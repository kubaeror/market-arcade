//! Promo-aware buy-price caps, including post-promo overhang ramping.

#[derive(Clone, Copy)]
enum PromoBuyCapKind {
    None,
    Active(i64),
    Cooling {
        sale_cents: i64,
        cooling_start_ms: i64,
    },
}

/// Precomputed promo-aware buy cap for one SKU at a fixed evaluation time.
/// Building it scans promos once; applying it to multiple price levels only
/// performs bounded integer arithmetic.
#[derive(Clone, Copy)]
pub(crate) struct PromoBuyCap {
    kind: PromoBuyCapKind,
    now_ms: i64,
    overhang_window_ms: i64,
}

impl PromoBuyCap {
    pub(crate) fn for_sku(world: &crate::world::World, sku: &str, now_ms: i64) -> Self {
        if !world.is_sku_promo_eligible(sku) {
            let overhang_window_ms =
                i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
            return Self {
                kind: PromoBuyCapKind::None,
                now_ms,
                overhang_window_ms,
            };
        }
        let active_discount = world.vault_active_promo_discount_bps_at(sku, now_ms);
        Self::for_eligible_sku_with_active_discount(world, sku, now_ms, active_discount)
    }

    /// Same as [`Self::for_sku`] with a caller-supplied active promo discount
    /// for `sku` at `now_ms` (avoids rescanning promo records when the caller
    /// already resolved it for retail-ask pricing).
    pub(crate) fn for_sku_with_active_discount(
        world: &crate::world::World,
        sku: &str,
        now_ms: i64,
        active_discount: Option<u64>,
    ) -> Self {
        if !world.is_sku_promo_eligible(sku) {
            let overhang_window_ms =
                i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
            return Self {
                kind: PromoBuyCapKind::None,
                now_ms,
                overhang_window_ms,
            };
        }
        Self::for_eligible_sku_with_active_discount(world, sku, now_ms, active_discount)
    }

    /// Same as [`Self::for_sku_with_active_discount`] for a SKU already known
    /// to be promo-eligible.
    pub(crate) fn for_eligible_sku_with_active_discount(
        world: &crate::world::World,
        sku: &str,
        now_ms: i64,
        active_discount: Option<u64>,
    ) -> Self {
        let overhang_window_ms = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
        if let Some(discount_bps) = active_discount
            && let Some(sale) = world.sku_promo_sale_cents(sku, discount_bps)
        {
            return Self {
                kind: PromoBuyCapKind::Active(sale.max(1)),
                now_ms,
                overhang_window_ms,
            };
        }
        let Some((cooling_start_ms, discount)) = world.promo_overhang_for_sku(sku, now_ms) else {
            return Self {
                kind: PromoBuyCapKind::None,
                now_ms,
                overhang_window_ms,
            };
        };
        let Some(sale_cents) = world.sku_promo_sale_cents(sku, discount) else {
            return Self {
                kind: PromoBuyCapKind::None,
                now_ms,
                overhang_window_ms,
            };
        };
        Self {
            kind: PromoBuyCapKind::Cooling {
                sale_cents,
                cooling_start_ms,
            },
            now_ms,
            overhang_window_ms,
        }
    }

    /// Same as [`Self::for_sku_with_active_discount`] when the caller already
    /// resolved both the active promo discount and the market reference price.
    /// `reference_cents` is `None` when the reference lookup failed, matching
    /// the original fallback to a no-op cap.
    pub(crate) fn for_sku_with_active_discount_and_reference(
        world: &crate::world::World,
        sku: &str,
        now_ms: i64,
        active_discount: Option<u64>,
        reference_cents: Option<i64>,
    ) -> Self {
        let overhang_window_ms = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
        let none_cap = Self {
            kind: PromoBuyCapKind::None,
            now_ms,
            overhang_window_ms,
        };
        if !world.is_sku_promo_eligible(sku) {
            return none_cap;
        }
        let Some(reference_cents) = reference_cents else {
            return none_cap;
        };
        let container_floor = world.container_sale_floor_cents(sku).unwrap_or(0);
        let sale_from = |discount_bps: u64| {
            let discount = i64::try_from(discount_bps).unwrap_or(0).min(9_000);
            let min_sale = world.rules.vault.pricing.min_sale_cents.max(1);
            crate::vault::pricing::round_bps(
                reference_cents.max(1),
                10_000i64.saturating_sub(discount).max(1),
            )
            .max(min_sale)
            .max(container_floor)
        };
        if let Some(discount_bps) = active_discount {
            return Self {
                kind: PromoBuyCapKind::Active(sale_from(discount_bps).max(1)),
                now_ms,
                overhang_window_ms,
            };
        }
        let Some((cooling_start_ms, discount)) = world.promo_overhang_for_sku(sku, now_ms) else {
            return none_cap;
        };
        Self {
            kind: PromoBuyCapKind::Cooling {
                sale_cents: sale_from(discount),
                cooling_start_ms,
            },
            now_ms,
            overhang_window_ms,
        }
    }

    /// Whether [`Self::apply`] is the identity for every non-negative input.
    #[must_use]
    pub(crate) const fn is_noop(&self) -> bool {
        matches!(self.kind, PromoBuyCapKind::None)
    }

    #[must_use]
    pub(crate) fn apply(&self, desired_max_cents: i64) -> i64 {
        let desired = desired_max_cents.max(0);
        if desired == 0 {
            return 0;
        }
        match self.kind {
            PromoBuyCapKind::None => desired,
            PromoBuyCapKind::Active(sale_cents) => desired.min(sale_cents),
            PromoBuyCapKind::Cooling {
                sale_cents,
                cooling_start_ms,
            } => {
                if desired <= sale_cents {
                    return desired;
                }
                if self.overhang_window_ms <= 0 {
                    return desired;
                }
                let elapsed = self
                    .now_ms
                    .saturating_sub(cooling_start_ms)
                    .clamp(0, self.overhang_window_ms);
                let ramp = crate::valuation::mul_div_sat(
                    desired.saturating_sub(sale_cents),
                    elapsed,
                    self.overhang_window_ms,
                );
                desired.min(sale_cents.saturating_add(ramp))
            }
        }
    }
}

impl crate::world::World {
    pub(super) fn sku_promo_sale_cents(&self, sku: &str, discount_bps: u64) -> Option<i64> {
        let reference = self.market_reference_price(sku).ok()?.max(1);
        let discount = i64::try_from(discount_bps).unwrap_or(0).min(9_000);
        let min_sale = self.rules.vault.pricing.min_sale_cents.max(1);
        let sale =
            crate::vault::pricing::round_bps(reference, 10_000i64.saturating_sub(discount).max(1))
                .max(min_sale);
        Some(sale.max(self.container_sale_floor_cents(sku).unwrap_or(0)))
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
        PromoBuyCap::for_sku(self, sku, now_ms).apply(desired_max_cents)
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
        Self::apply_retail_ask_cap(
            promo_capped,
            crate::vault::pricing::min_effective_retail_ask_cents(self, sku),
        )
    }

    /// Applies a precomputed Vault retail ask cap to a promo-aware bid cap.
    #[must_use]
    pub(crate) fn apply_retail_ask_cap(promo_capped: i64, retail_ask: Option<i64>) -> i64 {
        if promo_capped <= 0 {
            return 0;
        }
        match retail_ask {
            Some(sale) if sale > 0 => promo_capped.min(sale),
            _ => promo_capped,
        }
    }
}
