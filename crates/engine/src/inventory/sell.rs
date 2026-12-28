//! Sell-side inventory planning and stack lot mechanics.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{LockScope, TradePlatform};
use domain::money::mul_div_half_up;

use crate::error::WorldError;
use crate::inventory::{ItemInstance, ItemStack, StackLot};

/// Planned deduction from one owned stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackTake {
    /// Source stack id.
    pub stack_id: String,
    /// Units being removed.
    pub qty: u64,
    /// Proportional cost basis being removed.
    pub cost_basis_cents: i64,
}

/// Validated sell selection for `qty` units of a SKU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SellPlan {
    /// Explicit or auto-selected unique instance ids.
    Instances(Vec<String>),
    /// Quantities removed from one or more owned stacks.
    Stacks(Vec<StackTake>),
}

impl SellPlan {
    /// Number of units covered by the plan.
    #[must_use]
    pub fn qty(&self) -> u64 {
        match self {
            Self::Instances(ids) => u64::try_from(ids.len()).unwrap_or(u64::MAX),
            Self::Stacks(takes) => takes.iter().map(|take| take.qty).sum(),
        }
    }
}

fn split_basis(total_cents: i64, take: u64, qty: u64) -> Result<i64, WorldError> {
    mul_div_half_up(
        total_cents,
        i64::try_from(take).unwrap_or(1),
        i64::try_from(qty).unwrap_or(1),
    )
    .ok_or_else(|| WorldError::Domain(domain::DomainError::arithmetic("sell cost basis")))
}

fn locked_stack_error(stack: &ItemStack, now: i64) -> WorldError {
    WorldError::ItemLocked {
        item_id: stack.id.clone(),
        unlock_at_ms: stack.unlock_at_ms.unwrap_or(now),
        lock_scope: stack.lock_scope,
    }
}

impl crate::world::World {
    /// Validates and plans a sell of `qty` units without mutating state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for malformed selections,
    /// [`WorldError::InsufficientItems`] when not enough units are available,
    /// or [`WorldError::ItemLocked`] when a selected unit is still locked.
    pub fn plan_sell(
        &self,
        owner_id: &str,
        sku: &str,
        stackable: bool,
        qty: u64,
        instance_ids: Option<&[String]>,
    ) -> Result<SellPlan, WorldError> {
        self.plan_sell_with_platform(owner_id, sku, stackable, qty, instance_ids, None)
    }

    /// Validates and plans a sell for a specific trade platform, enforcing
    /// only locks whose scope blocks `platform` (same-platform trades stay
    /// unlocked).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for malformed selections,
    /// [`WorldError::InsufficientItems`] when not enough units are available,
    /// or [`WorldError::ItemLocked`] when a selected unit is locked for
    /// `platform`.
    pub fn plan_sell_for(
        &self,
        platform: TradePlatform,
        owner_id: &str,
        sku: &str,
        stackable: bool,
        qty: u64,
        instance_ids: Option<&[String]>,
    ) -> Result<SellPlan, WorldError> {
        self.plan_sell_with_platform(owner_id, sku, stackable, qty, instance_ids, Some(platform))
    }

    fn plan_sell_with_platform(
        &self,
        owner_id: &str,
        sku: &str,
        stackable: bool,
        qty: u64,
        instance_ids: Option<&[String]>,
        platform: Option<TradePlatform>,
    ) -> Result<SellPlan, WorldError> {
        if qty == 0 {
            return Err(WorldError::InvalidQty(
                "quantity must be positive".to_string(),
            ));
        }
        self.ensure_sku_tradable(sku)?;
        self.plan_sell_validated(owner_id, sku, stackable, qty, instance_ids, platform)
    }

    /// Internal house-retail variant used only by Vault checkout supply
    /// planning: allows retail-sellable keys (which remain purchasable from
    /// the house at normal price) while still rejecting collectibles and
    /// souvenir-only stickers
    /// kinds and all unknown SKUs. Never exposed to public/trade paths.
    pub(crate) fn plan_sell_house(
        &self,
        owner_id: &str,
        sku: &str,
        stackable: bool,
        qty: u64,
        instance_ids: Option<&[String]>,
    ) -> Result<SellPlan, WorldError> {
        if qty == 0 {
            return Err(WorldError::InvalidQty(
                "quantity must be positive".to_string(),
            ));
        }
        self.ensure_sku_retail_sellable(sku)?;
        self.plan_sell_validated(
            owner_id,
            sku,
            stackable,
            qty,
            instance_ids,
            Some(TradePlatform::NonMarket),
        )
    }

    fn plan_sell_validated(
        &self,
        owner_id: &str,
        sku: &str,
        stackable: bool,
        qty: u64,
        instance_ids: Option<&[String]>,
        platform: Option<TradePlatform>,
    ) -> Result<SellPlan, WorldError> {
        if stackable {
            if instance_ids.is_some_and(|ids| !ids.is_empty()) {
                return Err(WorldError::InvalidQty(
                    "stackable SKUs are sold by quantity, not instance ids".to_string(),
                ));
            }
            return self.plan_stack_sell(owner_id, sku, qty, platform);
        }
        if let Some(ids) = instance_ids.filter(|ids| !ids.is_empty()) {
            return self.plan_explicit_instances(owner_id, sku, qty, ids, platform);
        }
        self.plan_auto_instances(owner_id, sku, qty, platform)
    }

    /// Validates and plans an exact take from one owned stack lot.
    ///
    /// Consumes a requested `qty` only from the referenced stack lot, using
    /// the same half-up proportional basis split as automatic stack selection.
    /// A partial take keeps the remaining lot and its remaining basis.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for zero quantity,
    /// [`WorldError::InsufficientItems`] for unknown/wrong-owner/mismatched or
    /// insufficient stacks, [`WorldError::CollateralLocked`] for pledged
    /// collateral and [`WorldError::ItemLocked`] for a live lock.
    pub fn plan_stack_take_exact(
        &self,
        owner_id: &str,
        sku: &str,
        stack_id: &str,
        qty: u64,
    ) -> Result<StackTake, WorldError> {
        self.plan_stack_take_exact_with_platform(owner_id, sku, stack_id, qty, None)
    }

    /// Validates and plans an exact stack-lot take for actions on `platform`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidQty`] for zero quantity,
    /// [`WorldError::InsufficientItems`] for unknown/wrong-owner/mismatched or
    /// insufficient stacks, [`WorldError::CollateralLocked`] for pledged
    /// collateral and [`WorldError::ItemLocked`] for a live lock blocking
    /// `platform`.
    pub fn plan_stack_take_exact_for(
        &self,
        platform: TradePlatform,
        owner_id: &str,
        sku: &str,
        stack_id: &str,
        qty: u64,
    ) -> Result<StackTake, WorldError> {
        self.plan_stack_take_exact_with_platform(owner_id, sku, stack_id, qty, Some(platform))
    }

    fn plan_stack_take_exact_with_platform(
        &self,
        owner_id: &str,
        sku: &str,
        stack_id: &str,
        qty: u64,
        platform: Option<TradePlatform>,
    ) -> Result<StackTake, WorldError> {
        if qty == 0 {
            return Err(WorldError::InvalidQty(
                "quantity must be positive".to_string(),
            ));
        }
        let Some(stack) = self.inventory.stacks.get(stack_id) else {
            return Err(WorldError::InsufficientItems {
                sku: sku.to_string(),
                requested: qty,
                available: 0,
            });
        };
        if stack.owner_id != owner_id || stack.sku != sku {
            return Err(WorldError::InsufficientItems {
                sku: sku.to_string(),
                requested: qty,
                available: 0,
            });
        }
        if stack.is_collateral() {
            return Err(WorldError::CollateralLocked {
                item_id: stack_id.to_string(),
            });
        }
        let now = self.world_time_ms;
        if stack.is_locked_for_optional(now, platform) {
            return Err(WorldError::ItemLocked {
                item_id: stack_id.to_string(),
                unlock_at_ms: stack.unlock_at_ms.unwrap_or(now),
                lock_scope: stack.lock_scope,
            });
        }
        if stack.qty < qty {
            return Err(WorldError::InsufficientItems {
                sku: sku.to_string(),
                requested: qty,
                available: stack.qty,
            });
        }
        let cost_basis_cents = if qty == stack.qty {
            stack.cost_basis_total_cents
        } else {
            split_basis(stack.cost_basis_total_cents, qty, stack.qty)?
        };
        Ok(StackTake {
            stack_id: stack_id.to_string(),
            qty,
            cost_basis_cents,
        })
    }

    #[allow(clippy::too_many_lines)]
    fn plan_stack_sell(
        &self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        platform: Option<TradePlatform>,
    ) -> Result<SellPlan, WorldError> {
        let now = self.world_time_ms;
        let mut stacks: Vec<&ItemStack> = if let Some(by_sku) = self
            .inventory
            .owner_index
            .as_ref()
            .and_then(|index| index.stacks.get(owner_id))
        {
            let Some(ids) = by_sku.get(sku) else {
                return Err(WorldError::InsufficientItems {
                    sku: sku.to_string(),
                    requested: qty,
                    available: 0,
                });
            };
            ids.iter()
                .filter_map(|id| self.inventory.stacks.get(id))
                .filter(|stack| stack.qty > 0 && !stack.is_collateral())
                .collect()
        } else {
            self.inventory
                .stacks
                .values()
                .filter(|stack| {
                    stack.owner_id == owner_id
                        && stack.sku == sku
                        && stack.qty > 0
                        && !stack.is_collateral()
                })
                .collect()
        };
        stacks.sort_by(|a, b| {
            self.vault_is_lazy_baseline_stack(a)
                .cmp(&self.vault_is_lazy_baseline_stack(b))
                .then_with(|| a.promo_purchase.cmp(&b.promo_purchase))
                .then_with(|| a.acquired_at_ms.cmp(&b.acquired_at_ms))
                .then_with(|| a.id.cmp(&b.id))
        });
        let unlocked = stacks
            .iter()
            .filter(|stack| !stack.is_locked_for_optional(now, platform))
            .map(|stack| stack.qty)
            .fold(0u64, u64::saturating_add);
        if unlocked < qty {
            let collateral_total: u64 = if let Some(by_sku) = self
                .inventory
                .owner_index
                .as_ref()
                .and_then(|index| index.stacks.get(owner_id))
            {
                by_sku.get(sku).map_or(0, |ids| {
                    ids.iter()
                        .filter_map(|id| self.inventory.stacks.get(id))
                        .filter(|stack| stack.qty > 0 && stack.is_collateral())
                        .map(|stack| stack.qty)
                        .fold(0u64, u64::saturating_add)
                })
            } else {
                self.inventory
                    .stacks
                    .values()
                    .filter(|stack| {
                        stack.owner_id == owner_id
                            && stack.sku == sku
                            && stack.qty > 0
                            && stack.is_collateral()
                    })
                    .map(|stack| stack.qty)
                    .fold(0u64, u64::saturating_add)
            };
            if collateral_total >= qty {
                return Err(WorldError::CollateralLocked {
                    item_id: sku.to_string(),
                });
            }
            let locked = stacks
                .iter()
                .find(|stack| stack.is_locked_for_optional(now, platform));
            let total = stacks
                .iter()
                .map(|stack| stack.qty)
                .fold(0u64, u64::saturating_add);
            if let Some(stack) = locked
                && total >= qty
            {
                return Err(locked_stack_error(stack, now));
            }
            return Err(WorldError::InsufficientItems {
                sku: sku.to_string(),
                requested: qty,
                available: unlocked,
            });
        }
        let mut left = qty;
        let mut takes = Vec::new();
        for stack in stacks {
            if left == 0 || stack.is_locked_for_optional(now, platform) {
                continue;
            }
            let take = left.min(stack.qty);
            let basis = if take == stack.qty {
                stack.cost_basis_total_cents
            } else {
                split_basis(stack.cost_basis_total_cents, take, stack.qty)?
            };
            takes.push(StackTake {
                stack_id: stack.id.clone(),
                qty: take,
                cost_basis_cents: basis,
            });
            left -= take;
        }
        Ok(SellPlan::Stacks(takes))
    }

    fn plan_explicit_instances(
        &self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        ids: &[String],
        platform: Option<TradePlatform>,
    ) -> Result<SellPlan, WorldError> {
        if u64::try_from(ids.len()).unwrap_or(u64::MAX) != qty {
            return Err(WorldError::InvalidQty(
                "qty must equal the number of instance ids".to_string(),
            ));
        }
        let now = self.world_time_ms;
        let mut seen = BTreeSet::new();
        let mut selected = Vec::with_capacity(ids.len());
        for id in ids {
            if !seen.insert(id.as_str()) {
                return Err(WorldError::InvalidQty(format!(
                    "duplicate instance id `{id}`"
                )));
            }
            let unavailable = WorldError::InsufficientItems {
                sku: sku.to_string(),
                requested: qty,
                available: 0,
            };
            let Some(instance) = self.inventory.instances.get(id) else {
                return Err(unavailable);
            };
            if instance.owner_id != owner_id || instance.sku != sku {
                return Err(unavailable);
            }
            if instance.is_collateral() {
                return Err(WorldError::CollateralLocked {
                    item_id: instance.id.clone(),
                });
            }
            if instance.escrow_order_id.is_some() {
                return Err(unavailable);
            }
            if instance.is_locked_for_optional(now, platform) {
                return Err(WorldError::ItemLocked {
                    item_id: instance.id.clone(),
                    unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                    lock_scope: instance.lock_scope,
                });
            }
            selected.push(instance.id.clone());
        }
        Ok(SellPlan::Instances(selected))
    }

    fn plan_auto_instances(
        &self,
        owner_id: &str,
        sku: &str,
        qty: u64,
        platform: Option<TradePlatform>,
    ) -> Result<SellPlan, WorldError> {
        let now = self.world_time_ms;
        let mut available: Vec<&ItemInstance> = if let Some(by_sku) = self
            .inventory
            .owner_index
            .as_ref()
            .and_then(|index| index.instances.get(owner_id))
        {
            by_sku.get(sku).map_or_else(Vec::new, |ids| {
                ids.iter()
                    .filter_map(|id| self.inventory.instances.get(id))
                    .filter(|instance| !instance.is_escrowed())
                    .collect()
            })
        } else {
            self.inventory
                .instances
                .values()
                .filter(|instance| {
                    instance.owner_id == owner_id && instance.sku == sku && !instance.is_escrowed()
                })
                .collect()
        };
        available.sort_by(|a, b| {
            a.promo_purchase
                .cmp(&b.promo_purchase)
                .then_with(|| a.id.cmp(&b.id))
        });
        let unlocked: Vec<&ItemInstance> = available
            .iter()
            .copied()
            .filter(|instance| !instance.is_locked_for_optional(now, platform))
            .collect();
        let unlocked_count = u64::try_from(unlocked.len()).unwrap_or(u64::MAX);
        if unlocked_count < qty {
            let collateral_available = if let Some(by_sku) = self
                .inventory
                .owner_index
                .as_ref()
                .and_then(|index| index.instances.get(owner_id))
            {
                by_sku.get(sku).is_some_and(|ids| {
                    ids.iter()
                        .filter_map(|id| self.inventory.instances.get(id))
                        .any(ItemInstance::is_collateral)
                })
            } else {
                self.inventory.instances.values().any(|instance| {
                    instance.owner_id == owner_id && instance.sku == sku && instance.is_collateral()
                })
            };
            if collateral_available {
                return Err(WorldError::CollateralLocked {
                    item_id: sku.to_string(),
                });
            }
            let total = u64::try_from(available.len()).unwrap_or(u64::MAX);
            if let Some(locked) = available
                .iter()
                .find(|instance| instance.is_locked_for_optional(now, platform))
                && total >= qty
            {
                return Err(WorldError::ItemLocked {
                    item_id: locked.id.clone(),
                    unlock_at_ms: locked.unlock_at_ms.unwrap_or(now),
                    lock_scope: locked.lock_scope,
                });
            }
            return Err(WorldError::InsufficientItems {
                sku: sku.to_string(),
                requested: qty,
                available: unlocked_count,
            });
        }
        let selected = unlocked
            .into_iter()
            .take(usize::try_from(qty).unwrap_or(usize::MAX))
            .map(|instance| instance.id.clone())
            .collect();
        Ok(SellPlan::Instances(selected))
    }

    /// Validates every take in a stack plan without mutating inventory.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InsufficientItems`] when a stack vanished,
    /// mismatches owner/SKU, or does not cover the accumulated take quantity.
    pub(crate) fn validate_stack_plan_takes(
        &self,
        owner_id: &str,
        sku: &str,
        takes: &[StackTake],
    ) -> Result<(), WorldError> {
        let mut claimed: BTreeMap<&str, u64> = BTreeMap::new();
        for take in takes {
            let Some(stack) = self.inventory.stacks.get(&take.stack_id) else {
                return Err(WorldError::InsufficientItems {
                    sku: sku.to_string(),
                    requested: take.qty,
                    available: 0,
                });
            };
            if stack.owner_id != owner_id || stack.sku != sku {
                return Err(WorldError::InsufficientItems {
                    sku: sku.to_string(),
                    requested: take.qty,
                    available: stack.qty,
                });
            }
            let used = claimed.entry(take.stack_id.as_str()).or_insert(0);
            let available = stack.qty.saturating_sub(*used);
            if available < take.qty {
                return Err(WorldError::InsufficientItems {
                    sku: sku.to_string(),
                    requested: take.qty,
                    available,
                });
            }
            *used = used.saturating_add(take.qty);
        }
        Ok(())
    }

    /// Applies a stack plan that passed [`Self::validate_stack_plan_takes`].
    pub(crate) fn apply_stack_plan_validated(
        &mut self,
        owner_id: &str,
        sku: &str,
        takes: &[StackTake],
    ) -> Vec<StackLot> {
        let mut lots = Vec::with_capacity(takes.len());
        for take in takes {
            let (
                source,
                origin_source,
                promo_purchase,
                unlock_at_ms,
                lock_kind,
                lock_scope,
                locker_id,
                collateral_id,
                acquired_at_ms,
            ) = self.inventory.stacks.get(&take.stack_id).map_or_else(
                || {
                    (
                        String::new(),
                        String::new(),
                        false,
                        None,
                        None,
                        LockScope::Both,
                        None,
                        None,
                        None,
                    )
                },
                |stack| {
                    (
                        stack.source.clone(),
                        stack.effective_origin_source().to_string(),
                        stack.promo_purchase,
                        stack.unlock_at_ms,
                        stack.lock_kind,
                        stack.lock_scope,
                        stack.locker_id.clone(),
                        stack.collateral_id.clone(),
                        Some(stack.acquired_at_ms),
                    )
                },
            );
            let remaining = {
                let stack = self
                    .inventory
                    .stacks
                    .get_mut(&take.stack_id)
                    .expect("stack plan was prevalidated");
                debug_assert_eq!(stack.owner_id, owner_id);
                debug_assert_eq!(stack.sku, sku);
                debug_assert!(stack.qty >= take.qty);
                let remaining_qty = stack.qty - take.qty;
                let remaining_basis = stack
                    .cost_basis_total_cents
                    .saturating_sub(take.cost_basis_cents)
                    .max(0);
                if remaining_qty > 0 {
                    stack.qty = remaining_qty;
                    stack.cost_basis_total_cents = remaining_basis;
                }
                remaining_qty
            };
            if remaining == 0 {
                let removed = self.inventory.stacks.remove(&take.stack_id);
                if let Some(stack) = removed {
                    self.inventory
                        .on_stack_removed(&stack.id, &stack.owner_id, &stack.sku);
                }
            }
            lots.push(StackLot {
                sku: sku.to_string(),
                qty: take.qty,
                cost_basis_cents: take.cost_basis_cents,
                source,
                origin_source,
                promo_purchase,
                unlock_at_ms,
                lock_kind,
                lock_scope,
                locker_id,
                collateral_id,
                acquired_at_ms,
            });
        }
        lots
    }

    /// Applies a stack sell plan to owned stacks and returns the detached lots.
    ///
    /// The plan is validated completely before any stack is mutated, so an
    /// error never leaves a partial deduction.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InsufficientItems`] if a planned stack vanished
    /// or does not cover its take.
    pub fn apply_stack_plan(
        &mut self,
        owner_id: &str,
        sku: &str,
        takes: &[StackTake],
    ) -> Result<Vec<StackLot>, WorldError> {
        self.validate_stack_plan_takes(owner_id, sku, takes)?;
        Ok(self.apply_stack_plan_validated(owner_id, sku, takes))
    }

    /// Takes `qty` units from an order/iceberg stack lot list.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InsufficientItems`] when the lots hold fewer
    /// units than requested.
    pub fn take_stack_lot_units(
        lots: &mut Vec<StackLot>,
        qty: u64,
    ) -> Result<Vec<StackLot>, WorldError> {
        let mut left = qty;
        let mut taken = Vec::new();
        while left > 0 {
            let Some(first) = lots.first_mut() else {
                return Err(WorldError::InsufficientItems {
                    sku: String::new(),
                    requested: qty,
                    available: qty - left,
                });
            };
            let take = left.min(first.qty);
            let basis = if take == first.qty {
                first.cost_basis_cents
            } else {
                mul_div_half_up(
                    first.cost_basis_cents,
                    i64::try_from(take).unwrap_or(1),
                    i64::try_from(first.qty).unwrap_or(1),
                )
                .ok_or_else(|| {
                    WorldError::Domain(domain::DomainError::arithmetic("stack lot split"))
                })?
            };
            let sku = first.sku.clone();
            let source = first.source.clone();
            let origin_source = first.origin_source.clone();
            let promo_purchase = first.promo_purchase;
            let unlock_at_ms = first.unlock_at_ms;
            let lock_kind = first.lock_kind;
            let lock_scope = first.lock_scope;
            let locker_id = first.locker_id.clone();
            let collateral_id = first.collateral_id.clone();
            let acquired_at_ms = first.acquired_at_ms;
            first.qty -= take;
            first.cost_basis_cents -= basis;
            if first.qty == 0 {
                lots.remove(0);
            }
            taken.push(StackLot {
                sku,
                qty: take,
                cost_basis_cents: basis,
                source,
                origin_source,
                promo_purchase,
                unlock_at_ms,
                lock_kind,
                lock_scope,
                locker_id,
                collateral_id,
                acquired_at_ms,
            });
            left -= take;
        }
        Ok(taken)
    }
}

impl crate::world::World {
    /// Whether a planned sell touches any `promo_purchase`-tagged stack lot
    /// or unique instance. Used to keep promo/clearance inventory out of
    /// backed Market Maker bid fills (even after promo/overhang expiry).
    #[must_use]
    pub(crate) fn sell_plan_touches_promo(&self, plan: &SellPlan) -> bool {
        match plan {
            SellPlan::Instances(ids) => ids.iter().any(|id| {
                self.inventory
                    .instances
                    .get(id)
                    .is_some_and(|instance| instance.promo_purchase)
            }),
            SellPlan::Stacks(takes) => takes.iter().any(|take| {
                self.inventory
                    .stacks
                    .get(&take.stack_id)
                    .is_some_and(|stack| stack.promo_purchase)
            }),
        }
    }

    /// Whether an escrowed taker sell still contains any promo-tagged unit
    /// (partial stack lots carry the flag; instance escrow resolves owners).
    #[must_use]
    pub(crate) fn escrow_touches_promo(&self, escrow: &crate::market::OrderEscrow) -> bool {
        if escrow.instance_ids.is_empty() {
            escrow.stack_lots.iter().any(|lot| lot.promo_purchase)
        } else {
            escrow.instance_ids.iter().any(|id| {
                self.inventory
                    .instances
                    .get(id)
                    .is_some_and(|instance| instance.promo_purchase)
            })
        }
    }
}
