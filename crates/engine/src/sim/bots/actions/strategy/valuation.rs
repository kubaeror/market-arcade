#![allow(clippy::wildcard_imports)]

use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) struct VariantValue {
    pub(super) fair: i64,
    pub(super) cashout: i64,
    pub(super) max_buy: i64,
    pub(super) target: i64,
}

impl World {
    /// `PriceBook` confidence proxy in bps: live mapped median higher than
    /// fallback/tier-only metadata, neutral when no `PriceBook` was applied.
    #[must_use]
    pub(crate) fn bot_pricebook_confidence_bps(&self, sku: &str) -> i64 {
        if self.applied_pricebook.is_some() {
            if self.market.pricebook_references.contains_key(sku) {
                10_000
            } else if self.market.supply_tiers.contains_key(sku) {
                4_000
            } else {
                3_000
            }
        } else {
            6_500
        }
    }

    /// Effective `PriceBook` supply tier metadata for a SKU when present.
    #[must_use]
    pub(crate) fn bot_supply_tier(&self, sku: &str) -> Option<SupplyTier> {
        self.market.supply_tiers.get(sku).copied()
    }

    /// Whether the SKU is a finite/no-restock supply floor (tier 0 or a
    /// limited container).
    #[must_use]
    pub(crate) fn bot_finite_supply(&self, sku: &str) -> bool {
        self.vault_limited_supply(sku)
            || self.bot_supply_tier(sku).is_some_and(SupplyTier::is_finite)
    }

    /// Whether virtual effective supply is scarce/finite (price-capped or
    /// limited baseline <= 1, or a scarce/finite listing tier).
    #[must_use]
    fn bot_effective_scarce_supply(&self, sku: &str) -> bool {
        if !self.vault_virtual_stock_enabled() {
            return false;
        }
        let tier = self.bot_supply_tier(sku);
        let base = self.vault_virtual_base_stock_for(sku).unwrap_or(u64::MAX);
        crate::vault::supply::is_finite_or_scarce_supply(tier, base)
    }

    /// Extra edge guard in bps demanded when `PriceBook` confidence is lower.
    #[must_use]
    pub(crate) fn bot_confidence_guard_bps(&self, sku: &str) -> i64 {
        let confidence = self.bot_pricebook_confidence_bps(sku);
        if confidence >= 9_000 {
            0
        } else if confidence >= 5_000 {
            150
        } else {
            400
        }
    }

    /// Scarcity-aware premium used for funded demand on finite supply tiers
    /// and price/rarity-capped scarce virtual supply.
    #[must_use]
    pub(crate) fn bot_scarcity_premium_bps(&self, sku: &str) -> i64 {
        if self.bot_finite_supply(sku) {
            return 300;
        }
        if matches!(self.bot_supply_tier(sku), Some(SupplyTier::Scarce))
            || self.bot_effective_scarce_supply(sku)
        {
            return 150;
        }
        0
    }

    /// Fundamental blend of current FVM and the T42 fundamental anchor
    /// (`75% FVM + 25% anchor`), bounded to `[0.5x, 2x]` FVM so agent
    /// valuations stay finite and never rely on FVM alone. Returns plain FVM
    /// when `simulation.fundamentals.enabled` is false.
    #[must_use]
    pub(crate) fn bot_fundamental_fair_cents(&self, sku: &str) -> i64 {
        let fvm = self.sku_fvm_cents(sku).max(1);
        if !self.rules.simulation.fundamentals.enabled {
            return fvm;
        }
        let anchor =
            crate::valuation::fundamental::compute_fundamental_anchor_with_fvm(self, sku, fvm)
                .anchor_cents
                .max(1);
        let blended = mul_div_sat(fvm, 7_500, 10_000)
            .saturating_add(mul_div_sat(anchor, 2_500, 10_000))
            .max(1);
        blended.clamp((fvm / 2).max(1), fvm.saturating_mul(2))
    }

    /// Extra edge guard in bps derived from absolute sparse supply-chain flow
    /// pressure; zero on untouched/disabled SKUs so fresh-world agent behavior
    /// is unchanged while tracked supply-chain actions tighten decisions.
    #[must_use]
    pub(crate) fn bot_fundamental_pressure_guard_bps(&self, sku: &str) -> i64 {
        if !self.rules.simulation.fundamentals.enabled {
            return 0;
        }
        self.fundamental_pressure_bps(sku).abs().clamp(0, 300)
    }

    /// Extra edge guard in bps for tighter `PriceBook` supply tiers on
    /// specialist market buys (tier 0 finite also demands a deeper discount).
    #[must_use]
    pub(crate) fn bot_supply_tier_guard_bps(&self, sku: &str) -> i64 {
        match self.bot_supply_tier(sku) {
            Some(SupplyTier::Finite) => 400,
            Some(SupplyTier::Scarce) => 250,
            Some(SupplyTier::Thin) => 150,
            _ if self.bot_finite_supply(sku) => 400,
            _ if self.bot_effective_scarce_supply(sku) => 250,
            _ => 0,
        }
    }

    pub(super) fn bot_variant_value(
        &self,
        firm: &BotFirm,
        instance: &ItemInstance,
    ) -> VariantValue {
        let fair = crate::vault::pricing::instance_value_cents(self, instance).max(1);
        let cashout = crate::vault::pricing::instance_cashout_value_cents(self, instance).max(1);
        let valuation_cap = fair.min(cashout).max(1);
        let risk = regime_risk_multiplier_bps(self.sim_regime_label_ref()).max(1);
        let profile = self.bot_behavior_profile(firm);
        let profile_edge = if self.rules.simulation.agent_models.enabled {
            ((profile.risk_aversion_bps - 5_000) / 50).clamp(0, 150)
        } else {
            0
        };
        let edge_bps = mul_div_sat(500, 10_000, risk)
            .clamp(250, 1_400)
            .saturating_add(self.bot_confidence_guard_bps(&instance.sku))
            .saturating_add(profile_edge)
            .clamp(250, 1_400);
        let max_buy = mul_div_sat(valuation_cap, (10_000 - edge_bps).max(5_000), 10_000).max(1);
        let max_buy = self.bot_promo_aware_max_buy_price(&instance.sku, max_buy);
        let target = mul_div_sat(fair, 10_350, 10_000).max(1);
        VariantValue {
            fair,
            cashout,
            max_buy,
            target,
        }
    }
}
