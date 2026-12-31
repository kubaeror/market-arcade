//! Shared supply-chain and fundamental valuation contract (Task T42).
//!
//! [`FundamentalInputs`] captures the deterministic inputs used to value one
//! SKU from supply-chain economics and real ledger supply. It delegates every
//! expected-value/odds calculation to the existing single-source helpers:
//! `games/value.rs` (intrinsic expected unique value), container odds
//! (`items/containers/preview.rs`), trade-up eligibility/float/odds
//! (`items/tradeup/plan.rs`), sticker tier/slot uplift
//! (`items/stickers/valuation.rs`) and Armory pass/credit economics
//! (`progression/armory/*`). No EV or odds constants are duplicated here.
//!
//! [`compute_fundamental_anchor`] combines those inputs into a finite,
//! positive, deterministic anchor in cents, bounded to `[0.5x, 2x]` of the
//! non-recursive market reference basis. Inputs are derived on demand (never
//! persisted); only sparse per-SKU supply-chain flow counters
//! ([`FundamentalFlowState`]) are stored on [`crate::world::World`] and feed
//! the bounded dynamics pressure hook and scarcity adjustment.
//!
//! ## Anchor formula
//!
//! ```text
//! weights = {case_ev, trade_up, scarcity} from SimulationFundamentalsConfig,
//!           proportionally capped to sum <= 10 000 (market gets the remainder)
//! case_target       = max(1, container_drop_ev - key_cost)        (containers)
//! production_target = mean of available:
//!     trade_up_output_ev / required_inputs                    (trade-up skins)
//!     market_reference + single_slot_sticker_uplift           (stickers)
//!     armory_credit_cost * armory_credit_value                (armory offers)
//! scarcity_target   = intrinsic_expected_value *
//!                     (10 000 + clamp(scarcity_bps + pressure_bps)) / 10 000
//! fundamental_value = weighted_mean(market_fvm, case_target,
//!                                   production_target, scarcity_target)
//! anchor_cents      = clamp(fundamental_value, market_reference / 2,
//!                           market_reference * 2)
//! ```
//!
//! `supply_pressure_bps` comes from sparse flow counters (`burned - minted`
//! relative to live supply, bounded by `supply_pressure_weight_bps`) and is
//! zero when no supply-chain action has touched the SKU, so untouched worlds
//! keep T40's pure dynamics unchanged.
//!
//! When `simulation.fundamentals.enabled = false`, the contract is fully
//! gated off: [`FundamentalInputs`]/[`FundamentalAnchor`] are market-only
//! (`market_weight_bps = 10 000`, anchor/FVM = market FVM, all component and
//! supply fields neutral), sparse flow recording is skipped, fundamental
//! pressure is zero and agent fair-value/guard helpers return plain FVM, so
//! disabled behavior matches the pre-T42 market-only baseline and snapshots
//! stay free of sparse fundamental state.

mod flows;
mod inputs;
mod pure;

pub use self::flows::{
    FundamentalDemandShock, FundamentalFlowState, MAX_DEMAND_SHOCKS, MAX_FUNDAMENTAL_SERIES_POINTS,
    MAX_HEDGE_ACTORS, SkuFundamentalFlow,
};
pub(crate) use self::pure::compute_fundamental_anchor_with_fvm;
pub use self::pure::{
    FundamentalAnchor, FundamentalInputs, FundamentalMetrics, FundamentalSeriesPoint,
    compute_fundamental_anchor, compute_fundamental_anchor_from_inputs, fundamental_inputs,
};
