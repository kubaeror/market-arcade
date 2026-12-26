//! Quiet Desk escrow locking/release helpers.

use domain::enums::TradePlatform;
use std::collections::BTreeMap;

use super::state::{QuietDeal, QuietDealEscrow};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::venues::{BasisStackLot, StackLine};

impl crate::world::World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn escrow_quiet_profile_side(
        &mut self,
        profile_id: &str,
        deal_id: &str,
        give_instances: &[String],
        give_stacks: &[StackLine],
        locked_cash_cents: i64,
        now_ms: i64,
    ) -> Result<QuietDealEscrow, WorldError> {
        let now = self.world_time_ms;
        let balance = self.venue_balance(profile_id, domain::enums::Wallet::Vault);
        if balance < locked_cash_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: locked_cash_cents,
                available_cents: balance,
            });
        }
        // Validate items before mutating.
        let mut seen = std::collections::BTreeSet::new();
        for id in give_instances {
            if !seen.insert(id.as_str()) {
                return Err(WorldError::InvalidQuietDeal(format!(
                    "duplicate instance id `{id}`"
                )));
            }
            let instance =
                self.inventory
                    .instances
                    .get(id)
                    .ok_or_else(|| WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    })?;
            if instance.owner_id == profile_id {
                self.ensure_sku_tradable(&instance.sku)?;
            }
            if instance.owner_id == profile_id && instance.is_collateral() {
                return Err(WorldError::CollateralLocked {
                    item_id: id.clone(),
                });
            }
            if instance.owner_id != profile_id || instance.is_escrowed() {
                return Err(WorldError::InsufficientItems {
                    sku: instance.sku.clone(),
                    requested: 1,
                    available: 0,
                });
            }
            if instance.is_locked_for(now, TradePlatform::NonMarket) {
                return Err(WorldError::ItemLocked {
                    item_id: id.clone(),
                    unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                    lock_scope: instance.lock_scope,
                });
            }
        }
        for line in give_stacks {
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                profile_id,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
            if plan.qty() != line.qty {
                return Err(WorldError::InsufficientItems {
                    sku: line.sku.clone(),
                    requested: line.qty,
                    available: 0,
                });
            }
        }
        let marker = format!("quiet:{deal_id}");
        for id in give_instances {
            if let Some(instance) = self.inventory.instances.get_mut(id) {
                instance.escrow_order_id = Some(marker.clone());
            }
        }
        let mut stack_lots = Vec::new();
        for line in give_stacks {
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                profile_id,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
            let takes = match plan {
                crate::inventory::SellPlan::Stacks(takes) => takes,
                crate::inventory::SellPlan::Instances(_) => Vec::new(),
            };
            let lots = self.apply_stack_plan(profile_id, &line.sku, &takes)?;
            for lot in lots {
                stack_lots.push(BasisStackLot {
                    sku: lot.sku,
                    qty: lot.qty,
                    cost_basis_cents: lot.cost_basis_cents,
                    origin_source: lot.origin_source,
                    promo_purchase: lot.promo_purchase,
                    unlock_at_ms: lot.unlock_at_ms,
                    lock_kind: lot.lock_kind,
                    lock_scope: lot.lock_scope,
                    source: lot.source,
                    locker_id: lot.locker_id,
                    collateral_id: lot.collateral_id,
                    acquired_at_ms: lot.acquired_at_ms,
                });
            }
        }
        if locked_cash_cents > 0 {
            if self.profile(profile_id).is_some() {
                self.lock_profile_vault_escrow(
                    profile_id,
                    locked_cash_cents,
                    LedgerKind::QuietSettlement,
                    Some(deal_id.to_string()),
                    "Quiet deal escrow",
                    now_ms,
                )?;
            } else {
                self.debit_venue_wallet(
                    profile_id,
                    domain::enums::Wallet::Vault,
                    locked_cash_cents,
                    LedgerKind::QuietSettlement,
                    Some(deal_id.to_string()),
                    "Quiet deal escrow",
                    now_ms,
                )?;
            }
        }
        Ok(QuietDealEscrow {
            instance_ids: give_instances.to_vec(),
            stack_lots,
            locked_cash_cents,
        })
    }

    /// Releases escrowed items/cash when a deal is declined, cancelled or
    /// expired.
    pub(crate) fn release_quiet_escrow(&mut self, deal: &mut QuietDeal, now_ms: i64) {
        let Some(escrow) = deal.escrow.take() else {
            return;
        };
        let marker = format!("quiet:{}", deal.id);
        for id in &escrow.instance_ids {
            if let Some(instance) = self.inventory.instances.get_mut(id)
                && instance.escrow_order_id.as_deref() == Some(marker.as_str())
            {
                instance.escrow_order_id = None;
            }
        }
        if !escrow.stack_lots.is_empty() {
            let lots: Vec<crate::inventory::StackLot> = escrow
                .stack_lots
                .iter()
                .map(|lot| crate::inventory::StackLot {
                    sku: lot.sku.clone(),
                    qty: lot.qty,
                    cost_basis_cents: lot.cost_basis_cents,
                    source: lot.source.clone(),
                    origin_source: lot.origin_source.clone(),
                    promo_purchase: lot.promo_purchase,
                    unlock_at_ms: lot.unlock_at_ms,
                    lock_kind: lot.lock_kind,
                    lock_scope: lot.lock_scope,
                    locker_id: lot.locker_id.clone(),
                    collateral_id: lot.collateral_id.clone(),
                    acquired_at_ms: lot.acquired_at_ms,
                })
                .collect();
            self.return_stack_lots(&deal.profile_id, &lots, "quiet");
        }
        if escrow.locked_cash_cents > 0 {
            if self.profile(&deal.profile_id).is_some() {
                self.release_profile_vault_escrow(
                    &deal.profile_id,
                    escrow.locked_cash_cents,
                    LedgerKind::QuietSettlement,
                    Some(deal.id.clone()),
                    "Quiet deal escrow refund",
                    now_ms,
                );
            } else {
                self.credit_venue_wallet(
                    &deal.profile_id,
                    domain::enums::Wallet::Vault,
                    escrow.locked_cash_cents,
                    LedgerKind::QuietSettlement,
                    Some(deal.id.clone()),
                    "Quiet deal escrow refund",
                    now_ms,
                );
            }
        }
    }

    pub(super) fn quiet_sku_units(deal: &QuietDeal) -> BTreeMap<String, u64> {
        // SKUs for stack lines are known from lines; unique instances are
        // resolved by the caller with inventory lookups.
        let mut units = BTreeMap::new();
        for line in &deal.give_stacks {
            *units.entry(line.sku.clone()).or_insert(0) += line.qty;
        }
        for line in &deal.receive_stacks {
            *units.entry(line.sku.clone()).or_insert(0) += line.qty;
        }
        units
    }
}
