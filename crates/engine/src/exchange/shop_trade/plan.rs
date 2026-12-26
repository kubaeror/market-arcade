//! Read-only shop trade planning: give-side `TradeDesk` receive valuation with
//! the permanent A-1 promo-purchase guard, receive-side Vault retail pricing
//! with active promo/stock caps, top-up computation and structured change
//! detection.

use domain::enums::TradePlatform;
use domain::format_usd_cents;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::error::WorldError;
use crate::exchange::PartnerModel;
use crate::exchange::partners::{
    PartnerItemSide, partner_line_value_cents, partner_line_value_cents_for_owner,
};
use crate::inventory::{SellPlan, StackTake};
use crate::vault::PromoView;
use crate::vault::pricing::{
    instance_normal_sale_cents, instance_quote, sku_normal_sale_from_reference, sku_quote,
};
use crate::vault::state::{CheckoutChange, HOUSE_RETAIL_ACTOR, Promo};
use crate::vault::unique::{sku_bulk_purchasable, sku_is_floatless_unique};
use crate::vault::virtual_stock::{
    parse_virtual_instance_id, virtual_instance_id, virtual_offer_pool,
};

use super::types::{
    ShopGiveLineView, ShopReceiveLineView, ShopTradeIssue, ShopTradePreview, ShopTradeRequest,
};

pub(super) struct GiveInstanceExec {
    pub(super) instance_id: String,
    pub(super) sku: String,
    pub(super) line_value_cents: i64,
    pub(super) cost_basis_cents: i64,
    pub(super) origin_source: String,
}

pub(super) struct GiveStackExec {
    pub(super) sku: String,
    pub(super) qty: u64,
    pub(super) line_value_cents: i64,
    pub(super) takes: Vec<StackTake>,
    pub(super) cost_basis_cents: i64,
    pub(super) origin_sources: Vec<String>,
}

pub(super) enum GiveExec {
    Instance(GiveInstanceExec),
    Stack(GiveStackExec),
}

pub(super) struct PlannedShopTrade {
    pub(super) preview: ShopTradePreview,
    pub(super) give_exec: Vec<GiveExec>,
}

fn overflow_qty() -> WorldError {
    WorldError::InvalidQty("shop trade quantity exceeds supported range".to_string())
}

fn overflow_amount() -> WorldError {
    WorldError::InvalidQty("shop trade value overflow".to_string())
}

fn checked_i64_qty(qty: u64) -> Result<i64, WorldError> {
    i64::try_from(qty).map_err(|_| overflow_qty())
}

fn price_message(reason: &str, item_name: &str, current: i64, available: u64) -> String {
    match reason {
        "price_changed" => format!(
            "Price for {item_name} changed to {}",
            format_usd_cents(current)
        ),
        "out_of_stock" => format!("Only {available} available for {item_name}"),
        "promo_changed" => {
            format!("Promo stock changed for {item_name} (only {available} available)")
        }
        "instance_unavailable" => {
            format!("Instance offer for {item_name} is no longer available")
        }
        other => other.to_string(),
    }
}

#[allow(clippy::too_many_lines)]
fn plan_give(
    world: &crate::world::World,
    profile_id: &str,
    request: &ShopTradeRequest,
) -> Result<Vec<(ShopGiveLineView, GiveExec)>, WorldError> {
    let mut out = Vec::new();
    let mut seen_instances = BTreeSet::new();
    let mut seen_stack_skus = BTreeSet::new();
    for instance_id in &request.give_instances {
        if !seen_instances.insert(instance_id.clone()) {
            return Err(WorldError::InvalidQty(format!(
                "duplicate give instance id `{instance_id}`"
            )));
        }
        let instance = world.inventory.instances.get(instance_id).ok_or_else(|| {
            WorldError::InstanceNotFound {
                instance_id: instance_id.clone(),
            }
        })?;
        if instance.owner_id != profile_id {
            return Err(WorldError::InstanceNotFound {
                instance_id: instance_id.clone(),
            });
        }
        if instance.is_collateral() {
            return Err(WorldError::CollateralLocked {
                item_id: instance_id.clone(),
            });
        }
        if instance.escrow_order_id.is_some() {
            return Err(WorldError::InvalidQty(format!(
                "instance `{instance_id}` is escrowed in an order"
            )));
        }
        if instance.is_locked_for(world.world_time_ms, TradePlatform::NonMarket) {
            return Err(WorldError::ItemLocked {
                item_id: instance_id.clone(),
                unlock_at_ms: instance.unlock_at_ms.unwrap_or(world.world_time_ms),
                lock_scope: instance.lock_scope,
            });
        }
        world.ensure_sku_tradable(&instance.sku)?;
        let meta = world
            .catalog
            .sku(&instance.sku)
            .ok_or_else(|| WorldError::InvalidSku(instance.sku.clone()))?;
        if meta.stackable {
            return Err(WorldError::InvalidQty(format!(
                "`{}` is stackable; use give_stacks",
                instance.sku
            )));
        }
        let unit_fvm_cents = world
            .venue_unit_fvm_cents(&instance.sku, Some(instance_id))
            .max(1);
        let line_value_cents = partner_line_value_cents_for_owner(
            world,
            PartnerModel::TradeDesk,
            profile_id,
            &instance.sku,
            Some(instance_id),
            1,
            PartnerItemSide::PartnerReceives,
        )
        .max(0);
        let promo_purchase = instance.promo_purchase;
        let promo_guard_cap_cents =
            promo_purchase.then(|| world.promo_purchase_guard_cap(instance.cost_basis_cents));
        let index = out.len();
        let view = ShopGiveLineView {
            index,
            kind: "instance".to_string(),
            instance_id: Some(instance_id.clone()),
            sku: instance.sku.clone(),
            qty: 1,
            unit_fvm_cents,
            unit_value_cents: line_value_cents,
            line_value_cents,
            promo_purchase,
            promo_guard_cap_cents,
        };
        let exec = GiveInstanceExec {
            instance_id: instance_id.clone(),
            sku: instance.sku.clone(),
            line_value_cents,
            cost_basis_cents: instance.cost_basis_cents,
            origin_source: instance.effective_origin_source().to_string(),
        };
        out.push((view, GiveExec::Instance(exec)));
    }
    for line in &request.give_stacks {
        let sku = line.sku.clone();
        world.ensure_sku_tradable(&sku)?;
        let meta = world
            .catalog
            .sku(&sku)
            .ok_or_else(|| WorldError::InvalidSku(sku.clone()))?;
        if !meta.stackable {
            return Err(WorldError::InvalidQty(format!(
                "`{sku}` is a unique variant; use give_instances"
            )));
        }
        if line.qty == 0 {
            return Err(WorldError::InvalidQty(
                "give stack quantity must be positive".to_string(),
            ));
        }
        let qty_i = checked_i64_qty(line.qty)?;
        if !seen_stack_skus.insert(sku.clone()) {
            return Err(WorldError::InvalidQty(format!(
                "duplicate give stack sku `{sku}`"
            )));
        }
        let takes = match world.plan_sell_for(
            TradePlatform::NonMarket,
            profile_id,
            &sku,
            true,
            line.qty,
            None,
        )? {
            SellPlan::Stacks(takes) => takes,
            SellPlan::Instances(_) => {
                return Err(WorldError::InvalidQty(format!(
                    "`{sku}` is stackable; use quantity"
                )));
            }
        };
        if takes.iter().map(|take| take.qty).sum::<u64>() != line.qty {
            return Err(WorldError::InsufficientItems {
                sku,
                requested: line.qty,
                available: 0,
            });
        }
        let unit_fvm_cents = world.venue_unit_fvm_cents(&sku, None).max(1);
        let normal_unit = partner_line_value_cents(
            world,
            PartnerModel::TradeDesk,
            &sku,
            None,
            1,
            PartnerItemSide::PartnerReceives,
        )
        .max(0);
        if normal_unit > 0 && normal_unit.checked_mul(qty_i).is_none() {
            return Err(overflow_amount());
        }
        let line_value_cents = partner_line_value_cents_for_owner(
            world,
            PartnerModel::TradeDesk,
            profile_id,
            &sku,
            None,
            line.qty,
            PartnerItemSide::PartnerReceives,
        )
        .max(0);
        let mut promo_purchase = false;
        let mut cost_basis_cents = 0i64;
        let mut origin_sources: Vec<String> = Vec::new();
        for take in &takes {
            cost_basis_cents = cost_basis_cents.saturating_add(take.cost_basis_cents);
            if let Some(stack) = world.inventory.stacks.get(&take.stack_id) {
                promo_purchase |= stack.promo_purchase;
                let source = stack.effective_origin_source().to_string();
                if !source.is_empty() && !origin_sources.contains(&source) {
                    origin_sources.push(source);
                }
            }
        }
        let promo_guard_cap_cents = if promo_purchase {
            world
                .promo_purchase_stack_guard_line(profile_id, &sku, line.qty, normal_unit)
                .map(|line| line.total_cents)
                .or(Some(line_value_cents))
        } else {
            None
        };
        let index = out.len();
        let view = ShopGiveLineView {
            index,
            kind: "stack".to_string(),
            instance_id: None,
            sku: sku.clone(),
            qty: line.qty,
            unit_fvm_cents,
            unit_value_cents: line_value_cents / qty_i,
            line_value_cents,
            promo_purchase,
            promo_guard_cap_cents,
        };
        let exec = GiveStackExec {
            sku,
            qty: line.qty,
            line_value_cents,
            takes,
            cost_basis_cents,
            origin_sources,
        };
        out.push((view, GiveExec::Stack(exec)));
    }
    Ok(out)
}

fn unavailable_unique_line(
    world: &crate::world::World,
    profile_id: &str,
    index: usize,
    instance_id: &str,
    sku: &str,
) -> Result<ShopReceiveLineView, WorldError> {
    // Stale virtual offers still resolve their deterministic instance
    // attributes so the shown/changed price matches the instance quote (and
    // the catalog detail quote) rather than a SKU-level quote without
    // attribute premiums. Never-existing slots fall back to the SKU quote.
    let virtual_offer = virtual_offer_pool(world, sku)
        .into_iter()
        .find(|offer| offer.id == instance_id);
    let (unit_price, normal_unit) = if let Some(offer) = virtual_offer.as_ref() {
        let quote = instance_quote(world, offer, Some(profile_id))?;
        let normal = instance_normal_sale_cents(world, offer, Some(profile_id))?;
        (quote.sale_cents, normal.max(1))
    } else {
        let quote = sku_quote(world, sku, Some(profile_id))?;
        let reference = world.market_reference_price(sku)?.max(1);
        let normal =
            sku_normal_sale_from_reference(world, sku, Some(profile_id), reference)?.max(1);
        (quote.sale_cents, normal)
    };
    let promo = world.vault_active_promo(sku);
    let promo_view = promo.as_ref().map(|promo| {
        PromoView::from_promo(
            promo,
            world.world_time_ms,
            world.vault_purchasable_stock_units(sku),
        )
    });
    let line_total = unit_price;
    Ok(ShopReceiveLineView {
        index,
        kind: "instance".to_string(),
        instance_id: Some(instance_id.to_string()),
        sku: sku.to_string(),
        qty: 1,
        valid: false,
        reason: Some("instance_unavailable".to_string()),
        available: 0,
        stock_units: world.vault_stock_units(sku),
        normal_unit_price_cents: normal_unit,
        unit_price_cents: unit_price,
        promo_savings_cents: normal_unit.saturating_sub(unit_price).max(0),
        line_total_cents: line_total,
        promo_available_units: promo.as_ref().map(|_| 0),
        promo_id: promo.as_ref().map(|p| p.id.clone()),
        promo_discount_bps: promo.as_ref().map(|p| p.discount_bps),
        promo_end_at_ms: promo.as_ref().map(|p| p.end_at_ms),
        promo_remaining_qty: promo.as_ref().map(Promo::remaining),
        promo_qty_limit: promo.as_ref().map(|p| p.qty_limit),
        promo: promo_view,
    })
}

fn instance_offer_is_available(
    instance: &crate::inventory::ItemInstance,
    world_time_ms: i64,
) -> bool {
    instance.owner_id == HOUSE_RETAIL_ACTOR
        && !instance.is_escrowed()
        && !instance.is_collateral()
        && !instance.is_locked_for(world_time_ms, TradePlatform::NonMarket)
}

#[allow(clippy::too_many_lines)]
fn plan_receive(
    world: &crate::world::World,
    profile_id: &str,
    request: &ShopTradeRequest,
) -> Result<Vec<ShopReceiveLineView>, WorldError> {
    let mut lines = Vec::with_capacity(request.receive_items.len());
    let mut seen_instances = BTreeSet::new();
    let mut seen_stack_skus = BTreeSet::new();
    let mut reserved_instance_by_sku: BTreeMap<String, u64> = BTreeMap::new();
    for item in &request.receive_items {
        if let Some(instance_id) = &item.instance_id
            && let Some(instance) = world.vault_lookup_offer_instance(instance_id)
            && instance_offer_is_available(&instance, world.world_time_ms)
        {
            *reserved_instance_by_sku.entry(instance.sku).or_insert(0) += 1;
        }
    }
    for (index, item) in request.receive_items.iter().enumerate() {
        let has_instance = item.instance_id.is_some();
        let has_sku = item.sku.is_some();
        if has_instance == has_sku {
            return Err(WorldError::InvalidQty(
                "each receive line needs exactly one of instance_id or sku".to_string(),
            ));
        }
        if let Some(instance_id) = &item.instance_id {
            let qty = item.qty.unwrap_or(1);
            if qty != 1 {
                return Err(WorldError::InvalidQty(
                    "unique instance line quantity must be 1".to_string(),
                ));
            }
            let dedup_key = parse_virtual_instance_id(instance_id).map_or_else(
                || instance_id.clone(),
                |(sku, slot)| virtual_instance_id(sku, slot),
            );
            if !seen_instances.insert(dedup_key) {
                return Err(WorldError::InvalidQty(format!(
                    "duplicate instance id `{instance_id}`"
                )));
            }
            let Some(instance) = world.vault_lookup_offer_instance(instance_id) else {
                if let Some((sku, slot)) = parse_virtual_instance_id(instance_id)
                    && virtual_instance_id(sku, slot) == *instance_id
                    && world.catalog.sku(sku).is_some()
                {
                    world.ensure_sku_tradable(sku)?;
                    let meta = world
                        .catalog
                        .sku(sku)
                        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
                    if meta.stackable {
                        return Err(WorldError::InvalidQty(format!(
                            "`{sku}` is stackable; use sku + qty"
                        )));
                    }
                    lines.push(unavailable_unique_line(
                        world,
                        profile_id,
                        index,
                        instance_id,
                        sku,
                    )?);
                    continue;
                }
                return Err(WorldError::InstanceNotFound {
                    instance_id: instance_id.clone(),
                });
            };
            world.ensure_sku_tradable(&instance.sku)?;
            if !world.is_sku_retail_sellable(&instance.sku) {
                return Err(WorldError::ItemNotTradable {
                    sku: instance.sku.clone(),
                });
            }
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
            let owned_by_house = instance_offer_is_available(&instance, world.world_time_ms);
            let available = u64::from(owned_by_house);
            let quote = instance_quote(world, &instance, Some(profile_id))?;
            let normal_unit = instance_normal_sale_cents(world, &instance, Some(profile_id))?;
            let promo = world.vault_active_promo(&instance.sku);
            let promo_view = promo.as_ref().map(|promo| {
                PromoView::from_promo(
                    promo,
                    world.world_time_ms,
                    world.vault_purchasable_stock_units(&instance.sku),
                )
            });
            let promo_available_units =
                promo.as_ref().map(|promo| available.min(promo.remaining()));
            let unit_price = quote.sale_cents;
            let savings = normal_unit.saturating_sub(unit_price).max(0);
            let valid = available >= 1;
            let reason = if valid {
                None
            } else {
                Some("instance_unavailable".to_string())
            };
            lines.push(ShopReceiveLineView {
                index,
                kind: "instance".to_string(),
                instance_id: Some(instance_id.clone()),
                sku: instance.sku.clone(),
                qty: 1,
                valid,
                reason,
                available,
                stock_units: world.vault_stock_units(&instance.sku),
                normal_unit_price_cents: normal_unit,
                unit_price_cents: unit_price,
                promo_savings_cents: savings,
                line_total_cents: unit_price,
                promo_available_units,
                promo_id: promo.as_ref().map(|p| p.id.clone()),
                promo_discount_bps: promo.as_ref().map(|p| p.discount_bps),
                promo_end_at_ms: promo.as_ref().map(|p| p.end_at_ms),
                promo_remaining_qty: promo.as_ref().map(Promo::remaining),
                promo_qty_limit: promo.as_ref().map(|p| p.qty_limit),
                promo: promo_view,
            });
        } else {
            let sku = item
                .sku
                .clone()
                .ok_or_else(|| WorldError::InvalidSku(String::new()))?;
            world.ensure_sku_tradable(&sku)?;
            let meta = world
                .catalog
                .sku(&sku)
                .ok_or_else(|| WorldError::InvalidSku(sku.clone()))?;
            if !sku_bulk_purchasable(meta) {
                return Err(WorldError::InvalidQty(format!(
                    "`{sku}` is a unique variant; use instance_id"
                )));
            }
            let kind = if sku_is_floatless_unique(meta) {
                "bulk"
            } else {
                "stack"
            };
            if !seen_stack_skus.insert(sku.clone()) {
                return Err(WorldError::InvalidQty(format!(
                    "duplicate receive stack sku `{sku}`"
                )));
            }
            let qty = item.qty.unwrap_or(1);
            if qty == 0 {
                return Err(WorldError::InvalidQty(
                    "shop trade quantity must be positive".to_string(),
                ));
            }
            let qty_i = checked_i64_qty(qty)?;
            let quote = sku_quote(world, &sku, Some(profile_id))?;
            let reference = world.market_reference_price(&sku)?.max(1);
            let normal_unit =
                sku_normal_sale_from_reference(world, &sku, Some(profile_id), reference)?;
            let unit_price = quote.sale_cents.max(1);
            let line_total = unit_price.checked_mul(qty_i).ok_or_else(overflow_amount)?;
            let savings_unit = normal_unit.saturating_sub(unit_price).max(0);
            let promo_savings_cents = savings_unit
                .checked_mul(qty_i)
                .ok_or_else(overflow_amount)?;
            let stock_units = world.vault_stock_units(&sku);
            let reserved_instances = if sku_is_floatless_unique(meta) {
                reserved_instance_by_sku.get(&sku).copied().unwrap_or(0)
            } else {
                0
            };
            let available = quote
                .promo_available_units
                .unwrap_or_else(|| world.vault_purchasable_stock_units(&sku))
                .saturating_sub(reserved_instances);
            let promo_available_units = quote
                .promo_available_units
                .map(|units| units.saturating_sub(reserved_instances));
            let stock_for_line = stock_units.saturating_sub(reserved_instances);
            let promo_remaining = quote.promo.as_ref().map(|promo| promo.remaining_qty);
            let valid = qty <= available;
            let reason = if valid {
                None
            } else {
                Some(
                    if promo_remaining
                        .is_some_and(|remaining| stock_for_line >= qty && remaining < qty)
                    {
                        "promo_changed".to_string()
                    } else {
                        "out_of_stock".to_string()
                    },
                )
            };
            lines.push(ShopReceiveLineView {
                index,
                kind: kind.to_string(),
                instance_id: None,
                sku,
                qty,
                valid,
                reason,
                available,
                stock_units,
                normal_unit_price_cents: normal_unit,
                unit_price_cents: unit_price,
                promo_savings_cents,
                line_total_cents: line_total,
                promo: quote.promo.clone(),
                promo_id: quote.promo.as_ref().map(|promo| promo.id.clone()),
                promo_discount_bps: quote.promo.as_ref().map(|promo| promo.discount_bps),
                promo_end_at_ms: quote.promo.as_ref().map(|promo| promo.end_at_ms),
                promo_remaining_qty: quote.promo.as_ref().map(|promo| promo.remaining_qty),
                promo_qty_limit: quote.promo.as_ref().map(|promo| promo.qty_limit),
                promo_available_units,
            });
        }
    }
    Ok(lines)
}

#[allow(clippy::too_many_lines)]
pub(super) fn plan_shop_trade(
    world: &crate::world::World,
    profile_id: &str,
    request: &ShopTradeRequest,
) -> Result<PlannedShopTrade, WorldError> {
    let profile = world
        .profile(profile_id)
        .ok_or(WorldError::ProfileNotFound)?;
    if profile.retired {
        return Err(WorldError::ProfileRetired);
    }
    if request.give_instances.is_empty() && request.give_stacks.is_empty() {
        return Err(WorldError::InvalidQty(
            "shop trade give side must not be empty".to_string(),
        ));
    }
    if request.receive_items.is_empty() {
        return Err(WorldError::InvalidQty(
            "shop trade receive side must not be empty".to_string(),
        ));
    }
    let give_plan = plan_give(world, profile_id, request)?;
    let receive_lines = plan_receive(world, profile_id, request)?;
    let mut give_lines = Vec::with_capacity(give_plan.len());
    let mut give_exec = Vec::with_capacity(give_plan.len());
    let mut give_value_cents = 0i64;
    let mut give_item_count = 0u64;
    for (view, exec) in give_plan {
        give_value_cents = give_value_cents
            .checked_add(view.line_value_cents)
            .ok_or_else(overflow_amount)?;
        give_item_count = give_item_count.saturating_add(view.qty);
        give_lines.push(view);
        give_exec.push(exec);
    }
    let mut receive_value_cents = 0i64;
    let mut promo_savings_cents = 0i64;
    let mut receive_item_count = 0u64;
    for line in &receive_lines {
        receive_value_cents = receive_value_cents
            .checked_add(line.line_total_cents)
            .ok_or_else(overflow_amount)?;
        promo_savings_cents = promo_savings_cents
            .checked_add(line.promo_savings_cents)
            .ok_or_else(overflow_amount)?;
        receive_item_count = receive_item_count.saturating_add(line.qty);
    }
    let required_topup_cents = receive_value_cents.saturating_sub(give_value_cents).max(0);
    let excess_give_value_cents = give_value_cents.saturating_sub(receive_value_cents).max(0);
    let give_exceeds_receive = give_value_cents > receive_value_cents;
    let wallet_vault_cents = world
        .venue_balance(profile_id, domain::enums::Wallet::Vault)
        .max(0);
    let sufficient_balance = wallet_vault_cents >= required_topup_cents;
    let shortfall_cents = required_topup_cents
        .saturating_sub(wallet_vault_cents)
        .max(0);
    let vault_balance_after_cents = wallet_vault_cents
        .saturating_sub(required_topup_cents)
        .max(0);
    let all_available = receive_lines.iter().all(|line| line.valid);

    let mut changed_lines = Vec::new();
    let mut issues = Vec::new();
    for (line, item) in receive_lines.iter().zip(request.receive_items.iter()) {
        let reason = if !line.valid {
            Some(line.reason.clone().unwrap_or_else(|| "out_of_stock".into()))
        } else if item
            .expected_unit_price_cents
            .is_some_and(|expected| expected != line.unit_price_cents)
        {
            Some("price_changed".to_string())
        } else {
            None
        };
        if let Some(reason) = reason {
            let item_name = world.player_item_name(&line.sku);
            let message = price_message(&reason, &item_name, line.unit_price_cents, line.available);
            if !line.valid {
                issues.push(ShopTradeIssue {
                    code: reason.clone(),
                    message: message.clone(),
                    sku: Some(line.sku.clone()),
                    display_name: world.catalog.display_name_for_sku(&line.sku),
                    instance_id: line.instance_id.clone(),
                });
            }
            changed_lines.push(CheckoutChange {
                index: line.index,
                sku: line.sku.clone(),
                display_name: world.catalog.display_name_for_sku(&line.sku),
                instance_id: line.instance_id.clone(),
                expected_unit_price_cents: item.expected_unit_price_cents,
                current_unit_price_cents: line.unit_price_cents,
                available: line.available,
                reason,
                message,
            });
        }
    }
    let line_count = receive_lines.len();
    if let Some(expected) = request.expected_receive_value_cents
        && expected != receive_value_cents
    {
        changed_lines.push(CheckoutChange {
            index: line_count,
            sku: "total".to_string(),
            display_name: None,
            instance_id: None,
            expected_unit_price_cents: Some(expected),
            current_unit_price_cents: receive_value_cents,
            available: 0,
            reason: "total_changed".to_string(),
            message: format!(
                "Shop trade total changed from {} to {}",
                format_usd_cents(expected),
                format_usd_cents(receive_value_cents)
            ),
        });
    }
    if let Some(expected) = request.expected_give_value_cents
        && expected != give_value_cents
    {
        changed_lines.push(CheckoutChange {
            index: line_count.saturating_add(1),
            sku: "give_value".to_string(),
            display_name: None,
            instance_id: None,
            expected_unit_price_cents: Some(expected),
            current_unit_price_cents: give_value_cents,
            available: 0,
            reason: "give_value_changed".to_string(),
            message: format!(
                "Shop trade give value changed from {} to {}",
                format_usd_cents(expected),
                format_usd_cents(give_value_cents)
            ),
        });
    }
    if let Some(expected) = request.expected_topup_cents
        && expected != required_topup_cents
    {
        changed_lines.push(CheckoutChange {
            index: line_count.saturating_add(2),
            sku: "topup".to_string(),
            display_name: None,
            instance_id: None,
            expected_unit_price_cents: Some(expected),
            current_unit_price_cents: required_topup_cents,
            available: 0,
            reason: "topup_changed".to_string(),
            message: format!(
                "Shop trade top-up changed from {} to {}",
                format_usd_cents(expected),
                format_usd_cents(required_topup_cents)
            ),
        });
    }
    let has_expectation_change = changed_lines.iter().any(|line| {
        matches!(
            line.reason.as_str(),
            "price_changed" | "total_changed" | "give_value_changed" | "topup_changed"
        )
    });
    if has_expectation_change {
        let mut message = String::new();
        for (position, line) in changed_lines
            .iter()
            .filter(|line| {
                matches!(
                    line.reason.as_str(),
                    "price_changed" | "total_changed" | "give_value_changed" | "topup_changed"
                )
            })
            .enumerate()
        {
            if position > 0 {
                message.push_str("; ");
            }
            let _ = write!(message, "{}", line.message);
        }
        issues.push(ShopTradeIssue {
            code: "shop_trade_conflict".to_string(),
            message,
            sku: None,
            display_name: None,
            instance_id: None,
        });
    }
    if give_exceeds_receive {
        issues.push(ShopTradeIssue {
            code: "insufficient_shop_value".to_string(),
            message: format!(
                "Give-side value {} exceeds receive-side value {}; excess value is not paid out",
                format_usd_cents(give_value_cents),
                format_usd_cents(receive_value_cents)
            ),
            sku: None,
            display_name: None,
            instance_id: None,
        });
    }
    if !sufficient_balance {
        issues.push(ShopTradeIssue {
            code: "insufficient_funds".to_string(),
            message: format!(
                "Vault Balance {} is short of the {} top-up",
                format_usd_cents(wallet_vault_cents),
                format_usd_cents(required_topup_cents)
            ),
            sku: None,
            display_name: None,
            instance_id: None,
        });
    }
    let valid = all_available && !give_exceeds_receive;
    let can_execute =
        valid && changed_lines.is_empty() && sufficient_balance && receive_value_cents > 0;
    let preview = ShopTradePreview {
        valid,
        can_execute,
        all_available,
        sufficient_balance,
        give_lines,
        receive_lines,
        changed_lines,
        issues,
        give_value_cents,
        receive_value_cents,
        promo_savings_cents,
        required_topup_cents,
        excess_give_value_cents,
        give_exceeds_receive,
        wallet_vault_cents,
        vault_balance_after_cents,
        shortfall_cents,
        give_item_count,
        receive_item_count,
        expected_give_value_cents: request.expected_give_value_cents,
        expected_receive_value_cents: request.expected_receive_value_cents,
        expected_topup_cents: request.expected_topup_cents,
    };
    Ok(PlannedShopTrade { preview, give_exec })
}

impl crate::world::World {
    /// Previews a Vault Shop trade without mutating any state, serial or RNG.
    ///
    /// # Errors
    ///
    /// Returns validation/auth/ownership/lock/tradability errors; state is
    /// never changed.
    pub fn preview_shop_trade(
        &self,
        profile_id: &str,
        request: &ShopTradeRequest,
    ) -> Result<ShopTradePreview, WorldError> {
        plan_shop_trade(self, profile_id, request).map(|plan| plan.preview)
    }
}
