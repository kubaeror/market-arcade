use std::collections::BTreeSet;

use crate::error::WorldError;

use super::super::plan::{PlannedShopTrade, plan_shop_trade};
use super::super::types::ShopTradeRequest;

pub(super) fn preflight_shop_trade(
    world: &mut crate::world::World,
    profile_id: &str,
    request: &ShopTradeRequest,
) -> Result<PlannedShopTrade, WorldError> {
    world.ensure_actor_can_act(profile_id)?;
    let PlannedShopTrade { preview, give_exec } = plan_shop_trade(world, profile_id, request)?;
    if preview.give_exceeds_receive {
        return Err(WorldError::InsufficientShopValue {
            give_value_cents: preview.give_value_cents,
            receive_value_cents: preview.receive_value_cents,
        });
    }
    if !preview.changed_lines.is_empty() {
        return Err(WorldError::ShopTradeConflict {
            changed_lines: preview.changed_lines,
            new_total_cents: preview.receive_value_cents,
            give_value_cents: preview.give_value_cents,
            required_topup_cents: preview.required_topup_cents,
        });
    }
    if preview.receive_value_cents <= 0 {
        return Err(WorldError::InvalidAmount(
            "shop trade receive total must be positive".to_string(),
        ));
    }
    if !preview.sufficient_balance {
        return Err(WorldError::InsufficientFunds {
            required_cents: preview.required_topup_cents,
            available_cents: preview.wallet_vault_cents,
        });
    }
    // Preflight every SKU used by a tape print so no fallible print can run
    // after any mutation has started (does not depend on materialization).
    for line in &preview.give_lines {
        if !world.market.seeds.contains_key(&line.sku) {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        }
    }
    for line in &preview.receive_lines {
        if !world.market.seeds.contains_key(&line.sku) {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        }
    }
    {
        let mut skus = BTreeSet::new();
        for line in &preview.give_lines {
            skus.insert(line.sku.clone());
        }
        for line in &preview.receive_lines {
            skus.insert(line.sku.clone());
        }
        for sku in skus {
            world.ensure_vault_house_supply(&sku)?;
        }
    }
    Ok(PlannedShopTrade { preview, give_exec })
}
