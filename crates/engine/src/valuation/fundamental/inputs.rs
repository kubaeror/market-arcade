use crate::world::World;

use super::flows::{MAX_FUNDAMENTAL_SERIES_POINTS, SkuFundamentalFlow};
use super::pure::{
    FundamentalAnchor, FundamentalInputs, FundamentalMetrics, FundamentalSeriesPoint,
    anchor_from_final_inputs, assert_weight_partition, clamp_cfg_weight,
    compute_fundamental_anchor, fnv1a_local, fundamental_inputs, market_basis_price_cents,
    production_target_from_inputs, wear_scarcity_bps,
};

fn market_only_inputs(world: &World, sku: &str) -> FundamentalInputs {
    let market_reference = market_basis_price_cents(world, sku);
    let market_fvm = world.sku_fvm_cents(sku).max(1);
    FundamentalInputs {
        sku: sku.to_string(),
        market_reference_cents: market_reference,
        market_fvm_cents: market_fvm,
        market_weight_bps: 10_000,
        fundamental_value_cents: market_fvm,
        ..FundamentalInputs::default()
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_fundamental_inputs_at(
    world: &World,
    sku: &str,
    demand_at_ms: i64,
) -> FundamentalInputs {
    build_fundamental_inputs_at_with_fvm(world, sku, demand_at_ms, None)
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_fundamental_inputs_at_with_fvm(
    world: &World,
    sku: &str,
    demand_at_ms: i64,
    precomputed_fvm: Option<i64>,
) -> FundamentalInputs {
    let cfg = &world.rules.simulation.fundamentals;
    if !cfg.enabled {
        return market_only_inputs(world, sku);
    }
    let meta = world.catalog.sku(sku);
    let base = meta.and_then(|meta| world.catalog.base(&meta.base_id));
    let market_reference = market_basis_price_cents(world, sku);
    let market_fvm = precomputed_fvm
        .unwrap_or_else(|| world.sku_fvm_cents(sku))
        .max(1);

    // Container/key economics.
    let container = world
        .catalog
        .container_by_sku(sku)
        .or_else(|| world.catalog.container_by_id(sku));
    let mut container_cost = 0i64;
    let mut key_cost = 0i64;
    let mut container_drop_ev = None;
    let mut container_rtp_bps = 0i64;
    if let Some(container) = container.as_ref() {
        key_cost = container
            .key_sku
            .as_deref()
            .map_or(0, |key| market_basis_price_cents(world, key));
        container_cost = market_reference.saturating_add(key_cost).max(1);
        let drop_ev =
            crate::items::containers::container_ev_per_open_with_price(world, container, |other| {
                market_basis_price_cents(world, other)
            });
        container_drop_ev = Some(drop_ev);
        container_rtp_bps = crate::valuation::mul_div_sat(drop_ev, 10_000, container_cost);
    }

    // Trade-up input/output parity using shared plan helpers.
    let mut trade_up_required = None;
    let mut trade_up_output_ev = None;
    let mut trade_up_parity_bps = 0i64;
    if let (Some(meta), Some(base)) = (meta, base)
        && !meta.stackable
        && base.item_type == "skin"
        && !matches!(meta.category.as_str(), "knives" | "gloves" | "agents")
        && !base.rarity.contains("contraband")
    {
        let stat_trak = meta.edition.as_deref() == Some("stattrak");
        if let Some((output_ev, required_inputs)) =
            crate::items::tradeup::expected_trade_up_output_value_with_price(
                world,
                &meta.rarity,
                meta.collection.as_deref(),
                stat_trak,
                &|other| market_basis_price_cents(world, other),
            )
        {
            trade_up_required = Some(required_inputs);
            trade_up_output_ev = Some(output_ev);
            let per_input = crate::valuation::mul_div_sat(
                output_ev,
                1,
                i64::try_from(required_inputs.max(1))
                    .unwrap_or(i64::MAX)
                    .max(1),
            )
            .max(1);
            trade_up_parity_bps =
                crate::valuation::mul_div_sat(per_input, 10_000, market_reference.max(1));
        }
    }
    // Sticker craft/apply valuation uplift.
    let is_sticker = meta.is_some_and(|meta| {
        meta.category == "stickers" || base.is_some_and(|base| base.item_type == "sticker")
    });
    let (sticker_uplift_cents, sticker_tier_rate_bps) = if is_sticker {
        (
            crate::items::stickers::sticker_single_slot_uplift_cents(world, sku, market_reference),
            crate::items::stickers::sticker_tier_rate_bps(world, sku),
        )
    } else {
        (0, 0)
    };

    // Intrinsic expected value (games/value single source of truth).
    let intrinsic_expected_value = if meta.is_some_and(|meta| meta.stackable) {
        market_reference
    } else {
        let cached = world
            .games_catalog
            .cached_expected_premiums_bps_exact(&world.rules.crafting, sku)
            .ok()
            .and_then(|(float_num, float_den, pattern_num, pattern_den)| {
                crate::games::value::expected_intrinsic_value_cents_from_premiums(
                    &world.rules.crafting,
                    market_reference,
                    (float_num, float_den),
                    (pattern_num, pattern_den),
                )
                .ok()
            });
        cached.filter(|value| *value > 0).unwrap_or_else(|| {
            crate::games::expected_intrinsic_sku_value_cents(
                &world.catalog,
                &world.rules.crafting,
                sku,
                market_reference,
            )
            .ok()
            .filter(|value| *value > 0)
            .unwrap_or(market_reference)
        })
    }
    .max(1);

    // Armory pass/redemption economics (shared credit cost + credit value).
    let armory_pass_cost_cents = world.rules.armory.pass_price_cents.max(1);
    let armory_credit_value_cents = crate::progression::armory::armory_credit_value_cents(world);
    let armory_offer_cost_credits =
        crate::progression::armory::armory_credit_cost_for_sku(world, sku);
    let armory_redemption_cost_cents = armory_offer_cost_credits.map(|credits| {
        i64::try_from(credits)
            .unwrap_or(i64::MAX)
            .saturating_mul(armory_credit_value_cents)
    });

    // Real ledger supply/floats and sparse flows.
    let supply = world.supply_ledger.sku_supply(sku);
    let live_units = supply.map_or(0, crate::inventory::SkuSupply::live_units);
    let float_units = live_units.saturating_sub(supply.map_or(0, |supply| supply.house_units));
    let flow = world.fundamentals.skus.get(sku);
    let supply_pressure_bps = world.fundamental_pressure_bps(sku);
    let demand_cycle_bps = world.demand_cycle_bps_at(sku, demand_at_ms);
    let demand_shock_bps = world.demand_shock_bps_at(sku, demand_at_ms);
    let demand_adjustment_bps = demand_cycle_bps
        .saturating_add(demand_shock_bps)
        .clamp(-10_000, 10_000);
    let scarcity_cap = clamp_cfg_weight(cfg.scarcity_weight_bps);
    let rarity_tier = meta
        .and_then(|meta| world.catalog.rarity_tier(&meta.rarity))
        .unwrap_or(0)
        .max(0);
    let rarity_bps = rarity_tier.saturating_mul(100).min(1_000);
    let wear = meta.and_then(|meta| meta.wear.clone());
    let wear_bps = wear_scarcity_bps(wear.as_deref());
    let lazy_house_issued_units = supply.map_or(0, |supply| supply.lazy_house_issued_units);
    let house_units = supply.map_or(0, |supply| supply.house_units);
    let unique_units = supply.map_or(0, |supply| supply.unique_units);
    // Lazy baseline issuance is unmaterialized future house capacity (potential
    // supply), so a deficit of live units vs the plan lowers scarcity rather
    // than acting as artificial scarcity. Live supply above plan is positive.
    let baseline_bps = if lazy_house_issued_units > 0 {
        let baseline = i64::try_from(lazy_house_issued_units)
            .unwrap_or(i64::MAX)
            .max(1);
        let live = i64::try_from(live_units).unwrap_or(i64::MAX);
        crate::valuation::mul_div_sat(live.saturating_sub(baseline), 10_000, baseline)
            .clamp(-scarcity_cap, scarcity_cap)
    } else {
        0
    };
    let house_share_bps = if live_units > 0 {
        let house = i64::try_from(house_units).unwrap_or(i64::MAX);
        let live = i64::try_from(live_units).unwrap_or(i64::MAX).max(1);
        crate::valuation::mul_div_sat(house, 10_000, live)
    } else {
        0
    };
    // House-held inventory is non-circulating; convert its share into a
    // bounded structural scarcity premium (10% of the house share, capped at
    // 1 000 bps and by the configured scarcity weight).
    let house_scarcity_bps = (house_share_bps / 10).clamp(0, scarcity_cap.min(1_000));
    let supply_scarcity_bps = rarity_bps
        .saturating_add(wear_bps)
        .saturating_add(baseline_bps)
        .saturating_add(house_scarcity_bps)
        .clamp(-scarcity_cap, scarcity_cap);

    let mut inputs = FundamentalInputs {
        sku: sku.to_string(),
        market_reference_cents: market_reference,
        market_fvm_cents: market_fvm,
        container_cost_cents: container_cost,
        key_cost_cents: key_cost,
        container_drop_ev_cents: container_drop_ev,
        container_rtp_bps,
        trade_up_required_inputs: trade_up_required,
        trade_up_output_ev_cents: trade_up_output_ev,
        trade_up_parity_bps,
        sticker_uplift_cents,
        sticker_tier_rate_bps,
        intrinsic_expected_value_cents: intrinsic_expected_value,
        armory_pass_cost_cents,
        armory_credit_value_cents,
        armory_redemption_cost_cents,
        armory_offer_cost_credits,
        supply_live_units: live_units,
        supply_float_units: float_units,
        supply_unique_units: unique_units,
        supply_lazy_baseline_units: lazy_house_issued_units,
        flow_minted_units: flow.map_or(0, |flow| flow.minted_units),
        flow_burned_units: flow.map_or(0, |flow| flow.burned_units),
        rarity_tier,
        wear,
        case_weight_bps: 0,
        trade_up_weight_bps: 0,
        scarcity_weight_bps: 0,
        market_weight_bps: 10_000,
        supply_scarcity_bps,
        supply_pressure_bps,
        demand_cycle_bps,
        demand_shock_bps,
        demand_adjustment_bps,
        fundamental_value_cents: 0,
    };
    let production_target = production_target_from_inputs(&inputs);
    inputs.case_weight_bps = if inputs.container_drop_ev_cents.is_some() {
        clamp_cfg_weight(cfg.case_ev_weight_bps)
    } else {
        0
    };
    inputs.trade_up_weight_bps = if production_target.is_some() {
        clamp_cfg_weight(cfg.trade_up_weight_bps)
    } else {
        0
    };
    inputs.scarcity_weight_bps = if scarcity_cap > 0 {
        clamp_cfg_weight(cfg.scarcity_weight_bps)
    } else {
        0
    };
    // Single weight-finalization path (proportional normalization + market
    // remainder); anchor computation is shared by inputs/anchor reads.
    assert_weight_partition(&mut inputs);
    inputs
}

impl World {
    /// Fundamental anchor read model for `sku` (see [`compute_fundamental_anchor`]).
    #[must_use]
    pub fn fundamental_anchor(&self, sku: &str) -> FundamentalAnchor {
        compute_fundamental_anchor(self, sku)
    }

    /// Fundamental inputs read model for `sku`.
    #[must_use]
    pub fn fundamental_inputs(&self, sku: &str) -> FundamentalInputs {
        fundamental_inputs(self, sku)
    }

    /// Sparse supply-chain flow counters for `sku`, when recorded.
    #[must_use]
    pub fn fundamental_flow(&self, sku: &str) -> Option<&SkuFundamentalFlow> {
        self.fundamentals.skus.get(sku)
    }

    /// Bounded fundamental pressure in bps from sparse supply-chain flow
    /// counters (`burned - minted` relative to live supply). Zero when the
    /// fundamentals contract is disabled or no action has touched the SKU.
    #[must_use]
    pub fn fundamental_pressure_bps(&self, sku: &str) -> i64 {
        let cfg = &self.rules.simulation.fundamentals;
        if !cfg.enabled {
            return 0;
        }
        let Some(flow) = self.fundamentals.skus.get(sku) else {
            return 0;
        };
        let cap = clamp_cfg_weight(cfg.supply_pressure_weight_bps);
        if cap <= 0 {
            return 0;
        }
        let live = self
            .supply_ledger
            .sku_supply(sku)
            .map_or(0u64, crate::inventory::SkuSupply::live_units);
        let net = i128::from(flow.burned_units) - i128::from(flow.minted_units);
        if net == 0 {
            return 0;
        }
        let denom = i128::from(live).saturating_add(net.abs()).max(1);
        let ratio_bps = net.saturating_mul(10_000) / denom;
        let clamped = ratio_bps.clamp(-i128::from(cap), i128::from(cap));
        i64::try_from(clamped).unwrap_or(0)
    }

    /// Deterministic T44 demand cycle in bps at `at_ms` (zero unless
    /// `simulation.fundamentals.enabled && demand_cycles_enabled`).
    #[must_use]
    pub fn demand_cycle_bps_at(&self, sku: &str, at_ms: i64) -> i64 {
        let cfg = &self.rules.simulation.fundamentals;
        if !cfg.enabled || !cfg.demand_cycles_enabled || sku.trim().is_empty() {
            return 0;
        }
        let amplitude = clamp_cfg_weight(cfg.demand_amplitude_bps);
        if amplitude == 0 {
            return 0;
        }
        let cycle_ticks = cfg.demand_cycle_ticks.max(1);
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(at_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        let offset = fnv1a_local(self.seed, sku.as_bytes()) % cycle_ticks;
        let position = tick.wrapping_add(offset) % cycle_ticks;
        let wave = demand_triangle_wave_bps(position, cycle_ticks);
        crate::valuation::mul_div_sat(wave, amplitude, 10_000)
    }

    /// Deterministic T44 demand cycle in bps at the current world time.
    #[must_use]
    pub fn demand_cycle_bps(&self, sku: &str) -> i64 {
        self.demand_cycle_bps_at(sku, self.world_time_ms)
    }

    /// Active T44 demand shock in bps for `sku` at `at_ms` (zero unless
    /// `simulation.fundamentals.enabled && demand_cycles_enabled`).
    #[must_use]
    pub fn demand_shock_bps_at(&self, sku: &str, at_ms: i64) -> i64 {
        let cfg = &self.rules.simulation.fundamentals;
        if !cfg.enabled || !cfg.demand_cycles_enabled {
            return 0;
        }
        let Some(shock) = self.fundamentals.demand_shocks.get(sku) else {
            return 0;
        };
        if at_ms < shock.started_at_ms || at_ms >= shock.expires_at_ms {
            return 0;
        }
        let cap = clamp_cfg_weight(cfg.demand_sensitivity_bps);
        shock.delta_bps.clamp(-cap, cap)
    }

    /// Active T44 demand shock in bps at the current world time.
    #[must_use]
    pub fn demand_shock_bps(&self, sku: &str) -> i64 {
        self.demand_shock_bps_at(sku, self.world_time_ms)
    }

    /// Combined T44 demand cycle + shock adjustment in bps at `at_ms`.
    #[must_use]
    pub fn demand_adjustment_bps_at(&self, sku: &str, at_ms: i64) -> i64 {
        self.demand_cycle_bps_at(sku, at_ms)
            .saturating_add(self.demand_shock_bps_at(sku, at_ms))
            .clamp(-10_000, 10_000)
    }

    /// Combined T44 demand adjustment in bps at the current world time.
    #[must_use]
    pub fn demand_adjustment_bps(&self, sku: &str) -> i64 {
        self.demand_adjustment_bps_at(sku, self.world_time_ms)
    }

    /// Current aggregate fundamental counters for T50/T58 observability.
    #[must_use]
    pub fn fundamental_metrics(&self) -> FundamentalMetrics {
        let mut metrics = FundamentalMetrics {
            tracked_flow_skus: self.fundamentals.skus.len(),
            demand_shocks_recorded: self.fundamentals.demand_shocks_recorded,
            supply_shocks_recorded: self.fundamentals.supply_shocks_recorded,
            demand_cycles_enabled: self.rules.simulation.fundamentals.enabled
                && self.rules.simulation.fundamentals.demand_cycles_enabled,
            ..FundamentalMetrics::default()
        };
        for flow in self.fundamentals.skus.values() {
            metrics.total_flow_minted_units = metrics
                .total_flow_minted_units
                .saturating_add(flow.minted_units);
            metrics.total_flow_burned_units = metrics
                .total_flow_burned_units
                .saturating_add(flow.burned_units);
            metrics.total_demand_events = metrics
                .total_demand_events
                .saturating_add(flow.demand_events);
        }
        metrics.active_demand_shocks = self
            .fundamentals
            .demand_shocks
            .values()
            .filter(|shock| {
                shock.started_at_ms <= self.world_time_ms
                    && self.world_time_ms < shock.expires_at_ms
            })
            .count();
        metrics
    }

    /// Bounded deterministic fundamental series for `sku` ending at the
    /// current world time (at most [`MAX_FUNDAMENTAL_SERIES_POINTS`] points).
    #[must_use]
    pub fn fundamental_series(&self, sku: &str, count: usize) -> Vec<FundamentalSeriesPoint> {
        let count = count.clamp(1, MAX_FUNDAMENTAL_SERIES_POINTS);
        let tick_ms = self.rules.tick_ms.max(1);
        let cycle_ticks = i64::try_from(self.rules.simulation.fundamentals.demand_cycle_ticks)
            .unwrap_or(1)
            .max(1);
        let step_ms = tick_ms
            .saturating_mul(cycle_ticks)
            .checked_div(12)
            .unwrap_or(tick_ms)
            .max(tick_ms);
        let tail = i64::try_from(count.saturating_sub(1))
            .unwrap_or(i64::MAX)
            .saturating_mul(step_ms);
        let start_ms = self.world_time_ms.saturating_sub(tail);
        let mut points = Vec::with_capacity(count);
        for index in 0..count {
            let at_ms = start_ms.saturating_add(
                i64::try_from(index)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(step_ms),
            );
            let anchor = anchor_from_final_inputs(build_fundamental_inputs_at(self, sku, at_ms));
            points.push(FundamentalSeriesPoint {
                at_ms,
                anchor_cents: anchor.anchor_cents,
                demand_cycle_bps: anchor.demand_cycle_bps,
                demand_shock_bps: anchor.demand_shock_bps,
                demand_adjustment_bps: anchor.demand_adjustment_bps,
            });
        }
        points
    }
}

/// Deterministic integer triangle wave in `[-10 000, 10 000]`: starts at 0,
/// peaks at +10 000 at 1/4 cycle, crosses 0 at 1/2, troughs at 3/4 and returns
/// to 0 at the cycle end.
fn demand_triangle_wave_bps(position: u64, cycle: u64) -> i64 {
    let period = cycle.max(4);
    let pos = position % period;
    let quarter = period / 4;
    let half = period / 2;
    let three_quarter = (period * 3) / 4;
    let segment_span = quarter.max(1);
    let value = if pos < quarter {
        i64::try_from(pos.saturating_mul(10_000) / segment_span).unwrap_or(0)
    } else if pos < half {
        let frac = pos - quarter;
        let offset = i64::try_from(frac.saturating_mul(10_000) / segment_span).unwrap_or(10_000);
        10_000_i64.saturating_sub(offset)
    } else if pos < three_quarter {
        let frac = pos - half;
        -i64::try_from(frac.saturating_mul(10_000) / segment_span).unwrap_or(10_000)
    } else {
        let frac = pos - three_quarter;
        let span = period.saturating_sub(three_quarter).max(1);
        let offset = i64::try_from(frac.saturating_mul(10_000) / span).unwrap_or(10_000);
        -10_000_i64.saturating_add(offset)
    };
    value.clamp(-10_000, 10_000)
}
