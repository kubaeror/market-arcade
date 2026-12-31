//! Deterministic all-SKU speed-aware price dynamics (T40).
//!
//! [`derived_market_state`] is a pure O(1) function of the world seed, SKU,
//! catalog seed/anchor, liquidity tier, supply tier, game time / integrated
//! speed-time and bounds given by [`SimulationVolatilityConfig`]. It never
//! mutates state and never scans the catalog or order book, so untouched SKUs
//! derive current mid/reference, FVM fallback, volatility and spread hint on
//! demand without materializing `market.skus` entries.
//!
//! ## Formula summary
//!
//! 1. **Phase**: `phase_ms = max(integrated_speed_time_ms, elapsed_game_ms)`.
//!    `World::on_market_tick` integrates each crossed tick by
//!    `tick_ms × speed_multiplier_bps / 10 000` using [`SpeedSemantics`], so a
//!    `set_speed` call is continuous (phase does not jump) and batched/chunked
//!    catch-up at the same game time yields the same phase.
//! 2. **Noise**: three deterministic linearly interpolated hash lattices
//!    (slow 12 h drift, fast 1 h ticks, micro per-tick jitter), calibrated from
//!    the configured target 24 h range for the SKU's liquidity tier, plus a
//!    causal slow-wave momentum term (`momentum_weight_bps`).
//! 3. **Clustering**: a 24 h hash lattice scales fast/micro noise and reported
//!    volatility by `1 + volatility_clustering_weight_bps × u` (u in [0,1]).
//! 4. **Mean reversion / caps**: deviations are pulled toward the catalog
//!    anchor by `daily_mean_reversion_bps`, bounded by `daily_drift_max_bps`,
//!    and hard-clamped to `[collar_min_bps, collar_max_bps] × anchor`.
//! 5. **Hooks**: bounded `pressure_bps` (supply-tier / ledger / T42 sparse
//!    supply-chain fundamentals) and `event_shock_bps` (T53 news; clamped to
//!    `event_shock_max_bps`). Supply tier contributes a small deterministic
//!    scarcity/abundance bias; fundamental pressure is zero until a tracked
//!    supply-chain action touches the SKU.
//! 6. **Speed**: reported volatility scales by the bounded monotonic
//!    [`SpeedSemantics::volatility_multiplier_bps`] (3.25x at x1000 default),
//!    spread hint scales by half that amplification, and the phase velocity
//!    scales by the same multiplier; the current level never jumps on speed
//!    changes.
//!
//! ## Precedence contract for touched SKUs
//!
//! A touched SKU (present in `market.skus` because it traded, was shocked, or
//! had hooks set) remains authoritative for `reference_price_cents` and
//! `fvm_cents`; reference is clamped to the derived collars while FVM keeps
//! its separate valuation min/tick-move/premium bounds. The pure waveform
//! still supplies anchor, volatility and spread hints. On every market tick a
//! touched SKU's `reference_anchor_cents` tracks the derived baseline
//! reference and `reference_price_cents` reverts toward it by
//! `tick_mean_reversion_bps`, bounded by `max_tick_move_bps`.

mod pure;
mod touched;
mod world;

pub(crate) use self::pure::{
    DerivedBaselineContext, DerivedNoiseCache, derived_market_state_with_origin_cache,
};
pub use self::pure::{DerivedMarketInputs, DerivedMarketState, derived_market_state};
#[allow(unused_imports)]
pub(crate) use self::pure::{NoiseOrigin, NoiseOriginKey, raw_noise_origin};
pub(crate) use self::touched::update_touched_dynamics;

#[cfg(test)]
#[path = "tests.rs"]
mod origin_cache_tests;
