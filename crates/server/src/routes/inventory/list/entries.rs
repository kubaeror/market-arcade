//! Inventory entry construction, filtering and response building.

use std::collections::BTreeMap;

use crate::dto::inventory::{InventoryEntryDto, InventoryResponse};
use crate::float_view::FloatViewFields;
use crate::state::AppState;

use super::query::InventoryQuery;
use super::sort::{group_entries, sort_entries};

fn container_ev_per_open(state: &AppState, world: &engine::world::World, sku: &str) -> Option<i64> {
    let container = state.catalog.containers.iter().find(|c| c.sku == sku)?;
    let mut ev = 0i64;
    for row in &container.drop_table {
        let normal = world.sku_fvm_cents(&row.target_sku).max(1);
        let expected = match row.stat_trak_sku.as_deref() {
            Some(st) if row.stat_trak_chance_bps > 0 => {
                let chance = row.stat_trak_chance_bps.clamp(0, 10_000);
                engine::valuation::mul_div_sat(normal, 10_000 - chance, 10_000).saturating_add(
                    engine::valuation::mul_div_sat(world.sku_fvm_cents(st).max(1), chance, 10_000),
                )
            }
            _ => normal,
        };
        ev = ev.saturating_add(engine::valuation::mul_div_sat(
            expected,
            row.probability_bps.clamp(0, 10_000),
            10_000,
        ));
    }
    Some(ev)
}

fn promo_capped_buyback(
    world: &engine::world::World,
    quoted_cents: i64,
    cost_basis_cents: i64,
    qty: u64,
) -> Option<i64> {
    let min_margin = i64::try_from(world.rules.vault.min_buyback_margin_bps)
        .unwrap_or(300)
        .clamp(0, 9_999);
    let min_buyback = world.rules.vault.pricing.min_buyback_cents.max(1);
    let total_cap = engine::vault::buyback_guard_cap(cost_basis_cents, min_margin);
    let units = i64::try_from(qty.max(1)).unwrap_or(1);
    let cap_unit = total_cap / units;
    let capped = quoted_cents.min(cap_unit);
    if capped < min_buyback {
        None
    } else {
        Some(capped)
    }
}

fn instance_buyback_cents(
    world: &engine::world::World,
    profile_id: &str,
    instance_id: &str,
) -> Option<i64> {
    let item = world.inventory.instances.get(instance_id)?;
    let quoted = engine::vault::instance_quote(world, item, Some(profile_id))
        .ok()?
        .buyback_cents?;
    if item.promo_purchase {
        promo_capped_buyback(world, quoted, item.cost_basis_cents, 1)
    } else {
        Some(quoted)
    }
}

fn stack_buyback_cents(
    world: &engine::world::World,
    profile_id: &str,
    stack_id: &str,
) -> Option<i64> {
    let stack = world.inventory.stacks.get(stack_id)?;
    let quoted = engine::vault::sku_quote(world, &stack.sku, Some(profile_id))
        .ok()?
        .buyback_cents?;
    if stack.promo_purchase {
        promo_capped_buyback(world, quoted, stack.cost_basis_total_cents, stack.qty)
    } else {
        Some(quoted)
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_entries(
    state: &AppState,
    world: &engine::world::World,
    profile_id: &str,
    _query: &InventoryQuery,
) -> (
    Vec<InventoryEntryDto>,
    Vec<engine::inventory::LockerSummaryView>,
    Option<String>,
) {
    let snapshot = world.inventory_snapshot(profile_id);
    let main_locker_id = snapshot.main_locker_id.clone();
    let mut key_qty: BTreeMap<String, u64> = BTreeMap::new();
    for stack in &snapshot.stacks {
        *key_qty.entry(stack.sku.clone()).or_insert(0) += stack.qty;
    }
    let mut entries = Vec::with_capacity(snapshot.instances.len() + snapshot.stacks.len());
    for item in &snapshot.instances {
        let Some(sku) = state.catalog.sku(&item.sku) else {
            continue;
        };
        let base = state.catalog.base_item(&sku.base_id);
        let category_name = state
            .catalog
            .categories
            .iter()
            .find(|c| c.id == sku.category)
            .map_or_else(|| sku.category.clone(), |c| c.name.clone());
        let rarity = state.catalog.rarities.iter().find(|r| r.id == sku.rarity);
        let collection_name = item.collection.as_deref().and_then(|id| {
            state
                .catalog
                .collections
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.name.clone())
        });
        // Legacy status contract: `locked` means locked on any platform
        // (any-lock bit), not venue-specific. Per-platform flags
        // (`locked_market`/`locked_non_market`) are authoritative for venue
        // actions; `status=` and group-by keep this legacy any-lock value.
        let status = if item.escrow_order_id.is_some() {
            "listed".to_string()
        } else if item.locked {
            "locked".to_string()
        } else {
            "available".to_string()
        };
        let effective_locker_id = item.locker_id.clone().or_else(|| main_locker_id.clone());
        let meta = world.catalog.sku(&item.sku);
        let sticker_slots =
            engine::items::stickers::sticker_slots_for_sku(&world.catalog, &item.sku);
        let sticker_slots_used =
            engine::items::stickers::sticker_slots_used_for(sticker_slots, &item.stickers);
        let sticker_slots_free = sticker_slots.saturating_sub(sticker_slots_used);
        let legal_stickers: Vec<engine::inventory::AppliedSticker> = {
            let mut seen = std::collections::BTreeSet::new();
            item.stickers
                .iter()
                .filter(|sticker| sticker.slot < sticker_slots && seen.insert(sticker.slot))
                .cloned()
                .collect()
        };
        let float_view = FloatViewFields::for_sku(
            Some(item.float_micro),
            meta,
            sku.min_float_micro,
            sku.max_float_micro,
        );
        entries.push(InventoryEntryDto {
            kind: "instance".to_string(),
            id: item.id.clone(),
            instance_id: Some(item.id.clone()),
            stack_id: None,
            sku: item.sku.clone(),
            base_id: item.base_id.clone(),
            name: sku.display_name.clone(),
            base_name: base.map_or_else(|| sku.base_id.clone(), |b| b.name.clone()),
            image: sku.image.clone(),
            category: item.category.clone(),
            category_name,
            rarity: item.rarity.clone(),
            rarity_name: rarity.map_or_else(|| item.rarity.clone(), |r| r.name.clone()),
            rarity_color: rarity.map_or_else(|| "#8b8b8b".into(), |r| r.color.clone()),
            collection: item.collection.clone(),
            collection_name,
            qty: 1,
            floatless: float_view.floatless,
            float_micro: float_view.display_float_micro(Some(item.float_micro)),
            min_float_micro: sku.min_float_micro,
            max_float_micro: sku.max_float_micro,
            float_percentile_bps: float_view.percentile_bps,
            float_tier: float_view.tier,
            float_badges: float_view.badges,
            wear: item.wear.clone(),
            wear_name: sku.wear_name.clone(),
            edition: item.edition.clone(),
            pattern_label: item.pattern_label.clone(),
            pattern_tier: item.pattern_tier.clone(),
            stickers: legal_stickers.clone(),
            sticker_previews: engine::items::stickers::sticker_previews_for_instance(
                world,
                &legal_stickers,
            ),
            sticker_slots,
            sticker_slots_free,
            locked: item.locked,
            lock_scope: item.lock_scope.as_str().to_string(),
            locked_market: item.locked_market,
            locked_non_market: item.locked_non_market,
            lock_kind: item.lock_kind.map(|kind| kind.as_str().to_string()),
            unlock_at_ms: item.unlock_at_ms,
            escrow_order_id: item.escrow_order_id.clone(),
            status,
            cost_basis_cents: item.cost_basis_cents,
            unit_cost_cents: item.cost_basis_cents,
            value_cents: item.value_cents,
            unit_value_cents: item.value_cents,
            pnl_cents: item.pnl_cents,
            acquired_at_ms: item.acquired_at_ms,
            source: item.source.clone(),
            locker_id: item.locker_id.clone(),
            effective_locker_id,
            tags: item.tags.clone(),
            provenance_eligible: sku.provenance_eligible,
            certificate: item.provenance.certificate.clone(),
            provenance_premium_bps: world.provenance_premium_bps(&item.id),
            item_type: base.map_or_else(|| "skin".to_string(), |b| b.item_type.clone()),
            container_type: None,
            is_container: false,
            container_key_sku: None,
            container_key_name: None,
            container_keys_owned: None,
            container_opens_available: None,
            container_ev_per_open_cents: None,
            promo_purchase: item.promo_purchase,
            buyback_cents: instance_buyback_cents(world, profile_id, &item.id),
            tradable: item.tradable,
        });
    }
    for stack in &snapshot.stacks {
        let Some(sku) = state.catalog.sku(&stack.sku) else {
            continue;
        };
        let base = state.catalog.base_item(&sku.base_id);
        let category_name = state
            .catalog
            .categories
            .iter()
            .find(|c| c.id == sku.category)
            .map_or_else(|| sku.category.clone(), |c| c.name.clone());
        let rarity = state.catalog.rarities.iter().find(|r| r.id == sku.rarity);
        let collection_name = stack.collection.as_deref().and_then(|id| {
            state
                .catalog
                .collections
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.name.clone())
        });
        // Legacy any-platform lock status; see instance entry note above.
        let status = if stack.locked {
            "locked".to_string()
        } else {
            "available".to_string()
        };
        let effective_locker_id = stack.locker_id.clone().or_else(|| main_locker_id.clone());
        let container_meta = world.catalog.container_by_sku(&stack.sku);
        let container_key_sku = container_meta.and_then(|c| c.key_sku.clone());
        let container_key_name = container_meta.and_then(|c| c.key_name.clone());
        let keys_owned = container_key_sku
            .as_deref()
            .and_then(|key| key_qty.get(key).copied());
        let opens_available = container_meta.map(|container| {
            if container.requires_key {
                keys_owned.unwrap_or(0).min(stack.qty)
            } else {
                stack.qty
            }
        });
        let ev = container_ev_per_open(state, world, &stack.sku);
        entries.push(InventoryEntryDto {
            kind: "stack".to_string(),
            id: stack.id.clone(),
            instance_id: None,
            stack_id: Some(stack.id.clone()),
            sku: stack.sku.clone(),
            base_id: stack.base_id.clone(),
            name: sku.display_name.clone(),
            base_name: base.map_or_else(|| sku.base_id.clone(), |b| b.name.clone()),
            image: sku.image.clone(),
            category: stack.category.clone(),
            category_name,
            rarity: stack.rarity.clone(),
            rarity_name: rarity.map_or_else(|| stack.rarity.clone(), |r| r.name.clone()),
            rarity_color: rarity.map_or_else(|| "#8b8b8b".into(), |r| r.color.clone()),
            collection: stack.collection.clone(),
            collection_name,
            qty: stack.qty,
            floatless: false,
            float_micro: None,
            min_float_micro: None,
            max_float_micro: None,
            float_percentile_bps: None,
            float_tier: None,
            float_badges: Vec::new(),
            wear: None,
            wear_name: None,
            edition: None,
            pattern_label: None,
            pattern_tier: None,
            stickers: Vec::new(),
            sticker_previews: Vec::new(),
            sticker_slots: 0,
            sticker_slots_free: 0,
            locked: stack.locked,
            lock_scope: stack.lock_scope.as_str().to_string(),
            locked_market: stack.locked_market,
            locked_non_market: stack.locked_non_market,
            lock_kind: stack.lock_kind.map(|kind| kind.as_str().to_string()),
            unlock_at_ms: stack.unlock_at_ms,
            escrow_order_id: None,
            status,
            cost_basis_cents: stack.cost_basis_total_cents,
            unit_cost_cents: stack.unit_cost_cents,
            value_cents: stack.total_value_cents,
            unit_value_cents: stack.unit_value_cents,
            pnl_cents: stack.pnl_cents,
            acquired_at_ms: stack.acquired_at_ms,
            source: stack.source.clone(),
            locker_id: stack.locker_id.clone(),
            effective_locker_id,
            tags: stack.tags.clone(),
            provenance_eligible: sku.provenance_eligible,
            certificate: None,
            provenance_premium_bps: 0,
            item_type: stack.item_type.clone(),
            container_type: stack.container_type.clone(),
            is_container: stack.is_container,
            container_key_sku,
            container_key_name,
            container_keys_owned: keys_owned,
            container_opens_available: opens_available,
            container_ev_per_open_cents: ev,
            promo_purchase: stack.promo_purchase,
            buyback_cents: stack_buyback_cents(world, profile_id, &stack.id),
            tradable: stack.tradable,
        });
    }
    (entries, snapshot.lockers, main_locker_id)
}

pub(super) fn matches_filter(
    entry: &InventoryEntryDto,
    query: &InventoryQuery,
    main_locker_id: Option<&str>,
) -> bool {
    if let Some(category) = &query.category
        && &entry.category != category
    {
        return false;
    }
    if let Some(rarity) = &query.rarity
        && &entry.rarity != rarity
    {
        return false;
    }
    if let Some(collection) = &query.collection
        && entry.collection.as_deref() != Some(collection.as_str())
    {
        return false;
    }
    if let Some(wear) = &query.wear
        && entry.wear.as_deref() != Some(wear.as_str())
    {
        return false;
    }
    if let Some(edition) = &query.edition
        && entry.edition.as_deref() != Some(edition.as_str())
    {
        return false;
    }
    if query.float_min.is_some() || query.float_max.is_some() {
        let Some(float) = entry.float_micro else {
            return false;
        };
        if query.float_min.is_some_and(|min| float < min) {
            return false;
        }
        if query.float_max.is_some_and(|max| float > max) {
            return false;
        }
    }
    if let Some(locker) = &query.locker {
        let wanted = if locker == "main" {
            main_locker_id.unwrap_or("")
        } else {
            locker.as_str()
        };
        let actual = entry.effective_locker_id.as_deref().unwrap_or("");
        if actual != wanted && entry.locker_id.as_deref() != Some(wanted) {
            return false;
        }
    }
    if let Some(status) = &query.status
        && &entry.status != status
    {
        return false;
    }
    if let Some(source) = &query.source
        && &entry.source != source
    {
        return false;
    }
    if let Some(kind) = &query.kind
        && &entry.kind != kind
    {
        return false;
    }
    if let Some(search) = &query.search {
        let name = entry.name.to_lowercase();
        let base = entry.base_name.to_lowercase();
        let sku = entry.sku.to_lowercase();
        if !name.contains(search) && !base.contains(search) && !sku.contains(search) {
            return false;
        }
    }
    if let Some(min) = query.min_value
        && entry.value_cents < min
    {
        return false;
    }
    if let Some(max) = query.max_value
        && entry.value_cents > max
    {
        return false;
    }
    if query.has_stickers && entry.stickers.is_empty() {
        return false;
    }
    true
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_response(
    state: &AppState,
    world: &engine::world::World,
    profile_id: &str,
    query: &InventoryQuery,
) -> InventoryResponse {
    let (all_entries, lockers, main_locker_id) = build_entries(state, world, profile_id, query);
    let mut entries: Vec<InventoryEntryDto> = all_entries
        .into_iter()
        .filter(|entry| matches_filter(entry, query, main_locker_id.as_deref()))
        .collect();
    sort_entries(state, &mut entries, &query.sort, &query.sort_dir);
    let total = entries.len();
    let instance_count = entries.iter().filter(|e| e.kind == "instance").count();
    let stack_count = entries.iter().filter(|e| e.kind == "stack").count();
    let total_units = entries
        .iter()
        .map(|e| e.qty)
        .fold(0u64, u64::saturating_add);
    let total_value_cents = entries
        .iter()
        .map(|e| e.value_cents)
        .fold(0i64, i64::saturating_add);
    let total_cost_basis_cents = entries
        .iter()
        .map(|e| e.cost_basis_cents)
        .fold(0i64, i64::saturating_add);
    let total_pnl_cents = entries
        .iter()
        .map(|e| e.pnl_cents)
        .fold(0i64, i64::saturating_add);
    let groups = group_entries(&entries, &query.group_by, &lockers);
    let auto_file_rules = world
        .profile(profile_id)
        .map(|profile| profile.auto_file_rules.clone())
        .unwrap_or_default();
    InventoryResponse {
        total,
        instance_count,
        stack_count,
        total_units,
        total_value_cents,
        total_cost_basis_cents,
        total_pnl_cents,
        items: entries,
        groups,
        lockers,
        main_locker_id,
        group_by: query.group_by.clone(),
        sort: query.sort.clone(),
        sort_dir: query.sort_dir.clone(),
        auto_file_rules,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }
}
