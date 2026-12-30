//! CS.MONEY-style hero promotion campaigns: view types, read models, deals
//! sections and deterministic generator/rotation helpers.

mod deals;
mod generate;
mod rotate;
mod stock;
mod types;
mod views;

pub use types::{
    CampaignCtaView, CampaignDiscountView, CampaignFilterView, CampaignHeadlineView,
    CampaignItemView, CampaignSummaryView, DealSectionView, PromoCampaignView,
};

/// Maximum stored campaign records (active + upcoming + bounded history).
pub const MAX_CAMPAIGN_RECORDS: usize = 64;

impl crate::world::World {
    /// Fast exact untouched-SKU FVM/reference value for campaign pricing
    /// helpers, using one precomputed dynamics context instead of per-SKU
    /// cached derived-state rebuilds.
    pub(super) fn campaign_untouched_fvm_with_shock(
        &self,
        context: &crate::valuation::dynamics::DerivedBaselineContext,
        sku: &str,
        seed_price_cents: i64,
        liquidity_tier: &str,
        supply_tier: Option<crate::vault::supply::SupplyTier>,
        event_shock_bps: i64,
    ) -> i64 {
        let pressure_bps = self
            .supply_ledger_pressure_bps(sku)
            .saturating_add(self.fundamental_pressure_bps(sku));
        context.untouched_fvm_cents(
            sku,
            seed_price_cents,
            liquidity_tier,
            supply_tier,
            pressure_bps,
            event_shock_bps,
        )
    }

    /// Snapshot of the current per-SKU event shock cache (bounded by the
    /// configured shock maximum) for tightened untouched price bounds.
    pub(super) fn campaign_event_shock_map(&self) -> crate::util::FastHashMap<String, i64> {
        let shock_max = i64::try_from(self.rules.simulation.volatility.event_shock_max_bps)
            .unwrap_or(5_000)
            .clamp(1, 50_000);
        let _ = self.event_shock_bps_for_sku("");
        let cache = self
            .transient_caches
            .event_shock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut out = crate::util::FastHashMap::default();
        out.reserve(cache.by_sku.len());
        for (sku, value) in &cache.by_sku {
            out.insert(sku.clone(), (*value).clamp(-shock_max, shock_max));
        }
        out
    }

    /// Reference/FVM lookup matching `market_reference_and_fvm`, using the
    /// fast untouched dynamics context for SKUs without a materialized market
    /// state.
    pub(super) fn campaign_reference_and_fvm_fast(
        &self,
        context: &crate::valuation::dynamics::DerivedBaselineContext,
        sku: &str,
    ) -> Result<(i64, i64), crate::error::WorldError> {
        if self.market.skus.contains_key(sku) {
            return self.market_reference_and_fvm(sku);
        }
        let seed = self.market.require_seed(sku)?;
        let supply_tier = self.market.supply_tiers.get(sku).copied();
        let fvm = self.campaign_untouched_fvm_with_shock(
            context,
            sku,
            seed.seed_price_cents,
            seed.liquidity_tier.as_str(),
            supply_tier,
            self.event_shock_bps_for_sku(sku),
        );
        Ok((fvm, fvm))
    }
}
