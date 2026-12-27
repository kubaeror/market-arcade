//! Wanted fulfillment request validation and payout/commission math.

use domain::enums::TradePlatform;
use std::collections::{BTreeMap, BTreeSet};

use super::super::ads::{instance_matches_criteria, sku_matches_criteria};
use super::super::state::{WantedAd, WantedFulfillRequest};
use crate::error::WorldError;

/// Validated fulfillment quantities and payout split computed before any
/// state mutation.
pub(super) struct ValidatedFill {
    pub(super) total_qty: u64,
    pub(super) payout: i64,
    pub(super) commission_cents: i64,
    pub(super) net_payout: i64,
    pub(super) unlock_at_ms: i64,
}

#[allow(clippy::too_many_lines)]
pub(super) fn validate_fulfill_request(
    world: &crate::world::World,
    seller_id: &str,
    ad: &WantedAd,
    request: &WantedFulfillRequest,
    now: i64,
) -> Result<ValidatedFill, WorldError> {
    let mut seen = BTreeSet::new();
    let mut total_qty = u64::try_from(request.instance_ids.len()).unwrap_or(u64::MAX);
    let automated_poster = ad.poster_profile_id.is_none() || world.profile(&ad.poster_id).is_none();
    let mut promo_discount = 0i64;
    for id in &request.instance_ids {
        if !seen.insert(id.as_str()) {
            return Err(WorldError::InvalidWantedAd(format!(
                "duplicate instance id `{id}`"
            )));
        }
        let Some(instance) = world.inventory.instances.get(id) else {
            return Err(WorldError::InstanceNotFound {
                instance_id: id.clone(),
            });
        };
        if instance.owner_id == seller_id && instance.is_collateral() {
            return Err(WorldError::CollateralLocked {
                item_id: id.clone(),
            });
        }
        if instance.owner_id != seller_id || instance.is_escrowed() {
            return Err(WorldError::WantedCriteriaMismatch(format!(
                "instance `{id}` is not available from the seller"
            )));
        }
        world.ensure_sku_tradable(&instance.sku)?;
        if instance.is_locked_for(now, TradePlatform::NonMarket) {
            return Err(WorldError::ItemLocked {
                item_id: id.clone(),
                unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                lock_scope: instance.lock_scope,
            });
        }
        if !instance_matches_criteria(world, instance, &ad.criteria) {
            return Err(WorldError::WantedCriteriaMismatch(format!(
                "instance `{id}` does not match the ad criteria"
            )));
        }
        if automated_poster {
            let mut cap = world.automated_max_buy_price(&instance.sku, ad.price_per_unit_cents);
            if instance.promo_purchase {
                cap = cap.min(world.promo_purchase_guard_cap(instance.cost_basis_cents));
            }
            promo_discount = promo_discount
                .saturating_add(ad.price_per_unit_cents.saturating_sub(cap.max(0)).max(0));
        }
    }
    let mut stack_totals = BTreeMap::<String, u64>::new();
    for line in &request.stacks {
        if line.qty == 0 {
            return Err(WorldError::InvalidQty(
                "stack line quantity must be positive".to_string(),
            ));
        }
        if world.catalog.sku(&line.sku).is_some() {
            world.ensure_sku_tradable(&line.sku)?;
        }
        if !sku_matches_criteria(world, &line.sku, &ad.criteria) {
            return Err(WorldError::WantedCriteriaMismatch(format!(
                "stack `{}` does not match the ad criteria",
                line.sku
            )));
        }
        *stack_totals.entry(line.sku.clone()).or_insert(0) += line.qty;
        total_qty = total_qty.saturating_add(line.qty);
    }
    for (sku, qty) in &stack_totals {
        let plan =
            world.plan_sell_for(TradePlatform::NonMarket, seller_id, sku, true, *qty, None)?;
        if automated_poster {
            let unit_cap = world
                .automated_max_buy_price(sku, ad.price_per_unit_cents)
                .max(0);
            match plan {
                crate::inventory::SellPlan::Stacks(takes) => {
                    for take in takes {
                        let full = ad
                            .price_per_unit_cents
                            .saturating_mul(i64::try_from(take.qty).unwrap_or(i64::MAX));
                        let mut cap =
                            unit_cap.saturating_mul(i64::try_from(take.qty).unwrap_or(i64::MAX));
                        let promo = world
                            .inventory
                            .stacks
                            .get(&take.stack_id)
                            .is_some_and(|stack| stack.promo_purchase);
                        if promo {
                            cap = cap.min(world.promo_purchase_guard_cap(take.cost_basis_cents));
                        }
                        promo_discount =
                            promo_discount.saturating_add(full.saturating_sub(cap).max(0));
                    }
                }
                crate::inventory::SellPlan::Instances(ids) => {
                    for id in ids {
                        let Some(instance) = world.inventory.instances.get(&id) else {
                            continue;
                        };
                        let full = ad.price_per_unit_cents;
                        let mut cap = unit_cap;
                        if instance.promo_purchase {
                            cap =
                                cap.min(world.promo_purchase_guard_cap(instance.cost_basis_cents));
                        }
                        promo_discount =
                            promo_discount.saturating_add(full.saturating_sub(cap).max(0));
                    }
                }
            }
        }
    }
    if total_qty == 0 {
        return Err(WorldError::InvalidQty(
            "fulfillment must include at least one unit".to_string(),
        ));
    }
    if total_qty > ad.remaining {
        return Err(WorldError::InvalidQty(format!(
            "fulfillment quantity {total_qty} exceeds remaining {}",
            ad.remaining
        )));
    }
    if !ad.partial_fill && total_qty != ad.remaining {
        return Err(WorldError::InvalidWantedAd(
            "ad does not allow partial fills; deliver the full remaining quantity".to_string(),
        ));
    }
    let payout = payout_for_qty(ad.price_per_unit_cents, total_qty)?
        .saturating_sub(promo_discount)
        .max(0);
    if ad.escrow_remaining_cents < payout {
        return Err(WorldError::WantedAdClosed);
    }
    let commission_bps = i64::try_from(world.rules.fees.wanted_commission_bps).unwrap_or(0);
    let commission_cents = commission_for_payout(payout, commission_bps);
    let net_payout = payout.saturating_sub(commission_cents);
    let unlock_at_ms = world.purchase_unlock_at_ms();
    Ok(ValidatedFill {
        total_qty,
        payout,
        commission_cents,
        net_payout,
        unlock_at_ms,
    })
}

fn payout_for_qty(price_per_unit_cents: i64, qty: u64) -> Result<i64, WorldError> {
    price_per_unit_cents
        .checked_mul(i64::try_from(qty).unwrap_or(i64::MAX))
        .ok_or_else(|| WorldError::InvalidAmount("wanted payout overflow".to_string()))
}

fn commission_for_payout(payout: i64, commission_bps: i64) -> i64 {
    crate::valuation::mul_div_sat(payout, commission_bps, 10_000).max(0)
}

#[cfg(test)]
mod tests {
    use super::{commission_for_payout, payout_for_qty};
    use crate::error::WorldError;

    #[test]
    fn payout_for_qty_multiplies_and_detects_overflow() {
        assert_eq!(payout_for_qty(2_500, 3).expect("normal payout"), 7_500);
        assert_eq!(payout_for_qty(0, 9).expect("zero payout"), 0);
        assert!(matches!(
            payout_for_qty(i64::MAX, 2),
            Err(WorldError::InvalidAmount(ref message)) if message == "wanted payout overflow"
        ));
    }

    #[test]
    fn commission_for_payout_rounds_half_up_and_clamps_negative() {
        assert_eq!(commission_for_payout(1_000, 500), 50);
        assert_eq!(commission_for_payout(1_000, 0), 0);
        assert_eq!(commission_for_payout(1_000, -100), 0);
    }
}
