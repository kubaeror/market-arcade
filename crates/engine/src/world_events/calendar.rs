//! World calendar helpers: known schedule, macro/regime summaries and the
//! deterministic V730 index snapshot used by the newsroom and Gazette.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::state::{
    IndexSummary, KnownEventView, LeagueSeasonRecord, WorldEvent, WorldEventsState,
};
use crate::progression::time::{
    DAY_MS, WEEK_DAYS, day_index, day_start_ms, is_weekend, ms_into_day, rotation_end_ms,
    rotation_index, season_end_ms, season_index, season_start_ms, week_index, week_start_ms,
    weekday_index,
};
use crate::valuation::mul_div_sat;
use crate::world::World;

/// Idle world event tick length in game milliseconds (12 game hours).
pub const DIRECTOR_SLOT_MS: i64 = 43_200_000;

/// Current world week number relative to world creation (1-based).
#[must_use]
pub fn world_week_number(state: &WorldEventsState, week: u64) -> u64 {
    week.saturating_sub(state.epoch_week_index)
        .saturating_add(1)
}

impl World {
    /// Current scheduled/known world event occurrences (pure, computed from
    /// the content templates and `now_ms`).
    #[must_use]
    pub fn known_world_events(&self, now_ms: i64) -> Vec<KnownEventView> {
        let mut out = Vec::new();
        for template in &self.world_events.content.world_events {
            if template.period_days <= 0 {
                continue;
            }
            let period = template.period_days.saturating_mul(DAY_MS).max(1);
            let offset = template.offset_days.saturating_mul(DAY_MS);
            let index = now_ms.saturating_sub(offset).div_euclid(period);
            let mut start = index.saturating_mul(period).saturating_add(offset);
            let duration = template.duration_ms.max(1);
            if now_ms >= start.saturating_add(duration) {
                start = start.saturating_add(period);
            }
            let end = start.saturating_add(duration);
            out.push(KnownEventView {
                template_id: template.id.clone(),
                kind: template.kind.clone(),
                name: template.name.clone(),
                description: template.description.clone(),
                starts_at_ms: start,
                ends_at_ms: end,
                active: now_ms >= start && now_ms < end,
                period_days: template.period_days,
                offset_days: template.offset_days,
                related_skus: Vec::new(),
            });
        }
        out
    }

    /// Active scheduled world event kinds at `now_ms` (pure).
    #[must_use]
    pub fn active_scheduled_world_kinds(&self, now_ms: i64) -> BTreeSet<String> {
        let mut kinds = BTreeSet::new();
        for template in &self.world_events.content.world_events {
            if template.period_days <= 0 {
                continue;
            }
            let period = template.period_days.saturating_mul(DAY_MS).max(1);
            let offset = template.offset_days.saturating_mul(DAY_MS);
            let index = now_ms.saturating_sub(offset).div_euclid(period);
            let mut start = index.saturating_mul(period).saturating_add(offset);
            let duration = template.duration_ms.max(1);
            if now_ms >= start.saturating_add(duration) {
                start = start.saturating_add(period);
            }
            let end = start.saturating_add(duration);
            if now_ms >= start && now_ms < end {
                kinds.insert(template.kind.clone());
            }
        }
        kinds
    }

    /// Active event instance views including known schedule entries.
    #[must_use]
    pub fn active_event_instances(&self, now_ms: i64) -> Vec<WorldEvent> {
        self.world_events
            .events
            .iter()
            .filter(|event| event.is_active(now_ms))
            .cloned()
            .collect()
    }

    /// Combined active event kinds (scheduled world events + active flash and
    /// macro instances), sorted and deduplicated.
    #[must_use]
    pub fn current_active_event_kinds(&self, now_ms: i64) -> Vec<String> {
        let mut kinds = self.active_scheduled_world_kinds(now_ms);
        for event in self
            .world_events
            .events
            .iter()
            .filter(|event| event.is_active(now_ms))
        {
            kinds.insert(event.kind.clone());
        }
        kinds.into_iter().collect()
    }

    /// Day/week/rotation indices at `now_ms`.
    #[must_use]
    pub fn calendar_day(&self, now_ms: i64) -> u64 {
        day_index(now_ms)
    }

    /// Week index at `now_ms`.
    #[must_use]
    pub fn calendar_week(&self, now_ms: i64) -> u64 {
        week_index(now_ms)
    }

    /// Next daily reset timestamp (milliseconds) after `now_ms`.
    #[must_use]
    pub fn next_day_boundary_ms(&self, now_ms: i64) -> i64 {
        day_start_ms(now_ms).saturating_add(DAY_MS)
    }

    /// Next weekly reset timestamp (milliseconds) after `now_ms`.
    #[must_use]
    pub fn next_week_boundary_ms(&self, now_ms: i64) -> i64 {
        week_start_ms(now_ms).saturating_add(DAY_MS.saturating_mul(WEEK_DAYS))
    }

    /// Current Armory rotation index.
    #[must_use]
    pub fn current_armory_rotation_index(&self, now_ms: i64) -> u32 {
        rotation_index(now_ms, self.rules.armory.rotation_weeks)
    }

    /// End of the current Armory rotation.
    #[must_use]
    pub fn current_armory_rotation_end_ms(&self, now_ms: i64) -> i64 {
        rotation_end_ms(
            rotation_index(now_ms, self.rules.armory.rotation_weeks),
            self.rules.armory.rotation_weeks,
        )
    }

    /// Next upcoming operation/content-update boundary from the calendar.
    #[must_use]
    pub fn next_operation_start_ms(&self, now_ms: i64) -> Option<i64> {
        self.known_world_events(now_ms)
            .into_iter()
            .find(|event| event.kind == "content_update")
            .map(|event| event.starts_at_ms)
    }

    /// Next upcoming major boundary from the calendar.
    #[must_use]
    pub fn next_major_start_ms(&self, now_ms: i64) -> Option<i64> {
        self.known_world_events(now_ms)
            .into_iter()
            .find(|event| event.kind == "major")
            .map(|event| event.starts_at_ms)
    }

    /// Deterministic index-regime classifier used by the event director and
    /// newsroom before Task 11 owns the full regime state.
    #[must_use]
    pub fn market_regime_label(&self) -> &'static str {
        let summary = self.market_index_summary(self.world_time_ms);
        regime_for(summary.change_24h_bps, summary.breadth_bps)
    }

    /// Deterministic V730 index snapshot derived from the market anchor
    /// universe (base 1000.00 at `1_000_000` micros).
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub(crate) fn market_skus_by_liquidity_tier(&self) -> std::borrow::Cow<'_, [String]> {
        if !self.market.index_universe.is_empty() {
            return std::borrow::Cow::Borrowed(&self.market.index_universe);
        }
        let mut tagged: Vec<(u8, String)> = self
            .market
            .skus
            .keys()
            .map(|sku| {
                let tier = match self.catalog.sku(sku).map(|m| m.liquidity_tier.as_str()) {
                    Some("high") => 0,
                    Some("medium") => 1,
                    _ => 2,
                };
                (tier, sku.clone())
            })
            .collect();
        tagged.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        std::borrow::Cow::Owned(tagged.into_iter().map(|(_, sku)| sku).collect())
    }

    #[allow(clippy::too_many_lines)]
    pub fn market_index_summary(&self, now_ms: i64) -> IndexSummary {
        let sku_ids = self.market_skus_by_liquidity_tier();
        self.market_index_summary_with_skus(now_ms, sku_ids.as_ref())
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn market_index_summary_with_skus(
        &self,
        now_ms: i64,
        sku_ids: &[String],
    ) -> IndexSummary {
        let mut sum_seed = 0i128;
        let mut sum_fvm = 0i128;
        let mut above = 0u64;
        let mut counted = 0u64;
        let mut change_24h_weighted = 0i128;
        let mut change_7d_weighted = 0i128;
        let mut change_7d_seed_weight = 0i128;
        for sku in sku_ids {
            let Ok(derived) = self.derived_market_state(sku) else {
                continue;
            };
            let seed = derived.anchor_cents.max(1);
            let fvm = derived.fvm_cents.max(1);
            sum_seed += i128::from(seed);
            sum_fvm += i128::from(fvm);
            counted += 1;
            if fvm >= seed {
                above += 1;
            }
            let state = self.market.skus.get(sku);
            let previous = state
                .and_then(|state| {
                    state
                        .daily_candles
                        .iter()
                        .rev()
                        .find(|candle| candle.start_ms < now_ms.saturating_sub(DAY_MS))
                        .map(|candle| candle.close_cents.max(1))
                })
                .unwrap_or_else(|| {
                    self.derived_market_state_at_world_time(sku, now_ms.saturating_sub(DAY_MS))
                        .map_or(seed, |old| old.reference_cents.max(1))
                });
            let change_bps =
                crate::valuation::mul_div_sat(fvm.saturating_sub(previous), 10_000, previous);
            change_24h_weighted += i128::from(change_bps) * i128::from(seed);
            let previous_7d = state
                .and_then(|state| {
                    state
                        .daily_candles
                        .iter()
                        .rev()
                        .find(|candle| candle.start_ms < now_ms.saturating_sub(7 * DAY_MS))
                        .map(|candle| candle.close_cents.max(1))
                })
                .unwrap_or_else(|| {
                    self.derived_market_state_at_world_time(sku, now_ms.saturating_sub(7 * DAY_MS))
                        .map_or(seed, |old| old.reference_cents.max(1))
                });
            let change_7d =
                crate::valuation::mul_div_sat(fvm.saturating_sub(previous_7d), 10_000, previous_7d);
            change_7d_weighted += i128::from(change_7d) * i128::from(seed);
            change_7d_seed_weight += i128::from(seed);
        }
        let index_value_micros = if sum_seed > 0 {
            i64::try_from((1_000_000i128 * sum_fvm) / sum_seed).unwrap_or(1_000_000)
        } else {
            1_000_000
        };
        let change_24h_bps = if sum_seed > 0 {
            i64::try_from(change_24h_weighted / sum_seed).unwrap_or(0)
        } else {
            0
        };
        let change_7d_bps = if change_7d_seed_weight > 0 {
            i64::try_from(change_7d_weighted / change_7d_seed_weight).unwrap_or(0)
        } else {
            0
        };
        let breadth_bps = if counted > 0 {
            i64::try_from(i128::from(above) * 10_000 / i128::from(counted)).unwrap_or(5_000)
        } else {
            5_000
        };
        let cutoff = now_ms.saturating_sub(DAY_MS);
        let volume_gross_cents = self.regime_tape_total_volume(now_ms, cutoff);
        IndexSummary {
            index_value_micros,
            change_24h_bps,
            change_7d_bps,
            breadth_bps,
            volume_gross_cents,
            regime: regime_for(change_24h_bps, breadth_bps).to_string(),
        }
    }

    /// Formats the current game week/day label for plain-text news.
    #[must_use]
    pub fn world_calendar_label(&self, now_ms: i64) -> String {
        let week = world_week_number(&self.world_events, week_index(now_ms));
        let day = day_index(now_ms) % 7 + 1;
        format!("Week {week}, Day {day}")
    }
}

/// Maximum stable timezone-independent activity multiplier (5x).
pub const MAX_ACTIVITY_MULTIPLIER_BPS: i64 =
    domain::content::config::MAX_CALENDAR_MULTIPLIER_BPS.cast_signed();
/// Game-hour start of the deterministic peak bucket window (18:00).
const PEAK_START_HOUR: u32 = 18;
/// Game-hour end (exclusive) of the deterministic peak bucket window (23:00).
const PEAK_END_HOUR: u32 = 23;
/// Bounded number of active campaign titles exposed in calendar views.
const MAX_ACTIVE_CAMPAIGNS_VIEW: usize = 8;
/// Bounded number of active event kinds exposed in calendar views.
const MAX_ACTIVE_EVENTS_VIEW: usize = 16;
/// Fixed deterministic season rotation pool (rotation index modulo 4).
pub const SEASON_ROTATIONS: [&str; 4] = [
    "Spring Tide",
    "Summer Surge",
    "Autumn Rebalance",
    "Winter Vault",
];
const SEASON_THEMES: [&str; 6] = [
    "Liquidity Awakening",
    "Capsule Fever",
    "Collector's Gambit",
    "Vault Renaissance",
    "Sticker Mania",
    "Trade-Up Revival",
];
const SEASON_CAMPAIGNS: [&str; 6] = [
    "Season Opening",
    "Inventory Rebalance",
    "Vault Spotlight",
    "Case Rush",
    "Sticker Festival",
    "Final Stretch",
];

/// One deterministic daily activity burst window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CalendarBurstView {
    /// Slot ordinal within the day (`0` baseline first, then event/campaign).
    pub slot_index: u8,
    /// Deterministic burst origin: `baseline`, `event` or `campaign`.
    pub reason: String,
    /// Burst window start in game milliseconds.
    pub starts_at_ms: i64,
    /// Burst window end (exclusive) in game milliseconds.
    pub ends_at_ms: i64,
    /// Additive activity bonus in bps bounded by the configured peak delta.
    pub bonus_bps: i64,
}

/// Deterministic season/rotation narrative metadata for leagues and calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SeasonMetadataView {
    pub season_index: u64,
    /// Season rotation (`0..4`) fixed from the season index.
    pub rotation_index: u64,
    /// Rotation display title.
    pub rotation: String,
    /// Deterministic season title (rotation + season number).
    pub title: String,
    /// Deterministic season theme.
    pub theme: String,
    /// Deterministic season campaign label.
    pub campaign: String,
    /// Season length in game days.
    pub season_days: u64,
    /// Inclusive start game day index.
    pub start_day_index: u64,
    /// Exclusive end game day index.
    pub end_day_index: u64,
    /// Season start game time in ms.
    pub start_ms: i64,
    /// Season end (exclusive) game time in ms.
    pub end_ms: i64,
}

/// League season narrative view with completion/champion metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SeasonNarrativeView {
    pub season_index: u64,
    pub rotation_index: u64,
    pub rotation: String,
    pub title: String,
    pub theme: String,
    pub campaign: String,
    pub season_days: u64,
    pub start_day_index: u64,
    pub end_day_index: u64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub completed: bool,
    pub completed_at_ms: Option<i64>,
    pub champion_headline: Option<String>,
}

/// Pure deterministic calendar/seasonality read model at `now_ms`.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CalendarActivityView {
    pub enabled: bool,
    pub now_ms: i64,
    pub day_index: u64,
    /// Monday = 0 .. Sunday = 6 from the fixed game epoch.
    pub weekday_index: u8,
    pub is_weekend: bool,
    /// Current time bucket (`0..buckets_per_day`).
    pub bucket_index: u8,
    pub buckets_per_day: u8,
    /// Whether the current bucket is inside the 18:00-22:59 peak window.
    pub is_peak: bool,
    pub season_index: u64,
    pub season_day: u64,
    pub season_days: u64,
    /// Season wave in `-10000..=10000` bps.
    pub season_phase_bps: i64,
    pub season_multiplier_bps: i64,
    pub day_multiplier_bps: i64,
    pub bucket_multiplier_bps: i64,
    /// Generic multiplier from season/day/bucket + campaign windows (no burst).
    pub base_activity_multiplier_bps: i64,
    /// Generic multiplier including any active burst bonus.
    pub activity_multiplier_bps: i64,
    pub campaign_active: bool,
    pub active_campaigns: Vec<String>,
    pub active_event_kinds: Vec<String>,
    pub bursts_today: u8,
    pub max_bursts_per_day: u8,
    pub active_burst: Option<CalendarBurstView>,
    pub burst_actions_cap: u32,
    pub archetype_multipliers_bps: BTreeMap<String, i64>,
    pub venue_multipliers_bps: BTreeMap<String, i64>,
    /// Stable schedule fingerprint independent of host timezone/speed/batch.
    pub schedule_fingerprint: String,
}

#[derive(Debug, Clone)]
struct BurstSlot {
    slot_index: u8,
    reason: &'static str,
    starts_at_ms: i64,
    ends_at_ms: i64,
}

#[derive(Debug, Clone, Copy)]
struct CalendarFactors {
    is_weekend: bool,
    is_peak: bool,
    season_multiplier_bps: i64,
    day_multiplier_bps: i64,
    bucket_multiplier_bps: i64,
    campaign_bonus_bps: i64,
    burst_bonus_bps: i64,
}

/// Archetype sensitivity weights:
/// `[weekday, weekend, offpeak, peak, campaign, burst, season]` in bps
/// around neutral 10 000. Overrides from config are applied separately.
fn archetype_sensitivity_bps(archetype: &str) -> [i64; 7] {
    match archetype {
        "market_maker" => [10_000, 7_000, 9_000, 7_500, 7_000, 7_000, 9_000],
        "flipper" => [10_000, 9_500, 9_500, 9_500, 9_000, 9_000, 10_000],
        "sniper" => [10_000, 9_000, 9_500, 9_500, 8_500, 9_000, 10_000],
        "collector_fund" => [10_000, 11_000, 10_000, 10_500, 14_000, 12_000, 11_000],
        "whale" => [10_000, 10_000, 10_000, 10_000, 12_000, 11_000, 10_000],
        "unboxer_alchemist" => [10_000, 11_500, 10_500, 11_000, 13_000, 11_500, 10_500],
        "casual_cohort" => [9_500, 14_000, 9_000, 13_000, 12_000, 11_000, 10_500],
        "analyst" => [10_000, 8_000, 9_500, 9_000, 11_000, 9_500, 10_000],
        _ => [10_000; 7],
    }
}

/// Venue sensitivity weights with the same layout as archetype weights.
fn venue_sensitivity_bps(venue: &str) -> [i64; 7] {
    match venue {
        "market" => [10_000, 9_500, 10_000, 9_500, 9_000, 9_000, 10_000],
        "vault" => [10_000, 10_500, 9_500, 10_500, 11_000, 11_000, 10_000],
        "exchange" => [10_000, 9_500, 10_000, 9_500, 9_500, 9_500, 10_000],
        "otc" => [10_000, 8_500, 10_000, 9_000, 8_500, 8_500, 10_000],
        "quiet" => [10_000, 9_000, 10_000, 9_000, 9_000, 9_000, 10_000],
        "wanted" => [10_000, 10_000, 9_500, 10_000, 10_500, 10_000, 10_000],
        "lots" | "circle" => [10_000, 10_000, 9_500, 10_000, 10_000, 10_000, 10_000],
        "predictions" => [10_000, 10_000, 10_000, 10_000, 10_500, 10_500, 10_000],
        "games" => [10_000, 11_500, 9_500, 11_500, 12_500, 12_000, 10_500],
        "craft" | "armory" => [10_000, 10_500, 10_000, 10_500, 11_000, 10_500, 10_000],
        _ => [10_000; 7],
    }
}

// Sensitivity array indices: weekday, weekend, offpeak, peak, campaign,
// burst, season.
const SENS_DAY_OFFSET: usize = 0;
const SENS_PEAK_OFFSET: usize = 2;
const SENS_CAMPAIGN_OFFSET: usize = 4;
const SENS_BURST_OFFSET: usize = 5;
const SENS_SEASON_OFFSET: usize = 6;

fn combine_sensitivity_bps(a: i64, b: i64) -> i64 {
    mul_div_sat(a, b, 10_000).clamp(1, 100_000)
}

fn adjust_variation_bps(factor_bps: i64, sensitivity_bps: i64) -> i64 {
    10_000_i64.saturating_add(mul_div_sat(
        factor_bps.saturating_sub(10_000),
        sensitivity_bps,
        10_000,
    ))
}

fn compute_activity_multiplier(
    config: &domain::content::config::SimulationCalendarConfig,
    factors: CalendarFactors,
    archetype: Option<&str>,
    venue: Option<&str>,
) -> i64 {
    if !config.enabled {
        return 10_000;
    }
    let arch = archetype.map_or([10_000_i64; 7], archetype_sensitivity_bps);
    let ven = venue.map_or([10_000_i64; 7], venue_sensitivity_bps);
    let day_sensitivity = if factors.is_weekend {
        combine_sensitivity_bps(arch[SENS_DAY_OFFSET + 1], ven[SENS_DAY_OFFSET + 1])
    } else {
        combine_sensitivity_bps(arch[SENS_DAY_OFFSET], ven[SENS_DAY_OFFSET])
    };
    let bucket_sensitivity = if factors.is_peak {
        combine_sensitivity_bps(arch[SENS_PEAK_OFFSET + 1], ven[SENS_PEAK_OFFSET + 1])
    } else {
        combine_sensitivity_bps(arch[SENS_PEAK_OFFSET], ven[SENS_PEAK_OFFSET])
    };
    let day_eff = adjust_variation_bps(factors.day_multiplier_bps, day_sensitivity);
    let bucket_eff = adjust_variation_bps(factors.bucket_multiplier_bps, bucket_sensitivity);
    let season_eff = adjust_variation_bps(
        factors.season_multiplier_bps,
        combine_sensitivity_bps(arch[SENS_SEASON_OFFSET], ven[SENS_SEASON_OFFSET]),
    );
    let campaign_eff = mul_div_sat(
        factors.campaign_bonus_bps,
        combine_sensitivity_bps(arch[SENS_CAMPAIGN_OFFSET], ven[SENS_CAMPAIGN_OFFSET]),
        10_000,
    );
    let burst_eff = mul_div_sat(
        factors.burst_bonus_bps,
        combine_sensitivity_bps(arch[SENS_BURST_OFFSET], ven[SENS_BURST_OFFSET]),
        10_000,
    );
    let mut total = mul_div_sat(mul_div_sat(season_eff, day_eff, 10_000), bucket_eff, 10_000)
        .saturating_add(campaign_eff)
        .saturating_add(burst_eff);
    if let Some(arch_key) = archetype
        && let Some(override_bps) = config.archetype_activity_multipliers_bps.get(arch_key)
    {
        total = mul_div_sat(
            total,
            i64::try_from(*override_bps).unwrap_or(10_000),
            10_000,
        );
    }
    if let Some(venue_key) = venue
        && let Some(override_bps) = config.venue_activity_multipliers_bps.get(venue_key)
    {
        total = mul_div_sat(
            total,
            i64::try_from(*override_bps).unwrap_or(10_000),
            10_000,
        );
    }
    total.clamp(1, MAX_ACTIVITY_MULTIPLIER_BPS)
}

fn calendar_bucket_index(now_ms: i64, buckets_per_day: u8) -> u8 {
    let buckets = i64::from(buckets_per_day.max(1));
    let scaled = ms_into_day(now_ms)
        .saturating_mul(buckets)
        .div_euclid(DAY_MS);
    u8::try_from(scaled.clamp(0, buckets.saturating_sub(1))).unwrap_or(0)
}

fn calendar_bucket_is_peak(bucket_index: u8, buckets_per_day: u8) -> bool {
    let buckets = i128::from(buckets_per_day.max(1));
    // Bucket midpoint hour determines peak membership; this matches exact
    // hourly buckets and avoids counting the last coarse (e.g. 22:00-24:00)
    // bucket as peak when its midpoint is 23:00.
    let center_num = (i128::from(bucket_index) * 2 + 1) * i128::from(DAY_MS);
    let peak_start_ms = i64::from(PEAK_START_HOUR) * 3_600_000;
    let peak_end_ms = i64::from(PEAK_END_HOUR) * 3_600_000;
    let peak_start_num = buckets * 2 * i128::from(peak_start_ms);
    let peak_end_num = buckets * 2 * i128::from(peak_end_ms);
    center_num >= peak_start_num && center_num < peak_end_num
}

fn season_phase_calendar_bps(now_ms: i64, season_days: u64) -> (u64, u64, i64) {
    let season_days = season_days.max(1);
    let day = day_index(now_ms);
    let idx = season_index(now_ms, season_days);
    let season_day = day
        .saturating_sub(idx.saturating_mul(season_days))
        .min(season_days.saturating_sub(1));
    let phase = season_day
        .saturating_mul(10_000)
        .checked_div(season_days)
        .unwrap_or(0);
    let phase_i64 = i64::try_from(phase).unwrap_or(10_000);
    let triangle = if phase_i64 <= 5_000 {
        phase_i64.saturating_mul(2)
    } else {
        10_000_i64.saturating_sub(phase_i64).saturating_mul(2)
    };
    let wave = triangle.saturating_mul(2).saturating_sub(10_000);
    (idx, season_day, wave.clamp(-10_000, 10_000))
}

fn fnv1a_calendar(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn schedule_fingerprint_from_view(seed: u64, view: &CalendarActivityView) -> String {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    hash = fnv1a_calendar(hash, b"market-arcade-calendar-v2");
    hash = fnv1a_calendar(hash, &seed.to_le_bytes());
    hash = fnv1a_calendar(
        hash,
        &[
            u8::from(view.enabled),
            u8::from(view.is_weekend),
            u8::from(view.is_peak),
            u8::from(view.campaign_active),
        ],
    );
    for value in [
        view.day_index,
        u64::from(view.weekday_index),
        u64::from(view.bucket_index),
        u64::from(view.buckets_per_day),
        view.season_index,
        view.season_day,
        view.season_days,
        u64::from(view.bursts_today),
        u64::from(view.max_bursts_per_day),
        u64::from(view.burst_actions_cap),
    ] {
        hash = fnv1a_calendar(hash, &value.to_le_bytes());
    }
    for value in [
        view.season_phase_bps,
        view.season_multiplier_bps,
        view.day_multiplier_bps,
        view.bucket_multiplier_bps,
        view.base_activity_multiplier_bps,
        view.activity_multiplier_bps,
    ] {
        hash = fnv1a_calendar(hash, &value.to_le_bytes());
    }
    for campaign in &view.active_campaigns {
        hash = fnv1a_calendar(hash, &[1]);
        hash = fnv1a_calendar(hash, campaign.as_bytes());
    }
    for kind in &view.active_event_kinds {
        hash = fnv1a_calendar(hash, &[2]);
        hash = fnv1a_calendar(hash, kind.as_bytes());
    }
    for (archetype, value) in &view.archetype_multipliers_bps {
        hash = fnv1a_calendar(hash, &[3]);
        hash = fnv1a_calendar(hash, archetype.as_bytes());
        hash = fnv1a_calendar(hash, &value.to_le_bytes());
    }
    for (venue, value) in &view.venue_multipliers_bps {
        hash = fnv1a_calendar(hash, &[4]);
        hash = fnv1a_calendar(hash, venue.as_bytes());
        hash = fnv1a_calendar(hash, &value.to_le_bytes());
    }
    if let Some(burst) = &view.active_burst {
        hash = fnv1a_calendar(hash, &[burst.slot_index]);
        hash = fnv1a_calendar(hash, burst.reason.as_bytes());
        hash = fnv1a_calendar(hash, &burst.starts_at_ms.to_le_bytes());
        hash = fnv1a_calendar(hash, &burst.ends_at_ms.to_le_bytes());
        hash = fnv1a_calendar(hash, &burst.bonus_bps.to_le_bytes());
    }
    format!("{hash:016x}")
}

impl World {
    /// Deterministic season metadata derived from the fixed game epoch and
    /// configured `season_days`; no wall clock/timezone/OS randomness.
    #[must_use]
    pub fn calendar_season_metadata(&self, season_idx: u64) -> SeasonMetadataView {
        let season_days = u64::from(self.rules.simulation.calendar.season_days.max(1));
        let rotation_index = season_idx % 4;
        let rotation = SEASON_ROTATIONS[usize::try_from(rotation_index).unwrap_or(0)].to_string();
        let theme_index = usize::try_from(
            season_idx.saturating_add(self.seed % SEASON_THEMES.len() as u64)
                % SEASON_THEMES.len() as u64,
        )
        .unwrap_or(0);
        let campaign_index = usize::try_from(
            season_idx
                .saturating_div(2)
                .saturating_add((self.seed >> 8) % SEASON_CAMPAIGNS.len() as u64)
                % SEASON_CAMPAIGNS.len() as u64,
        )
        .unwrap_or(0);
        let start_day_index = season_idx.saturating_mul(season_days);
        let end_day_index = start_day_index.saturating_add(season_days);
        SeasonMetadataView {
            season_index: season_idx,
            rotation_index,
            title: format!("{rotation} Season {}", season_idx.saturating_add(1)),
            rotation,
            theme: SEASON_THEMES[theme_index].to_string(),
            campaign: SEASON_CAMPAIGNS[campaign_index].to_string(),
            season_days,
            start_day_index,
            end_day_index,
            start_ms: season_start_ms(season_idx, season_days),
            end_ms: season_end_ms(season_idx, season_days),
        }
    }

    /// Deterministic calendar/seasonality read model at `now_ms`.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn calendar_activity_view(&self, now_ms: i64) -> CalendarActivityView {
        let cfg = &self.rules.simulation.calendar;
        let buckets_per_day = cfg.buckets_per_day.max(1);
        let bucket_index = calendar_bucket_index(now_ms, buckets_per_day);
        let is_peak = calendar_bucket_is_peak(bucket_index, buckets_per_day);
        let weekend = is_weekend(now_ms);
        let day = day_index(now_ms);
        let dow = weekday_index(now_ms);
        let season_days = u64::from(cfg.season_days.max(1));
        let (season_idx, season_day, season_phase_bps) =
            season_phase_calendar_bps(now_ms, season_days);
        let season_multiplier_bps = 10_000_i64.saturating_add(mul_div_sat(
            i64::try_from(cfg.season_amplitude_bps).unwrap_or(10_000),
            season_phase_bps,
            10_000,
        ));
        let day_multiplier_bps = i64::try_from(if weekend {
            cfg.weekend_activity_multiplier_bps
        } else {
            cfg.weekday_activity_multiplier_bps
        })
        .unwrap_or(10_000);
        let bucket_multiplier_bps = i64::try_from(if is_peak {
            cfg.peak_activity_multiplier_bps
        } else {
            cfg.offpeak_activity_multiplier_bps
        })
        .unwrap_or(10_000);
        let mut active_campaigns: Vec<String> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| campaign.window_active(now_ms))
            .map(|campaign| {
                if campaign.title.trim().is_empty() {
                    campaign.kind.clone()
                } else {
                    campaign.title.clone()
                }
            })
            .collect();
        active_campaigns.sort();
        active_campaigns.dedup();
        active_campaigns.truncate(MAX_ACTIVE_CAMPAIGNS_VIEW);
        let active_event_kinds: Vec<String> = self
            .current_active_event_kinds(now_ms)
            .into_iter()
            .take(MAX_ACTIVE_EVENTS_VIEW)
            .collect();
        let campaign_active =
            cfg.enabled && (!active_campaigns.is_empty() || !active_event_kinds.is_empty());
        let campaign_bonus_bps = if campaign_active && cfg.enabled {
            i64::try_from(cfg.peak_activity_multiplier_bps.saturating_sub(10_000))
                .unwrap_or(0)
                .clamp(0, 10_000)
        } else {
            0
        };

        let tick_ms = self.rules.tick_ms.max(1);
        let window_ms = i64::from(cfg.burst_window_ticks.max(1))
            .saturating_mul(tick_ms)
            .clamp(1, DAY_MS);
        let max_slots = usize::from(cfg.max_bursts_per_day).min(usize::from(u8::MAX));
        let slots: Vec<BurstSlot> = if cfg.enabled && max_slots > 0 {
            let event_count = active_event_kinds.len().min(max_slots);
            let campaign_count = active_campaigns.len().min(max_slots);
            let desired = 1usize
                .saturating_add(event_count)
                .saturating_add(campaign_count)
                .min(max_slots);
            let day_start = day_start_ms(now_ms);
            let latest = DAY_MS.saturating_sub(window_ms);
            let span = u64::try_from(latest.saturating_add(1)).unwrap_or(1).max(1);
            (0..desired)
                .map(|idx| {
                    let mixed = domain::rng::splitmix64(
                        self.seed
                            ^ 0x51A7_CA1E_55AA_0037
                            ^ day.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                            ^ u64::try_from(idx)
                                .unwrap_or(0)
                                .wrapping_mul(0xBF58_476D_1CE4_E5B9),
                    );
                    let offset = i64::try_from(mixed % span).unwrap_or(0);
                    let starts_at_ms = day_start.saturating_add(offset);
                    let reason = if idx == 0 {
                        "baseline"
                    } else if idx <= event_count {
                        "event"
                    } else {
                        "campaign"
                    };
                    BurstSlot {
                        slot_index: u8::try_from(idx).unwrap_or(u8::MAX),
                        reason,
                        starts_at_ms,
                        ends_at_ms: starts_at_ms.saturating_add(window_ms),
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let burst_bonus_bps =
            i64::try_from(cfg.peak_activity_multiplier_bps.saturating_sub(10_000))
                .unwrap_or(0)
                .clamp(0, 10_000);
        let active_burst = slots
            .iter()
            .find(|slot| now_ms >= slot.starts_at_ms && now_ms < slot.ends_at_ms)
            .map(|slot| CalendarBurstView {
                slot_index: slot.slot_index,
                reason: slot.reason.to_string(),
                starts_at_ms: slot.starts_at_ms,
                ends_at_ms: slot.ends_at_ms,
                bonus_bps: if cfg.enabled { burst_bonus_bps } else { 0 },
            });
        let factors = CalendarFactors {
            is_weekend: weekend,
            is_peak,
            season_multiplier_bps,
            day_multiplier_bps,
            bucket_multiplier_bps,
            campaign_bonus_bps,
            burst_bonus_bps: 0,
        };
        let base_activity_multiplier_bps = compute_activity_multiplier(cfg, factors, None, None);
        let factors_with_burst = CalendarFactors {
            burst_bonus_bps: active_burst.as_ref().map_or(0, |burst| burst.bonus_bps),
            ..factors
        };
        let activity_multiplier_bps =
            compute_activity_multiplier(cfg, factors_with_burst, None, None);
        let mut archetype_multipliers_bps = BTreeMap::new();
        for archetype in domain::content::AGENT_ARCHETYPES {
            archetype_multipliers_bps.insert(
                archetype.to_string(),
                compute_activity_multiplier(cfg, factors_with_burst, Some(archetype), None),
            );
        }
        let mut venue_multipliers_bps = BTreeMap::new();
        for venue in domain::content::config::CALENDAR_VENUE_IDS {
            venue_multipliers_bps.insert(
                venue.to_string(),
                compute_activity_multiplier(cfg, factors_with_burst, None, Some(venue)),
            );
        }
        let bursts_today = u8::try_from(slots.len()).unwrap_or(u8::MAX);
        let mut view = CalendarActivityView {
            enabled: cfg.enabled,
            now_ms,
            day_index: day,
            weekday_index: dow,
            is_weekend: weekend,
            bucket_index,
            buckets_per_day,
            is_peak,
            season_index: season_idx,
            season_day,
            season_days,
            season_phase_bps,
            season_multiplier_bps,
            day_multiplier_bps,
            bucket_multiplier_bps,
            base_activity_multiplier_bps,
            activity_multiplier_bps,
            campaign_active,
            active_campaigns,
            active_event_kinds,
            bursts_today,
            max_bursts_per_day: cfg.max_bursts_per_day,
            active_burst: active_burst.clone(),
            burst_actions_cap: if active_burst.is_some() && cfg.enabled {
                cfg.max_burst_actions_per_tick
            } else {
                0
            },
            archetype_multipliers_bps,
            venue_multipliers_bps,
            schedule_fingerprint: String::new(),
        };
        view.schedule_fingerprint = schedule_fingerprint_from_view(self.seed, &view);
        view
    }

    /// Effective activity multiplier derived from an already-built per-tick
    /// `CalendarActivityView` without rebuilding maps/lists/fingerprint.
    #[must_use]
    pub(crate) fn calendar_activity_multiplier_from_view(
        &self,
        view: &CalendarActivityView,
        archetype: Option<&str>,
        venue: Option<&str>,
    ) -> i64 {
        let cfg = &self.rules.simulation.calendar;
        if !cfg.enabled {
            return 10_000;
        }
        let factors = CalendarFactors {
            is_weekend: view.is_weekend,
            is_peak: view.is_peak,
            season_multiplier_bps: view.season_multiplier_bps,
            day_multiplier_bps: view.day_multiplier_bps,
            bucket_multiplier_bps: view.bucket_multiplier_bps,
            campaign_bonus_bps: if view.campaign_active {
                i64::try_from(cfg.peak_activity_multiplier_bps.saturating_sub(10_000))
                    .unwrap_or(0)
                    .clamp(0, 10_000)
            } else {
                0
            },
            burst_bonus_bps: view
                .active_burst
                .as_ref()
                .map_or(0, |burst| burst.bonus_bps),
        };
        compute_activity_multiplier(cfg, factors, archetype, venue)
    }

    /// Effective activity multiplier in bps for `now_ms`, optional archetype
    /// and optional venue. Disabled config always returns neutral 10 000 bps.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn calendar_activity_multiplier_bps(
        &self,
        now_ms: i64,
        archetype: Option<&str>,
        venue: Option<&str>,
    ) -> i64 {
        let cfg = &self.rules.simulation.calendar;
        if !cfg.enabled {
            return 10_000;
        }
        let buckets_per_day = cfg.buckets_per_day.max(1);
        let bucket_index = calendar_bucket_index(now_ms, buckets_per_day);
        let is_peak = calendar_bucket_is_peak(bucket_index, buckets_per_day);
        let weekend = is_weekend(now_ms);
        let season_days = u64::from(cfg.season_days.max(1));
        let (_, _, season_phase_bps) = season_phase_calendar_bps(now_ms, season_days);
        let season_multiplier_bps = 10_000_i64.saturating_add(mul_div_sat(
            i64::try_from(cfg.season_amplitude_bps).unwrap_or(10_000),
            season_phase_bps,
            10_000,
        ));
        let day_multiplier_bps = i64::try_from(if weekend {
            cfg.weekend_activity_multiplier_bps
        } else {
            cfg.weekday_activity_multiplier_bps
        })
        .unwrap_or(10_000);
        let bucket_multiplier_bps = i64::try_from(if is_peak {
            cfg.peak_activity_multiplier_bps
        } else {
            cfg.offpeak_activity_multiplier_bps
        })
        .unwrap_or(10_000);
        let mut active_campaigns: Vec<String> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| campaign.window_active(now_ms))
            .map(|campaign| {
                if campaign.title.trim().is_empty() {
                    campaign.kind.clone()
                } else {
                    campaign.title.clone()
                }
            })
            .collect();
        active_campaigns.sort();
        active_campaigns.dedup();
        active_campaigns.truncate(MAX_ACTIVE_CAMPAIGNS_VIEW);
        let active_event_kinds: Vec<String> = self
            .current_active_event_kinds(now_ms)
            .into_iter()
            .take(MAX_ACTIVE_EVENTS_VIEW)
            .collect();
        let campaign_active = !active_campaigns.is_empty() || !active_event_kinds.is_empty();
        let campaign_bonus_bps = if campaign_active {
            i64::try_from(cfg.peak_activity_multiplier_bps.saturating_sub(10_000))
                .unwrap_or(0)
                .clamp(0, 10_000)
        } else {
            0
        };
        let tick_ms = self.rules.tick_ms.max(1);
        let window_ms = i64::from(cfg.burst_window_ticks.max(1))
            .saturating_mul(tick_ms)
            .clamp(1, DAY_MS);
        let max_slots = usize::from(cfg.max_bursts_per_day).min(usize::from(u8::MAX));
        let burst_bonus_bps = if max_slots > 0 {
            let event_count = active_event_kinds.len().min(max_slots);
            let campaign_count = active_campaigns.len().min(max_slots);
            let desired = 1usize
                .saturating_add(event_count)
                .saturating_add(campaign_count)
                .min(max_slots);
            let day_start = day_start_ms(now_ms);
            let latest = DAY_MS.saturating_sub(window_ms);
            let span = u64::try_from(latest.saturating_add(1)).unwrap_or(1).max(1);
            let bonus = i64::try_from(cfg.peak_activity_multiplier_bps.saturating_sub(10_000))
                .unwrap_or(0)
                .clamp(0, 10_000);
            let mut active_bonus = 0;
            for idx in 0..desired {
                let mixed = domain::rng::splitmix64(
                    self.seed
                        ^ 0x51A7_CA1E_55AA_0037
                        ^ day_index(now_ms).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        ^ u64::try_from(idx)
                            .unwrap_or(0)
                            .wrapping_mul(0xBF58_476D_1CE4_E5B9),
                );
                let offset = i64::try_from(mixed % span).unwrap_or(0);
                let starts_at_ms = day_start.saturating_add(offset);
                let ends_at_ms = starts_at_ms.saturating_add(window_ms);
                if now_ms >= starts_at_ms && now_ms < ends_at_ms {
                    active_bonus = bonus;
                    break;
                }
            }
            active_bonus
        } else {
            0
        };
        let factors = CalendarFactors {
            is_weekend: weekend,
            is_peak,
            season_multiplier_bps,
            day_multiplier_bps,
            bucket_multiplier_bps,
            campaign_bonus_bps,
            burst_bonus_bps,
        };
        compute_activity_multiplier(cfg, factors, archetype, venue)
    }

    /// T43/T50 read hook: effective calendar activity multiplier for an active
    /// agent firm and optional venue at `now_ms`.
    #[must_use]
    pub fn agent_calendar_activity_multiplier_bps(
        &self,
        firm_id: &str,
        venue: Option<&str>,
        now_ms: i64,
    ) -> Option<i64> {
        let bot = self.bots.bots.get(firm_id.trim())?;
        if !bot.is_active() {
            return None;
        }
        Some(self.calendar_activity_multiplier_bps(now_ms, Some(&bot.archetype), venue))
    }

    /// Stable timezone/speed/batch-independent fingerprint of the calendar
    /// schedule/activity state derived at `now_ms`.
    #[must_use]
    pub fn calendar_schedule_fingerprint(&self, now_ms: i64) -> String {
        self.calendar_activity_view(now_ms).schedule_fingerprint
    }

    /// League season narrative metadata with completion/champion fields.
    #[must_use]
    pub fn league_season_narrative(
        &self,
        season_idx: u64,
        record: Option<&LeagueSeasonRecord>,
    ) -> SeasonNarrativeView {
        let meta = self.calendar_season_metadata(season_idx);
        let champion_headline = record.and_then(|record| {
            let mut parts: Vec<String> = record
                .champions
                .iter()
                .take(3)
                .map(|(division_id, champion)| {
                    format!("{} claims {}", champion.name, division_id.replace('_', " "))
                })
                .collect();
            if parts.is_empty() {
                None
            } else {
                parts.sort();
                Some(parts.join("; "))
            }
        });
        SeasonNarrativeView {
            season_index: meta.season_index,
            rotation_index: meta.rotation_index,
            rotation: meta.rotation,
            title: meta.title,
            theme: meta.theme,
            campaign: meta.campaign,
            season_days: meta.season_days,
            start_day_index: meta.start_day_index,
            end_day_index: meta.end_day_index,
            start_ms: meta.start_ms,
            end_ms: meta.end_ms,
            completed: record.is_some_and(|record| record.completed),
            completed_at_ms: record.and_then(|record| record.completed_at_ms),
            champion_headline,
        }
    }
}

#[must_use]
pub fn regime_for(change_24h_bps: i64, breadth_bps: i64) -> &'static str {
    if change_24h_bps <= -900 || breadth_bps < 3_000 {
        if change_24h_bps <= -1_500 {
            "crash"
        } else {
            "fear"
        }
    } else if change_24h_bps >= 900 && breadth_bps > 6_500 {
        "euphoria"
    } else if change_24h_bps >= 250 {
        "bull"
    } else if change_24h_bps > 0 && breadth_bps > 5_200 {
        "recovery"
    } else {
        "calm"
    }
}

/// Plain-text game-time label (`Day N, HH:MM game time`).
#[must_use]
pub fn format_time_ms(ms: i64) -> String {
    let day = ms.div_euclid(DAY_MS);
    let day_ms = ms.rem_euclid(DAY_MS);
    let hour = day_ms / 3_600_000;
    let minute = (day_ms % 3_600_000) / 60_000;
    format!("Day {day}, {hour:02}:{minute:02} game time")
}
