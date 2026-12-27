//! Promo-aware buy-price caps, including post-promo overhang ramping.

impl crate::world::World {
    pub(super) fn sku_promo_sale_cents(&self, sku: &str, discount_bps: u64) -> Option<i64> {
        let reference = self.market_reference_price(sku).ok()?.max(1);
        let discount = i64::try_from(discount_bps).unwrap_or(0).min(9_000);
        let min_sale = self.rules.vault.pricing.min_sale_cents.max(1);
        Some(
            crate::vault::pricing::round_bps(reference, 10_000i64.saturating_sub(discount).max(1))
                .max(min_sale),
        )
    }

    /// Shared promo-aware bot buy-price cap: never above the active Vault
    /// promo sale price, and after promo expiry/exhaustion ramps linearly from
    /// that promo sale price back to `desired_max_cents` over
    /// `promos.promo_overhang_ms`. Works for any per-unit desired bid (Market,
    /// Wanted, lot components, OTC desk bids, Quiet counterparty bids).
    #[must_use]
    pub fn promo_aware_max_buy_price_at(
        &self,
        sku: &str,
        desired_max_cents: i64,
        now_ms: i64,
    ) -> i64 {
        let desired = desired_max_cents.max(0);
        if desired == 0 || !self.is_sku_promo_eligible(sku) {
            return desired;
        }
        if let Some(promo) = self.vault_active_promo_at(sku, now_ms)
            && let Some(sale) = self.sku_promo_sale_cents(sku, promo.discount_bps)
        {
            return desired.min(sale.max(1));
        }
        let Some((cooling_start, discount)) = self.promo_overhang_for_sku(sku, now_ms) else {
            return desired;
        };
        let Some(promo_sale) = self.sku_promo_sale_cents(sku, discount) else {
            return desired;
        };
        if desired <= promo_sale {
            return desired;
        }
        let window = i64::try_from(self.rules.promos.promo_overhang_ms).unwrap_or(0);
        if window <= 0 {
            return desired;
        }
        let elapsed = now_ms.saturating_sub(cooling_start).clamp(0, window);
        let ramp =
            crate::valuation::mul_div_sat(desired.saturating_sub(promo_sale), elapsed, window);
        desired.min(promo_sale.saturating_add(ramp))
    }

    /// Promo-aware max buy price evaluated at the stored world time.
    #[must_use]
    pub fn promo_aware_max_buy_price(&self, sku: &str, desired_max_cents: i64) -> i64 {
        self.promo_aware_max_buy_price_at(sku, desired_max_cents, self.world_time_ms)
    }

    /// Cross-venue automated max buy price: combines the active-promo /
    /// cooling cap with the current Vault retail ask (when the SKU is retail
    /// sellable) so no automated bid/valuation can buy Vault stock and
    /// instantly resell to an automated venue bid for a guaranteed profit.
    #[must_use]
    pub fn automated_max_buy_price(&self, sku: &str, desired_max_cents: i64) -> i64 {
        let desired = desired_max_cents.max(0);
        if desired == 0 {
            return 0;
        }
        let promo_capped = self.promo_aware_max_buy_price(sku, desired);
        if promo_capped <= 0 {
            return 0;
        }
        match crate::vault::pricing::effective_retail_ask_cents(self, sku) {
            Some(sale) if sale > 0 => promo_capped.min(sale),
            _ => promo_capped,
        }
    }
}
