//! Analyst Desk: deterministic per-SKU consensus from bot analyst models with
//! bounded noise and lag, daily sentiment poll and Gazette Analyst Desk
//! summaries. Only public/past market data is read; no future, quiet or
//! private profile data can influence estimates.

use std::collections::BTreeMap;

use domain::rng::splitmix64;

use super::state::{
    AnalystEstimate, AnalystState, ConsensusSnapshot, GazetteAnalystDesk, SentimentPoll,
};
use crate::progression::time::day_index;
use crate::util::FastHashMap;
use crate::valuation::dynamics::DerivedBaselineContext;
use crate::world::World;

/// Maximum analyst noise in bps.
pub const ANALYST_NOISE_BPS: i64 = 550;
/// Maximum expected 7-day return in bps.
pub const ANALYST_TARGET_BOUND_BPS: i64 = 2_000;
/// Upper bound on worker threads for the full-catalog day-boundary consensus
/// batch. Work is split into small category slices and merged deterministically,
/// so the output is independent of this cap and of the chunk partition.
const MAX_ANALYST_CONSENSUS_THREADS: usize = 4;

#[derive(Clone, Copy)]
struct AnalystCategorySlice<'a> {
    category: &'a str,
    skus: &'a [String],
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

#[inline]
fn signed_noise_hashed(seed: u64, label_hash: u64, salt: u64, bound: i64) -> i64 {
    if bound <= 0 {
        return 0;
    }
    let mixed = splitmix64(seed ^ label_hash ^ splitmix64(salt));
    let span = u64::try_from(bound.saturating_mul(2).saturating_add(1)).unwrap_or(1);
    i64::try_from(mixed % span).unwrap_or(0) - bound
}

fn signed_noise(seed: u64, label: &str, salt: u64, bound: i64) -> i64 {
    signed_noise_hashed(seed, fnv1a(label.as_bytes()), salt, bound)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnalystStyle {
    Bullish,
    Bearish,
    Value,
    Momentum,
    Other,
}

fn analyst_style(style: &str) -> AnalystStyle {
    match style {
        "bullish" => AnalystStyle::Bullish,
        "bearish" => AnalystStyle::Bearish,
        "value" => AnalystStyle::Value,
        "momentum" => AnalystStyle::Momentum,
        _ => AnalystStyle::Other,
    }
}

struct PreparedAnalyst<'a> {
    analyst: &'a super::content::AnalystPersona,
    id_hash: u64,
    estimate_label_hash: u64,
    lag_label_hash: u64,
    style: AnalystStyle,
}

type AnalystConsensusEntries = Vec<(String, ConsensusSnapshot)>;
type AnalystConsensusBatch = (
    AnalystConsensusEntries,
    Vec<(i64, String)>,
    BTreeMap<String, (i64, i64)>,
);

fn prepare_analysts(analysts: &[super::content::AnalystPersona]) -> Vec<PreparedAnalyst<'_>> {
    let estimate_label_hash = fnv1a(b"analyst_estimate");
    let lag_label_hash = fnv1a(b"analyst_lag");
    analysts
        .iter()
        .map(|analyst| PreparedAnalyst {
            analyst,
            id_hash: fnv1a(analyst.id.as_bytes()),
            estimate_label_hash,
            lag_label_hash,
            style: analyst_style(&analyst.style),
        })
        .collect()
}

#[derive(Clone, Copy)]
struct AnalystSkuInputs {
    reference: i64,
    seed_price: i64,
    recent_close: i64,
    older_close: i64,
    event_bias: i64,
}

/// Lock-free per-pass analyst market context: derived baselines use shared
/// precomputed pass constants and a one-shot event shock map so parallel chunks
/// do not contend on the global transient-cache mutexes.
struct AnalystBulkContext {
    derived: DerivedBaselineContext,
    event_shocks: FastHashMap<String, i64>,
}

impl AnalystBulkContext {
    fn for_world(world: &World) -> Self {
        Self {
            derived: DerivedBaselineContext::for_world(world),
            event_shocks: world.event_shock_bps_map(),
        }
    }

    fn sku_inputs(&self, world: &World, sku: &str) -> AnalystSkuInputs {
        let event_shock = self.event_shocks.get(sku).copied().unwrap_or(0);
        let event_bias = (event_shock.clamp(-1_500, 1_500) / 3).clamp(-500, 500);
        if let Some(state) = world.market.skus.get(sku) {
            let reference = state.reference_price_cents.max(1);
            let seed_price = state.seed_price_cents.max(1);
            let recent_close = state
                .daily_candles
                .last()
                .map_or(reference, |candle| candle.close_cents.max(1));
            let older_close = {
                let len = state.daily_candles.len();
                if len >= 3 {
                    Some(state.daily_candles[len - 3].close_cents.max(1))
                } else {
                    state
                        .daily_candles
                        .first()
                        .map(|candle| candle.close_cents.max(1))
                }
            }
            .unwrap_or(recent_close);
            return AnalystSkuInputs {
                reference,
                seed_price,
                recent_close,
                older_close,
                event_bias,
            };
        }
        let reference = world.market.seeds.get(sku).map_or(1, |seed| {
            let supply_tier = world.market.supply_tiers.get(sku).copied();
            let pressure = world
                .supply_ledger_pressure_bps(sku)
                .saturating_add(world.fundamental_pressure_bps(sku));
            self.derived
                .untouched_fvm_cents(
                    sku,
                    seed.seed_price_cents,
                    seed.liquidity_tier.as_str(),
                    supply_tier,
                    pressure,
                    event_shock,
                )
                .max(1)
        });
        AnalystSkuInputs {
            reference,
            seed_price: reference,
            recent_close: reference,
            older_close: reference,
            event_bias,
        }
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn analyst_target_cents(
    prepared: &PreparedAnalyst<'_>,
    home_bias: i64,
    lagged_momentum: i64,
    reversion_bps: i64,
    reference: i64,
    day_salt: u64,
    sku_hash: u64,
    seed: u64,
    event_bias: i64,
) -> i64 {
    let style_bias = match prepared.style {
        AnalystStyle::Bullish => 230 + lagged_momentum / 4 + home_bias,
        AnalystStyle::Bearish => -230 + lagged_momentum / 6 - home_bias,
        AnalystStyle::Value => reversion_bps / 2 - lagged_momentum / 8,
        AnalystStyle::Momentum => lagged_momentum / 2 + home_bias,
        AnalystStyle::Other => lagged_momentum / 12 + reversion_bps / 8,
    };
    let salt = splitmix64(day_salt ^ prepared.id_hash ^ sku_hash);
    let noise = signed_noise_hashed(seed, prepared.estimate_label_hash, salt, ANALYST_NOISE_BPS);
    let lag_anchor = signed_noise_hashed(seed, prepared.lag_label_hash, salt.wrapping_add(1), 120);
    let expected = (style_bias + noise / 2 + lag_anchor + event_bias)
        .clamp(-ANALYST_TARGET_BOUND_BPS, ANALYST_TARGET_BOUND_BPS);
    crate::valuation::mul_div_sat(reference, 10_000 + expected, 10_000).max(1)
}

fn home_biases_for_category(prepared: &[PreparedAnalyst<'_>], category: &str) -> Vec<i64> {
    prepared
        .iter()
        .map(|analyst| {
            if analyst
                .analyst
                .home_categories
                .iter()
                .any(|home| home == category)
            {
                90
            } else {
                0
            }
        })
        .collect()
}

fn sort_ranked(ranked: &mut [(i64, String)]) {
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
}

fn sort_ranked_reversed(ranked: &mut [(i64, String)]) {
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
}

fn insert_ranked_best(ranked: &mut Vec<(i64, String)>, change: i64, sku: &str) {
    if ranked.len() >= 5 {
        let last = &ranked[4];
        let before = change > last.0 || (change == last.0 && sku < last.1.as_str());
        if !before {
            return;
        }
        ranked.pop();
    }
    ranked.push((change, sku.to_string()));
    sort_ranked(ranked);
}

fn insert_ranked_worst(ranked: &mut Vec<(i64, String)>, change: i64, sku: &str) {
    if ranked.len() >= 5 {
        let last = &ranked[4];
        let before = change < last.0 || (change == last.0 && sku > last.1.as_str());
        if !before {
            return;
        }
        ranked.pop();
    }
    ranked.push((change, sku.to_string()));
    sort_ranked_reversed(ranked);
}

#[derive(Default)]
struct AnalystDeskAccumulator {
    expected_changes: Vec<i64>,
    by_category: BTreeMap<String, (i64, i64)>,
    top: Vec<(i64, String)>,
    bottom: Vec<(i64, String)>,
}

impl AnalystDeskAccumulator {
    fn push(&mut self, change: i64, sku: &str, category: Option<&str>) {
        self.expected_changes.push(change);
        if let Some(category) = category {
            let entry = self
                .by_category
                .entry(category.to_string())
                .or_insert((0, 0));
            entry.0 = entry.0.saturating_add(change);
            entry.1 += 1;
        }
        insert_ranked_best(&mut self.top, change, sku);
        insert_ranked_worst(&mut self.bottom, change, sku);
    }

    fn merge(&mut self, other: Self) {
        self.expected_changes.extend(other.expected_changes);
        for (category, (sum, count)) in other.by_category {
            let entry = self.by_category.entry(category).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(sum);
            entry.1 += count;
        }
        self.top.extend(other.top);
        sort_ranked(&mut self.top);
        self.top.truncate(5);
        self.bottom.extend(other.bottom);
        sort_ranked_reversed(&mut self.bottom);
        self.bottom.truncate(5);
    }
}

fn analyst_tradable_slices(world: &World) -> (Vec<AnalystCategorySlice<'_>>, usize) {
    let categories: Vec<&str> = world
        .catalog
        .category_skus
        .keys()
        .map(String::as_str)
        .collect();
    let mut full_slices = Vec::new();
    let mut total_tradable = 0usize;
    for category in categories {
        let skus = world.catalog.tradable_skus_in_category(category);
        if !skus.is_empty() {
            full_slices.push(AnalystCategorySlice { category, skus });
            total_tradable = total_tradable.saturating_add(skus.len());
        }
    }
    (full_slices, total_tradable)
}

fn analyst_thread_count(world: &World, categories_len: usize) -> usize {
    if world.catalog.skus.len() >= 6_000 {
        std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .clamp(1, MAX_ANALYST_CONSENSUS_THREADS)
            .min(categories_len.max(1))
    } else {
        1
    }
}

fn partition_analyst_slices<'a>(
    full_slices: &[AnalystCategorySlice<'a>],
    total_tradable: usize,
    threads: usize,
) -> Vec<Vec<AnalystCategorySlice<'a>>> {
    // Split each category's tradable SKU list into smaller pieces and
    // greedily balance them across workers so a single large category
    // (for example stickers) does not dominate the critical path.
    let target_piece = total_tradable.div_ceil(threads.saturating_mul(4)).max(1);
    let mut pieces: Vec<AnalystCategorySlice<'a>> = Vec::new();
    for slice in full_slices {
        for part in slice.skus.chunks(target_piece) {
            pieces.push(AnalystCategorySlice {
                category: slice.category,
                skus: part,
            });
        }
    }
    pieces.sort_by(|a, b| {
        b.skus
            .len()
            .cmp(&a.skus.len())
            .then_with(|| a.category.cmp(b.category))
            .then_with(|| a.skus[0].cmp(&b.skus[0]))
    });
    let mut chunks: Vec<Vec<AnalystCategorySlice<'a>>> = vec![Vec::new(); threads];
    let mut loads: Vec<usize> = vec![0; threads];
    for piece in pieces {
        let weight = piece.skus.len();
        let target = (0..threads)
            .min_by_key(|index| (loads[*index], *index))
            .unwrap_or(0);
        loads[target] = loads[target].saturating_add(weight);
        chunks[target].push(piece);
    }
    chunks
}

impl World {
    fn analyst_sku_inputs_cached(&self, sku: &str) -> AnalystSkuInputs {
        let state = self.market.skus.get(sku);
        let reference = state.map_or_else(
            || self.sku_fvm_cents(sku),
            |s| s.reference_price_cents.max(1),
        );
        let seed_price = state.map_or(reference, |s| s.seed_price_cents.max(1));
        let recent_close = state
            .and_then(|s| s.daily_candles.last())
            .map_or(reference, |candle| candle.close_cents.max(1));
        let older_close = state
            .and_then(|s| {
                let len = s.daily_candles.len();
                if len >= 3 {
                    Some(s.daily_candles[len - 3].close_cents.max(1))
                } else {
                    s.daily_candles.first().map(|c| c.close_cents.max(1))
                }
            })
            .unwrap_or(recent_close);
        let event_bias =
            (self.event_shock_bps_for_sku(sku).clamp(-1_500, 1_500) / 3).clamp(-500, 500);
        AnalystSkuInputs {
            reference,
            seed_price,
            recent_close,
            older_close,
            event_bias,
        }
    }

    fn analyst_expected_bps(
        &self,
        sku: &str,
        day: u64,
        analyst: &super::content::AnalystPersona,
    ) -> i64 {
        let Some(meta) = self.catalog.sku(sku) else {
            return 0;
        };
        let inputs = self.analyst_sku_inputs_cached(sku);
        let lagged_momentum = crate::valuation::mul_div_sat(
            inputs.recent_close.saturating_sub(inputs.older_close),
            10_000,
            inputs.older_close.max(1),
        )
        .clamp(-1_500, 1_500)
            / 2;
        let reversion_bps = crate::valuation::mul_div_sat(
            inputs.seed_price.saturating_sub(inputs.reference),
            10_000,
            inputs.reference.max(1),
        )
        .clamp(-1_500, 1_500);
        let home_bias = if analyst.home_categories.iter().any(|c| c == &meta.category) {
            90
        } else {
            0
        };
        let style_bias = match analyst.style.as_str() {
            "bullish" => 230 + lagged_momentum / 4 + home_bias,
            "bearish" => -230 + lagged_momentum / 6 - home_bias,
            "value" => reversion_bps / 2 - lagged_momentum / 8,
            "momentum" => lagged_momentum / 2 + home_bias,
            _ => lagged_momentum / 12 + reversion_bps / 8,
        };
        let salt = splitmix64(
            day.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ fnv1a(analyst.id.as_bytes())
                ^ fnv1a(sku.as_bytes()).rotate_left(17),
        );
        let noise = signed_noise_hashed(
            self.seed,
            fnv1a(b"analyst_estimate"),
            salt,
            ANALYST_NOISE_BPS,
        );
        // Lag: models keep a small fraction of yesterday's view.
        let lag_anchor =
            signed_noise_hashed(self.seed, fnv1a(b"analyst_lag"), salt.wrapping_add(1), 120);
        (style_bias + noise / 2 + lag_anchor + inputs.event_bias)
            .clamp(-ANALYST_TARGET_BOUND_BPS, ANALYST_TARGET_BOUND_BPS)
    }

    /// Active analyst personas for consensus/sentiment views: active analyst
    /// agents from the registry (preserving curated persona style metadata
    /// when ids match), or content personas before population initialization.
    #[must_use]
    pub fn active_analyst_personas(&self) -> Vec<super::content::AnalystPersona> {
        let mut personas: Vec<super::content::AnalystPersona> = self
            .bots
            .bots
            .values()
            .filter(|bot| {
                bot.is_active()
                    && (bot.is_analyst
                        || bot.archetype == "analyst"
                        || bot.id.starts_with("analyst_"))
            })
            .map(|bot| {
                if let Some(content) = self
                    .leagues
                    .content
                    .analysts
                    .iter()
                    .find(|analyst| analyst.id == bot.id)
                {
                    return content.clone();
                }
                let styles = ["bullish", "bearish", "value", "momentum"];
                let hash =
                    usize::try_from(crate::sim::bots::fnv1a_local(bot.id.as_bytes())).unwrap_or(0);
                let style = bot
                    .strategy_traits
                    .iter()
                    .find_map(|trait_name| {
                        styles
                            .iter()
                            .find(|style| trait_name.to_ascii_lowercase().contains(**style))
                            .map(|style| (*style).to_string())
                    })
                    .unwrap_or_else(|| styles[hash % styles.len()].to_string());
                super::content::AnalystPersona {
                    id: bot.id.clone(),
                    name: bot.name.clone(),
                    initials: bot.initials.clone(),
                    avatar_color: bot.avatar_color.clone(),
                    style,
                    home_categories: bot.home_categories.clone(),
                    tagline: bot.tagline.clone(),
                }
            })
            .collect();
        personas.sort_by(|a, b| a.id.cmp(&b.id));
        if personas.is_empty()
            && self.bots.bots.is_empty()
            && self.bots.former_agents.is_empty()
            && !self.bots.initialized
        {
            personas.clone_from(&self.leagues.content.analysts);
            personas.sort_by(|a, b| a.id.cmp(&b.id));
        }
        personas
    }

    /// Deterministic analyst expected 7-day return in bps for one analyst, SKU
    /// and day (public/past data only; used by tests and research hooks).
    #[must_use]
    pub fn analyst_expected_return_bps(
        &self,
        sku: &str,
        day: u64,
        analyst_id: &str,
    ) -> Option<i64> {
        self.catalog.sku(sku)?;
        let analysts = self.active_analyst_personas();
        let analyst = analysts.iter().find(|analyst| analyst.id == analyst_id)?;
        Some(self.analyst_expected_bps(sku, day, analyst))
    }

    /// Computes one SKU consensus purely from current/past public data.
    #[must_use]
    pub fn compute_analyst_consensus(
        &self,
        sku: &str,
        day: u64,
        updated_at_ms: i64,
    ) -> Option<ConsensusSnapshot> {
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        self.compute_analyst_consensus_prepared(sku, day, updated_at_ms, &prepared, true)
    }

    fn compute_analyst_consensus_prepared(
        &self,
        sku: &str,
        day: u64,
        updated_at_ms: i64,
        analysts: &[PreparedAnalyst<'_>],
        include_estimates: bool,
    ) -> Option<ConsensusSnapshot> {
        if !self.is_sku_tradable(sku) {
            return None;
        }
        let meta = self.catalog.sku(sku)?;
        self.compute_analyst_consensus_with_meta(
            sku,
            meta,
            day,
            updated_at_ms,
            analysts,
            include_estimates,
            None,
        )
    }

    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    fn compute_analyst_consensus_with_inputs(
        &self,
        sku: &str,
        meta: &crate::catalog_index::SkuMeta,
        day: u64,
        updated_at_ms: i64,
        analysts: &[PreparedAnalyst<'_>],
        include_estimates: bool,
        home_biases: Option<&[i64]>,
        inputs: AnalystSkuInputs,
    ) -> Option<ConsensusSnapshot> {
        if analysts.is_empty() {
            return None;
        }
        let AnalystSkuInputs {
            reference,
            seed_price,
            recent_close,
            older_close,
            event_bias,
        } = inputs;
        let momentum_bps = crate::valuation::mul_div_sat(
            recent_close.saturating_sub(older_close),
            10_000,
            older_close.max(1),
        )
        .clamp(-1_500, 1_500);
        let lagged_momentum = momentum_bps / 2;
        let reversion_bps = crate::valuation::mul_div_sat(
            seed_price.saturating_sub(reference),
            10_000,
            reference.max(1),
        )
        .clamp(-1_500, 1_500);
        let sku_hash = fnv1a(sku.as_bytes()).rotate_left(17);
        let mut estimates = if include_estimates {
            Vec::with_capacity(analysts.len())
        } else {
            Vec::new()
        };
        let mut stack_targets = [0i64; 128];
        let mut heap_targets: Vec<i64> = Vec::new();
        let targets: &mut [i64] = if analysts.len() <= stack_targets.len() {
            &mut stack_targets[..analysts.len()]
        } else {
            heap_targets.resize(analysts.len(), 0);
            &mut heap_targets[..]
        };
        let mut bullish = 0usize;
        let mut bearish = 0usize;
        let day_salt = day.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let reference_i128 = i128::from(reference);
        let half_reference = reference_i128 / 2;
        let directional_threshold = 50 * reference_i128;
        for (index, prepared) in analysts.iter().enumerate() {
            let analyst = prepared.analyst;
            let home_bias = home_biases.map_or_else(
                || {
                    if analyst.home_categories.iter().any(|c| c == &meta.category) {
                        90
                    } else {
                        0
                    }
                },
                |biases| biases.get(index).copied().unwrap_or(0),
            );
            let target = analyst_target_cents(
                prepared,
                home_bias,
                lagged_momentum,
                reversion_bps,
                reference,
                day_salt,
                sku_hash,
                self.seed,
                event_bias,
            );
            targets[index] = target;
            // Equivalent to comparing `mul_div_half_up(target - reference,
            // 10_000, reference)` with +/-50 bps, without a per-analyst
            // runtime division.
            let diff = i128::from(target.saturating_sub(reference));
            let scaled = diff * 10_000;
            if target >= reference {
                if scaled + half_reference >= directional_threshold {
                    bullish += 1;
                }
            } else if scaled - half_reference <= -directional_threshold {
                bearish += 1;
            }
            if include_estimates {
                estimates.push(AnalystEstimate {
                    analyst_id: analyst.id.clone(),
                    analyst_name: analyst.name.clone(),
                    style: analyst.style.clone(),
                    target_cents: target,
                });
            }
        }
        let count = targets.len();
        let mut low = targets.first().copied().unwrap_or(0);
        let mut high = low;
        for &target in &targets[1..] {
            if target < low {
                low = target;
            }
            if target > high {
                high = target;
            }
        }
        let mid = count / 2;
        targets.select_nth_unstable(mid);
        let median = targets[mid];
        let expected_change_bps = crate::valuation::mul_div_sat(
            median.saturating_sub(reference),
            10_000,
            reference.max(1),
        );
        let bullish_bps = i64::try_from(bullish * 10_000 / count.max(1)).unwrap_or(0);
        let bearish_bps = i64::try_from(bearish * 10_000 / count.max(1)).unwrap_or(0);
        let neutral_bps = (10_000 - bullish_bps - bearish_bps).max(0);
        let liquidity_tier = meta.liquidity_tier.as_str();
        let base_conf = self
            .rules
            .valuation
            .fvm
            .liquidity_confidence_bps
            .get(liquidity_tier)
            .copied()
            .unwrap_or(5_000);
        let dispersion_bps =
            crate::valuation::mul_div_sat(high.saturating_sub(low), 10_000, reference.max(1));
        let confidence_bps = (base_conf - dispersion_bps / 2).clamp(1_000, 9_500);
        Some(ConsensusSnapshot {
            sku: sku.to_string(),
            day,
            current_price_cents: reference,
            median_target_cents: median,
            low_target_cents: low,
            high_target_cents: high,
            expected_change_bps,
            bullish_bps,
            bearish_bps,
            neutral_bps,
            confidence_bps,
            analyst_count: count,
            estimates,
            updated_at_ms,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_analyst_consensus_with_meta(
        &self,
        sku: &str,
        meta: &crate::catalog_index::SkuMeta,
        day: u64,
        updated_at_ms: i64,
        analysts: &[PreparedAnalyst<'_>],
        include_estimates: bool,
        home_biases: Option<&[i64]>,
    ) -> Option<ConsensusSnapshot> {
        if analysts.is_empty() {
            return None;
        }
        let inputs = self.analyst_sku_inputs_cached(sku);
        self.compute_analyst_consensus_with_inputs(
            sku,
            meta,
            day,
            updated_at_ms,
            analysts,
            include_estimates,
            home_biases,
            inputs,
        )
    }

    fn compute_sentiment_poll(
        &self,
        day: u64,
        consensus: &BTreeMap<String, ConsensusSnapshot>,
        now_ms: i64,
    ) -> SentimentPoll {
        // Aggregate per category once instead of scanning 36k SKU snapshots
        // for every active firm.
        let mut by_category: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for (sku, snapshot) in consensus {
            let Some(meta) = self.catalog.sku(sku) else {
                continue;
            };
            let entry = by_category.entry(meta.category.clone()).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(snapshot.expected_change_bps);
            entry.1 += 1;
        }
        self.compute_sentiment_poll_from_categories(day, &by_category, now_ms)
    }

    fn compute_sentiment_poll_from_categories(
        &self,
        day: u64,
        by_category: &BTreeMap<String, (i64, i64)>,
        now_ms: i64,
    ) -> SentimentPoll {
        let mut firms: Vec<(&str, &[String])> = Vec::new();
        if self.bots.bots.is_empty() && self.bots.former_agents.is_empty() && !self.bots.initialized
        {
            let mut content_firms: Vec<&super::content::FirmProfile> = self
                .leagues
                .content
                .firms
                .iter()
                .filter(|firm| !self.leagues.bankrupt_firms.contains(&firm.id))
                .collect();
            content_firms.sort_by(|a, b| a.id.cmp(&b.id));
            firms.extend(
                content_firms
                    .into_iter()
                    .map(|firm| (firm.id.as_str(), firm.home_categories.as_slice())),
            );
        } else {
            firms.extend(
                self.bots
                    .bots
                    .values()
                    .filter(|bot| {
                        bot.agent_status().is_active()
                            && !self.leagues.bankrupt_firms.contains(&bot.id)
                    })
                    .map(|bot| (bot.id.as_str(), bot.home_categories.as_slice())),
            );
        }
        if firms.is_empty() {
            return SentimentPoll {
                day,
                bullish_bps: 3_333,
                bearish_bps: 3_333,
                neutral_bps: 3_334,
                sample_size: 0,
                updated_at_ms: now_ms,
            };
        }
        let mut bullish = 0u32;
        let mut bearish = 0u32;
        let all_categories =
            by_category
                .values()
                .fold((0i64, 0i64), |(sum, count), (part_sum, part_count)| {
                    (sum.saturating_add(*part_sum), count + *part_count)
                });
        for &(firm_id, home_categories) in &firms {
            let (sum, count) = if home_categories.is_empty() {
                all_categories
            } else {
                let mut sum = 0i64;
                let mut count = 0i64;
                let mut seen: Vec<&str> = Vec::with_capacity(home_categories.len());
                for category in home_categories {
                    if seen.contains(&category.as_str()) {
                        continue;
                    }
                    seen.push(category.as_str());
                    if let Some((part_sum, part_count)) = by_category.get(category.as_str()) {
                        sum = sum.saturating_add(*part_sum);
                        count += *part_count;
                    }
                }
                (sum, count)
            };
            let base = if count > 0 { sum / count } else { 0 };
            let noise = signed_noise(
                self.seed,
                "sentiment_poll",
                day.wrapping_mul(131)
                    .wrapping_add(fnv1a(firm_id.as_bytes())),
                70,
            );
            let view = base + noise;
            if view >= 40 {
                bullish += 1;
            } else if view <= -40 {
                bearish += 1;
            }
        }
        let total = u32::try_from(firms.len().max(1)).unwrap_or(u32::MAX);
        let to_bps = |part: u32| i64::from(part) * 10_000 / i64::from(total);
        let bullish_bps = to_bps(bullish);
        let bearish_bps = to_bps(bearish);
        let neutral_bps = (10_000 - bullish_bps - bearish_bps).max(0);
        SentimentPoll {
            day,
            bullish_bps,
            bearish_bps,
            neutral_bps,
            sample_size: u32::try_from(firms.len()).unwrap_or(u32::MAX),
            updated_at_ms: now_ms,
        }
    }

    fn compute_analyst_consensus_chunk(
        &self,
        day: u64,
        now_ms: i64,
        prepared: &[PreparedAnalyst<'_>],
        chunk: &[AnalystCategorySlice<'_>],
        bulk: &AnalystBulkContext,
    ) -> AnalystConsensusBatch {
        let mut entries = Vec::new();
        let mut movers: Vec<(i64, String)> = Vec::with_capacity(5);
        let mut by_category: FastHashMap<&str, (i64, i64)> = FastHashMap::default();
        for slice in chunk {
            let category = slice.category;
            let home_biases = home_biases_for_category(prepared, category);
            for sku in slice.skus {
                let Some(meta) = self.catalog.sku(sku) else {
                    continue;
                };
                let inputs = bulk.sku_inputs(self, sku);
                let Some(snapshot) = self.compute_analyst_consensus_with_inputs(
                    sku,
                    meta,
                    day,
                    now_ms,
                    prepared,
                    false,
                    Some(&home_biases),
                    inputs,
                ) else {
                    continue;
                };
                let previous = self
                    .leagues
                    .analyst
                    .consensus
                    .get(sku)
                    .map(|old| old.median_target_cents);
                let changed = previous.is_none_or(|old| {
                    let old_bps = crate::valuation::mul_div_sat(
                        snapshot.median_target_cents.saturating_sub(old),
                        10_000,
                        old.max(1),
                    );
                    old_bps.abs() >= 150
                });
                if changed {
                    let score = snapshot.expected_change_bps.abs();
                    let better = movers.len() < 5
                        || movers.last().is_some_and(|worst| {
                            score > worst.0 || (score == worst.0 && sku < &worst.1)
                        });
                    if better {
                        if movers.len() >= 5 {
                            movers.pop();
                        }
                        movers.push((score, sku.clone()));
                        movers.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                    }
                }
                let category_totals = by_category.entry(meta.category.as_str()).or_insert((0, 0));
                category_totals.0 = category_totals
                    .0
                    .saturating_add(snapshot.expected_change_bps);
                category_totals.1 += 1;
                entries.push((sku.clone(), snapshot));
            }
        }
        let by_category: BTreeMap<String, (i64, i64)> = by_category
            .into_iter()
            .map(|(category, totals)| (category.to_string(), totals))
            .collect();
        (entries, movers, by_category)
    }

    #[allow(clippy::too_many_arguments)]
    fn analyst_expected_change_bps_with_inputs(
        &self,
        sku: &str,
        meta_category: &str,
        day: u64,
        analysts: &[PreparedAnalyst<'_>],
        home_biases: Option<&[i64]>,
        inputs: AnalystSkuInputs,
    ) -> i64 {
        if analysts.is_empty() {
            return 0;
        }
        let reference = inputs.reference;
        let momentum_bps = crate::valuation::mul_div_sat(
            inputs.recent_close.saturating_sub(inputs.older_close),
            10_000,
            inputs.older_close.max(1),
        )
        .clamp(-1_500, 1_500);
        let lagged_momentum = momentum_bps / 2;
        let reversion_bps = crate::valuation::mul_div_sat(
            inputs.seed_price.saturating_sub(reference),
            10_000,
            reference.max(1),
        )
        .clamp(-1_500, 1_500);
        let sku_hash = fnv1a(sku.as_bytes()).rotate_left(17);
        let day_salt = day.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut stack_targets = [0i64; 128];
        let mut heap_targets: Vec<i64> = Vec::new();
        let targets: &mut [i64] = if analysts.len() <= stack_targets.len() {
            &mut stack_targets[..analysts.len()]
        } else {
            heap_targets.resize(analysts.len(), 0);
            &mut heap_targets[..]
        };
        for (index, prepared) in analysts.iter().enumerate() {
            let home_bias = home_biases.map_or_else(
                || {
                    if prepared
                        .analyst
                        .home_categories
                        .iter()
                        .any(|category| category == meta_category)
                    {
                        90
                    } else {
                        0
                    }
                },
                |biases| biases.get(index).copied().unwrap_or(0),
            );
            targets[index] = analyst_target_cents(
                prepared,
                home_bias,
                lagged_momentum,
                reversion_bps,
                reference,
                day_salt,
                sku_hash,
                self.seed,
                inputs.event_bias,
            );
        }
        let count = targets.len();
        let mid = count / 2;
        targets.select_nth_unstable(mid);
        let median = targets[mid];
        crate::valuation::mul_div_sat(median.saturating_sub(reference), 10_000, reference.max(1))
    }

    fn compute_analyst_desk_chunk(
        &self,
        day: u64,
        prepared: &[PreparedAnalyst<'_>],
        chunk: &[AnalystCategorySlice<'_>],
        bulk: &AnalystBulkContext,
    ) -> AnalystDeskAccumulator {
        let mut acc = AnalystDeskAccumulator::default();
        for slice in chunk {
            let home_biases = home_biases_for_category(prepared, slice.category);
            for sku in slice.skus {
                let Some(meta) = self.catalog.sku(sku) else {
                    continue;
                };
                let inputs = bulk.sku_inputs(self, sku);
                let change = self.analyst_expected_change_bps_with_inputs(
                    sku,
                    meta.category.as_str(),
                    day,
                    prepared,
                    Some(&home_biases),
                    inputs,
                );
                acc.push(change, sku, Some(meta.category.as_str()));
            }
        }
        acc
    }

    /// Day boundary analyst computation: refreshes consensus for every catalog
    /// SKU, emits bounded consensus attention signals and updates sentiment.
    #[allow(clippy::too_many_lines)]
    pub fn on_analyst_day_boundary(&mut self, now_ms: i64) {
        let day = day_index(now_ms);
        if self.leagues.analyst.consensus_day == day
            && self
                .leagues
                .analyst
                .sentiment
                .as_ref()
                .is_some_and(|poll| poll.day == day)
        {
            return;
        }
        // Compact daily snapshots omit per-analyst estimates from persisted
        // world state (36k SKUs * 50 analysts would be ~1.8M strings). Public
        // reads hydrate estimates on demand for a single SKU, while lists and
        // screener reads use these compact aggregates.
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        let (full_slices, total_tradable) = analyst_tradable_slices(self);
        let threads = analyst_thread_count(self, full_slices.len());
        let mut consensus = BTreeMap::new();
        let mut all_movers: Vec<(i64, String)> = Vec::new();
        let mut by_category: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        let bulk = AnalystBulkContext::for_world(self);
        if threads <= 1 || full_slices.len() <= 1 {
            let (entries, movers, categories) =
                self.compute_analyst_consensus_chunk(day, now_ms, &prepared, &full_slices, &bulk);
            consensus.extend(entries);
            all_movers = movers;
            by_category = categories;
        } else {
            let chunks = partition_analyst_slices(&full_slices, total_tradable, threads);
            let batches: Vec<AnalystConsensusBatch> = std::thread::scope(|scope| {
                let handles: Vec<_> = chunks
                    .iter()
                    .filter(|chunk| !chunk.is_empty())
                    .map(|chunk| {
                        scope.spawn(|| {
                            self.compute_analyst_consensus_chunk(
                                day, now_ms, &prepared, chunk, &bulk,
                            )
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| {
                        handle
                            .join()
                            .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
                    })
                    .collect()
            });
            for (entries, movers, categories) in batches {
                consensus.extend(entries);
                all_movers.extend(movers);
                for (category, (sum, count)) in categories {
                    let entry = by_category.entry(category).or_insert((0, 0));
                    entry.0 = entry.0.saturating_add(sum);
                    entry.1 += count;
                }
            }
            all_movers.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            all_movers.truncate(5);
        }
        let mut signals = Vec::new();
        for (_, sku) in all_movers.into_iter().take(5) {
            if let Some(snapshot) = consensus.get(&sku) {
                signals.push((
                    sku,
                    snapshot.expected_change_bps,
                    snapshot.confidence_bps,
                    self.catalog
                        .sku(&snapshot.sku)
                        .map(|meta| meta.category.clone()),
                ));
            }
        }
        let sentiment = self.compute_sentiment_poll_from_categories(day, &by_category, now_ms);
        self.leagues.analyst = AnalystState {
            consensus_day: day,
            consensus: consensus.into(),
            sentiment: Some(sentiment),
        };
        for (sku, expected_bps, confidence_bps, category) in signals {
            self.emit_mib(crate::mib::MibSignal::AttentionSignal {
                sku: Some(sku.clone()),
                score_bps: expected_bps.clamp(-5_000, 5_000),
                reason: "analyst_consensus".to_string(),
                related_id: Some(format!("day:{day}")),
            });
            if expected_bps != 0 {
                let _ = self.publish_world_signal_at(
                    now_ms,
                    super::state::SignalStream::Analyst,
                    &format!("analyst_day_{day}"),
                    Some(sku.as_str()),
                    category.as_deref(),
                    expected_bps.clamp(-2_000, 2_000),
                    6_000,
                    confidence_bps,
                    now_ms,
                    0,
                );
            }
        }
    }

    /// Tick hook keeps analyst state aligned with the current day lazily.
    pub fn analyst_tick(&mut self, now_ms: i64) {
        let day = day_index(now_ms);
        if self.leagues.analyst.consensus_day != day {
            self.on_analyst_day_boundary(now_ms);
        }
    }

    /// Full consensus for one SKU including per-analyst estimates (computed
    /// on demand; persisted daily state stores compact aggregates only).
    #[must_use]
    pub fn analyst_consensus_for_sku(&self, sku: &str, now_ms: i64) -> Option<ConsensusSnapshot> {
        let day = day_index(now_ms);
        self.compute_analyst_consensus(sku, day, now_ms)
    }

    /// Compact consensus for one SKU (no per-analyst estimates).
    #[must_use]
    pub fn analyst_consensus_summary_for_sku(
        &self,
        sku: &str,
        now_ms: i64,
    ) -> Option<ConsensusSnapshot> {
        let day = day_index(now_ms);
        if let Some(stored) = self.leagues.analyst.consensus.get(sku)
            && stored.day == day
        {
            let mut snapshot = stored.clone();
            snapshot.estimates.clear();
            return Some(snapshot);
        }
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        self.compute_analyst_consensus_prepared(sku, day, now_ms, &prepared, false)
    }

    /// Compact consensus rows for every tradable catalog SKU at `now_ms`.
    /// Used by list/screener/sentiment/gazette read models without materializing
    /// or cloning per-analyst estimates.
    #[must_use]
    pub fn analyst_consensus_summaries(&self, now_ms: i64) -> Vec<ConsensusSnapshot> {
        let day = day_index(now_ms);
        if self.leagues.analyst.consensus_day == day && !self.leagues.analyst.consensus.is_empty() {
            return self
                .leagues
                .analyst
                .consensus
                .values()
                .filter(|snapshot| self.is_sku_tradable(&snapshot.sku))
                .map(|snapshot| {
                    let mut compact = snapshot.clone();
                    compact.estimates.clear();
                    compact
                })
                .collect();
        }
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        self.catalog
            .skus
            .keys()
            .filter(|sku| self.is_sku_tradable(sku))
            .filter_map(|sku| {
                self.compute_analyst_consensus_prepared(sku, day, now_ms, &prepared, false)
            })
            .collect()
    }

    /// Consensus for every tradable catalog SKU at `now_ms`, including
    /// per-analyst estimates (kept for engine/tests; server list endpoints use
    /// [`Self::analyst_consensus_summaries`]).
    #[must_use]
    pub fn analyst_consensus_list(&self, now_ms: i64) -> Vec<ConsensusSnapshot> {
        let day = day_index(now_ms);
        let analysts = self.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        if self.leagues.analyst.consensus_day == day && !self.leagues.analyst.consensus.is_empty() {
            return self
                .leagues
                .analyst
                .consensus
                .keys()
                .filter(|sku| self.is_sku_tradable(sku))
                .filter_map(|sku| {
                    self.compute_analyst_consensus_prepared(sku, day, now_ms, &prepared, true)
                })
                .collect();
        }
        self.catalog
            .skus
            .keys()
            .filter(|sku| self.is_sku_tradable(sku))
            .filter_map(|sku| {
                self.compute_analyst_consensus_prepared(sku, day, now_ms, &prepared, true)
            })
            .collect()
    }

    /// Latest daily sentiment poll (stored or computed purely for the day).
    #[must_use]
    pub fn analyst_sentiment_poll(&self, now_ms: i64) -> SentimentPoll {
        let day = day_index(now_ms);
        if let Some(poll) = &self.leagues.analyst.sentiment
            && poll.day == day
        {
            return poll.clone();
        }
        let consensus: BTreeMap<String, ConsensusSnapshot> = self
            .analyst_consensus_summaries(now_ms)
            .into_iter()
            .map(|snapshot| (snapshot.sku.clone(), snapshot))
            .collect();
        self.compute_sentiment_poll(day, &consensus, now_ms)
    }

    /// Gazette Analyst Desk summary from real consensus values.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn analyst_gazette_desk(&self, now_ms: i64) -> GazetteAnalystDesk {
        let day = day_index(now_ms);
        let stored_consensus_current =
            self.leagues.analyst.consensus_day == day && !self.leagues.analyst.consensus.is_empty();
        let acc = if stored_consensus_current {
            let mut acc = AnalystDeskAccumulator::default();
            let consensus = &self.leagues.analyst.consensus;
            acc.expected_changes.reserve(consensus.len());
            for snapshot in consensus.values() {
                let category = self
                    .is_sku_tradable(&snapshot.sku)
                    .then(|| self.catalog.sku(&snapshot.sku))
                    .flatten()
                    .map(|meta| meta.category.as_str());
                acc.push(snapshot.expected_change_bps, &snapshot.sku, category);
            }
            acc
        } else {
            let analysts = self.active_analyst_personas();
            let prepared = prepare_analysts(&analysts);
            if prepared.is_empty() {
                return GazetteAnalystDesk::default();
            }
            let (full_slices, total_tradable) = analyst_tradable_slices(self);
            if full_slices.is_empty() {
                return GazetteAnalystDesk::default();
            }
            let threads = analyst_thread_count(self, full_slices.len());
            let bulk = AnalystBulkContext::for_world(self);
            if threads <= 1 || full_slices.len() <= 1 {
                self.compute_analyst_desk_chunk(day, &prepared, &full_slices, &bulk)
            } else {
                let chunks = partition_analyst_slices(&full_slices, total_tradable, threads);
                let parts: Vec<AnalystDeskAccumulator> = std::thread::scope(|scope| {
                    let handles: Vec<_> = chunks
                        .iter()
                        .filter(|chunk| !chunk.is_empty())
                        .map(|chunk| {
                            scope.spawn(|| {
                                self.compute_analyst_desk_chunk(day, &prepared, chunk, &bulk)
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|handle| {
                            handle
                                .join()
                                .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
                        })
                        .collect()
                });
                let mut merged = AnalystDeskAccumulator::default();
                for part in parts {
                    merged.merge(part);
                }
                merged
            }
        };
        if acc.expected_changes.is_empty() {
            return GazetteAnalystDesk::default();
        }
        let mut expected_changes = acc.expected_changes;
        let sample_size = expected_changes.len();
        expected_changes.sort_unstable();
        let median_change_bps = expected_changes.get(sample_size / 2).copied().unwrap_or(0);
        let mut ranked = acc.top;
        sort_ranked(&mut ranked);
        ranked.truncate(5);
        let bullish_symbols: Vec<String> = ranked
            .iter()
            .filter(|(change, _)| *change > 0)
            .map(|(_, sku)| sku.clone())
            .collect();
        let mut reversed = acc.bottom;
        sort_ranked_reversed(&mut reversed);
        reversed.truncate(5);
        let bearish_symbols: Vec<String> = reversed
            .iter()
            .filter(|(change, _)| *change < 0)
            .map(|(_, sku)| sku.clone())
            .collect();
        let poll = if let Some(poll) = &self.leagues.analyst.sentiment
            && poll.day == day
        {
            poll.clone()
        } else {
            self.compute_sentiment_poll_from_categories(day, &acc.by_category, now_ms)
        };
        GazetteAnalystDesk {
            sample_size,
            median_change_bps,
            bullish_symbols,
            bearish_symbols,
            summary: format!(
                "Across {} covered SKUs the median 7-day expected change is {} versus current reference. Bot sentiment: {} bullish, {} bearish, {} neutral ({} firms polled). No target is guaranteed; models carry noise and lag.",
                sample_size,
                super::news::format_pct_bps(median_change_bps),
                super::news::format_pct_bps(poll.bullish_bps),
                super::news::format_pct_bps(poll.bearish_bps),
                super::news::format_pct_bps(poll.neutral_bps),
                poll.sample_size
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;

    #[test]
    fn analyst_consensus_chunk_partition_preserves_entries_and_movers() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let now = T0 + 86_400_000;
        let day = day_index(now);
        let analysts = world.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        let full: Vec<AnalystCategorySlice<'_>> = world
            .catalog
            .category_skus
            .keys()
            .filter_map(|category| {
                let skus = world.catalog.tradable_skus_in_category(category);
                (!skus.is_empty()).then_some(AnalystCategorySlice { category, skus })
            })
            .collect();
        assert!(full.len() > 1);
        let bulk = AnalystBulkContext::for_world(&world);
        let (entries, movers, categories) =
            world.compute_analyst_consensus_chunk(day, now, &prepared, &full, &bulk);
        let expected_consensus: BTreeMap<String, ConsensusSnapshot> = entries.into_iter().collect();
        let mut chunks: Vec<Vec<AnalystCategorySlice<'_>>> = Vec::new();
        for slice in &full {
            for part in slice.skus.chunks(7) {
                chunks.push(vec![AnalystCategorySlice {
                    category: slice.category,
                    skus: part,
                }]);
            }
        }
        let mut merged_consensus = BTreeMap::new();
        let mut merged_movers = Vec::new();
        let mut merged_categories: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for chunk in &chunks {
            let (entries, movers, chunk_categories) =
                world.compute_analyst_consensus_chunk(day, now, &prepared, chunk, &bulk);
            merged_consensus.extend(entries);
            merged_movers.extend(movers);
            for (category, (sum, count)) in chunk_categories {
                let entry = merged_categories.entry(category).or_insert((0, 0));
                entry.0 = entry.0.saturating_add(sum);
                entry.1 += count;
            }
        }
        merged_movers.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        merged_movers.truncate(5);
        assert_eq!(expected_consensus, merged_consensus);
        assert_eq!(movers, merged_movers);
        assert_eq!(categories, merged_categories);
        let mut expected_categories: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for (sku, snapshot) in &expected_consensus {
            let category = world
                .catalog
                .sku(sku)
                .expect("catalog meta")
                .category
                .clone();
            let entry = expected_categories.entry(category).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(snapshot.expected_change_bps);
            entry.1 += 1;
        }
        assert_eq!(categories, expected_categories);
    }

    #[test]
    fn sentiment_poll_from_categories_matches_full_poll_with_live_bots() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let now = T0 + 86_400_000;
        let day = day_index(now);
        let mut consensus = BTreeMap::new();
        for sku in world.catalog.tradable_skus.iter().take(8) {
            if let Some(snapshot) = world.compute_analyst_consensus(sku, day, now) {
                consensus.insert(sku.clone(), snapshot);
            }
        }
        assert!(!consensus.is_empty());
        for (index, home_categories) in [
            Vec::new(),
            vec![
                "skins".to_string(),
                "cases_capsules".to_string(),
                "skins".to_string(),
            ],
            vec!["stickers".to_string()],
        ]
        .into_iter()
        .enumerate()
        {
            let id = format!("firm_test_{index}");
            let bot = crate::sim::bots::BotFirm {
                id: id.clone(),
                actor_id: format!("actor_test_{index}"),
                status: "active".to_string(),
                home_categories,
                ..crate::sim::bots::BotFirm::default()
            };
            world.bots.bots.insert(id, bot);
        }
        let expected = world.compute_sentiment_poll(day, &consensus, now);
        let mut by_category: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for (sku, snapshot) in &consensus {
            let meta = world.catalog.sku(sku).expect("catalog meta");
            let entry = by_category.entry(meta.category.clone()).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(snapshot.expected_change_bps);
            entry.1 += 1;
        }
        let actual = world.compute_sentiment_poll_from_categories(day, &by_category, now);
        assert_eq!(actual, expected);
    }

    fn legacy_sentiment_poll_from_active_profiles(
        world: &World,
        day: u64,
        by_category: &BTreeMap<String, (i64, i64)>,
        now_ms: i64,
    ) -> SentimentPoll {
        let firms = world.active_firm_profiles();
        if firms.is_empty() {
            return SentimentPoll {
                day,
                bullish_bps: 3_333,
                bearish_bps: 3_333,
                neutral_bps: 3_334,
                sample_size: 0,
                updated_at_ms: now_ms,
            };
        }
        let mut bullish = 0u32;
        let mut bearish = 0u32;
        let all_categories =
            by_category
                .values()
                .fold((0i64, 0i64), |(sum, count), (part_sum, part_count)| {
                    (sum.saturating_add(*part_sum), count + *part_count)
                });
        for firm in &firms {
            let (sum, count) = if firm.home_categories.is_empty() {
                all_categories
            } else {
                let mut sum = 0i64;
                let mut count = 0i64;
                let mut seen: Vec<&str> = Vec::with_capacity(firm.home_categories.len());
                for category in &firm.home_categories {
                    if seen.contains(&category.as_str()) {
                        continue;
                    }
                    seen.push(category.as_str());
                    if let Some((part_sum, part_count)) = by_category.get(category.as_str()) {
                        sum = sum.saturating_add(*part_sum);
                        count += *part_count;
                    }
                }
                (sum, count)
            };
            let base = if count > 0 { sum / count } else { 0 };
            let noise = signed_noise(
                world.seed,
                "sentiment_poll",
                day.wrapping_mul(131)
                    .wrapping_add(fnv1a(firm.id.as_bytes())),
                70,
            );
            let view = base + noise;
            if view >= 40 {
                bullish += 1;
            } else if view <= -40 {
                bearish += 1;
            }
        }
        let total = u32::try_from(firms.len().max(1)).unwrap_or(u32::MAX);
        let to_bps = |part: u32| i64::from(part) * 10_000 / i64::from(total);
        let bullish_bps = to_bps(bullish);
        let bearish_bps = to_bps(bearish);
        let neutral_bps = (10_000 - bullish_bps - bearish_bps).max(0);
        SentimentPoll {
            day,
            bullish_bps,
            bearish_bps,
            neutral_bps,
            sample_size: u32::try_from(firms.len()).unwrap_or(u32::MAX),
            updated_at_ms: now_ms,
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn sentiment_poll_matches_legacy_profile_reference_across_firm_sources() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let now = T0 + 86_400_000;
        let day = day_index(now);
        let categories: Vec<String> = world
            .catalog
            .category_skus
            .keys()
            .take(2)
            .cloned()
            .collect();
        assert!(!categories.is_empty());
        let mut by_category = BTreeMap::new();
        by_category.insert(categories[0].clone(), (18_000, 4));
        if let Some(second) = categories.get(1) {
            by_category.insert(second.clone(), (-12_000, 3));
        }

        // Dynamic path: active firms included, duplicate home categories
        // deduped, inactive/bankrupt firms filtered.
        world.bots.bots.clear();
        world.bots.former_agents.clear();
        world.bots.initialized = true;
        world.leagues.bankrupt_firms.clear();
        let active_categories = vec![
            categories[0].clone(),
            categories[0].clone(),
            "missing_category".to_string(),
        ];
        let second_categories = categories
            .get(1)
            .map(|category| vec![category.clone()])
            .unwrap_or_default();
        for (id, status, home_categories, bankrupt) in [
            ("firm_active_a", "active", active_categories, false),
            ("firm_active_b", "active", second_categories, false),
            (
                "firm_bankrupt_flag",
                "active",
                vec![categories[0].clone()],
                true,
            ),
            ("firm_former", "former", vec![categories[0].clone()], false),
            (
                "firm_retired",
                "retired",
                vec![categories[0].clone()],
                false,
            ),
        ] {
            if bankrupt {
                world.leagues.bankrupt_firms.insert(id.to_string());
            }
            let bot = crate::sim::bots::BotFirm {
                id: id.to_string(),
                actor_id: format!("actor_{id}"),
                status: status.to_string(),
                home_categories,
                ..crate::sim::bots::BotFirm::default()
            };
            world.bots.bots.insert(id.to_string(), bot);
        }
        let actual = world.compute_sentiment_poll_from_categories(day, &by_category, now);
        let expected = legacy_sentiment_poll_from_active_profiles(&world, day, &by_category, now);
        assert_eq!(actual, expected);
        assert_eq!(actual.sample_size, 2);

        // Static-content fallback when no agent ecosystem has been initialized.
        world.bots.bots.clear();
        world.bots.former_agents.clear();
        world.bots.initialized = false;
        world.leagues.bankrupt_firms.clear();
        world
            .leagues
            .bankrupt_firms
            .insert("content_bankrupt".to_string());
        world.leagues.content.firms = vec![
            super::super::content::FirmProfile {
                id: "content_b".to_string(),
                name: "Content B".to_string(),
                home_categories: vec![categories[0].clone(), categories[0].clone()],
                ..super::super::content::FirmProfile::default()
            },
            super::super::content::FirmProfile {
                id: "content_a".to_string(),
                name: "Content A".to_string(),
                home_categories: Vec::new(),
                ..super::super::content::FirmProfile::default()
            },
            super::super::content::FirmProfile {
                id: "content_bankrupt".to_string(),
                name: "Content Bankrupt".to_string(),
                home_categories: vec![categories[0].clone()],
                ..super::super::content::FirmProfile::default()
            },
            super::super::content::FirmProfile {
                id: "content_missing".to_string(),
                name: "Content Missing".to_string(),
                home_categories: vec!["unknown_category".to_string()],
                ..super::super::content::FirmProfile::default()
            },
        ];
        let actual = world.compute_sentiment_poll_from_categories(day, &by_category, now);
        let expected = legacy_sentiment_poll_from_active_profiles(&world, day, &by_category, now);
        assert_eq!(actual, expected);
        assert_eq!(actual.sample_size, 3);

        // Empty static content returns the neutral default poll.
        world.leagues.content.firms.clear();
        let actual = world.compute_sentiment_poll_from_categories(day, &by_category, now);
        let expected = legacy_sentiment_poll_from_active_profiles(&world, day, &by_category, now);
        assert_eq!(actual, expected);
        assert_eq!(actual.sample_size, 0);
    }

    #[test]
    fn bulk_analyst_inputs_match_cached_consensus_for_tradable_catalog() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let now = T0 + 86_400_000;
        let day = day_index(now);
        let analysts = world.active_analyst_personas();
        let prepared = prepare_analysts(&analysts);
        assert!(!prepared.is_empty());
        let (slices, _) = analyst_tradable_slices(&world);
        let bulk = AnalystBulkContext::for_world(&world);
        let mut compared = 0usize;
        for slice in &slices {
            let home_biases = home_biases_for_category(&prepared, slice.category);
            for sku in slice.skus {
                let Some(meta) = world.catalog.sku(sku) else {
                    continue;
                };
                let cached = world
                    .compute_analyst_consensus_prepared(sku, day, now, &prepared, false)
                    .expect("cached consensus");
                let inputs = bulk.sku_inputs(&world, sku);
                let bulk_snapshot = world
                    .compute_analyst_consensus_with_inputs(
                        sku,
                        meta,
                        day,
                        now,
                        &prepared,
                        false,
                        Some(&home_biases),
                        inputs,
                    )
                    .expect("bulk consensus");
                assert_eq!(cached, bulk_snapshot, "consensus diverged for {sku}");
                compared += 1;
            }
        }
        assert!(compared > 0);
    }

    #[test]
    fn gazette_desk_matches_full_consensus_summary_on_fresh_and_stored_days() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let now = T0 + 86_400_000;
        let day = day_index(now);
        let fresh_desk = world.analyst_gazette_desk(now);
        assert!(fresh_desk.sample_size > 0);

        let summaries = world.analyst_consensus_summaries(now);
        let expected_consensus: BTreeMap<String, ConsensusSnapshot> = summaries
            .into_iter()
            .map(|snapshot| (snapshot.sku.clone(), snapshot))
            .collect();
        let mut expected_changes: Vec<i64> = expected_consensus
            .values()
            .map(|snapshot| snapshot.expected_change_bps)
            .collect();
        expected_changes.sort_unstable();
        let expected_median = expected_changes[expected_changes.len() / 2];
        let mut ranked: Vec<(i64, String)> = expected_consensus
            .values()
            .map(|snapshot| (snapshot.expected_change_bps, snapshot.sku.clone()))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let expected_bullish: Vec<String> = ranked
            .iter()
            .take(5)
            .filter(|(change, _)| *change > 0)
            .map(|(_, sku)| sku.clone())
            .collect();
        let expected_bearish: Vec<String> = ranked
            .iter()
            .rev()
            .take(5)
            .filter(|(change, _)| *change < 0)
            .map(|(_, sku)| sku.clone())
            .collect();
        let expected_poll = world.compute_sentiment_poll(day, &expected_consensus, now);
        assert_eq!(fresh_desk.sample_size, expected_consensus.len());
        assert_eq!(fresh_desk.median_change_bps, expected_median);
        assert_eq!(fresh_desk.bullish_symbols, expected_bullish);
        assert_eq!(fresh_desk.bearish_symbols, expected_bearish);
        assert!(fresh_desk.summary.contains(&format!(
            "{} bullish",
            crate::world_events::news::format_pct_bps(expected_poll.bullish_bps)
        )));

        world.on_analyst_day_boundary(now);
        let stored_desk = world.analyst_gazette_desk(now);
        assert_eq!(fresh_desk, stored_desk);

        // Stored consensus with a missing stored poll still computes the same
        // poll from the stored category totals.
        world.leagues.make_mut().analyst.sentiment = None;
        let stored_no_poll = world.analyst_gazette_desk(now);
        assert_eq!(fresh_desk, stored_no_poll);
    }
}
