//! Deterministic "select all within budget" for Trade site/inventory books.

use std::collections::BTreeMap;

use domain::enums::{LockKind, LockScope, TradePlatform, Wallet};
use serde::{Deserialize, Serialize};

use super::query::trade_item_base;
use super::types::TradeInventoryItem;
use crate::error::WorldError;
use crate::exchange::partners::{
    PartnerItemSide, partner_line_value_cents, partner_line_value_cents_for_owner, resolve_partner,
};
use crate::exchange::state::PartnerRef;
use crate::valuation::mul_div_sat;
use crate::venues::StackLine;

/// Request for `POST /api/exchange/trade/select-budget`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeSelectBudgetRequest {
    /// Partner id (default `trade_desk`).
    #[serde(default, alias = "partner_id")]
    pub partner: Option<String>,
    /// `receive`/`site` (partner book, default) or `give`/`inventory`.
    #[serde(default)]
    pub side: Option<String>,
    /// Maximum total partner value in cents (defaults to viewer Vault balance).
    #[serde(default)]
    pub budget_cents: Option<i64>,
    /// Maximum selected units per category (default 2, clamped 1..=50).
    #[serde(default)]
    pub max_per_category: Option<usize>,
    /// Optional category allowlist.
    #[serde(default)]
    pub categories: Vec<String>,
    /// Maximum units per stack line (default 1).
    #[serde(default)]
    pub qty: Option<u64>,
}

/// Deterministic selection produced within a budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeSelectBudgetResponse {
    /// Resolved partner descriptor.
    pub partner: PartnerRef,
    /// Effective side (`receive` or `give`).
    pub side: String,
    /// Selected unique instance ids (sorted).
    pub selected_instances: Vec<String>,
    /// Selected stack lines (sorted by SKU).
    pub selected_stacks: Vec<StackLine>,
    /// Selected card rows (with selected stack qty).
    pub selected_items: Vec<TradeInventoryItem>,
    /// Partner/valuation total of the selected lines in cents.
    pub total_value_cents: i64,
    /// Number of selected units.
    pub selected_units: u64,
    /// Effective budget in cents.
    pub budget_cents: i64,
    /// Effective per-category limit.
    pub max_per_category: usize,
    /// Selected units per category.
    pub per_category: BTreeMap<String, usize>,
}

/// Collects trade cards for an arbitrary actor/book side without pagination.
pub(crate) fn actor_trade_items(
    world: &crate::world::World,
    partner: &PartnerRef,
    actor_id: &str,
    side: PartnerItemSide,
    viewer: Option<&str>,
    include_locked: bool,
) -> Vec<TradeInventoryItem> {
    let now = world.world_time_ms;
    let mut items = Vec::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id != actor_id {
            continue;
        }
        if instance.is_escrowed() {
            continue;
        }
        let locked = instance.is_locked_for(now, TradePlatform::NonMarket);
        if locked && !include_locked {
            continue;
        }
        let Some(mut item) =
            trade_item_base(world, partner, viewer, &instance.sku, Some(&instance.id))
        else {
            continue;
        };
        item.kind = "instance".to_string();
        item.pattern_tier.clone_from(&instance.pattern_tier);
        item.pattern_label.clone_from(&instance.pattern_label);
        item.pattern_seed = instance.pattern_seed;
        item.float_micro = Some(instance.float_micro);
        item.wear = instance.wear.clone().or(item.wear);
        item.wear_name = item
            .wear
            .as_deref()
            .map(super::facets::wear_name)
            .map(str::to_string);
        item.edition = instance.edition.clone().or(item.edition);
        item.stickers =
            crate::items::stickers::sticker_previews_for_legal_instance(world, instance);
        item.sticker_slots = crate::items::stickers::sticker_slots_for_instance(world, instance);
        let used = crate::items::stickers::sticker_slots_used(world, instance);
        item.sticker_count = usize::from(used);
        item.sticker_slots_free = item.sticker_slots.saturating_sub(used);
        item.locked = locked;
        item.unlock_at_ms = instance.unlock_at_ms;
        item.lock_scope = instance.lock_scope;
        item.locked_market = instance.is_locked_for(now, TradePlatform::Market);
        item.locked_non_market = locked;
        item.lock_kind = instance.lock_kind;
        apply_side_value(
            world,
            partner,
            actor_id,
            side,
            &instance.sku,
            Some(&instance.id),
            &mut item,
        );
        items.push(item);
    }
    let mut stacks =
        BTreeMap::<String, (u64, bool, LockScope, Option<LockKind>, Option<i64>)>::new();
    for stack in world.inventory.stacks.values() {
        if stack.owner_id == actor_id
            && stack.qty > 0
            && !stack.is_locked_for(now, TradePlatform::NonMarket)
            && !stack.is_collateral()
        {
            let market_locked = stack.is_locked_for(now, TradePlatform::Market);
            let entry =
                stacks
                    .entry(stack.sku.clone())
                    .or_insert((0, false, LockScope::Both, None, None));
            entry.0 += stack.qty;
            if market_locked && !entry.1 {
                entry.1 = true;
                entry.2 = stack.lock_scope;
                entry.3 = stack.lock_kind;
                entry.4 = stack.unlock_at_ms;
            }
        }
    }
    for (sku, (qty, locked_market, lock_scope, lock_kind, unlock_at_ms)) in stacks {
        let Some(mut item) = trade_item_base(world, partner, viewer, &sku, None) else {
            continue;
        };
        item.kind = "stack".to_string();
        item.qty = qty;
        item.stickers.clear();
        item.sticker_count = 0;
        item.sticker_slots = 0;
        item.sticker_slots_free = 0;
        item.locked_market = locked_market;
        item.lock_scope = lock_scope;
        item.lock_kind = lock_kind;
        item.unlock_at_ms = unlock_at_ms;
        apply_side_value(world, partner, actor_id, side, &sku, None, &mut item);
        items.push(item);
    }
    items
}

pub(crate) fn apply_side_value(
    world: &crate::world::World,
    partner: &PartnerRef,
    owner_id: &str,
    side: PartnerItemSide,
    sku: &str,
    instance_id: Option<&str>,
    item: &mut TradeInventoryItem,
) {
    let mut value = partner_line_value_cents_for_owner(
        world,
        partner.model,
        owner_id,
        sku,
        instance_id,
        1,
        side,
    )
    .max(1);
    if side == PartnerItemSide::PartnerReceives
        && instance_id.is_none()
        && item.kind == "stack"
        && item.qty > 0
    {
        // Card/budget unit value must reflect the owner-aware promo guard for
        // the whole stack so selecting multiple mixed units can never price
        // them above the guarded aggregate.
        let guarded = partner_line_value_cents_for_owner(
            world,
            partner.model,
            owner_id,
            sku,
            None,
            item.qty,
            side,
        );
        let unguarded = partner_line_value_cents(world, partner.model, sku, None, item.qty, side);
        if guarded < unguarded {
            value = value.min((guarded / i64::try_from(item.qty).unwrap_or(1)).max(1));
        }
    }
    item.partner_value_cents = value;
    let reference = item.reference_price_cents.max(1);
    item.discount_vs_reference_bps =
        mul_div_sat(reference.saturating_sub(value), 10_000, reference);
    item.below_steam = value < reference;
}

/// Selects the cheapest deterministic basket within budget and per-category
/// limits (instances first by value then SKU/id; stacks honour `qty` cap).
///
/// # Errors
///
/// Returns structured partner/profile/validation errors.
#[allow(clippy::too_many_lines)]
pub fn select_trade_within_budget(
    world: &crate::world::World,
    viewer: Option<&str>,
    request: &TradeSelectBudgetRequest,
) -> Result<TradeSelectBudgetResponse, WorldError> {
    if let Some(budget) = request.budget_cents
        && budget < 0
    {
        return Err(WorldError::InvalidAmount(
            "budget_cents must not be negative".to_string(),
        ));
    }
    let partner_id = request
        .partner
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("trade_desk");
    let partner = resolve_partner(world, partner_id, viewer)?;
    if !partner.unlocked {
        return Err(WorldError::PartnerNotFound(partner_id.to_string()));
    }
    let side_raw = request
        .side
        .as_deref()
        .unwrap_or("receive")
        .to_ascii_lowercase();
    let receive_side = match side_raw.as_str() {
        "" | "receive" | "site" => true,
        "give" | "inventory" => false,
        other => {
            return Err(WorldError::InvalidOffer(format!(
                "unknown select-budget side `{other}`"
            )));
        }
    };
    let actor_id = if receive_side {
        partner.actor_id.as_str()
    } else {
        viewer.ok_or_else(|| {
            WorldError::InvalidOffer("give-side selection requires an active profile".to_string())
        })?
    };
    let item_side = if receive_side {
        PartnerItemSide::PartnerGives
    } else {
        PartnerItemSide::PartnerReceives
    };
    let budget_cents = match request.budget_cents {
        Some(value) => value,
        None => viewer.map_or(0, |profile| {
            world.venue_balance(profile, Wallet::Vault).max(0)
        }),
    };
    let max_per_category = request.max_per_category.unwrap_or(2).clamp(1, 50);
    let stack_cap = request.qty.unwrap_or(1).clamp(1, 1_000);
    let categories: Vec<String> = request
        .categories
        .iter()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .collect();
    let mut items = actor_trade_items(world, &partner, actor_id, item_side, viewer, false);
    if !categories.is_empty() {
        items.retain(|item| categories.iter().any(|category| category == &item.category));
    }
    items.sort_by(|a, b| {
        a.partner_value_cents
            .cmp(&b.partner_value_cents)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.sku.cmp(&b.sku))
            .then_with(|| a.instance_id.cmp(&b.instance_id))
    });
    let mut remaining = budget_cents.max(0);
    let mut per_category: BTreeMap<String, usize> = BTreeMap::new();
    let mut selected_instances = Vec::new();
    let mut selected_stacks = Vec::new();
    let mut selected_items = Vec::new();
    let mut total_value_cents = 0i64;
    let mut selected_units = 0u64;
    for item in items {
        if remaining <= 0 {
            break;
        }
        let unit_value = item.partner_value_cents.max(1);
        let used = per_category.get(&item.category).copied().unwrap_or(0);
        if used >= max_per_category {
            continue;
        }
        let category_left = u64::try_from(max_per_category - used).unwrap_or(0);
        let affordable = u64::try_from(remaining / unit_value).unwrap_or(0);
        let qty = if item.kind == "stack" {
            affordable.min(stack_cap).min(item.qty).min(category_left)
        } else {
            u64::from(affordable >= 1 && category_left >= 1)
        };
        if qty == 0 {
            continue;
        }
        let line_value = unit_value.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
        remaining = remaining.saturating_sub(line_value);
        total_value_cents = total_value_cents.saturating_add(line_value);
        selected_units = selected_units.saturating_add(qty);
        *per_category.entry(item.category.clone()).or_insert(0) +=
            usize::try_from(qty).unwrap_or(usize::MAX);
        if item.kind == "stack" {
            selected_stacks.push(StackLine {
                sku: item.sku.clone(),
                qty,
            });
            let mut row = item;
            row.qty = qty;
            selected_items.push(row);
        } else {
            if let Some(instance_id) = &item.instance_id {
                selected_instances.push(instance_id.clone());
            }
            selected_items.push(item);
        }
    }
    selected_instances.sort();
    selected_stacks.sort_by(|a, b| a.sku.cmp(&b.sku));
    Ok(TradeSelectBudgetResponse {
        partner,
        side: if receive_side { "receive" } else { "give" }.to_string(),
        selected_instances,
        selected_stacks,
        selected_items,
        total_value_cents,
        selected_units,
        budget_cents,
        max_per_category,
        per_category,
    })
}
