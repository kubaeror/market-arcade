use crate::cow::CowSlotIdentity;
use crate::vault::supply::SupplyTier;

/// Complete input fingerprint for the fast non-touched derived-market memo.
/// Every time/config/partition input consumed by the pure formula is part of
/// the epoch so any mutation invalidates stale entries; touched market states
/// bypass this memo and use the fully-keyed per-SKU cache instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DerivedFastEpoch {
    pub(super) world_time_ms: i64,
    pub(super) created_at_ms: i64,
    pub(super) seed: u64,
    pub(super) active_speed: u64,
    pub(super) rules: CowSlotIdentity,
    pub(super) seeds_epoch: u64,
    pub(super) supply_tiers_epoch: u64,
    pub(super) dynamics_speed_time_ms: i64,
    pub(super) supply_ledger: CowSlotIdentity,
    pub(super) fundamentals: CowSlotIdentity,
    pub(super) world_events: CowSlotIdentity,
    pub(super) catalog_ptr: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DerivedSeedInputs {
    pub(super) seed_price_cents: i64,
    pub(super) liquidity_tier: u8,
}

impl DerivedSeedInputs {
    pub(super) fn from_seed(seed: &crate::market::SeedInfo) -> Self {
        Self {
            seed_price_cents: seed.seed_price_cents,
            liquidity_tier: match seed.liquidity_tier.as_str() {
                "high" => 0,
                "medium" => 1,
                "low" => 2,
                _ => 3,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SkuFvmEpoch {
    pub(super) base: DerivedFastEpoch,
    pub(super) market: CowSlotIdentity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DerivedMarketKey {
    pub(super) seed: u64,
    pub(super) rules_generation: u64,
    pub(super) seed_price_cents: i64,
    pub(super) min_price_cents: i64,
    pub(super) tick_ms: i64,
    pub(super) phase_ms: i64,
    pub(super) active_speed: u64,
    pub(super) liquidity_tier: u8,
    pub(super) supply_tier: Option<SupplyTier>,
    pub(super) pressure_bps: i64,
    pub(super) event_shock_bps: i64,
    pub(super) touched_reference_cents: Option<i64>,
    pub(super) touched_fvm_cents: Option<i64>,
}
