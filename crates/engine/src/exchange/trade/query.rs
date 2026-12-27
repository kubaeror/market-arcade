//! Pure deterministic Trade inventory query: filters, sorting and pagination
//! over a partner's available (and optionally locked) book.

use domain::enums::{LockKind, LockScope, TradePlatform};
use std::cmp::Ordering;

use crate::items::stickers::sticker_previews_for_legal_instance;
use crate::valuation::mul_div_sat;

use super::facets::{build_facets, wear_name};
use super::types::{TradeInventoryItem, TradeInventoryPage, TradeQuery, TradeSort};
use crate::exchange::partners::{PartnerItemSide, partner_line_value_cents};
use crate::exchange::state::PartnerRef;
use crate::vault::unique::sku_is_floatless_unique;

pub(crate) fn trade_item_base(
    world: &crate::world::World,
    partner: &PartnerRef,
    viewer: Option<&str>,
    sku: &str,
    instance_id: Option<&str>,
) -> Option<TradeInventoryItem> {
    if !world.is_sku_tradable(sku) {
        return None;
    }
    let meta = world.catalog.sku(sku)?;
    let floatless = sku_is_floatless_unique(meta);
    let base = world.catalog.base(&meta.base_id);
    let name = if meta.display_name.is_empty() {
        base.map_or_else(|| meta.base_id.clone(), |b| b.name.clone())
    } else {
        meta.display_name.clone()
    };
    let base_name = base.map_or_else(|| meta.base_id.clone(), |b| b.name.clone());
    let collection = meta
        .collection
        .clone()
        .or_else(|| base.and_then(|b| b.collection.clone()));
    let collection_name = collection
        .as_deref()
        .and_then(|id| world.catalog.collection_name(id))
        .map(str::to_string);
    let category_name = world
        .catalog
        .category_name(&meta.category)
        .unwrap_or(&meta.category)
        .to_string();
    let rarity_name = world
        .catalog
        .rarity_name(&meta.rarity)
        .unwrap_or(&meta.rarity)
        .to_string();
    let rarity_color = world
        .catalog
        .rarity_color(&meta.rarity)
        .unwrap_or("#8b8b8b")
        .to_string();
    let reference = world
        .quote(sku, viewer)
        .ok()
        .map(|quote| quote.reference_price_cents)
        .filter(|value| *value > 0)
        .unwrap_or_else(|| meta.seed_price_cents.max(1))
        .max(1);
    let partner_value_cents = partner_line_value_cents(
        world,
        partner.model,
        sku,
        instance_id,
        1,
        PartnerItemSide::PartnerGives,
    )
    .max(1);
    let sticker_slots = crate::items::stickers::sticker_slots_for_sku(&world.catalog, sku);
    let discount_vs_reference_bps = mul_div_sat(
        reference.saturating_sub(partner_value_cents),
        10_000,
        reference,
    );
    Some(TradeInventoryItem {
        kind: String::new(),
        instance_id: instance_id.map(str::to_string),
        base_id: meta.base_id.clone(),
        sku: sku.to_string(),
        qty: 1,
        name,
        base_name,
        image: meta.image.clone(),
        category: meta.category.clone(),
        category_name,
        rarity: meta.rarity.clone(),
        rarity_name,
        rarity_color,
        collection,
        collection_name,
        wear: meta.wear.clone(),
        wear_name: meta.wear.as_deref().map(wear_name).map(str::to_string),
        edition: meta.edition.clone(),
        pattern_tier: None,
        pattern_label: None,
        pattern_seed: None,
        float_micro: None,
        floatless,
        stickers: Vec::new(),
        sticker_count: 0,
        sticker_slots,
        sticker_slots_free: sticker_slots,
        fvm_cents: world.venue_unit_fvm_cents(sku, instance_id).max(1),
        reference_price_cents: reference,
        partner_value_cents,
        discount_vs_reference_bps,
        below_steam: partner_value_cents < reference,
        unlock_at_ms: None,
        locked: false,
        lock_scope: LockScope::Both,
        locked_market: false,
        locked_non_market: false,
        lock_kind: None,
    })
}

#[allow(clippy::too_many_lines)]
fn collect_trade_items(
    world: &crate::world::World,
    partner: &PartnerRef,
    viewer: Option<&str>,
    include_locked: bool,
) -> Vec<TradeInventoryItem> {
    let now = world.world_time_ms;
    let mut items = Vec::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id != partner.actor_id || instance.is_escrowed() {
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
        let floatless = world
            .catalog
            .sku(&instance.sku)
            .is_some_and(sku_is_floatless_unique);
        item.floatless = floatless;
        item.pattern_tier = if floatless {
            None
        } else {
            instance.pattern_tier.clone()
        };
        item.pattern_label = if floatless {
            None
        } else {
            instance.pattern_label.clone()
        };
        item.pattern_seed = if floatless {
            None
        } else {
            instance.pattern_seed
        };
        item.float_micro = if floatless {
            None
        } else {
            Some(instance.float_micro)
        };
        item.wear = instance.wear.clone().or(item.wear);
        item.wear_name = item.wear.as_deref().map(wear_name).map(str::to_string);
        item.edition = instance.edition.clone().or(item.edition);
        item.stickers = sticker_previews_for_legal_instance(world, instance);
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
        if locked {
            item.qty = 1;
        }
        items.push(item);
    }
    let mut stacks = std::collections::BTreeMap::<
        String,
        (u64, bool, LockScope, Option<LockKind>, Option<i64>),
    >::new();
    for stack in world.inventory.stacks.values() {
        if stack.owner_id == partner.actor_id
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
        items.push(item);
    }
    items
}

#[allow(clippy::too_many_lines)]
fn matches_query(item: &TradeInventoryItem, query: &TradeQuery, now_ms: i64) -> bool {
    if query.lock_instant_only && item.locked {
        return false;
    }
    if query.lock_locked_only && !item.locked {
        return false;
    }
    if let Some(window) = query.ending_within_ms {
        let deadline = now_ms.saturating_add(window.max(0));
        let ending = item.locked
            && item
                .unlock_at_ms
                .is_some_and(|unlock| unlock > now_ms && unlock <= deadline);
        if !ending {
            return false;
        }
    }
    if let Some(favorites) = &query.favorite_skus
        && !favorites.iter().any(|sku| sku == &item.sku)
    {
        return false;
    }
    if !query.categories.is_empty() && !query.categories.iter().any(|c| c == &item.category) {
        return false;
    }
    if !query.wears.is_empty()
        && !item
            .wear
            .as_deref()
            .is_some_and(|wear| query.wears.iter().any(|w| w.eq_ignore_ascii_case(wear)))
    {
        return false;
    }
    if !query.editions.is_empty()
        && !item.edition.as_deref().is_some_and(|edition| {
            query
                .editions
                .iter()
                .any(|e| e.eq_ignore_ascii_case(edition))
        })
    {
        return false;
    }
    if let Some(rarity) = &query.rarity
        && &item.rarity != rarity
    {
        return false;
    }
    if let Some(collection) = &query.collection
        && item.collection.as_deref() != Some(collection.as_str())
    {
        return false;
    }
    if let Some(tier) = &query.pattern_tier
        && item.pattern_tier.as_deref() != Some(tier.as_str())
    {
        return false;
    }
    if let Some(min_price) = query.min_price_cents
        && item.partner_value_cents < min_price
    {
        return false;
    }
    if let Some(max_price) = query.max_price_cents
        && item.partner_value_cents > max_price
    {
        return false;
    }
    if let Some(min_discount) = query.min_discount_bps
        && item.discount_vs_reference_bps < min_discount
    {
        return false;
    }
    if query.only_below_steam && !item.below_steam {
        return false;
    }
    if let Some(min_float) = query.float_min_micro
        && item.float_micro.is_none_or(|value| value < min_float)
    {
        return false;
    }
    if let Some(max_float) = query.float_max_micro
        && item.float_micro.is_none_or(|value| value > max_float)
    {
        return false;
    }
    if query.has_stickers && item.sticker_count == 0 {
        return false;
    }
    if let Some(min_stickers) = query.min_stickers
        && item.sticker_count < min_stickers
    {
        return false;
    }
    if let Some(search) = &query.search {
        let needle = search.trim().to_lowercase();
        if !needle.is_empty() {
            let haystack = format!(
                "{} {} {} {} {}",
                item.name,
                item.base_name,
                item.sku,
                item.collection.as_deref().unwrap_or(""),
                item.collection_name.as_deref().unwrap_or("")
            )
            .to_lowercase();
            if !haystack.contains(&needle) {
                return false;
            }
        }
    }
    true
}

fn tie_break(a: &TradeInventoryItem, b: &TradeInventoryItem) -> Ordering {
    a.sku
        .cmp(&b.sku)
        .then_with(|| a.instance_id.cmp(&b.instance_id))
        .then_with(|| a.kind.cmp(&b.kind))
}

fn ratio_cmp(a: &TradeInventoryItem, b: &TradeInventoryItem) -> Ordering {
    let left = i128::from(a.partner_value_cents) * i128::from(b.reference_price_cents.max(1));
    let right = i128::from(b.partner_value_cents) * i128::from(a.reference_price_cents.max(1));
    left.cmp(&right)
}

fn sort_items(items: &mut [TradeInventoryItem], sort: TradeSort) {
    items.sort_by(|a, b| {
        let ord = match sort {
            TradeSort::Default => b
                .partner_value_cents
                .cmp(&a.partner_value_cents)
                .then_with(|| b.reference_price_cents.cmp(&a.reference_price_cents)),
            TradeSort::BelowSteam => b
                .discount_vs_reference_bps
                .cmp(&a.discount_vs_reference_bps)
                .then_with(|| a.partner_value_cents.cmp(&b.partner_value_cents)),
            TradeSort::PriceToSteamAsc => ratio_cmp(a, b).then_with(|| {
                b.discount_vs_reference_bps
                    .cmp(&a.discount_vs_reference_bps)
            }),
            TradeSort::PriceAsc => a.partner_value_cents.cmp(&b.partner_value_cents),
            TradeSort::PriceDesc => b.partner_value_cents.cmp(&a.partner_value_cents),
            TradeSort::FloatAsc => match (a.float_micro, b.float_micro) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            TradeSort::FloatDesc => match (a.float_micro, b.float_micro) {
                (Some(x), Some(y)) => y.cmp(&x),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            TradeSort::StickersDesc => b
                .sticker_count
                .cmp(&a.sticker_count)
                .then_with(|| b.partner_value_cents.cmp(&a.partner_value_cents)),
            TradeSort::EndingSoon => match (a.locked, b.locked) {
                (true, true) => a
                    .unlock_at_ms
                    .unwrap_or(i64::MAX)
                    .cmp(&b.unlock_at_ms.unwrap_or(i64::MAX)),
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                (false, false) => b
                    .partner_value_cents
                    .cmp(&a.partner_value_cents)
                    .then_with(|| b.reference_price_cents.cmp(&a.reference_price_cents)),
            },
        };
        ord.then_with(|| tie_break(a, b))
    });
}

/// Queries a partner's trade inventory with filters, facets, deterministic
/// sorting and pagination. Locked items are included only when
/// `query.lock_instant_only` is false; callers must keep them unselectable.
#[must_use]
pub fn query_trade_inventory(
    world: &crate::world::World,
    partner: &PartnerRef,
    viewer: Option<&str>,
    query: &TradeQuery,
) -> TradeInventoryPage {
    let all_items = collect_trade_items(world, partner, viewer, true);
    let facets = build_facets(&all_items);
    let per_page = query.per_page.clamp(1, 60);
    let start = query
        .offset
        .unwrap_or_else(|| query.page.max(1).saturating_sub(1).saturating_mul(per_page));
    let page = start / per_page + 1;
    let now = world.world_time_ms;
    let mut items: Vec<TradeInventoryItem> = all_items
        .into_iter()
        .filter(|item| matches_query(item, query, now))
        .collect();
    sort_items(&mut items, query.sort);
    let total = items.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let page_items = items.into_iter().skip(start).take(per_page).collect();
    TradeInventoryPage {
        items: page_items,
        total,
        page,
        per_page,
        total_pages,
        facets,
    }
}

/// Builds rich trade cards for a partner without pagination (used by tests
/// and compatibility enrichment of partner detail responses).
#[must_use]
pub fn trade_inventory_all(
    world: &crate::world::World,
    partner: &PartnerRef,
    viewer: Option<&str>,
) -> Vec<TradeInventoryItem> {
    collect_trade_items(world, partner, viewer, false)
}
