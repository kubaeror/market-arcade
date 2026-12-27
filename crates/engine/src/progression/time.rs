//! Game-time calendar helpers shared by quest resets and the Armory rotation.
//!
//! Day boundaries align with `00:00` UTC game time (the world clock starts at
//! real UTC milliseconds). Weeks are 7 game days and Armory rotations are
//! `armory.rotation_weeks` weeks (4 weeks = 28 days by default).

/// Milliseconds in one game day.
pub const DAY_MS: i64 = 86_400_000;
/// Game days in one week.
pub const WEEK_DAYS: i64 = 7;
/// Allowed `reset_group` values bound to recurring cycles.
pub const RESET_GROUP_WEEKLY: &str = "weekly";
/// Daily reset group.
pub const RESET_GROUP_DAILY: &str = "daily";
/// Armory rotation reset group.
pub const RESET_GROUP_ARMORY: &str = "armory_rotation";

/// Game day index (UTC epoch aligned).
#[must_use]
pub fn day_index(world_time_ms: i64) -> u64 {
    u64::try_from(world_time_ms.div_euclid(DAY_MS)).unwrap_or(0)
}

/// Start of the current game day in milliseconds.
#[must_use]
pub fn day_start_ms(world_time_ms: i64) -> i64 {
    world_time_ms.div_euclid(DAY_MS).saturating_mul(DAY_MS)
}

/// Week index (7 game days).
#[must_use]
pub fn week_index(world_time_ms: i64) -> u64 {
    u64::try_from(world_time_ms.div_euclid(DAY_MS.saturating_mul(WEEK_DAYS))).unwrap_or(0)
}

/// Start of the current week in milliseconds.
#[must_use]
pub fn week_start_ms(world_time_ms: i64) -> i64 {
    world_time_ms
        .div_euclid(DAY_MS.saturating_mul(WEEK_DAYS))
        .saturating_mul(DAY_MS.saturating_mul(WEEK_DAYS))
}

/// Milliseconds elapsed since the current game day boundary (`0..DAY_MS`).
#[must_use]
pub fn ms_into_day(world_time_ms: i64) -> i64 {
    world_time_ms.rem_euclid(DAY_MS)
}

/// Fixed game-epoch weekday index (Monday = 0 .. Sunday = 6).
///
/// The game epoch is aligned with Unix UTC midnight where day 0 is Thursday
/// (1970-01-01), so no host wall clock or local timezone participates.
#[must_use]
pub fn weekday_index(world_time_ms: i64) -> u8 {
    let day_mod = world_time_ms.div_euclid(DAY_MS).rem_euclid(7);
    u8::try_from((day_mod + 3).rem_euclid(7)).unwrap_or(0)
}

/// Whether the fixed game-epoch weekday is Saturday or Sunday.
#[must_use]
pub fn is_weekend(world_time_ms: i64) -> bool {
    weekday_index(world_time_ms) >= 5
}

/// Season index for `season_days`-long fixed game seasons (0-based).
#[must_use]
pub fn season_index(world_time_ms: i64, season_days: u64) -> u64 {
    let days = u64::try_from(world_time_ms.div_euclid(DAY_MS).max(0)).unwrap_or(0);
    days / season_days.max(1)
}

/// Start timestamp of season `index` in milliseconds.
#[must_use]
pub fn season_start_ms(index: u64, season_days: u64) -> i64 {
    let days = index.saturating_mul(season_days.max(1));
    i64::try_from(days)
        .unwrap_or(i64::MAX)
        .saturating_mul(DAY_MS)
}

/// End timestamp (exclusive) of season `index` in milliseconds.
#[must_use]
pub fn season_end_ms(index: u64, season_days: u64) -> i64 {
    season_start_ms(index.saturating_add(1), season_days)
}

/// Rotation length in milliseconds for `rotation_weeks` weeks (min 1).
#[must_use]
pub fn rotation_ms(rotation_weeks: u8) -> i64 {
    i64::from(rotation_weeks.max(1))
        .saturating_mul(DAY_MS)
        .saturating_mul(WEEK_DAYS)
}

/// Armory rotation index (0-based; 4 weeks by default).
#[must_use]
pub fn rotation_index(world_time_ms: i64, rotation_weeks: u8) -> u32 {
    let span = rotation_ms(rotation_weeks).max(1);
    u32::try_from(u64::try_from(world_time_ms.div_euclid(span)).unwrap_or(0)).unwrap_or(u32::MAX)
}

/// Start timestamp of rotation `index`.
#[must_use]
pub fn rotation_start_ms(index: u32, rotation_weeks: u8) -> i64 {
    i64::from(index).saturating_mul(rotation_ms(rotation_weeks))
}

/// End timestamp (exclusive) of rotation `index`.
#[must_use]
pub fn rotation_end_ms(index: u32, rotation_weeks: u8) -> i64 {
    i64::from(index.saturating_add(1)).saturating_mul(rotation_ms(rotation_weeks))
}

/// Period key for `reset_group` at `world_time_ms` (`None` for non-cyclic
/// quests).
#[must_use]
pub fn period_key(
    reset_group: Option<&str>,
    world_time_ms: i64,
    rotation_weeks: u8,
) -> Option<String> {
    match reset_group? {
        RESET_GROUP_WEEKLY => Some(format!("week:{}", week_index(world_time_ms))),
        RESET_GROUP_DAILY => Some(format!("day:{}", day_index(world_time_ms))),
        RESET_GROUP_ARMORY => Some(format!(
            "rotation:{}",
            rotation_index(world_time_ms, rotation_weeks)
        )),
        _ => None,
    }
}

/// Period end timestamp for a reset group (next boundary).
#[must_use]
pub fn period_end_ms(reset_group: &str, world_time_ms: i64, rotation_weeks: u8) -> i64 {
    match reset_group {
        RESET_GROUP_WEEKLY => {
            week_start_ms(world_time_ms).saturating_add(DAY_MS.saturating_mul(WEEK_DAYS))
        }
        RESET_GROUP_DAILY => day_start_ms(world_time_ms).saturating_add(DAY_MS),
        RESET_GROUP_ARMORY => {
            let index = rotation_index(world_time_ms, rotation_weeks);
            rotation_end_ms(index, rotation_weeks)
        }
        _ => world_time_ms,
    }
}
