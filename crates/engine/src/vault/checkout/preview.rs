//! Checkout line pricing, preview and cart revalidation with structured
//! change detection and additive T36 offer selection.

use std::collections::{BTreeMap, BTreeSet};

use super::{CheckoutLineView, CheckoutPreview, CheckoutRequest};
use crate::error::WorldError;
use crate::vault::offers::{
    MAX_VAULT_ASK_LEVELS, VAULT_OFFER_SOURCE, VaultCheckoutSelection, VaultOfferBook, split_depth,
    validate_offer_generation, vault_ask_level_offer_id, vault_offer_id_for_instance,
    vault_offer_schedule,
};
use crate::vault::pricing::{instance_quote, sku_quote};
use crate::vault::state::{CheckoutChange, HOUSE_RETAIL_ACTOR};
use crate::vault::unique::{sku_bulk_purchasable, sku_is_floatless_unique};
use crate::vault::virtual_stock::parse_virtual_instance_id;
use domain::enums::TradePlatform;
use domain::format_usd_cents;

fn cached_book<'a>(
    world: &crate::world::World,
    cache: &'a mut BTreeMap<String, VaultOfferBook>,
    sku: &str,
    owner: Option<&str>,
) -> Result<&'a VaultOfferBook, WorldError> {
    if !cache.contains_key(sku) {
        let book = world.vault_offer_book(sku, owner)?;
        cache.insert(sku.to_string(), book);
    }
    Ok(cache.get(sku).expect("inserted offer book"))
}

fn slippage_bps(best_cents: Option<i64>, average_cents: i64) -> i64 {
    match best_cents {
        Some(best) if best > 0 && average_cents > best => {
            crate::valuation::mul_div_sat(average_cents.saturating_sub(best), 10_000, best).max(0)
        }
        _ => 0,
    }
}

fn validate_generation(
    book: &VaultOfferBook,
    expected: Option<u64>,
    offer_id: u32,
) -> Result<(), WorldError> {
    validate_offer_generation(book.generation, expected, offer_id)
}

#[allow(clippy::too_many_lines)]
fn price_lines(
    world: &crate::world::World,
    profile_id: &str,
    request: &CheckoutRequest,
    selection: &VaultCheckoutSelection,
) -> Result<Vec<CheckoutLineView>, WorldError> {
    let mut lines = Vec::with_capacity(request.items.len());
    let mut seen_instances = BTreeSet::new();
    let mut stack_demands: BTreeMap<String, u64> = BTreeMap::new();
    let mut books: BTreeMap<String, VaultOfferBook> = BTreeMap::new();
    for (index, item) in request.items.iter().enumerate() {
        let has_instance = item.instance_id.is_some();
        let has_sku = item.sku.is_some();
        if has_instance == has_sku {
            return Err(WorldError::InvalidQty(
                "each cart line needs exactly one of instance_id or sku".to_string(),
            ));
        }
        let line_selection = selection.line(index);
        let selected_generation = line_selection.and_then(|line| line.expected_generation);
        let selected_offer_id = line_selection.and_then(|line| line.offer_id);
        let selected_offer_ids = line_selection
            .and_then(|line| line.offer_ids.clone())
            .or_else(|| selected_offer_id.map(|offer_id| vec![offer_id]));
        let max_price_cents = line_selection.and_then(|line| line.max_price_cents);
        if let Some(instance_id) = &item.instance_id {
            let dedup_key = parse_virtual_instance_id(instance_id).map_or_else(
                || instance_id.clone(),
                |(sku, slot)| crate::vault::virtual_stock::virtual_instance_id(sku, slot),
            );
            if !seen_instances.insert(dedup_key) {
                return Err(WorldError::InvalidQty(format!(
                    "duplicate instance id `{instance_id}`"
                )));
            }
            let qty = item.qty.unwrap_or(1);
            if qty != 1 {
                return Err(WorldError::InvalidQty(
                    "unique instance line quantity must be 1".to_string(),
                ));
            }
            let Some(instance) = world.vault_lookup_offer_instance(instance_id) else {
                lines.push(CheckoutLineView {
                    index,
                    kind: "instance".to_string(),
                    instance_id: item.instance_id.clone(),
                    sku: String::new(),
                    qty: 1,
                    unit_price_cents: 0,
                    promo_id: None,
                    promo_discount_bps: None,
                    promo_available_units: None,
                    promo_qty_limit: None,
                    available: 0,
                    valid: false,
                    line_total_cents: 0,
                    reason: Some("instance_unavailable".to_string()),
                    selected_offer_ids: Vec::new(),
                    offer_generation: 0,
                    offer_expires_tick: 0,
                    offer_expires_at_ms: 0,
                    offer_ttl_ticks: 0,
                    weighted_average_price_cents: 0,
                    slippage_bps: 0,
                    offer_source: VAULT_OFFER_SOURCE.to_string(),
                });
                continue;
            };
            world.ensure_sku_retail_sellable(&instance.sku)?;
            let meta = world
                .catalog
                .sku(&instance.sku)
                .ok_or_else(|| WorldError::InvalidSku(instance.sku.clone()))?;
            if meta.stackable {
                return Err(WorldError::InvalidQty(format!(
                    "`{}` is stackable; use sku + qty",
                    instance.sku
                )));
            }
            *stack_demands.entry(instance.sku.clone()).or_insert(0) += 1;
            let quote = instance_quote(world, &instance, Some(profile_id))?;
            let book = cached_book(world, &mut books, &instance.sku, Some(profile_id))?.clone();
            validate_generation(
                &book,
                selected_generation.or(selection.expected_generation),
                selected_offer_id.unwrap_or(0),
            )?;
            let computed_offer_id = book
                .offers
                .iter()
                .find(|offer| offer.instance_id.as_deref() == Some(instance_id.as_str()))
                .map_or_else(
                    || vault_offer_id_for_instance(instance_id),
                    |offer| offer.offer_id,
                );
            if let Some(requested) = selected_offer_id
                && requested != computed_offer_id
            {
                return Err(WorldError::VaultOfferStale {
                    offer_id: requested,
                    reason: "unknown_offer".to_string(),
                });
            }
            if let Some(ids) = selected_offer_ids.as_ref()
                && (ids.len() != 1 || ids[0] != computed_offer_id)
            {
                return Err(WorldError::VaultOfferStale {
                    offer_id: ids.first().copied().unwrap_or(computed_offer_id),
                    reason: "unknown_offer".to_string(),
                });
            }
            if max_price_cents.is_some_and(|max| quote.sale_cents > max) {
                return Err(WorldError::VaultOfferStale {
                    offer_id: computed_offer_id,
                    reason: "price_above_limit".to_string(),
                });
            }
            let best_ask = book.ask_min_cents;
            let line_slippage = slippage_bps(best_ask, quote.sale_cents);
            if selection
                .max_slippage_bps
                .is_some_and(|max| line_slippage > max)
            {
                return Err(WorldError::VaultOfferStale {
                    offer_id: computed_offer_id,
                    reason: "slippage_exceeded".to_string(),
                });
            }
            let owned_by_house = instance.owner_id == HOUSE_RETAIL_ACTOR
                && !instance.is_escrowed()
                && !instance.is_locked_for(world.world_time_ms, TradePlatform::NonMarket);
            let promo = world.vault_active_promo(&instance.sku);
            let available = u64::from(owned_by_house);
            let promo_available_units = world.vault_effective_promo_available_units(&instance.sku);
            let line_total = quote.sale_cents.max(0);
            lines.push(CheckoutLineView {
                index,
                kind: "instance".to_string(),
                instance_id: item.instance_id.clone(),
                sku: instance.sku.clone(),
                qty: 1,
                unit_price_cents: quote.sale_cents,
                promo_id: promo.as_ref().map(|p| p.id.clone()),
                promo_discount_bps: promo.as_ref().map(|p| p.discount_bps),
                promo_available_units,
                promo_qty_limit: promo.as_ref().map(|p| p.qty_limit),
                available,
                valid: available >= 1,
                line_total_cents: line_total,
                reason: if available >= 1 {
                    None
                } else {
                    Some("instance_unavailable".to_string())
                },
                selected_offer_ids: vec![computed_offer_id],
                offer_generation: book.generation,
                offer_expires_tick: book.expires_tick,
                offer_expires_at_ms: book.expires_at_ms,
                offer_ttl_ticks: book.ttl_ticks,
                weighted_average_price_cents: quote.sale_cents,
                slippage_bps: line_slippage,
                offer_source: VAULT_OFFER_SOURCE.to_string(),
            });
        } else {
            let sku = item
                .sku
                .clone()
                .ok_or_else(|| WorldError::InvalidSku(String::new()))?;
            world.ensure_sku_retail_sellable(&sku)?;
            let meta = world
                .catalog
                .sku(&sku)
                .ok_or_else(|| WorldError::InvalidSku(sku.clone()))?;
            if !sku_bulk_purchasable(meta) {
                return Err(WorldError::InvalidQty(format!(
                    "`{sku}` is a unique variant; use instance_id"
                )));
            }
            let qty = item.qty.unwrap_or(1);
            if qty == 0 {
                return Err(WorldError::InvalidQty(
                    "cart line quantity must be positive".to_string(),
                ));
            }
            let kind = if sku_is_floatless_unique(meta) {
                "bulk"
            } else {
                "stack"
            };
            *stack_demands.entry(sku.clone()).or_insert(0) += qty;
            let quote = sku_quote(world, &sku, Some(profile_id))?;
            let selected_line_offer = selected_offer_id
                .or_else(|| {
                    selected_offer_ids
                        .as_ref()
                        .and_then(|ids| ids.first().copied())
                })
                .unwrap_or(0);
            if kind == "stack" {
                // Stackable offer books are a pure schedule + split-depth
                // projection; compute the few fields the line needs directly
                // instead of building and cloning a full offer book.
                let (
                    generation,
                    _issued_tick,
                    expires_tick,
                    ttl_ticks,
                    _current_tick,
                    expires_at_ms,
                ) = vault_offer_schedule(world);
                validate_offer_generation(
                    generation,
                    selected_generation.or(selection.expected_generation),
                    selected_line_offer,
                )?;
                let stock = world.vault_purchasable_stock_units_at(&sku, world.world_time_ms);
                let total = if quote.promo.is_some() {
                    quote.promo_available_units.unwrap_or(0)
                } else {
                    stock
                };
                let price = quote.sale_cents.max(1);
                let ask_levels: Vec<(u32, u64)> = if total > 0 {
                    split_depth(total, MAX_VAULT_ASK_LEVELS)
                        .into_iter()
                        .enumerate()
                        .map(|(index, level_qty)| {
                            let level = u32::try_from(index + 1).unwrap_or(u32::from(u8::MAX));
                            (vault_ask_level_offer_id(level), level_qty)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let best_ask = (total > 0).then_some(price);
                let mut chosen_offer_ids: Vec<u32> = Vec::new();
                if let Some(ids) = selected_offer_ids.as_ref() {
                    let mut seen = BTreeSet::new();
                    let mut capacity = 0u64;
                    for id in ids {
                        if !seen.insert(*id) {
                            return Err(WorldError::InvalidQty(format!(
                                "duplicate offer id `{id}`"
                            )));
                        }
                        let Some(level_qty) = ask_levels
                            .iter()
                            .find(|(offer_id, _)| offer_id == id)
                            .map(|(_, level_qty)| *level_qty)
                        else {
                            return Err(WorldError::VaultOfferStale {
                                offer_id: *id,
                                reason: "unknown_offer".to_string(),
                            });
                        };
                        if max_price_cents.is_some_and(|max| price > max) {
                            return Err(WorldError::VaultOfferStale {
                                offer_id: *id,
                                reason: "price_above_limit".to_string(),
                            });
                        }
                        capacity = capacity.saturating_add(level_qty);
                        chosen_offer_ids.push(*id);
                    }
                    if qty > capacity {
                        return Err(WorldError::VaultOfferStale {
                            offer_id: chosen_offer_ids.first().copied().unwrap_or(0),
                            reason: "insufficient_level_qty".to_string(),
                        });
                    }
                } else if max_price_cents.is_some_and(|max| quote.sale_cents > max) {
                    return Err(WorldError::VaultOfferStale {
                        offer_id: ask_levels.first().map_or(0, |(offer_id, _)| *offer_id),
                        reason: "price_above_limit".to_string(),
                    });
                } else {
                    let mut remaining = qty;
                    for (offer_id, level_qty) in &ask_levels {
                        if remaining == 0 {
                            break;
                        }
                        chosen_offer_ids.push(*offer_id);
                        remaining = remaining.saturating_sub((*level_qty).min(remaining));
                    }
                }
                let line_slippage = slippage_bps(best_ask, quote.sale_cents);
                if selection
                    .max_slippage_bps
                    .is_some_and(|max| line_slippage > max)
                {
                    return Err(WorldError::VaultOfferStale {
                        offer_id: chosen_offer_ids.first().copied().unwrap_or(0),
                        reason: "slippage_exceeded".to_string(),
                    });
                }
                let promo = quote.promo.as_ref();
                let promo_remaining = promo.map_or(stock, |promo| promo.remaining_qty);
                let effective_available = stock.min(promo_remaining);
                let promo_available_units = promo.map(|_| effective_available);
                let promo_qty_limit = promo.map(|promo| promo.qty_limit);
                let valid = qty <= effective_available;
                let reason = if valid {
                    None
                } else {
                    Some(if stock >= qty && promo_remaining < qty {
                        "promo_changed".to_string()
                    } else {
                        "out_of_stock".to_string()
                    })
                };
                let line_total = quote
                    .sale_cents
                    .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
                lines.push(CheckoutLineView {
                    index,
                    kind: kind.to_string(),
                    instance_id: None,
                    sku: sku.clone(),
                    qty,
                    unit_price_cents: quote.sale_cents,
                    promo_id: promo.map(|p| p.id.clone()),
                    promo_discount_bps: promo.map(|p| p.discount_bps),
                    promo_available_units,
                    promo_qty_limit,
                    available: effective_available,
                    valid,
                    line_total_cents: line_total,
                    reason,
                    selected_offer_ids: chosen_offer_ids,
                    offer_generation: generation,
                    offer_expires_tick: expires_tick,
                    offer_expires_at_ms: expires_at_ms,
                    offer_ttl_ticks: ttl_ticks,
                    weighted_average_price_cents: quote.sale_cents,
                    slippage_bps: line_slippage,
                    offer_source: VAULT_OFFER_SOURCE.to_string(),
                });
                continue;
            }
            let book = cached_book(world, &mut books, &sku, Some(profile_id))?.clone();
            validate_generation(
                &book,
                selected_generation.or(selection.expected_generation),
                selected_line_offer,
            )?;
            let mut chosen_offer_ids: Vec<u32> = Vec::new();
            {
                let candidates: Vec<_> = book
                    .offers
                    .iter()
                    .filter(|offer| offer.kind == "instance")
                    .cloned()
                    .collect();
                if let Some(ids) = selected_offer_ids.as_ref() {
                    if ids.is_empty() {
                        return Err(WorldError::InvalidQty(
                            "offer_ids must not be empty".to_string(),
                        ));
                    }
                    if u64::try_from(ids.len()).unwrap_or(u64::MAX) != qty {
                        return Err(WorldError::InvalidQty(
                            "offer_ids count must match line qty".to_string(),
                        ));
                    }
                    let mut seen = BTreeSet::new();
                    for id in ids {
                        if !seen.insert(*id) {
                            return Err(WorldError::InvalidQty(format!(
                                "duplicate offer id `{id}`"
                            )));
                        }
                        let Some(offer) = candidates.iter().find(|offer| offer.offer_id == *id)
                        else {
                            return Err(WorldError::VaultOfferStale {
                                offer_id: *id,
                                reason: "unknown_offer".to_string(),
                            });
                        };
                        if max_price_cents.is_some_and(|max| offer.price_cents > max) {
                            return Err(WorldError::VaultOfferStale {
                                offer_id: *id,
                                reason: "price_above_limit".to_string(),
                            });
                        }
                        chosen_offer_ids.push(*id);
                    }
                } else {
                    let mut eligible: Vec<_> = candidates
                        .iter()
                        .filter(|offer| max_price_cents.is_none_or(|max| offer.price_cents <= max))
                        .cloned()
                        .collect();
                    eligible.sort_by(|a, b| {
                        a.price_cents
                            .cmp(&b.price_cents)
                            .then_with(|| a.offer_id.cmp(&b.offer_id))
                    });
                    let take = usize::try_from(qty).unwrap_or(usize::MAX);
                    chosen_offer_ids = eligible
                        .iter()
                        .take(take)
                        .map(|offer| offer.offer_id)
                        .collect();
                    if chosen_offer_ids.len() < take
                        && max_price_cents.is_some()
                        && !eligible.is_empty()
                    {
                        return Err(WorldError::VaultOfferStale {
                            offer_id: chosen_offer_ids.first().copied().unwrap_or(0),
                            reason: "price_above_limit".to_string(),
                        });
                    }
                }
            }
            let best_ask = book.ask_min_cents;
            let line_slippage = slippage_bps(best_ask, quote.sale_cents);
            if selection
                .max_slippage_bps
                .is_some_and(|max| line_slippage > max)
            {
                return Err(WorldError::VaultOfferStale {
                    offer_id: chosen_offer_ids.first().copied().unwrap_or(0),
                    reason: "slippage_exceeded".to_string(),
                });
            }
            let stock = world.vault_purchasable_stock_units_at(&sku, world.world_time_ms);
            let promo = quote.promo.as_ref();
            let promo_remaining = promo.map_or(stock, |promo| promo.remaining_qty);
            let effective_available = stock.min(promo_remaining);
            let promo_available_units = promo.map(|_| effective_available);
            let promo_qty_limit = promo.map(|promo| promo.qty_limit);
            let valid = qty <= effective_available;
            let reason = if valid {
                None
            } else {
                Some(if stock >= qty && promo_remaining < qty {
                    "promo_changed".to_string()
                } else {
                    "out_of_stock".to_string()
                })
            };
            let line_total = quote
                .sale_cents
                .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            lines.push(CheckoutLineView {
                index,
                kind: kind.to_string(),
                instance_id: None,
                sku: sku.clone(),
                qty,
                unit_price_cents: quote.sale_cents,
                promo_id: promo.map(|p| p.id.clone()),
                promo_discount_bps: promo.map(|p| p.discount_bps),
                promo_available_units,
                promo_qty_limit,
                available: effective_available,
                valid,
                line_total_cents: line_total,
                reason,
                selected_offer_ids: chosen_offer_ids,
                offer_generation: book.generation,
                offer_expires_tick: book.expires_tick,
                offer_expires_at_ms: book.expires_at_ms,
                offer_ttl_ticks: book.ttl_ticks,
                weighted_average_price_cents: quote.sale_cents,
                slippage_bps: line_slippage,
                offer_source: VAULT_OFFER_SOURCE.to_string(),
            });
        }
    }
    for line in &mut lines {
        if !line.valid || line.sku.is_empty() {
            continue;
        }
        let Some(total_demand) = stack_demands.get(&line.sku).copied() else {
            continue;
        };
        let has_promo = line.promo_id.is_some();
        let capacity = match line.kind.as_str() {
            "instance" if has_promo => line.promo_available_units.unwrap_or(line.available),
            "stack" | "bulk" => line.available,
            _ => continue,
        };
        if total_demand > capacity {
            line.valid = false;
            let stock = world.vault_purchasable_stock_units_at(&line.sku, world.world_time_ms);
            line.reason = Some(if has_promo && stock >= total_demand {
                "promo_changed".to_string()
            } else {
                "out_of_stock".to_string()
            });
        }
    }
    Ok(lines)
}

impl crate::world::World {
    /// Previews checkout lines at current prices/stock/promos and reports
    /// structured changes relative to client expectations.
    ///
    /// # Errors
    ///
    /// Returns validation errors for malformed lines or unknown SKUs.
    pub fn preview_checkout(
        &self,
        profile_id: &str,
        request: &CheckoutRequest,
    ) -> Result<CheckoutPreview, WorldError> {
        self.preview_checkout_with_selection(
            profile_id,
            request,
            &VaultCheckoutSelection::default(),
        )
    }

    /// Previews checkout lines with additive T36 offer selection and stale
    /// generation/slippage/price-cap guards.
    ///
    /// # Errors
    ///
    /// Returns validation, out-of-stock or `vault_offer_stale` errors.
    #[allow(clippy::too_many_lines)]
    pub fn preview_checkout_with_selection(
        &self,
        profile_id: &str,
        request: &CheckoutRequest,
        selection: &VaultCheckoutSelection,
    ) -> Result<CheckoutPreview, WorldError> {
        if profile_id.trim().is_empty() {
            return Err(WorldError::ProfileNotFound);
        }
        let lines = price_lines(self, profile_id, request, selection)?;
        let (default_generation, _issued, default_expires_tick, default_ttl, _cur, default_exp) =
            vault_offer_schedule(self);
        let offer_generation = lines
            .first()
            .map_or(default_generation, |line| line.offer_generation);
        let offer_expires_tick = lines
            .first()
            .map_or(default_expires_tick, |line| line.offer_expires_tick);
        let offer_expires_at_ms = lines
            .first()
            .map_or(default_exp, |line| line.offer_expires_at_ms);
        let offer_ttl_ticks = lines
            .first()
            .map_or(default_ttl, |line| line.offer_ttl_ticks);
        // Only valid lines contribute to the payable total and item count;
        // invalid/out-of-stock lines keep their quoted line fields for UI
        // display but never inflate accounting totals.
        let total_cents = lines
            .iter()
            .filter(|line| line.valid)
            .map(|line| line.line_total_cents)
            .fold(0i64, i64::saturating_add);
        let item_count = lines
            .iter()
            .filter(|line| line.valid)
            .map(|line| line.qty)
            .fold(0u64, u64::saturating_add);
        let mut changed_lines = Vec::new();
        for (line, req_item) in lines.iter().zip(request.items.iter()) {
            let expected = req_item.expected_unit_price_cents;
            let mut reason: Option<String> = None;
            if !line.valid {
                reason = Some(line.reason.clone().unwrap_or_else(|| "out_of_stock".into()));
            } else if expected.is_some_and(|price| price != line.unit_price_cents) {
                reason = Some("price_changed".to_string());
            }
            if let Some(reason) = reason {
                let display_name = self.catalog.display_name_for_sku(&line.sku);
                let item_label = display_name.clone().unwrap_or_else(|| {
                    if line.sku.is_empty() {
                        "item".to_string()
                    } else {
                        self.player_item_name(&line.sku)
                    }
                });
                let message = match reason.as_str() {
                    "price_changed" => format!(
                        "Price for {item_label} changed to {}",
                        format_usd_cents(line.unit_price_cents)
                    ),
                    "out_of_stock" => format!("Only {} available for {item_label}", line.available),
                    "promo_changed" => "Promo stock changed".to_string(),
                    "instance_unavailable" => "Instance is no longer available".to_string(),
                    other => other.to_string(),
                };
                changed_lines.push(CheckoutChange {
                    index: line.index,
                    sku: line.sku.clone(),
                    display_name,
                    instance_id: line.instance_id.clone(),
                    expected_unit_price_cents: expected,
                    current_unit_price_cents: line.unit_price_cents,
                    available: line.available,
                    reason,
                    message,
                });
            }
        }
        let total_changed = request
            .expected_total_cents
            .is_some_and(|expected| expected != total_cents);
        if total_changed {
            changed_lines.push(CheckoutChange {
                index: lines.len(),
                sku: "total".to_string(),
                display_name: None,
                instance_id: None,
                expected_unit_price_cents: request.expected_total_cents,
                current_unit_price_cents: total_cents,
                available: 0,
                reason: "total_changed".to_string(),
                message: format!(
                    "Checkout total changed from {} to {}",
                    format_usd_cents(request.expected_total_cents.unwrap_or_default()),
                    format_usd_cents(total_cents)
                ),
            });
        }
        let all_available = lines.iter().all(|line| line.valid);
        let balance_cents = self.venue_balance(profile_id, domain::Wallet::Vault).max(0);
        let sufficient = balance_cents >= total_cents;
        let shortfall_cents = total_cents.saturating_sub(balance_cents).max(0);
        Ok(CheckoutPreview {
            lines,
            changed_lines,
            total_cents,
            expected_total_cents: request.expected_total_cents,
            total_changed,
            all_available,
            balance_cents,
            sufficient,
            shortfall_cents,
            item_count,
            requires_confirmation: !all_available || total_changed,
            offer_generation,
            offer_revision: self.revision,
            offer_expires_tick,
            offer_expires_at_ms,
            offer_ttl_ticks,
            offer_source: VAULT_OFFER_SOURCE.to_string(),
            max_slippage_bps: selection.max_slippage_bps,
        })
    }

    /// Cart revalidation endpoint helper: computes the same preview.
    ///
    /// # Errors
    ///
    /// Returns validation errors for malformed lines or unknown SKUs.
    pub fn revalidate_checkout(
        &self,
        profile_id: &str,
        request: &CheckoutRequest,
    ) -> Result<CheckoutPreview, WorldError> {
        self.preview_checkout(profile_id, request)
    }
}
