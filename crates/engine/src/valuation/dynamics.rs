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

use domain::content::config::SimulationVolatilityConfig;
use domain::rng::splitmix64;

use crate::error::WorldError;
use crate::market::state::SkuMarketState;
use crate::sim::SpeedSemantics;
use crate::valuation::{mul_div_sat, scale_bps};
use crate::vault::supply::SupplyTier;
use crate::world::World;

/// Slow drift lattice bucket (6 game hours).
const SLOW_BUCKET_MS: i64 = 21_600_000;
/// Fast tick-noise lattice bucket (1 game hour).
const FAST_BUCKET_MS: i64 = 3_600_000;
/// Volatility-clustering lattice bucket (1 game day).
const CLUSTER_BUCKET_MS: i64 = 86_400_000;
/// Salt separators for deterministic lattice hashes.
const SALT_SLOW: u64 = 0x51A0_0001_0000_0001;
const SALT_FAST: u64 = 0x51A0_0002_0000_0002;
const SALT_MICRO: u64 = 0x51A0_0003_0000_0003;
const SALT_CLUSTER: u64 = 0x51A0_0004_0000_0004;

/// Derived (or touched-overridden) per-SKU market state. All prices are
/// integer cents, all offsets/volatilities integer bps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DerivedMarketState {
    /// Catalog / `PriceBook` anchor price in cents.
    pub anchor_cents: i64,
    /// Simulated reference/mid price in cents (touched state precedence or
    /// pure derived baseline).
    pub reference_cents: i64,
    /// Fair Value Mark anchor in cents (touched `fvm_cents` or derived
    /// baseline; quote blending happens separately in the FVM read path).
    pub fvm_cents: i64,
    /// Reference offset from anchor in bps.
    pub mid_offset_bps: i64,
    /// Current derived volatility estimate in bps (24 h range scale, speed and
    /// clustering amplified).
    pub volatility_bps: i64,
    /// Advisory quote spread hint in bps (base tier spread + volatility and
    /// speed premium; T35 quotes can consume directly).
    pub spread_hint_bps: i64,
    /// Active speed volatility multiplier in bps (10 000 = 1.0x).
    pub speed_multiplier_bps: i64,
    /// Slow drift component in bps.
    pub slow_drift_bps: i64,
    /// Fast tick-noise component (clustered) in bps.
    pub fast_tick_bps: i64,
    /// Causal momentum component in bps.
    pub momentum_bps: i64,
    /// Volatility clustering multiplier in bps (10 000 = 1.0x).
    pub cluster_multiplier_bps: i64,
    /// Lower hard collar in cents.
    pub collar_min_cents: i64,
    /// Upper hard collar in cents.
    pub collar_max_cents: i64,
}

/// Explicit pure inputs for [`derived_market_state`].
pub struct DerivedMarketInputs<'a> {
    /// World seed.
    pub world_seed: u64,
    /// SKU id.
    pub sku: &'a str,
    /// Catalog/PriceBook seed anchor in cents.
    pub seed_price_cents: i64,
    /// Liquidity tier (`high`, `medium`, `low`).
    pub liquidity_tier: &'a str,
    /// Optional `PriceBook` supply tier (small scarcity/abundance bias hook).
    pub supply_tier: Option<SupplyTier>,
    /// Current tick index (diagnostic input for callers; phase drives noise).
    pub tick: u64,
    /// Tick length in game milliseconds.
    pub tick_ms: i64,
    /// Current game time in milliseconds.
    pub world_time_ms: i64,
    /// World creation timestamp in game milliseconds (epoch for ramp).
    pub created_at_ms: i64,
    /// Integrated speed-time in milliseconds.
    pub speed_phase_ms: i64,
    /// Active session/world speed (x1, x5, ... x1000).
    pub active_speed: u64,
    /// T28a volatility configuration.
    pub config: &'a SimulationVolatilityConfig,
    /// Minimum positive price in cents.
    pub min_price_cents: i64,
    /// Touched state override when materialized; `None` derives purely.
    pub touched: Option<&'a SkuMarketState>,
    /// External pressure/fundamentals bias hook in bps (T42 supplies sparse
    /// supply-chain flow pressure via `World::fundamental_pressure_bps`).
    pub pressure_bps: i64,
    /// External event/news shock hook in bps (T53 extends).
    pub event_shock_bps: i64,
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn lattice_value(world_seed: u64, sku_hash: u64, phase_ms: i64, bucket_ms: i64, salt: u64) -> i64 {
    let bucket = bucket_ms.max(1);
    let index = phase_ms.div_euclid(bucket);
    let rem = phase_ms.rem_euclid(bucket);
    let mixed = |bucket_index: i64| {
        let bucket_u64 = u64::from_le_bytes(bucket_index.to_le_bytes());
        splitmix64(
            world_seed
                ^ sku_hash
                ^ splitmix64(bucket_u64.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt),
        )
    };
    let hash_bps = |value: u64| -> i64 {
        let span = value % 20_001;
        i64::try_from(span).unwrap_or(10_000) - 10_000
    };
    let start = hash_bps(mixed(index));
    if rem == 0 {
        return start;
    }
    let end = hash_bps(mixed(index.saturating_add(1)));
    let frac = mul_div_sat(rem, 10_000, bucket).clamp(0, 10_000);
    start.saturating_add(mul_div_sat(end.saturating_sub(start), frac, 10_000))
}

fn range_pair(values: &[u64], fallback: [i64; 2]) -> (i64, i64) {
    let min = values
        .first()
        .and_then(|value| i64::try_from(*value).ok())
        .unwrap_or(fallback[0])
        .max(1);
    let max = values
        .get(1)
        .and_then(|value| i64::try_from(*value).ok())
        .unwrap_or(fallback[1])
        .max(min);
    (min, max)
}

fn target_mid_bps(config: &SimulationVolatilityConfig, liquidity_tier: &str) -> i64 {
    let low = range_pair(&config.target_daily_range_low_liquidity_bps, [500, 1_500]);
    let high = range_pair(&config.target_daily_range_high_liquidity_bps, [200, 600]);
    let mid_low = (low.0.saturating_add(low.1)) / 2;
    let mid_high = (high.0.saturating_add(high.1)) / 2;
    match liquidity_tier {
        "high" => mid_high,
        "low" => mid_low,
        _ => (mid_low.saturating_add(mid_high)) / 2,
    }
}

struct NoiseWaveParams {
    world_seed: u64,
    sku_hash: u64,
    tick_ms: i64,
    slow_amp: i64,
    fast_amp: i64,
    micro_amp: i64,
    momentum_weight: i64,
    clustering_weight: i64,
}

/// Complete immutable input key for the phase-zero noise baseline of
/// [`raw_noise_at_phase`]. Every field of [`NoiseWaveParams`] is included, so
/// cached values are pure functions of the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct NoiseOriginKey {
    world_seed: u64,
    sku_hash: u64,
    tick_ms: i64,
    slow_amp: i64,
    fast_amp: i64,
    micro_amp: i64,
    momentum_weight: i64,
    clustering_weight: i64,
}

/// Phase-zero `(slow, momentum, fast_tick, cluster_multiplier, total)` tuple.
pub(crate) type NoiseOrigin = (i64, i64, i64, i64, i64);

/// Snapshot-excluded pure noise cache: phase noise is cleared whenever the
/// dynamics epoch changes, while phase-zero origins persist across ticks.
#[derive(Default)]
pub(crate) struct DerivedNoiseCache {
    phase_epoch: Option<(i64, u64)>,
    phase: std::collections::HashMap<NoiseOriginKey, NoiseOrigin>,
    origins: std::collections::HashMap<NoiseOriginKey, NoiseOrigin>,
}

impl DerivedNoiseCache {
    fn prepare_phase(&mut self, phase_ms: i64, active_speed: u64) {
        let epoch = (phase_ms, active_speed);
        if self.phase_epoch != Some(epoch) {
            self.phase.clear();
            self.phase_epoch = Some(epoch);
        }
    }

    fn phase_noise(&mut self, params: &NoiseWaveParams, phase_ms: i64) -> NoiseOrigin {
        let key = params.origin_key();
        if let Some(value) = self.phase.get(&key) {
            return *value;
        }
        let value = raw_noise_at_phase(params, phase_ms);
        if self.phase.len() >= 16_384 {
            self.phase.clear();
        }
        self.phase.insert(key, value);
        value
    }

    fn origin(&mut self, params: &NoiseWaveParams) -> NoiseOrigin {
        let key = params.origin_key();
        if let Some(value) = self.origins.get(&key) {
            return *value;
        }
        let value = raw_noise_origin(key);
        if self.origins.len() >= 16_384 {
            self.origins.clear();
        }
        self.origins.insert(key, value);
        value
    }
}

impl NoiseWaveParams {
    fn origin_key(&self) -> NoiseOriginKey {
        NoiseOriginKey {
            world_seed: self.world_seed,
            sku_hash: self.sku_hash,
            tick_ms: self.tick_ms,
            slow_amp: self.slow_amp,
            fast_amp: self.fast_amp,
            micro_amp: self.micro_amp,
            momentum_weight: self.momentum_weight,
            clustering_weight: self.clustering_weight,
        }
    }
}

/// Computes the raw phase-zero noise baseline for a key. Used to fill the
/// snapshot-excluded transient cache without duplicating formula internals.
pub(crate) fn raw_noise_origin(key: NoiseOriginKey) -> NoiseOrigin {
    let params = NoiseWaveParams {
        world_seed: key.world_seed,
        sku_hash: key.sku_hash,
        tick_ms: key.tick_ms,
        slow_amp: key.slow_amp,
        fast_amp: key.fast_amp,
        micro_amp: key.micro_amp,
        momentum_weight: key.momentum_weight,
        clustering_weight: key.clustering_weight,
    };
    raw_noise_at_phase(&params, 0)
}

/// Evaluates the raw (unshifted, un-mean-reverted) multi-scale noise in bps at
/// `phase_ms`. Returns `(slow, momentum, fast_tick, cluster_multiplier, total)`.
fn raw_noise_at_phase(params: &NoiseWaveParams, phase_ms: i64) -> (i64, i64, i64, i64, i64) {
    let cluster_noise = lattice_value(
        params.world_seed,
        params.sku_hash,
        phase_ms,
        CLUSTER_BUCKET_MS,
        SALT_CLUSTER,
    );
    let cluster_unit = (cluster_noise.saturating_add(10_000)).clamp(0, 20_000) / 2;
    let cluster_multiplier_bps =
        10_000 + mul_div_sat(cluster_unit, params.clustering_weight, 10_000);
    let slow_wave = lattice_value(
        params.world_seed,
        params.sku_hash,
        phase_ms,
        SLOW_BUCKET_MS,
        SALT_SLOW,
    );
    let fast_wave = lattice_value(
        params.world_seed,
        params.sku_hash,
        phase_ms,
        FAST_BUCKET_MS,
        SALT_FAST,
    );
    let micro_wave = lattice_value(
        params.world_seed,
        params.sku_hash,
        phase_ms,
        params.tick_ms,
        SALT_MICRO,
    );
    let slow_bps = mul_div_sat(params.slow_amp, slow_wave, 10_000);
    let slow_prev_wave = lattice_value(
        params.world_seed,
        params.sku_hash,
        phase_ms.saturating_sub(SLOW_BUCKET_MS / 4),
        SLOW_BUCKET_MS,
        SALT_SLOW,
    );
    let slow_prev_bps = mul_div_sat(params.slow_amp, slow_prev_wave, 10_000);
    let momentum_bps = mul_div_sat(
        slow_bps.saturating_sub(slow_prev_bps),
        params.momentum_weight,
        10_000,
    );
    let fast_bps = scale_bps(
        mul_div_sat(params.fast_amp, fast_wave, 10_000),
        cluster_multiplier_bps,
    );
    let micro_bps = scale_bps(
        mul_div_sat(params.micro_amp, micro_wave, 10_000),
        cluster_multiplier_bps,
    );
    let fast_tick_bps = fast_bps.saturating_add(micro_bps);
    let total = slow_bps
        .saturating_add(momentum_bps)
        .saturating_add(fast_tick_bps);
    (
        slow_bps,
        momentum_bps,
        fast_tick_bps,
        cluster_multiplier_bps,
        total,
    )
}

#[derive(Clone, Copy)]
struct DerivedTierConstants {
    base_total_amp: i64,
    wave_bound_micro: i128,
}

/// Reusable pure inputs for evaluating many untouched SKUs without touching the
/// process-local derived-state caches (used by bulk analyst consensus passes,
/// where per-SKU locking and bounded cache thrash dominate).
pub(crate) struct DerivedBaselineContext {
    world_seed: u64,
    tick_ms: i64,
    phase_ms: i64,
    min_price_cents: i64,
    mean_reversion: i64,
    drift_max: i64,
    clustering_weight: i64,
    momentum_weight: i64,
    shock_max: i64,
    collar_min_bps: i64,
    collar_max_bps: i64,
    ramp: i64,
    step_ms: i128,
    micro_scale: i128,
    fast_bucket: i128,
    desired_cap_micro: i128,
    high_tier: DerivedTierConstants,
    low_tier: DerivedTierConstants,
    other_tier: DerivedTierConstants,
}

impl DerivedBaselineContext {
    #[allow(clippy::too_many_lines)]
    pub(crate) fn for_world(world: &World) -> Self {
        let tick_ms = world.rules.tick_ms.max(1);
        let config = &world.rules.simulation.volatility;
        let phase_ms = world.effective_dynamics_phase_ms().max(0);
        let active_speed = world.market_active_speed().max(1);
        let semantics = SpeedSemantics::from_config(config);
        let speed_multiplier_bps = semantics.volatility_multiplier_bps(active_speed);
        let clustering_weight = i64::try_from(config.volatility_clustering_weight_bps)
            .unwrap_or(2_000)
            .clamp(0, 10_000);
        let momentum_weight = i64::try_from(config.momentum_weight_bps)
            .unwrap_or(1_500)
            .clamp(0, 10_000);
        let mean_reversion = i64::try_from(config.daily_mean_reversion_bps)
            .unwrap_or(800)
            .clamp(0, 10_000);
        let drift_max = i64::try_from(config.daily_drift_max_bps)
            .unwrap_or(1_200)
            .clamp(1, 10_000);
        let max_tick_move_bps = i64::try_from(config.max_tick_move_bps)
            .unwrap_or(500)
            .clamp(1, 5_000);
        let step_ms = i128::from(mul_div_sat(tick_ms, speed_multiplier_bps, 10_000).max(1));
        let slow_bucket = i128::from(SLOW_BUCKET_MS.max(1));
        let fast_bucket = i128::from(FAST_BUCKET_MS.max(1));
        let tick_i = i128::from(tick_ms.max(1));
        let cluster_max = 10_000i128 + i128::from(clustering_weight);
        let micro_scale = 1_000_000i128;
        let slow_rate = 2i128 * 7_000 * step_ms * micro_scale / (10_000 * slow_bucket);
        let fast_rate =
            2i128 * 2_500 * cluster_max * step_ms * micro_scale / (10_000 * 10_000 * fast_bucket);
        let micro_rate =
            2i128 * 500 * cluster_max * step_ms * micro_scale / (10_000 * 10_000 * tick_i);
        let momentum_rate = 2i128 * i128::from(momentum_weight) * slow_rate / 10_000;
        let reversion_factor = i128::from(10_000i64.saturating_sub(mean_reversion));
        let wave_rate =
            (slow_rate + momentum_rate + fast_rate + micro_rate) * reversion_factor / 10_000;
        let desired_cap_micro = i128::from(max_tick_move_bps) * 98 / 100 * micro_scale;
        let tier_constants = |liquidity_tier: &str| {
            let base_total_amp = mul_div_sat(target_mid_bps(config, liquidity_tier), 8_900, 10_000);
            DerivedTierConstants {
                base_total_amp,
                wave_bound_micro: i128::from(base_total_amp).saturating_mul(wave_rate)
                    / micro_scale,
            }
        };
        let ramp = if phase_ms <= 0 {
            0
        } else {
            mul_div_sat(phase_ms.min(FAST_BUCKET_MS), 10_000, FAST_BUCKET_MS).clamp(0, 10_000)
        };
        Self {
            world_seed: world.seed,
            tick_ms,
            phase_ms,
            min_price_cents: world.rules.valuation.reference.min_price_cents,
            mean_reversion,
            drift_max,
            clustering_weight,
            momentum_weight,
            shock_max: i64::try_from(config.event_shock_max_bps)
                .unwrap_or(5_000)
                .clamp(1, 50_000),
            collar_min_bps: i64::try_from(config.collar_min_bps)
                .unwrap_or(3_500)
                .clamp(1, 9_999),
            collar_max_bps: i64::try_from(config.collar_max_bps)
                .unwrap_or(25_000)
                .max(10_001),
            ramp,
            step_ms,
            micro_scale,
            fast_bucket,
            desired_cap_micro,
            high_tier: tier_constants("high"),
            low_tier: tier_constants("low"),
            other_tier: tier_constants("medium"),
        }
    }

    /// Exact untouched-SKU FVM value matching `World::sku_fvm_cents` for a SKU
    /// without a materialized `market.skus` entry.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(crate) fn untouched_fvm_cents(
        &self,
        sku: &str,
        seed_price_cents: i64,
        liquidity_tier: &str,
        supply_tier: Option<SupplyTier>,
        pressure_bps: i64,
        event_shock_bps: i64,
    ) -> i64 {
        let min_price = self.min_price_cents.max(1);
        let anchor = seed_price_cents.max(min_price);
        let supply_bias: i64 = match supply_tier {
            Some(tier) => match tier.number() {
                0 => 150,
                1 => 90,
                2 => 40,
                3 => -15,
                4 => -60,
                _ => -110,
            },
            None => 0,
        };
        let pressure = supply_bias
            .saturating_add(pressure_bps)
            .clamp(-self.drift_max, self.drift_max);
        let tier = match liquidity_tier {
            "high" => &self.high_tier,
            "low" => &self.low_tier,
            _ => &self.other_tier,
        };
        let pressure_bound_micro = i128::from(pressure.abs())
            .saturating_mul(self.step_ms)
            .saturating_mul(self.micro_scale)
            / self.fast_bucket;
        let bound_micro = tier.wave_bound_micro.saturating_add(pressure_bound_micro);
        let move_scale_bps = if bound_micro > self.desired_cap_micro && bound_micro > 0 {
            i64::try_from((self.desired_cap_micro * 10_000 / bound_micro).clamp(0, 10_000))
                .unwrap_or(1)
        } else {
            10_000
        };
        let total_amp = mul_div_sat(tier.base_total_amp, move_scale_bps, 10_000);
        let pressure_scaled = mul_div_sat(pressure, move_scale_bps, 10_000);
        let slow_amp = mul_div_sat(total_amp, 7_000, 10_000);
        let fast_amp = mul_div_sat(total_amp, 2_500, 10_000);
        let micro_amp = total_amp
            .saturating_sub(slow_amp)
            .saturating_sub(fast_amp)
            .max(0);
        let params = NoiseWaveParams {
            world_seed: self.world_seed,
            sku_hash: fnv1a(sku.as_bytes()),
            tick_ms: self.tick_ms,
            slow_amp,
            fast_amp,
            micro_amp,
            momentum_weight: self.momentum_weight,
            clustering_weight: self.clustering_weight,
        };
        let (_, _, _, _, noise_raw) = raw_noise_at_phase(&params, self.phase_ms);
        let pressure_ramped = scale_bps(pressure_scaled, self.ramp);
        let shock = event_shock_bps.clamp(-self.shock_max, self.shock_max);
        let collar_min_cents = scale_bps(anchor, self.collar_min_bps).max(min_price);
        let collar_max_cents = scale_bps(anchor, self.collar_max_bps).max(collar_min_cents);
        let (_, _, _, _, noise_origin) = raw_noise_at_phase(&params, 0);
        let noise_delta = noise_raw.saturating_sub(noise_origin);
        let noise_reverted =
            noise_delta.saturating_sub(scale_bps(noise_delta, self.mean_reversion));
        let noise_capped = noise_reverted.clamp(-self.drift_max, self.drift_max);
        let total_offset_bps = noise_capped
            .saturating_add(pressure_ramped)
            .saturating_add(shock);
        let mut baseline = scale_bps(anchor, 10_000i64.saturating_add(total_offset_bps))
            .clamp(collar_min_cents, collar_max_cents)
            .max(min_price);
        if total_offset_bps != 0 && baseline == anchor && anchor > min_price {
            let step = if total_offset_bps > 0 { 1 } else { -1 };
            baseline = baseline
                .saturating_add(step)
                .clamp(collar_min_cents, collar_max_cents)
                .max(min_price);
        }
        baseline
    }
}

/// Computes the deterministic derived market state in O(1) with no mutation.
#[must_use]
pub fn derived_market_state(inputs: &DerivedMarketInputs<'_>) -> DerivedMarketState {
    derived_market_state_with_origin_cache(inputs, None)
}

/// Same as [`derived_market_state`] with an optional snapshot-excluded cache of
/// the phase-independent noise origin, keyed by every immutable input.
#[allow(clippy::too_many_lines)]
pub(crate) fn derived_market_state_with_origin_cache(
    inputs: &DerivedMarketInputs<'_>,
    mut noise_cache: Option<&mut DerivedNoiseCache>,
) -> DerivedMarketState {
    let config = inputs.config;
    let anchor = inputs.seed_price_cents.max(inputs.min_price_cents.max(1));
    let tick_ms = inputs.tick_ms.max(1);
    // Supplied/integrated phase is authoritative (World::effective_dynamics_phase_ms
    // already falls back to tick-floored elapsed time when no phase is stored),
    // so sqrt-diffused multi-tick catch-up jumps are not overridden by elapsed
    // wall game time.
    let phase_ms = inputs.speed_phase_ms.max(0);
    let semantics = SpeedSemantics::from_config(config);
    let active_speed = inputs.active_speed.max(1);
    let speed_multiplier_bps = semantics.volatility_multiplier_bps(active_speed);

    let sku_hash = fnv1a(inputs.sku.as_bytes());

    let target_mid = target_mid_bps(config, inputs.liquidity_tier);
    let base_total_amp = mul_div_sat(target_mid, 8_900, 10_000);
    let clustering_weight = i64::try_from(config.volatility_clustering_weight_bps)
        .unwrap_or(2_000)
        .clamp(0, 10_000);
    let momentum_weight = i64::try_from(config.momentum_weight_bps)
        .unwrap_or(1_500)
        .clamp(0, 10_000);
    let mean_reversion = i64::try_from(config.daily_mean_reversion_bps)
        .unwrap_or(800)
        .clamp(0, 10_000);
    let drift_max = i64::try_from(config.daily_drift_max_bps)
        .unwrap_or(1_200)
        .clamp(1, 10_000);
    let supply_bias: i64 = match inputs.supply_tier {
        Some(tier) => match tier.number() {
            0 => 150,
            1 => 90,
            2 => 40,
            3 => -15,
            4 => -60,
            _ => -110,
        },
        None => 0,
    };
    let pressure = supply_bias
        .saturating_add(inputs.pressure_bps)
        .clamp(-drift_max, drift_max);

    // Scale waveform + pressure by an analytic worst-case per-tick slope bound
    // so the configured hard `max_tick_move_bps` cap holds for every seed,
    // tier and active speed (including x1000) without needing state history.
    let max_tick_move_bps = i64::try_from(config.max_tick_move_bps)
        .unwrap_or(500)
        .clamp(1, 5_000);
    let step_ms = i128::from(mul_div_sat(tick_ms, speed_multiplier_bps, 10_000).max(1));
    let slow_bucket = i128::from(SLOW_BUCKET_MS.max(1));
    let fast_bucket = i128::from(FAST_BUCKET_MS.max(1));
    let tick_i = i128::from(tick_ms.max(1));
    let cluster_max = 10_000i128 + i128::from(clustering_weight);
    let micro_scale = 1_000_000i128;
    let slow_rate = 2i128 * 7_000 * step_ms * micro_scale / (10_000 * slow_bucket);
    let fast_rate =
        2i128 * 2_500 * cluster_max * step_ms * micro_scale / (10_000 * 10_000 * fast_bucket);
    let micro_rate = 2i128 * 500 * cluster_max * step_ms * micro_scale / (10_000 * 10_000 * tick_i);
    let momentum_rate = 2i128 * i128::from(momentum_weight) * slow_rate / 10_000;
    let reversion_factor = i128::from(10_000i64.saturating_sub(mean_reversion));
    let wave_rate =
        (slow_rate + momentum_rate + fast_rate + micro_rate) * reversion_factor / 10_000;
    let wave_bound_micro = i128::from(base_total_amp).saturating_mul(wave_rate) / micro_scale;
    let pressure_bound_micro = i128::from(pressure.abs())
        .saturating_mul(step_ms)
        .saturating_mul(micro_scale)
        / fast_bucket;
    let desired_cap_micro = i128::from(max_tick_move_bps) * 98 / 100 * micro_scale;
    let bound_micro = wave_bound_micro.saturating_add(pressure_bound_micro);
    let move_scale_bps = if bound_micro > desired_cap_micro && bound_micro > 0 {
        i64::try_from((desired_cap_micro * 10_000 / bound_micro).clamp(0, 10_000)).unwrap_or(1)
    } else {
        10_000
    };
    let total_amp = mul_div_sat(base_total_amp, move_scale_bps, 10_000);
    let pressure_scaled = mul_div_sat(pressure, move_scale_bps, 10_000);
    let slow_amp = mul_div_sat(total_amp, 7_000, 10_000);
    let fast_amp = mul_div_sat(total_amp, 2_500, 10_000);
    let micro_amp = total_amp
        .saturating_sub(slow_amp)
        .saturating_sub(fast_amp)
        .max(0);

    let params = NoiseWaveParams {
        world_seed: inputs.world_seed,
        sku_hash,
        tick_ms,
        slow_amp,
        fast_amp,
        micro_amp,
        momentum_weight,
        clustering_weight,
    };
    let (slow_bps, momentum_bps, fast_tick_bps, cluster_multiplier_bps, noise_raw) =
        if let Some(cache) = noise_cache.as_deref_mut() {
            cache.prepare_phase(phase_ms, inputs.active_speed);
            cache.phase_noise(&params, phase_ms)
        } else {
            raw_noise_at_phase(&params, phase_ms)
        };

    let ramp = if phase_ms <= 0 {
        0
    } else {
        mul_div_sat(phase_ms.min(FAST_BUCKET_MS), 10_000, FAST_BUCKET_MS).clamp(0, 10_000)
    };
    let pressure_ramped = scale_bps(pressure_scaled, ramp);
    let shock_max = i64::try_from(config.event_shock_max_bps)
        .unwrap_or(5_000)
        .clamp(1, 50_000);
    let shock = inputs.event_shock_bps.clamp(-shock_max, shock_max);

    let collar_min_bps = i64::try_from(config.collar_min_bps)
        .unwrap_or(3_500)
        .clamp(1, 9_999);
    let collar_max_bps = i64::try_from(config.collar_max_bps)
        .unwrap_or(25_000)
        .max(10_001);
    let collar_min_cents = scale_bps(anchor, collar_min_bps).max(inputs.min_price_cents.max(1));
    let collar_max_cents = scale_bps(anchor, collar_max_bps).max(collar_min_cents);
    let baseline_reference = if inputs.touched.is_some() {
        anchor
    } else {
        let noise_origin = if let Some(cache) = noise_cache {
            cache.origin(&params).4
        } else {
            let (_, _, _, _, origin) = raw_noise_at_phase(&params, 0);
            origin
        };
        let noise_delta = noise_raw.saturating_sub(noise_origin);
        let noise_reverted = noise_delta.saturating_sub(scale_bps(noise_delta, mean_reversion));
        let noise_capped = noise_reverted.clamp(-drift_max, drift_max);
        let total_offset_bps = noise_capped
            .saturating_add(pressure_ramped)
            .saturating_add(shock);
        let mut baseline = scale_bps(anchor, 10_000i64.saturating_add(total_offset_bps))
            .clamp(collar_min_cents, collar_max_cents)
            .max(inputs.min_price_cents.max(1));
        if total_offset_bps != 0 && baseline == anchor && anchor > inputs.min_price_cents.max(1) {
            let step = if total_offset_bps > 0 { 1 } else { -1 };
            baseline = baseline
                .saturating_add(step)
                .clamp(collar_min_cents, collar_max_cents)
                .max(inputs.min_price_cents.max(1));
        }
        baseline
    };

    let volatility_base = scale_bps(total_amp, cluster_multiplier_bps);
    let volatility_bps = mul_div_sat(
        scale_bps(volatility_base, ramp),
        speed_multiplier_bps,
        10_000,
    );
    let tier_base_spread: i64 = match inputs.liquidity_tier {
        "high" => 30,
        "medium" => 70,
        _ => 140,
    };
    let vol_spread = mul_div_sat(volatility_bps.max(0), 2_500, 10_000);
    let spread_before_speed = tier_base_spread.saturating_add(vol_spread).max(1);
    let spread_hint_bps = mul_div_sat(
        spread_before_speed,
        semantics.spread_multiplier_bps(active_speed),
        10_000,
    )
    .clamp(5, 5_000);

    let (reference_cents, fvm_cents, mid_offset_bps) = if let Some(state) = inputs.touched {
        let reference = state
            .reference_price_cents
            .max(inputs.min_price_cents.max(1))
            .clamp(collar_min_cents, collar_max_cents);
        // FVM has its own valuation min/tick-move/premium bounds; dynamic
        // collars govern reference/mid and anchor baselines, not stored FVM.
        let fvm = state.fvm_cents.max(inputs.min_price_cents.max(1));
        let offset = mul_div_sat(reference.saturating_sub(anchor), 10_000, anchor.max(1));
        (reference, fvm, offset)
    } else {
        let offset = mul_div_sat(
            baseline_reference.saturating_sub(anchor),
            10_000,
            anchor.max(1),
        );
        (baseline_reference, baseline_reference, offset)
    };

    DerivedMarketState {
        anchor_cents: anchor,
        reference_cents,
        fvm_cents,
        mid_offset_bps,
        volatility_bps,
        spread_hint_bps,
        speed_multiplier_bps,
        slow_drift_bps: slow_bps,
        fast_tick_bps,
        momentum_bps,
        cluster_multiplier_bps,
        collar_min_cents,
        collar_max_cents,
    }
}

/// Updates a touched SKU's dynamic anchor/reference and per-tick bounds.
pub(crate) fn update_touched_dynamics(
    state: &mut SkuMarketState,
    baseline: &DerivedMarketState,
    config: &SimulationVolatilityConfig,
    min_price_cents: i64,
    tick: u64,
) {
    let min_price = min_price_cents.max(1);
    state.reference_anchor_cents = baseline.reference_cents.max(min_price);
    let tick_bps = i64::try_from(config.tick_mean_reversion_bps)
        .unwrap_or(25)
        .clamp(0, 10_000);
    let current = state.reference_price_cents.max(min_price);
    let diff = state.reference_anchor_cents.saturating_sub(current);
    // Exact integer bps reversion with deterministic fractional-cent
    // distribution: when the per-tick bps move is below one cent (common for
    // low-priced items with 25 bps), carry the remainder into a tick-phased
    // extra cent instead of forcing a full cent every tick (which would
    // over-revert small prices by an order of magnitude) or truncating to zero
    // forever (which would freeze touched prices).
    let move_cents = if diff == 0 || tick_bps == 0 {
        0
    } else {
        let magnitude = u128::from(diff.unsigned_abs());
        let bps = u128::try_from(tick_bps).unwrap_or(10_000);
        let numerator = magnitude.saturating_mul(bps);
        let base = numerator / 10_000;
        let remainder = numerator % 10_000;
        let extra =
            remainder != 0 && (u128::from(tick).saturating_mul(remainder) % 10_000) < remainder;
        let total = base.saturating_add(u128::from(extra));
        let limit = u128::try_from(i64::MAX).unwrap_or(u128::MAX);
        let signed = i64::try_from(total.min(limit)).unwrap_or(i64::MAX);
        if diff > 0 { signed } else { -signed }
    };
    let max_move_bps = i64::try_from(config.max_tick_move_bps)
        .unwrap_or(500)
        .clamp(0, 5_000);
    let max_move = scale_bps(current, max_move_bps).max(1);
    let bounded_move = move_cents.clamp(-max_move, max_move);
    state.reference_price_cents = current
        .saturating_add(bounded_move)
        .clamp(baseline.collar_min_cents, baseline.collar_max_cents)
        .max(min_price);
    // Mark recency only when dynamics actually moved the reference; refreshing
    // every touched entry to the same tick collapses sparse-map eviction to
    // arbitrary SKU order and can drop a just-shocked reference state.
    if state.reference_price_cents != current {
        state.last_dynamics_tick = tick;
    }
}

impl World {
    /// Active speed used for dynamics integration: offline/catch-up ticks are
    /// always x1, online sessions use their active speed, and idle worlds use
    /// `World::speed` (also used by deterministic tests).
    #[must_use]
    pub fn market_active_speed(&self) -> u64 {
        if let Some(session) = &self.active_session {
            if session.catching_up {
                return self.rules.offline_catchup_speed.max(1);
            }
            return session.speed.max(1);
        }
        self.speed.max(1)
    }

    /// Effective integrated speed-time phase in game milliseconds. Once a
    /// tick has integrated `dynamics_speed_time_ms`, that persisted phase is
    /// authoritative (multi-tick jumps use bounded sqrt diffusion); legacy /
    /// fresh worlds fall back to tick-floored elapsed game time so sub-tick
    /// clock alignment never moves derived prices before a market tick.
    #[must_use]
    pub fn effective_dynamics_phase_ms(&self) -> i64 {
        let stored = self.market.dynamics_speed_time_ms.max(0);
        if stored > 0 {
            return stored;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let elapsed = self
            .world_time_ms
            .saturating_sub(self.created_at_ms)
            .max(0)
            .div_euclid(tick_ms)
            .saturating_mul(tick_ms);
        elapsed.max(0)
    }

    pub(crate) fn supply_ledger_pressure_bps(&self, sku: &str) -> i64 {
        let Some(supply) = self.supply_ledger.skus.get(sku) else {
            return 0;
        };
        let planned = supply.lazy_house_issued_units;
        if planned == 0 {
            return 0;
        }
        let live = supply.live_units();
        let delta = i128::from(planned) - i128::from(live);
        let pct = delta.saturating_mul(200) / i128::from(planned.max(1));
        i64::try_from(pct.clamp(-200, 200)).unwrap_or(0)
    }

    /// Pure O(1) derived market state for `sku` (uses touched precedence when
    /// `market.skus` has a materialized entry; never mutates or scans).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn derived_market_state(&self, sku: &str) -> Result<DerivedMarketState, WorldError> {
        self.fast_derived_market_state(sku)
    }

    /// Baseline derived state with an optional touched seed-anchor override
    /// (existing tests/legacy snapshots may carry a materialized state seed
    /// distinct from the catalog seed map).
    pub(crate) fn derived_market_baseline_with_seed(
        &self,
        sku: &str,
        seed_override: Option<i64>,
    ) -> Result<DerivedMarketState, WorldError> {
        let phase = self.effective_dynamics_phase_ms();
        self.cached_derived_market_state(sku, phase, None, seed_override)
    }

    /// Baseline derived state using an already-resolved catalog seed row.
    pub(crate) fn derived_market_baseline_with_seed_info(
        &self,
        sku: &str,
        seed_override: Option<i64>,
        seed: &crate::market::SeedInfo,
    ) -> DerivedMarketState {
        let phase = self.effective_dynamics_phase_ms();
        self.cached_derived_market_state_for_seed(sku, phase, None, seed_override, seed)
    }

    /// Derived state using an already-resolved catalog seed row.
    pub(crate) fn derived_market_state_with_seed(
        &self,
        sku: &str,
        seed: &crate::market::SeedInfo,
    ) -> DerivedMarketState {
        self.fast_derived_market_state_with_seed(sku, seed)
    }

    /// Pure baseline derived state (touched-state precedence ignored), useful
    /// for harness diagnostics and bounds checks.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn derived_market_baseline(&self, sku: &str) -> Result<DerivedMarketState, WorldError> {
        self.derived_market_baseline_with_seed(sku, None)
    }

    /// Pure baseline derived state at a historical game timestamp, assuming the
    /// current speed multiplier backwards. Used by derived candles/stats and
    /// the bounded all-SKU index.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub(crate) fn derived_market_state_at_world_time(
        &self,
        sku: &str,
        at_world_time_ms: i64,
    ) -> Result<DerivedMarketState, WorldError> {
        let seed = self.market.require_seed(sku)?;
        let tick_ms = self.rules.tick_ms.max(1);
        let now_tick = u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let at_tick = u64::try_from(at_world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let delta_ticks = now_tick.saturating_sub(at_tick);
        let phase_now = self.effective_dynamics_phase_ms();
        let multiplier = SpeedSemantics::from_config(&self.rules.simulation.volatility)
            .volatility_multiplier_bps(self.market_active_speed());
        let delta_ms = i64::try_from(delta_ticks)
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        let phase = phase_now
            .saturating_sub(mul_div_sat(delta_ms, multiplier, 10_000))
            .max(0);
        Ok(self.cached_derived_history_state_for_seed(sku, phase, seed, at_world_time_ms, at_tick))
    }
}

#[cfg(test)]
mod origin_cache_tests {
    use super::*;

    #[test]
    fn historical_derived_cache_matches_uncached_and_invalidates() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world =
            crate::world::initialize_new_world(&catalog, &content, &config, 730, 1_700_006_400_000)
                .expect("world");
        world.advance_ticks(2);
        let sku = world.market.seeds.keys().next().cloned().expect("seed sku");
        let at_world_time_ms = world.world_time_ms - 36_000_000;
        let expected_for = |world: &World| {
            let tick_ms = world.rules.tick_ms.max(1);
            let now_tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
            let at_tick = u64::try_from(at_world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
            let delta_ticks = now_tick.saturating_sub(at_tick);
            let phase_now = world.effective_dynamics_phase_ms();
            let multiplier = SpeedSemantics::from_config(&world.rules.simulation.volatility)
                .volatility_multiplier_bps(world.market_active_speed());
            let delta_ms = i64::try_from(delta_ticks)
                .unwrap_or(i64::MAX)
                .saturating_mul(tick_ms);
            let phase = phase_now
                .saturating_sub(mul_div_sat(delta_ms, multiplier, 10_000))
                .max(0);
            let seed = world.market.require_seed(&sku).expect("seed");
            let inputs = DerivedMarketInputs {
                world_seed: world.seed,
                sku: &sku,
                seed_price_cents: seed.seed_price_cents,
                liquidity_tier: seed.liquidity_tier.as_str(),
                supply_tier: world.market.supply_tiers.get(&sku).copied(),
                tick: at_tick,
                tick_ms,
                world_time_ms: at_world_time_ms,
                created_at_ms: world.created_at_ms,
                speed_phase_ms: phase,
                active_speed: world.market_active_speed(),
                config: &world.rules.simulation.volatility,
                min_price_cents: world.rules.valuation.reference.min_price_cents,
                touched: None,
                pressure_bps: world
                    .supply_ledger_pressure_bps(&sku)
                    .saturating_add(world.fundamental_pressure_bps(&sku)),
                event_shock_bps: world.event_shock_bps_for_sku(&sku),
            };
            derived_market_state(&inputs)
        };
        let expected = expected_for(&world);
        let cached = world
            .derived_market_state_at_world_time(&sku, at_world_time_ms)
            .expect("cached history");
        assert_eq!(cached, expected);
        // Repeat hits the cache and stays identical.
        assert_eq!(
            world
                .derived_market_state_at_world_time(&sku, at_world_time_ms)
                .expect("cached history repeat"),
            expected
        );
        // Active event shock changes the key and invalidates the cached entry.
        world.world_time_ms = at_world_time_ms + 86_400_000;
        let event = crate::world_events::WorldEvent {
            id: "hist-evt".to_string(),
            template_id: "hist-evt".to_string(),
            kind: "flash".to_string(),
            name: "History".to_string(),
            description: String::new(),
            tier: "flash".to_string(),
            source: "manual".to_string(),
            start_at_ms: at_world_time_ms - 1_000,
            end_at_ms: at_world_time_ms + 2 * 86_400_000,
            announced_at_ms: at_world_time_ms - 1_000,
            params: serde_json::Value::Null,
            targets: vec![sku.clone()],
            categories: Vec::new(),
            summary: String::new(),
            headline: String::new(),
            effects: crate::world_events::EventEffects {
                reference_shock_bps: 800,
                ..Default::default()
            },
            news_id: None,
            finalized: false,
            boom_id: None,
        };
        world.world_events.events.push(event);
        let expected = expected_for(&world);
        let cached = world
            .derived_market_state_at_world_time(&sku, at_world_time_ms)
            .expect("cached history after event");
        assert_eq!(cached, expected);
    }

    #[test]
    fn derived_baseline_context_matches_derived_market_state_for_untouched_skus() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        for speed in [1_u64, 5, 1_000] {
            let mut world = crate::world::initialize_new_world(
                &catalog,
                &content,
                &config,
                730,
                1_700_006_400_000,
            )
            .expect("world");
            world.speed = speed;
            world.advance_ticks(5);
            let mut sample = Vec::new();
            let mut tiers = std::collections::BTreeSet::new();
            for sku in world.market.seeds.keys() {
                let seed = world.market.require_seed(sku).expect("seed");
                if tiers.insert(seed.liquidity_tier.clone()) || sample.len() < 4 {
                    sample.push(sku.clone());
                }
                if sample.len() >= 8 && tiers.len() >= 3 {
                    break;
                }
            }
            assert!(!sample.is_empty());
            for extreme_config in [false, true] {
                world.rules.simulation.volatility = config.simulation.volatility.clone();
                if extreme_config {
                    let volatility = &mut world.rules.simulation.volatility;
                    volatility.collar_min_bps = 9_999;
                    volatility.collar_max_bps = 10_001;
                    volatility.daily_drift_max_bps = 10_000;
                    volatility.event_shock_max_bps = 50_000;
                    volatility.max_tick_move_bps = 5_000;
                }
                for phase_ms in [0, 1, FAST_BUCKET_MS - 1, FAST_BUCKET_MS, FAST_BUCKET_MS * 3] {
                    world.market.dynamics_speed_time_ms = phase_ms;
                    world.world_time_ms = world.created_at_ms.saturating_add(phase_ms);
                    let derived_baseline = DerivedBaselineContext::for_world(&world);
                    let tick_ms = world.rules.tick_ms.max(1);
                    let tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
                    for sku in &sample {
                        let seed = world.market.require_seed(sku).expect("seed");
                        let supply_tier = world.market.supply_tiers.get(sku).copied();
                        for pressure_bps in [-1_000_000, -400, 0, 700, 1_000_000] {
                            for event_shock_bps in [-1_000_000, -150, 0, 250, 1_000_000] {
                                let inputs = DerivedMarketInputs {
                                    world_seed: world.seed,
                                    sku,
                                    seed_price_cents: seed.seed_price_cents,
                                    liquidity_tier: seed.liquidity_tier.as_str(),
                                    supply_tier,
                                    tick,
                                    tick_ms,
                                    world_time_ms: world.world_time_ms,
                                    created_at_ms: world.created_at_ms,
                                    speed_phase_ms: world.effective_dynamics_phase_ms(),
                                    active_speed: world.market_active_speed(),
                                    config: &world.rules.simulation.volatility,
                                    min_price_cents: world
                                        .rules
                                        .valuation
                                        .reference
                                        .min_price_cents,
                                    touched: None,
                                    pressure_bps,
                                    event_shock_bps,
                                };
                                let expected = derived_market_state(&inputs).fvm_cents;
                                let actual = derived_baseline.untouched_fvm_cents(
                                    sku,
                                    seed.seed_price_cents,
                                    seed.liquidity_tier.as_str(),
                                    supply_tier,
                                    pressure_bps,
                                    event_shock_bps,
                                );
                                assert_eq!(
                                    actual, expected,
                                    "context mismatch speed={speed} extreme={extreme_config} phase={phase_ms} sku={sku} pressure={pressure_bps} shock={event_shock_bps}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn noise_origin_cache_matches_uncached_across_inputs() {
        let config = SimulationVolatilityConfig::default();
        let mut cache = DerivedNoiseCache::default();
        for seed in [730_u64, 731] {
            for tier in ["low", "medium", "high"] {
                for phase_ms in [0, 300_000, 3_600_000, 12 * 3_600_000, 7 * 86_400_000] {
                    for pressure_bps in [-400, 0, 700] {
                        for event_shock_bps in [-150, 0, 250] {
                            for sku in ["skin-test_ft_normal", "sticker-34_stack"] {
                                let inputs = DerivedMarketInputs {
                                    world_seed: seed,
                                    sku,
                                    seed_price_cents: 10_000,
                                    liquidity_tier: tier,
                                    supply_tier: None,
                                    tick: u64::try_from(phase_ms / 300_000).unwrap_or(0),
                                    tick_ms: 300_000,
                                    world_time_ms: 1_700_006_400_000 + phase_ms,
                                    created_at_ms: 1_700_006_400_000,
                                    speed_phase_ms: phase_ms,
                                    active_speed: 1,
                                    config: &config,
                                    min_price_cents: 1,
                                    touched: None,
                                    pressure_bps,
                                    event_shock_bps,
                                };
                                let cached = derived_market_state_with_origin_cache(
                                    &inputs,
                                    Some(&mut cache),
                                );
                                let uncached = derived_market_state(&inputs);
                                assert_eq!(
                                    cached, uncached,
                                    "cached derived state must match uncached for seed={seed} tier={tier} phase={phase_ms} pressure={pressure_bps} shock={event_shock_bps} sku={sku}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
