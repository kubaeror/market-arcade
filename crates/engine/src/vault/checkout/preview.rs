//! Checkout line pricing, preview and cart revalidation with structured
//! change detection.

use super::{CheckoutLineView, CheckoutPreview, CheckoutRequest};
use crate::error::WorldError;
use crate::vault::pricing::{instance_quote, sku_quote};
use crate::vault::state::{CheckoutChange, HOUSE_RETAIL_ACTOR};
use crate::vault::unique::{sku_bulk_purchasable, sku_is_floatless_unique};
use domain::enums::TradePlatform;

#[allow(clippy::too_many_lines)]
fn price_lines(
    world: &crate::world::World,
    profile_id: &str,
    request: &CheckoutRequest,
) -> Result<Vec<CheckoutLineView>, WorldError> {
    let mut lines = Vec::with_capacity(request.items.len());
    let mut seen_instances = std::collections::BTreeSet::new();
    let mut stack_demands: std::collections::BTreeMap<String, u64> =
        std::collections::BTreeMap::new();
    for (index, item) in request.items.iter().enumerate() {
        let has_instance = item.instance_id.is_some();
        let has_sku = item.sku.is_some();
        if has_instance == has_sku {
            return Err(WorldError::InvalidQty(
                "each cart line needs exactly one of instance_id or sku".to_string(),
            ));
        }
        if let Some(instance_id) = &item.instance_id {
            let dedup_key = crate::vault::virtual_stock::parse_virtual_instance_id(instance_id)
                .map_or_else(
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
            let owned_by_house = instance.owner_id == HOUSE_RETAIL_ACTOR
                && !instance.is_escrowed()
                && !instance.is_locked_for(world.world_time_ms, TradePlatform::NonMarket);
            let promo = world.vault_active_promo(&instance.sku);
            let available = u64::from(owned_by_house);
            // SKU-level effective promo units across all available offers, so
            // a locked/sold line does not report the promo as sold out while
            // other offers remain. `available` stays per-line (0/1).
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
            });
        }
    }
    for line in &mut lines {
        if matches!(line.kind.as_str(), "stack" | "bulk")
            && line.valid
            && let Some(total_demand) = stack_demands.get(&line.sku)
            && *total_demand > line.available
        {
            line.valid = false;
            line.reason = Some("out_of_stock".to_string());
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
        if profile_id.trim().is_empty() {
            return Err(WorldError::ProfileNotFound);
        }
        let lines = price_lines(self, profile_id, request)?;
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
                let message = match reason.as_str() {
                    "price_changed" => format!(
                        "Price for {} changed to {} cents",
                        if line.sku.is_empty() {
                            "item"
                        } else {
                            &line.sku
                        },
                        line.unit_price_cents
                    ),
                    "out_of_stock" => format!(
                        "Only {} available for {}",
                        line.available,
                        if line.sku.is_empty() {
                            "item"
                        } else {
                            &line.sku
                        }
                    ),
                    "promo_changed" => "Promo stock changed".to_string(),
                    "instance_unavailable" => "Instance is no longer available".to_string(),
                    other => other.to_string(),
                };
                changed_lines.push(CheckoutChange {
                    index: line.index,
                    sku: line.sku.clone(),
                    display_name: self.catalog.display_name_for_sku(&line.sku),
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
                    "Checkout total changed from {} to {} cents",
                    request.expected_total_cents.unwrap_or_default(),
                    total_cents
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
