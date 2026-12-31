use domain::enums::TradePlatform;

use crate::error::WorldError;
use crate::inventory::{SellPlan, StackTake};
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::world::World;

impl World {
    /// Plans a stack sale from the materialized house inventory. Callers
    /// materialize lazy baseline supply first; no phantom virtual units are
    /// ever sold or minted on checkout.
    ///
    /// # Errors
    ///
    /// Returns structured ownership/lock/insufficient errors for house stacks.
    pub(crate) fn vault_stack_supply_plan(
        &self,
        sku: &str,
        qty: u64,
    ) -> Result<(Vec<StackTake>, u64), WorldError> {
        let unlocked =
            self.available_units_for(TradePlatform::NonMarket, HOUSE_RETAIL_ACTOR, sku, true);
        let available = self.vault_total_house_qty(sku).min(unlocked);
        if available < qty {
            return Err(WorldError::VaultOutOfStock {
                sku: sku.to_string(),
                requested: qty,
                available,
            });
        }
        let takes = match self.plan_sell_house(HOUSE_RETAIL_ACTOR, sku, true, qty, None)? {
            SellPlan::Stacks(takes) => takes,
            SellPlan::Instances(_) => Vec::new(),
        };
        if takes.iter().map(|take| take.qty).sum::<u64>() != qty {
            return Err(WorldError::VaultOutOfStock {
                sku: sku.to_string(),
                requested: qty,
                available,
            });
        }
        Ok((takes, 0))
    }
}
