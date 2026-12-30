//! Advanced order-profile flags, fees, latency/queue and trade-hold profile.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

use super::super::invalid_config;

/// Supported trade-hold profiles for `order_profile`.
pub const TRADE_HOLD_PROFILES: [&str; 2] = ["game_30m", "realism_7d"];

/// Advanced order-profile flags, fees, latency/queue and trade-hold profile.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimulationOrderProfileConfig {
    /// Enables advanced order types (T38).
    pub advanced_orders_enabled: bool,
    /// Enables pegged orders.
    pub pegged_orders_enabled: bool,
    /// Enables stop orders.
    pub stop_orders_enabled: bool,
    /// Enables trailing stops.
    pub trailing_stop_enabled: bool,
    /// Maker fee in bps.
    pub maker_fee_bps: u64,
    /// Taker fee in bps.
    pub taker_fee_bps: u64,
    /// Maker rebate in bps (funded from taker fees when enabled).
    pub maker_rebate_bps: u64,
    /// Base order latency in ticks.
    pub latency_ticks: u32,
    /// Maximum order latency in ticks.
    pub max_latency_ticks: u32,
    /// Maximum open working orders per agent.
    pub max_working_orders_per_agent: u16,
    /// Maximum price-level queue entries tracked per side.
    pub max_queue_depth_per_level: u32,
    /// Maximum ticks an unexecuted queue entry stays pending.
    pub queue_ttl_ticks: u32,
    /// Trade-hold profile id (`game_30m` default, `realism_7d` optional).
    pub trade_hold_profile: String,
    /// Game-profile trade-hold duration in game ms (30 minutes).
    pub trade_hold_ms: u64,
    /// Optional 7-day realism hold duration in game ms.
    pub realism_trade_hold_ms: u64,
    /// Maximum pegged-order offset from reference in bps.
    pub max_pegged_offset_bps: u64,
    /// Maximum stop slippage in bps.
    pub max_stop_slippage_bps: u64,
    /// Trigger evaluation interval in ticks.
    pub trigger_check_interval_ticks: u64,
}

impl Default for SimulationOrderProfileConfig {
    fn default() -> Self {
        Self {
            advanced_orders_enabled: false,
            pegged_orders_enabled: false,
            stop_orders_enabled: false,
            trailing_stop_enabled: false,
            maker_fee_bps: 0,
            taker_fee_bps: 300,
            maker_rebate_bps: 0,
            latency_ticks: 0,
            max_latency_ticks: 2,
            max_working_orders_per_agent: 64,
            max_queue_depth_per_level: 64,
            queue_ttl_ticks: 4,
            trade_hold_profile: "game_30m".to_owned(),
            trade_hold_ms: 1_800_000,
            realism_trade_hold_ms: 604_800_000,
            max_pegged_offset_bps: 500,
            max_stop_slippage_bps: 1_000,
            trigger_check_interval_ticks: 1,
        }
    }
}

impl SimulationOrderProfileConfig {
    /// Selected trade-hold duration in game milliseconds for the active
    /// `trade_hold_profile` id. Consumers must always call this helper rather
    /// than reading either duration field directly.
    #[must_use]
    pub fn active_trade_hold_ms(&self) -> u64 {
        if self.trade_hold_profile.as_str() == "realism_7d" {
            self.realism_trade_hold_ms
        } else {
            self.trade_hold_ms
        }
    }

    /// Whether the realism (7-day) trade-hold profile is selected.
    #[must_use]
    pub fn uses_realism_trade_hold(&self) -> bool {
        self.trade_hold_profile.as_str() == "realism_7d"
    }

    /// Whether the advanced maker/taker fee/rebate schedule is active.
    /// Defaults (`advanced_orders_enabled=false`, maker fee/rebate 0, taker
    /// fee 300) keep the legacy seller-fee schedule untouched; any explicit
    /// fee/rebate override or enabling the advanced profile activates it.
    #[must_use]
    pub fn advanced_fees_active(&self) -> bool {
        self.advanced_orders_enabled
            || self.maker_fee_bps != 0
            || self.maker_rebate_bps != 0
            || self.taker_fee_bps != 300
    }

    pub(super) fn validate(&self) -> Result<(), DomainError> {
        if self.maker_fee_bps > 10_000 || self.maker_rebate_bps > 10_000 {
            return Err(invalid_config(
                "simulation.order_profile maker fee/rebate must be <= 10000",
            ));
        }
        if self.taker_fee_bps > 10_000 {
            return Err(invalid_config(
                "simulation.order_profile.taker_fee_bps must be <= 10000",
            ));
        }
        if self.maker_rebate_bps > self.taker_fee_bps {
            return Err(invalid_config(
                "simulation.order_profile.maker_rebate_bps must be <= taker_fee_bps",
            ));
        }
        if self.latency_ticks > self.max_latency_ticks || self.max_latency_ticks > 1_000 {
            return Err(invalid_config(
                "simulation.order_profile latency must satisfy latency_ticks <= max_latency_ticks <= 1000",
            ));
        }
        if self.max_working_orders_per_agent == 0
            || self.max_queue_depth_per_level == 0
            || self.queue_ttl_ticks == 0
        {
            return Err(invalid_config(
                "simulation.order_profile queue/order caps must be positive",
            ));
        }
        if !TRADE_HOLD_PROFILES.contains(&self.trade_hold_profile.as_str()) {
            return Err(invalid_config(
                "simulation.order_profile.trade_hold_profile must be `game_30m` or `realism_7d`",
            ));
        }
        if self.trade_hold_ms == 0 || self.realism_trade_hold_ms == 0 {
            return Err(invalid_config(
                "simulation.order_profile trade-hold durations must be positive",
            ));
        }
        if self.realism_trade_hold_ms <= self.trade_hold_ms {
            return Err(invalid_config(
                "simulation.order_profile.realism_trade_hold_ms must exceed trade_hold_ms",
            ));
        }
        if self.max_pegged_offset_bps > 10_000 {
            return Err(invalid_config(
                "simulation.order_profile.max_pegged_offset_bps must be <= 10000",
            ));
        }
        if self.max_stop_slippage_bps > 10_000 {
            return Err(invalid_config(
                "simulation.order_profile.max_stop_slippage_bps must be <= 10000",
            ));
        }
        if self.trigger_check_interval_ticks == 0 {
            return Err(invalid_config(
                "simulation.order_profile.trigger_check_interval_ticks must be positive",
            ));
        }
        Ok(())
    }
}
