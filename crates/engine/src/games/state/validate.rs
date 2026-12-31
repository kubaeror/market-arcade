use std::collections::BTreeSet;

use domain::games::{
    GAME_ACHIEVEMENT_COUNT, GAME_BATTLE_MAX_CASES, GAME_CASE_BULK_MAX, GAME_FEED_LIMIT,
    GAME_HISTORY_LIMIT, GAME_HISTORY_RECORD_MAX_BYTES, GAME_MAX_TITLES, GAME_MISSIONS_PER_SEASON,
    GAME_PASS_TIER_COUNT, GAME_PREFERENCES_MAX_FAVORITES, GAME_UPGRADER_MAX_STAKE_UNITS,
    GAME_UPGRADER_MAX_STEPS,
};
use domain::pricebook::MAX_PRICE_CENTS;

use crate::error::WorldError;

use super::model::{
    GAME_BOT_STATS_MAX, GAME_NPC_ACTORS_MAX, GAME_NPC_HISTORY_LIMIT,
    GAME_PREFERENCE_STRING_MAX_CHARS, GameRecord, GamesPreferences, GamesState, ProfileGameStats,
    SeasonProgress,
};

fn invalid_state(message: impl Into<String>) -> WorldError {
    WorldError::Snapshot(format!("invalid games state: {}", message.into()))
}

impl GamesState {
    /// Validates structural bounds, uniqueness, serial monotonicity, preference
    /// shape, claim masks and per-record byte budgets.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] describing the first violated games
    /// state invariant.
    #[allow(clippy::too_many_lines)]
    pub fn validate_invariants(&self) -> Result<(), WorldError> {
        if self.next_serial == 0 {
            return Err(invalid_state("next_serial must be >= 1"));
        }
        if self.feed.len() > GAME_FEED_LIMIT {
            return Err(invalid_state(format!(
                "feed contains {} entries, max {GAME_FEED_LIMIT}",
                self.feed.len()
            )));
        }
        if self.bot_stats.len() > GAME_BOT_STATS_MAX {
            return Err(invalid_state(format!(
                "bot_stats contains {} entries, max {GAME_BOT_STATS_MAX}",
                self.bot_stats.len()
            )));
        }
        let mut feed_ids = BTreeSet::new();
        for entry in &self.feed {
            if entry.id.trim().is_empty() {
                return Err(invalid_state("feed entry id must not be empty"));
            }
            if !feed_ids.insert(entry.id.as_str()) {
                return Err(invalid_state(format!(
                    "duplicate feed entry id `{}`",
                    entry.id
                )));
            }
            if entry.value_cents < 0 {
                return Err(invalid_state(format!(
                    "feed entry `{}` has negative value",
                    entry.id
                )));
            }
        }
        for (bot_id, stats) in &self.bot_stats {
            if bot_id.trim().is_empty() || stats.bot_id != *bot_id {
                return Err(invalid_state(format!(
                    "bot_stats key `{bot_id}` does not match bot_id `{}`",
                    stats.bot_id
                )));
            }
            if stats.last_battle_win_at_ms < 0
                || stats.last_underdog_win_at_ms < 0
                || stats.season_last_battle_win_at_ms < 0
                || stats.season_last_underdog_win_at_ms < 0
            {
                return Err(invalid_state(format!(
                    "bot_stats for `{bot_id}` contains negative timestamps"
                )));
            }
        }

        if self.npc_actors.len() > GAME_NPC_ACTORS_MAX {
            return Err(invalid_state(format!(
                "npc_actors contains {} entries, max {GAME_NPC_ACTORS_MAX}",
                self.npc_actors.len()
            )));
        }

        let mut record_ids: BTreeSet<&str> = BTreeSet::new();
        for (profile_id, profile) in &self.profiles {
            if profile_id.trim().is_empty() {
                return Err(invalid_state("profile games state key must not be empty"));
            }
            if profile.history.len() > GAME_HISTORY_LIMIT {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` history contains {} records, max {GAME_HISTORY_LIMIT}",
                    profile.history.len()
                )));
            }
            validate_preferences_shape(&profile.preferences).map_err(|err| {
                invalid_state(format!("profile `{profile_id}` preferences: {err}"))
            })?;
            validate_profile_stats(&profile.stats, profile_id)?;
            validate_season_progress(&profile.season, profile_id)?;
            if profile.achievements.len() > GAME_ACHIEVEMENT_COUNT {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` achievements map contains {} entries, max {GAME_ACHIEVEMENT_COUNT}",
                    profile.achievements.len()
                )));
            }
            if profile.titles.len() > GAME_MAX_TITLES {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` titles map contains {} entries, max {GAME_MAX_TITLES}",
                    profile.titles.len()
                )));
            }
            for (achievement_id, at_ms) in &profile.achievements {
                if achievement_id.trim().is_empty() || *at_ms < 0 {
                    return Err(invalid_state(format!(
                        "profile `{profile_id}` has invalid achievement entry `{achievement_id}`"
                    )));
                }
            }
            for (title_id, at_ms) in &profile.titles {
                if title_id.trim().is_empty() || *at_ms < 0 {
                    return Err(invalid_state(format!(
                        "profile `{profile_id}` has invalid title entry `{title_id}`"
                    )));
                }
            }
            for record in &profile.history {
                let id = record.id();
                if id.trim().is_empty() {
                    return Err(invalid_state(format!(
                        "profile `{profile_id}` has a record with an empty id"
                    )));
                }
                if !record_ids.insert(id) {
                    return Err(invalid_state(format!("duplicate game record id `{id}`")));
                }
                if record.serial() == 0 || record.serial() >= self.next_serial {
                    return Err(invalid_state(format!(
                        "record `{id}` serial {} must be in 1..{}",
                        record.serial(),
                        self.next_serial
                    )));
                }
                let serialized_len = record.serialized_len();
                if serialized_len > GAME_HISTORY_RECORD_MAX_BYTES {
                    return Err(invalid_state(format!(
                        "record `{id}` serialized length {serialized_len} exceeds max {GAME_HISTORY_RECORD_MAX_BYTES} bytes"
                    )));
                }
                validate_record_shape(record, profile_id)?;
            }
        }
        for (actor_id, actor) in &self.npc_actors {
            if actor_id.trim().is_empty() {
                return Err(invalid_state("npc actor games state key must not be empty"));
            }
            if actor.history.len() > GAME_NPC_HISTORY_LIMIT {
                return Err(invalid_state(format!(
                    "npc actor `{actor_id}` history contains {} records, max {GAME_NPC_HISTORY_LIMIT}",
                    actor.history.len()
                )));
            }
            validate_profile_stats(&actor.stats, actor_id)?;
            for record in &actor.history {
                let id = record.id();
                if id.trim().is_empty() {
                    return Err(invalid_state(format!(
                        "npc actor `{actor_id}` has a record with an empty id"
                    )));
                }
                if !record_ids.insert(id) {
                    return Err(invalid_state(format!("duplicate game record id `{id}`")));
                }
                if record.serial() == 0 || record.serial() >= self.next_serial {
                    return Err(invalid_state(format!(
                        "record `{id}` serial {} must be in 1..{}",
                        record.serial(),
                        self.next_serial
                    )));
                }
                let serialized_len = record.serialized_len();
                if serialized_len > GAME_HISTORY_RECORD_MAX_BYTES {
                    return Err(invalid_state(format!(
                        "record `{id}` serialized length {serialized_len} exceeds max {GAME_HISTORY_RECORD_MAX_BYTES} bytes"
                    )));
                }
                validate_record_shape(record, actor_id)?;
            }
        }
        Ok(())
    }
}

fn validate_profile_stats(stats: &ProfileGameStats, profile_id: &str) -> Result<(), WorldError> {
    let nonnegative = [
        ("case_spend_cents", stats.case_spend_cents),
        ("case_prize_value_cents", stats.case_prize_value_cents),
        (
            "upgrade_staked_value_cents",
            stats.upgrade_staked_value_cents,
        ),
        (
            "upgrade_target_expected_value_cents",
            stats.upgrade_target_expected_value_cents,
        ),
        (
            "upgrade_delivered_value_cents",
            stats.upgrade_delivered_value_cents,
        ),
        ("battle_entry_spend_cents", stats.battle_entry_spend_cents),
        ("battle_prize_value_cents", stats.battle_prize_value_cents),
        (
            "largest_single_pull_value_cents",
            stats.largest_single_pull_value_cents,
        ),
        ("largest_single_pull_at_ms", stats.largest_single_pull_at_ms),
        (
            "largest_upgrade_value_cents",
            stats.largest_upgrade_value_cents,
        ),
        (
            "largest_upgrade_value_at_ms",
            stats.largest_upgrade_value_at_ms,
        ),
        (
            "best_upgrade_multiplier_bps",
            stats.best_upgrade_multiplier_bps,
        ),
        (
            "best_upgrade_multiplier_at_ms",
            stats.best_upgrade_multiplier_at_ms,
        ),
        ("last_battle_win_at_ms", stats.last_battle_win_at_ms),
        ("last_underdog_win_at_ms", stats.last_underdog_win_at_ms),
    ];
    for (field, value) in nonnegative {
        if value < 0 {
            return Err(invalid_state(format!(
                "profile `{profile_id}` stats.{field} must be non-negative"
            )));
        }
    }
    Ok(())
}

fn validate_season_progress(season: &SeasonProgress, profile_id: &str) -> Result<(), WorldError> {
    if season.season_index != SeasonProgress::season_index_for(season.season_number) {
        return Err(invalid_state(format!(
            "profile `{profile_id}` season_index {} does not match season_number {}",
            season.season_index, season.season_number
        )));
    }
    let tier_mask_limit = (1u16 << GAME_PASS_TIER_COUNT) - 1;
    if season.claimed_tiers_mask & !tier_mask_limit != 0 {
        return Err(invalid_state(format!(
            "profile `{profile_id}` claimed_tiers_mask {} has out-of-range bits",
            season.claimed_tiers_mask
        )));
    }
    let mission_mask_limit = (1u32 << GAME_MISSIONS_PER_SEASON) - 1;
    if season.claimed_missions_mask & !mission_mask_limit != 0 {
        return Err(invalid_state(format!(
            "profile `{profile_id}` claimed_missions_mask {} has out-of-range bits",
            season.claimed_missions_mask
        )));
    }
    let nonnegative = [
        ("largest_pull_value_cents", season.largest_pull_value_cents),
        ("largest_pull_at_ms", season.largest_pull_at_ms),
        (
            "largest_upgrade_value_cents",
            season.largest_upgrade_value_cents,
        ),
        (
            "largest_upgrade_multiplier_bps",
            season.largest_upgrade_multiplier_bps,
        ),
        ("largest_upgrade_at_ms", season.largest_upgrade_at_ms),
        ("xp_at_ms", season.xp_at_ms),
        ("last_battle_win_at_ms", season.last_battle_win_at_ms),
        ("last_underdog_win_at_ms", season.last_underdog_win_at_ms),
        ("last_upgrade_win_at_ms", season.last_upgrade_win_at_ms),
    ];
    for (field, value) in nonnegative {
        if value < 0 {
            return Err(invalid_state(format!(
                "profile `{profile_id}` season.{field} must be non-negative"
            )));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn validate_record_shape(record: &GameRecord, profile_id: &str) -> Result<(), WorldError> {
    match record {
        GameRecord::CaseOpen {
            id,
            qty,
            price_per_open_cents,
            total_cost_cents,
            outcomes,
            total_estimated_value_cents,
            best_value_cents,
            big_pull_count,
            ..
        } => {
            if *qty == 0 || usize::try_from(*qty).is_err() || *qty as usize > GAME_CASE_BULK_MAX {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has invalid qty {qty}"
                )));
            }
            if outcomes.len() != *qty as usize {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has {} outcomes for qty {qty}",
                    outcomes.len()
                )));
            }
            if *price_per_open_cents < 0
                || *total_cost_cents < 0
                || *total_estimated_value_cents < 0
                || *best_value_cents < 0
                || u64::from(*big_pull_count) > u64::from(*qty)
            {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has invalid case-open totals"
                )));
            }
        }
        GameRecord::Upgrade {
            id,
            input_summaries,
            stake_value_cents,
            consumed_basis_cents,
            steps,
            terminal_step,
            delivered_expected_value_cents,
            delivered_actual_value_cents,
            ..
        } => {
            if input_summaries.is_empty() || input_summaries.len() > GAME_UPGRADER_MAX_STAKE_UNITS {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has {} upgrade inputs",
                    input_summaries.len()
                )));
            }
            let total_units: u64 = input_summaries
                .iter()
                .map(|input| u64::from(input.qty))
                .sum();
            if total_units == 0
                || total_units > u64::try_from(GAME_UPGRADER_MAX_STAKE_UNITS).unwrap_or(20)
            {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has invalid upgrade units {total_units}"
                )));
            }
            if input_summaries.iter().any(|input| {
                input.qty == 0
                    || input.total_intrinsic_value_cents < 0
                    || input.cost_basis_cents < 0
            }) {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has invalid upgrade input summary"
                )));
            }
            if steps.is_empty() || steps.len() > GAME_UPGRADER_MAX_STEPS {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has {} upgrade steps",
                    steps.len()
                )));
            }
            if *stake_value_cents < 0
                || *consumed_basis_cents < 0
                || delivered_expected_value_cents.is_some_and(|value| value < 0)
                || delivered_actual_value_cents.is_some_and(|value| value < 0)
            {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has invalid upgrade totals"
                )));
            }
            if let Some(step) = terminal_step
                && (*step == 0 || usize::from(*step) > steps.len())
            {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has invalid terminal_step {step}"
                )));
            }
        }
        GameRecord::Battle {
            id,
            case_ids,
            entry_fee_cents,
            seats,
            winner_seat,
            tie_break,
            player_outcome_value_cents,
            ..
        } => {
            if case_ids.is_empty() || case_ids.len() > GAME_BATTLE_MAX_CASES {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has {} battle cases",
                    case_ids.len()
                )));
            }
            if seats.is_empty() || seats.len() > 4 {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has {} battle seats",
                    seats.len()
                )));
            }
            if usize::from(*winner_seat) >= seats.len() {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` winner seat {winner_seat} out of range"
                )));
            }
            if *entry_fee_cents < 0 || *player_outcome_value_cents < 0 {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has invalid battle totals"
                )));
            }
            for seat in seats {
                if seat.outcome_value_cents < 0 || seat.outcomes.len() != case_ids.len() {
                    return Err(invalid_state(format!(
                        "profile `{profile_id}` record `{id}` has invalid battle seat outcomes"
                    )));
                }
                if seat
                    .outcomes
                    .iter()
                    .any(|outcome| usize::from(outcome.case_index) >= case_ids.len())
                {
                    return Err(invalid_state(format!(
                        "profile `{profile_id}` record `{id}` battle outcome case index out of range"
                    )));
                }
            }
            if let Some(tie_break) = tie_break
                && (tie_break.tied_seats.is_empty()
                    || usize::from(tie_break.winner_seat) >= seats.len()
                    || tie_break
                        .tied_seats
                        .iter()
                        .any(|seat| usize::from(*seat) >= seats.len()))
            {
                return Err(invalid_state(format!(
                    "profile `{profile_id}` record `{id}` has invalid tie-break"
                )));
            }
        }
    }
    Ok(())
}

fn validate_preference_list(label: &str, values: &[String]) -> Result<(), WorldError> {
    if values.len() > GAME_PREFERENCES_MAX_FAVORITES {
        return Err(WorldError::InvalidGamePreferences(format!(
            "{label} contains {} entries, max {GAME_PREFERENCES_MAX_FAVORITES}",
            values.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for value in values {
        if value.trim().is_empty() || value.chars().count() > GAME_PREFERENCE_STRING_MAX_CHARS {
            return Err(WorldError::InvalidGamePreferences(format!(
                "{label} entries must be non-empty and at most {GAME_PREFERENCE_STRING_MAX_CHARS} characters"
            )));
        }
        if !seen.insert(value.as_str()) {
            return Err(WorldError::InvalidGamePreferences(format!(
                "{label} contains duplicate entry `{value}`"
            )));
        }
    }
    Ok(())
}

/// Validates preference caps, string bounds, uniqueness and threshold range.
///
/// # Errors
///
/// Returns [`WorldError::InvalidGamePreferences`] when a preference field
/// violates the bounded request contract.
pub fn validate_preferences_shape(preferences: &GamesPreferences) -> Result<(), WorldError> {
    validate_preference_list("favorite_case_ids", &preferences.favorite_case_ids)?;
    validate_preference_list("favorite_target_skus", &preferences.favorite_target_skus)?;
    if let Some(threshold) = preferences.auto_sell_threshold_cents
        && !(1..=MAX_PRICE_CENTS).contains(&threshold)
    {
        return Err(WorldError::InvalidGamePreferences(format!(
            "auto_sell_threshold_cents must be in 1..={MAX_PRICE_CENTS}, got {threshold}"
        )));
    }
    Ok(())
}
