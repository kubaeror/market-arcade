use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::progression::time::{DAY_MS, day_index, ms_into_day, season_index};
use crate::valuation::mul_div_sat;

/// Idle world event tick length in game milliseconds (12 game hours).
pub const DIRECTOR_SLOT_MS: i64 = 43_200_000;

/// Maximum stable timezone-independent activity multiplier (5x).
pub const MAX_ACTIVITY_MULTIPLIER_BPS: i64 =
    domain::content::config::MAX_CALENDAR_MULTIPLIER_BPS.cast_signed();
/// Game-hour start of the deterministic peak bucket window (18:00).
const PEAK_START_HOUR: u32 = 18;
/// Game-hour end (exclusive) of the deterministic peak bucket window (23:00).
const PEAK_END_HOUR: u32 = 23;
/// Bounded number of active campaign titles exposed in calendar views.
pub(super) const MAX_ACTIVE_CAMPAIGNS_VIEW: usize = 8;
/// Bounded number of active event kinds exposed in calendar views.
pub(super) const MAX_ACTIVE_EVENTS_VIEW: usize = 16;
/// Fixed deterministic season rotation pool (rotation index modulo 4).
pub const SEASON_ROTATIONS: [&str; 4] = [
    "Spring Tide",
    "Summer Surge",
    "Autumn Rebalance",
    "Winter Vault",
];
pub(super) const SEASON_THEMES: [&str; 6] = [
    "Liquidity Awakening",
    "Capsule Fever",
    "Collector's Gambit",
    "Vault Renaissance",
    "Sticker Mania",
    "Trade-Up Revival",
];
pub(super) const SEASON_CAMPAIGNS: [&str; 6] = [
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
pub(super) struct BurstSlot {
    pub(super) slot_index: u8,
    pub(super) reason: &'static str,
    pub(super) starts_at_ms: i64,
    pub(super) ends_at_ms: i64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct CalendarFactors {
    pub(super) is_weekend: bool,
    pub(super) is_peak: bool,
    pub(super) season_multiplier_bps: i64,
    pub(super) day_multiplier_bps: i64,
    pub(super) bucket_multiplier_bps: i64,
    pub(super) campaign_bonus_bps: i64,
    pub(super) burst_bonus_bps: i64,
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

pub(super) fn compute_activity_multiplier(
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

pub(super) fn calendar_bucket_index(now_ms: i64, buckets_per_day: u8) -> u8 {
    let buckets = i64::from(buckets_per_day.max(1));
    let scaled = ms_into_day(now_ms)
        .saturating_mul(buckets)
        .div_euclid(DAY_MS);
    u8::try_from(scaled.clamp(0, buckets.saturating_sub(1))).unwrap_or(0)
}

pub(super) fn calendar_bucket_is_peak(bucket_index: u8, buckets_per_day: u8) -> bool {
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

pub(super) fn season_phase_calendar_bps(now_ms: i64, season_days: u64) -> (u64, u64, i64) {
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

pub(super) fn schedule_fingerprint_from_view(seed: u64, view: &CalendarActivityView) -> String {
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
