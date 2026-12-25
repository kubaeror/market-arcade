//! Inventory sorting and grouping.

use std::collections::BTreeMap;

use crate::dto::inventory::{InventoryEntryDto, InventoryGroupDto};
use crate::state::AppState;

fn wear_rank(wear: Option<&str>) -> u8 {
    match wear {
        Some("fn") => 0,
        Some("mw") => 1,
        Some("ft") => 2,
        Some("ww") => 3,
        Some("bs") => 4,
        _ => 9,
    }
}

pub(super) fn sort_entries(
    state: &AppState,
    entries: &mut [InventoryEntryDto],
    sort: &str,
    dir: &str,
) {
    let rarity_tier: BTreeMap<String, i64> = state
        .catalog
        .rarities
        .iter()
        .map(|rarity| (rarity.id.clone(), rarity.tier))
        .collect();
    let desc = dir == "desc";
    entries.sort_by(|a, b| {
        let ord = match sort {
            "rarity" => {
                let ta = rarity_tier.get(&a.rarity).copied().unwrap_or(0);
                let tb = rarity_tier.get(&b.rarity).copied().unwrap_or(0);
                ta.cmp(&tb)
                    .then_with(|| a.rarity_name.cmp(&b.rarity_name))
                    .then_with(|| a.name.cmp(&b.name))
            }
            "unit_fvm" => a.unit_value_cents.cmp(&b.unit_value_cents),
            "value" | "stack_value" => a.value_cents.cmp(&b.value_cents),
            "qty" => a.qty.cmp(&b.qty),
            "float" => a
                .float_micro
                .unwrap_or(i64::MAX)
                .cmp(&b.float_micro.unwrap_or(i64::MAX)),
            "wear" => wear_rank(a.wear.as_deref())
                .cmp(&wear_rank(b.wear.as_deref()))
                .then_with(|| a.float_micro.unwrap_or(0).cmp(&b.float_micro.unwrap_or(0))),
            "pnl" => a.pnl_cents.cmp(&b.pnl_cents),
            "cost_basis" => a.unit_cost_cents.cmp(&b.unit_cost_cents),
            "acquired" => a.acquired_at_ms.cmp(&b.acquired_at_ms),
            "unlock_time" => a
                .unlock_at_ms
                .unwrap_or(i64::MAX)
                .cmp(&b.unlock_at_ms.unwrap_or(i64::MAX)),
            "collection" => a
                .collection
                .cmp(&b.collection)
                .then_with(|| a.name.cmp(&b.name)),
            "container_opens" => a
                .container_opens_available
                .unwrap_or(0)
                .cmp(&b.container_opens_available.unwrap_or(0)),
            "ev" => a
                .container_ev_per_open_cents
                .unwrap_or(0)
                .cmp(&b.container_ev_per_open_cents.unwrap_or(0)),
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        let ord = if desc { ord.reverse() } else { ord };
        ord.then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
}

pub(super) fn group_entries(
    entries: &[InventoryEntryDto],
    group_by: &str,
    lockers: &[engine::inventory::LockerSummaryView],
) -> Vec<InventoryGroupDto> {
    if group_by == "none" {
        return Vec::new();
    }
    let mut buckets: BTreeMap<String, (String, Vec<InventoryEntryDto>)> = BTreeMap::new();
    for entry in entries {
        let (key, label) = match group_by {
            "stack" => (format!("sku:{}", entry.sku), entry.name.clone()),
            "base_skin" => (format!("base:{}", entry.base_id), entry.base_name.clone()),
            "category" => (
                format!("category:{}", entry.category),
                entry.category_name.clone(),
            ),
            "rarity" => (
                format!("rarity:{}", entry.rarity),
                entry.rarity_name.clone(),
            ),
            "collection" => (
                format!(
                    "collection:{}",
                    entry.collection.as_deref().unwrap_or("none")
                ),
                entry
                    .collection_name
                    .clone()
                    .unwrap_or_else(|| "Uncategorized".to_string()),
            ),
            "locker" => {
                let id = entry
                    .effective_locker_id
                    .clone()
                    .unwrap_or_else(|| "main".to_string());
                let label = lockers
                    .iter()
                    .find(|locker| locker.id == id)
                    .map_or_else(|| "Main Shelf".to_string(), |locker| locker.name.clone());
                (format!("locker:{id}"), label)
            }
            // Legacy any-lock status grouping (final contract: `status`
            // reflects an active lock on any platform; per-platform venue
            // actions use `locked_market`/`locked_non_market`).
            "status" => (
                format!("status:{}", entry.status),
                match entry.status.as_str() {
                    "listed" => "Listed".to_string(),
                    "locked" => "Locked".to_string(),
                    _ => "Available".to_string(),
                },
            ),
            "source" => (format!("source:{}", entry.source), entry.source.clone()),
            other => (other.to_string(), other.to_string()),
        };
        buckets
            .entry(key)
            .or_insert_with(|| (label, Vec::new()))
            .1
            .push(entry.clone());
    }
    buckets
        .into_iter()
        .map(|(key, (label, items))| {
            let total_units = items
                .iter()
                .map(|item| item.qty)
                .fold(0u64, u64::saturating_add);
            let total_value_cents = items
                .iter()
                .map(|item| item.value_cents)
                .fold(0i64, i64::saturating_add);
            let total_pnl_cents = items
                .iter()
                .map(|item| item.pnl_cents)
                .fold(0i64, i64::saturating_add);
            InventoryGroupDto {
                key,
                label,
                items,
                total_units,
                total_value_cents,
                total_pnl_cents,
            }
        })
        .collect()
}
