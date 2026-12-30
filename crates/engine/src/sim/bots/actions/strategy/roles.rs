#![allow(clippy::wildcard_imports)]

use super::*;

/// Maximum candidates examined per sniper decision.
pub(super) const BOT_CANDIDATE_LIMIT: usize = 10;
/// Maximum candidates examined per specialist decision (reserves category slots).
pub(super) const BOT_SPECIALIST_CANDIDATE_LIMIT: usize = 16;
/// Relative cap on inventory index entries inspected by bounded owned queries.
pub(super) const BOT_OWNED_INSPECT_LIMIT: usize = 64;

impl World {
    pub(super) fn bot_fee_floor_cents(&self, actor_id: &str, basis_cents: i64) -> i64 {
        if basis_cents <= 0 {
            return 1;
        }
        let fee_bps = self
            .seller_fee_bps(actor_id, basis_cents)
            .bps()
            .clamp(0, 9_000);
        mul_div_sat(basis_cents, 10_000, (10_000 - fee_bps).max(1)).saturating_add(1)
    }

    /// Ensures a resting sell target nets at least `basis_cents` after the
    /// effective seller fee even when fee tiers change with gross value.
    pub(super) fn bot_fee_aware_target(
        &self,
        actor_id: &str,
        target_cents: i64,
        basis_cents: i64,
    ) -> i64 {
        let mut target = target_cents.max(1);
        if basis_cents <= 0 {
            return target;
        }
        for _ in 0..3 {
            let net = target.saturating_sub(self.seller_fee_cents(actor_id, target));
            if net >= basis_cents {
                break;
            }
            target = target
                .saturating_add(basis_cents.saturating_sub(net))
                .saturating_add(1);
        }
        target
    }

    pub(super) fn bot_prorated_basis_cents(
        total_basis_cents: i64,
        qty: u64,
        total_qty: u64,
    ) -> i64 {
        if total_qty == 0 || qty == 0 {
            return 0;
        }
        mul_div_sat(
            total_basis_cents,
            i64::try_from(qty).unwrap_or(i64::MAX),
            i64::try_from(total_qty).unwrap_or(1),
        )
    }

    pub(super) fn bot_target_price_cents(
        &self,
        firm: &BotFirm,
        sku: &str,
        premium_bps: i64,
    ) -> i64 {
        let fvm = self.sku_fvm_cents(sku).max(1);
        let scarce = self
            .bot_scarcity_premium_bps(sku)
            .saturating_add(self.fundamental_pressure_bps(sku).clamp(-200, 200));
        let owned = self.bot_owned_units_indexed(&firm.actor_id, sku);
        let fair = self
            .bot_model_quote(firm, sku, owned, 2, self.world_time_ms, 0)
            .map_or(fvm, |model| model.fair_cents.max(1));
        let desired = mul_div_sat(fair, premium_bps.saturating_add(scarce), 10_000).max(1);
        self.bot_promo_aware_max_buy_price(sku, desired).max(0)
    }
}
