//! Item systems: Container Bay shared request/helpers and submodules for
//! preview/EV and atomic opening.

mod open;
mod preview;

pub use open::{ContainerOpenResult, ContainerOutcome};
pub(crate) use preview::ContainerEvModelCache;
pub use preview::{
    ContainerOddsEntry, ContainerPreview, container_ev_per_open_for_catalog,
    container_ev_per_open_with_price, container_ev_within_ceiling,
    container_open_required_acquisition_cents, container_row_expected_value_cents,
};

use serde::{Deserialize, Serialize};

use crate::catalog_index::ContainerMeta;
use crate::error::WorldError;
use crate::valuation::mul_div_sat;

/// Request body for container preview/open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerOpenRequest {
    /// Container SKU or container id.
    pub sku: String,
    /// Number of containers to open (defaults to 1).
    #[serde(default)]
    pub qty: Option<u64>,
    /// Open as many as possible (bounded by containers, keys and bulk cap).
    #[serde(default)]
    pub all_possible: Option<bool>,
}

fn stack_qty(world: &crate::world::World, owner: &str, sku: &str) -> u64 {
    if let Some(ids) = world.inventory.indexed_stack_ids_for(owner, sku) {
        return ids
            .iter()
            .filter_map(|id| world.inventory.stacks.get(id))
            .filter(|stack| stack.qty > 0 && !stack.is_collateral())
            .map(|stack| stack.qty)
            .fold(0u64, u64::saturating_add);
    }
    world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == owner && stack.sku == sku && stack.qty > 0 && !stack.is_collateral()
        })
        .map(|stack| stack.qty)
        .fold(0u64, u64::saturating_add)
}

fn collateral_stack_qty(world: &crate::world::World, owner: &str, sku: &str) -> u64 {
    if let Some(ids) = world.inventory.indexed_stack_ids_for(owner, sku) {
        return ids
            .iter()
            .filter_map(|id| world.inventory.stacks.get(id))
            .filter(|stack| stack.qty > 0 && stack.is_collateral())
            .map(|stack| stack.qty)
            .fold(0u64, u64::saturating_add);
    }
    world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == owner && stack.sku == sku && stack.qty > 0 && stack.is_collateral()
        })
        .map(|stack| stack.qty)
        .fold(0u64, u64::saturating_add)
}

fn collateral_blocked(
    world: &crate::world::World,
    owner: &str,
    sku: &str,
    available: u64,
    requested: u64,
) -> Option<WorldError> {
    if available < requested && collateral_stack_qty(world, owner, sku) >= requested {
        Some(WorldError::CollateralLocked {
            item_id: sku.to_string(),
        })
    } else {
        None
    }
}

pub(crate) struct ConsumedStackUnits {
    pub(crate) basis_cents: i64,
    pub(crate) originals: Vec<crate::inventory::ItemStack>,
}

fn consume_stack_units(
    world: &mut crate::world::World,
    owner: &str,
    sku: &str,
    qty: u64,
) -> Result<ConsumedStackUnits, WorldError> {
    let mut stack_ids: Vec<String> =
        if let Some(index_ids) = world.inventory.indexed_stack_ids_for(owner, sku) {
            let mut ids: Vec<String> = index_ids
                .iter()
                .filter_map(|id| world.inventory.stacks.get(id))
                .filter(|stack| stack.qty > 0 && !stack.is_collateral())
                .map(|stack| stack.id.clone())
                .collect();
            ids.sort();
            ids
        } else {
            let mut ids: Vec<String> = world
                .inventory
                .stacks
                .values()
                .filter(|stack| {
                    stack.owner_id == owner
                        && stack.sku == sku
                        && stack.qty > 0
                        && !stack.is_collateral()
                })
                .map(|stack| stack.id.clone())
                .collect();
            ids.sort();
            ids
        };
    stack_ids.sort();
    let available = stack_qty(world, owner, sku);
    if available < qty {
        return Err(WorldError::InsufficientItems {
            sku: sku.to_string(),
            requested: qty,
            available,
        });
    }
    let mut next_ledger = world.supply_ledger.clone();
    next_ledger
        .record_burn(
            sku,
            qty,
            world.supply_owner_bucket(owner),
            None,
            "container_open",
        )
        .map_err(WorldError::from)?;
    let mut left = qty;
    let mut consumed_basis = 0i64;
    let mut originals = Vec::new();
    for id in stack_ids {
        if left == 0 {
            break;
        }
        let Some(stack) = world.inventory.stacks.get(&id) else {
            continue;
        };
        if stack.qty == 0 || stack.is_collateral() {
            continue;
        }
        originals.push(stack.clone());
        let take = left.min(stack.qty);
        let basis = if take == stack.qty {
            stack.cost_basis_total_cents
        } else {
            mul_div_sat(
                stack.cost_basis_total_cents,
                i64::try_from(take).unwrap_or(1),
                i64::try_from(stack.qty).unwrap_or(1),
            )
        };
        let remove = take == stack.qty;
        if let Some(stack) = world.inventory.stacks.get_mut(&id) {
            stack.qty -= take;
            stack.cost_basis_total_cents =
                stack.cost_basis_total_cents.saturating_sub(basis).max(0);
        }
        if remove && let Some(removed) = world.inventory.stacks.remove(&id) {
            world
                .inventory
                .on_stack_removed(&removed.id, &removed.owner_id, &removed.sku);
        }
        consumed_basis = consumed_basis.saturating_add(basis);
        left -= take;
    }
    world.supply_ledger = next_ledger;
    Ok(ConsumedStackUnits {
        basis_cents: consumed_basis,
        originals,
    })
}

pub(crate) fn resolve_container<'a>(
    world: &'a crate::world::World,
    key: &str,
) -> Result<&'a ContainerMeta, WorldError> {
    world
        .catalog
        .container_by_sku(key)
        .or_else(|| world.catalog.container_by_id(key))
        .ok_or_else(|| WorldError::ContainerNotOpenable(key.to_string()))
}

/// Resolves the requested open quantity, validating bounds and availability.
fn resolve_qty(
    request: &ContainerOpenRequest,
    container_qty: u64,
    key_qty: u64,
    requires_key: bool,
    max_bulk: u64,
    key_sku: Option<&str>,
) -> Result<(u64, u64, bool, Option<String>), WorldError> {
    let possible_without_cap = if requires_key {
        container_qty.min(key_qty)
    } else {
        container_qty
    };
    let max_opens = possible_without_cap.min(max_bulk);
    if request.all_possible.unwrap_or(false) {
        if max_opens == 0 {
            let reason = if container_qty == 0 {
                "no_containers".to_string()
            } else {
                "missing_keys".to_string()
            };
            return Err(if reason == "missing_keys" {
                WorldError::MissingKeys {
                    container_sku: request.sku.clone(),
                    key_sku: key_sku.unwrap_or_default().to_string(),
                    required: 1,
                    available: key_qty,
                }
            } else {
                WorldError::InsufficientItems {
                    sku: request.sku.clone(),
                    requested: 1,
                    available: 0,
                }
            });
        }
        return Ok((max_opens, possible_without_cap, true, None));
    }
    let qty = request.qty.unwrap_or(1);
    if qty == 0 {
        return Err(WorldError::InvalidQty(
            "container opening quantity must be positive".to_string(),
        ));
    }
    if qty > max_bulk {
        return Err(WorldError::InvalidQty(format!(
            "at most {max_bulk} containers can be opened per request"
        )));
    }
    if container_qty < qty {
        return Err(WorldError::InsufficientItems {
            sku: request.sku.clone(),
            requested: qty,
            available: container_qty,
        });
    }
    if requires_key && key_qty < qty {
        return Err(WorldError::MissingKeys {
            container_sku: request.sku.clone(),
            key_sku: key_sku.unwrap_or_default().to_string(),
            required: qty,
            available: key_qty,
        });
    }
    let possible = if qty <= possible_without_cap {
        possible_without_cap
    } else {
        qty
    };
    Ok((qty, possible, true, None))
}

pub(crate) fn reward_lock_until_ms(world: &crate::world::World) -> i64 {
    let base = i64::try_from(world.rules.reward_lock_ms).unwrap_or(21_600_000);
    world
        .world_time_ms
        .saturating_add(mul_div_sat(base, world.trade_lock_multiplier_bps(), 10_000))
}

#[cfg(test)]
mod tests {
    use domain::enums::{Difficulty, LockKind, LockScope, TradePlatform};

    use super::*;
    use crate::world::{World, initialize_new_world};

    const T0: i64 = 1_700_006_400_000;

    fn test_world() -> World {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn stack_qty_indexed_missing_owner_and_full_scan_match() {
        let mut world = test_world();
        let sku = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("tradable stack sku");
        let unique_sku = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("tradable unique sku");
        let missing = "p_missing_owner";

        let alice = world
            .create_profile("Alice", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        world
            .mint_stack(&alice, &sku, 5, 500, "test", None, None)
            .expect("mint stack");
        let base_stack_id = world
            .inventory
            .stacks
            .values()
            .find(|stack| stack.owner_id == alice && stack.sku == sku)
            .expect("minted stack")
            .id
            .clone();
        let base_stack = world
            .inventory
            .stacks
            .get(&base_stack_id)
            .cloned()
            .expect("stack");
        let mut locked_stack = base_stack.clone();
        locked_stack.id = "stk_test_locked".to_string();
        locked_stack.qty = 2;
        locked_stack.unlock_at_ms = Some(T0 + 10_000_000);
        locked_stack.lock_kind = Some(LockKind::Purchase);
        locked_stack.lock_scope = LockScope::Both;
        let mut collateral_stack = base_stack;
        collateral_stack.id = "stk_test_collateral".to_string();
        collateral_stack.qty = 3;
        collateral_stack.collateral_id = Some("col_test".to_string());
        world.inventory.ensure_owner_index();
        {
            let inventory = world.inventory.make_mut();
            inventory
                .stacks
                .insert(locked_stack.id.clone(), locked_stack.clone());
            inventory.on_stack_inserted(&locked_stack.id, &alice, &sku);
            inventory
                .stacks
                .insert(collateral_stack.id.clone(), collateral_stack.clone());
            inventory.on_stack_inserted(&collateral_stack.id, &alice, &sku);
        }

        let meta = world.catalog.sku(&unique_sku).cloned().expect("meta");
        let unlocked_instance = world
            .mint_instance(
                &alice,
                &unique_sku,
                100_000,
                meta.wear.clone(),
                meta.edition.clone(),
                1_000,
                "test",
                None,
                None,
            )
            .expect("mint unlocked instance");
        let locked_instance = world
            .mint_instance(
                &alice,
                &unique_sku,
                100_000,
                meta.wear.clone(),
                meta.edition.clone(),
                1_000,
                "test",
                Some(T0 + 10_000_000),
                Some(LockKind::Purchase),
            )
            .expect("mint locked instance");
        let escrowed_instance = world
            .mint_instance(
                &alice,
                &unique_sku,
                100_000,
                meta.wear.clone(),
                meta.edition.clone(),
                1_000,
                "test",
                None,
                None,
            )
            .expect("mint escrowed instance");
        {
            let inventory = world.inventory.make_mut();
            inventory
                .instances
                .get_mut(&locked_instance)
                .expect("locked instance")
                .lock_scope = LockScope::Both;
            inventory
                .instances
                .get_mut(&escrowed_instance)
                .expect("escrowed instance")
                .escrow_order_id = Some("ord_test".to_string());
        }
        let _ = unlocked_instance;

        // Missing owner: indexed path must not full-scan and match an
        // unindexed scan even while other owners hold real locked/escrowed data.
        let indexed_missing = (
            stack_qty(&world, missing, &sku),
            collateral_stack_qty(&world, missing, &sku),
            world.available_units_for(TradePlatform::NonMarket, missing, &sku, true),
            world.available_units_for(TradePlatform::NonMarket, missing, &unique_sku, false),
        );
        assert_eq!(indexed_missing, (0, 0, 0, 0));

        let alice_indexed = (
            stack_qty(&world, &alice, &sku),
            collateral_stack_qty(&world, &alice, &sku),
            world.available_units_for(TradePlatform::NonMarket, &alice, &sku, true),
            world.available_units_for(TradePlatform::NonMarket, &alice, &unique_sku, false),
            world.available_units_for(TradePlatform::Market, &alice, &sku, true),
        );
        assert_eq!(alice_indexed, (7, 3, 5, 1, 5));

        world.inventory.clear_owner_index_for_test();
        let scanned_missing = (
            stack_qty(&world, missing, &sku),
            collateral_stack_qty(&world, missing, &sku),
            world.available_units_for(TradePlatform::NonMarket, missing, &sku, true),
            world.available_units_for(TradePlatform::NonMarket, missing, &unique_sku, false),
        );
        let alice_scanned = (
            stack_qty(&world, &alice, &sku),
            collateral_stack_qty(&world, &alice, &sku),
            world.available_units_for(TradePlatform::NonMarket, &alice, &sku, true),
            world.available_units_for(TradePlatform::NonMarket, &alice, &unique_sku, false),
            world.available_units_for(TradePlatform::Market, &alice, &sku, true),
        );
        assert_eq!(scanned_missing, indexed_missing);
        assert_eq!(alice_scanned, alice_indexed);
    }
}
