use std::cmp::Ordering;

use domain::enums::Wallet;
use domain::games::{BattleMode, GAME_BATTLE_MAX_CASES, GameCaseDef};
use domain::rng::splitmix64;

use super::execute::BattleTieBreakWire;
use super::quote::{BattleBotView, BattleCaseInfo};
use crate::error::WorldError;
use crate::games::catalog::CaseUnavailableReason;
use crate::games::state::GameValidationIssue;
use crate::progression::time::week_index;
use crate::util::fnv1a;
use crate::world::World;

pub(super) fn issue_from_error(err: &WorldError, field: Option<&str>) -> GameValidationIssue {
    GameValidationIssue {
        code: err.code().to_string(),
        message: err.to_string(),
        field: field.map(str::to_string),
    }
}

pub(super) fn invalid_request_issue(message: String, field: &str) -> GameValidationIssue {
    GameValidationIssue {
        code: "invalid_game_request".to_string(),
        message,
        field: Some(field.to_string()),
    }
}

pub(super) fn case_info(world: &World, case: &GameCaseDef) -> BattleCaseInfo {
    let availability = world.games_catalog.case_availability(world, case);
    BattleCaseInfo {
        id: case.id.clone(),
        name: case.name.clone(),
        price_cents: case.price_cents,
        rarity: case.rarity,
        pool_type: case.pool_type,
        available: availability.available,
        unavailable_reason: availability.reason,
        theme: case.theme.clone(),
    }
}

/// Deterministic rank hash for bot selection.
pub(crate) fn battle_bot_rank(seed: u64, planned_serial: u64, actor_id: &str) -> u64 {
    splitmix64(
        seed ^ fnv1a(actor_id.as_bytes())
            ^ splitmix64(planned_serial.wrapping_add(0x9E37_79B9_7F4A_7C15)),
    )
}

pub(super) fn select_battle_bots_ranked(
    seed: u64,
    eligible: &[BattleBotView],
    count: u32,
    planned_serial: u64,
) -> Vec<BattleBotView> {
    let mut ranked: Vec<(u64, &BattleBotView)> = eligible
        .iter()
        .map(|bot| (battle_bot_rank(seed, planned_serial, &bot.actor_id), bot))
        .collect();
    ranked.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.actor_id.cmp(&right.1.actor_id))
    });
    ranked
        .into_iter()
        .take(usize::try_from(count).unwrap_or(usize::MAX))
        .map(|(_, bot)| bot.clone())
        .collect()
}

fn effective_bot_weekly_remaining(bot: &crate::sim::bots::BotFirm, current_week: u64) -> i64 {
    if bot.week_index == current_week {
        bot.weekly_budget_cents
            .saturating_sub(bot.weekly_spent_cents)
            .max(0)
    } else {
        bot.weekly_budget_cents.max(0)
    }
}

fn bot_view(
    world: &World,
    bot: &crate::sim::bots::BotFirm,
    weekly_budget_remaining_cents: i64,
) -> BattleBotView {
    BattleBotView {
        firm_id: bot.id.clone(),
        actor_id: bot.actor_id.clone(),
        name: bot.name.clone(),
        archetype: bot.archetype.clone(),
        initials: bot.initials.clone(),
        avatar_color: bot.avatar_color.clone(),
        vault_balance_cents: world.venue_balance(&bot.actor_id, Wallet::Vault),
        weekly_budget_remaining_cents,
    }
}

/// Validates a battle case sequence length, case existence and availability,
/// and returns the summed per-seat entry fee.
///
/// # Errors
///
/// Returns [`WorldError::InvalidGameRequest`] for empty/too many case ids or
/// invalid prices/overflow, [`WorldError::GameCaseNotFound`] for unknown ids,
/// [`WorldError::GameCaseUnavailableSeason`] /
/// [`WorldError::GameCaseUnavailableEvent`] for locked cases and
/// [`WorldError::GamesUnavailable`] without a games artifact.
pub(crate) fn battle_entry_fee(world: &World, case_ids: &[String]) -> Result<i64, WorldError> {
    if !world.games_catalog.is_available() {
        return Err(WorldError::GamesUnavailable);
    }
    if case_ids.is_empty() || case_ids.len() > GAME_BATTLE_MAX_CASES {
        return Err(WorldError::InvalidGameRequest(format!(
            "battle must contain 1..={GAME_BATTLE_MAX_CASES} cases, got {}",
            case_ids.len()
        )));
    }
    let mut total: i128 = 0;
    for case_id in case_ids {
        let case = world
            .games_catalog
            .case(case_id)
            .ok_or_else(|| WorldError::GameCaseNotFound(case_id.clone()))?;
        let availability = world.games_catalog.case_availability(world, case);
        match availability.reason {
            Some(CaseUnavailableReason::Season) => {
                return Err(WorldError::GameCaseUnavailableSeason(case_id.clone()));
            }
            Some(CaseUnavailableReason::Event) => {
                return Err(WorldError::GameCaseUnavailableEvent(case_id.clone()));
            }
            None => {}
        }
        if !availability.available {
            return Err(WorldError::GamesUnavailable);
        }
        if case.price_cents <= 0 {
            return Err(WorldError::InvalidGameRequest(
                "case price must be positive".to_string(),
            ));
        }
        total = total
            .checked_add(i128::from(case.price_cents))
            .ok_or_else(|| {
                WorldError::InvalidGameRequest("battle entry fee overflow".to_string())
            })?;
    }
    i64::try_from(total)
        .map_err(|_| WorldError::InvalidGameRequest("battle entry fee overflow".to_string()))
}

/// Lists bots eligible for a battle entry fee using read-only game-time week
/// and budget evaluation (never calls mutating `bot_roll_week`), sorted by
/// actor id.
#[must_use]
pub(crate) fn eligible_battle_bots_read_only(
    world: &World,
    entry_fee_cents: i64,
) -> Vec<BattleBotView> {
    let current_week = week_index(world.world_time_ms);
    let mut eligible: Vec<BattleBotView> = world
        .bots
        .bots
        .values()
        .filter(|bot| {
            bot.is_active()
                && bot.status == "active"
                && !bot.is_analyst
                && !bot.actor_id.trim().is_empty()
        })
        .filter(|bot| world.venue_accounts.accounts.contains_key(&bot.actor_id))
        .filter_map(|bot| {
            if world.venue_balance(&bot.actor_id, Wallet::Vault) < entry_fee_cents {
                return None;
            }
            let remaining = effective_bot_weekly_remaining(bot, current_week);
            if remaining < entry_fee_cents {
                return None;
            }
            Some(bot_view(world, bot, remaining))
        })
        .collect();
    eligible.sort_by(|left, right| left.actor_id.cmp(&right.actor_id));
    eligible
}

/// Deterministically selects the first `count` eligible bots ranked by hash of
/// `(world.seed, planned_serial, actor_id)` with ascending actor-id tiebreak.
#[must_use]
pub(crate) fn select_battle_bots(
    world: &World,
    eligible: &[BattleBotView],
    count: u32,
    planned_serial: u64,
) -> Vec<BattleBotView> {
    select_battle_bots_ranked(world.seed, eligible, count, planned_serial)
}

/// Determines the winning seat and tie-break metadata for a battle.
///
/// Highest selects the maximum seat total, Underdog the minimum. Remaining
/// ties are broken by sorted-descending outcome-value vectors compared
/// lexicographically higher (Highest) or lower (Underdog). If seats still
/// tie, `tie_roll.unwrap_or(0) % tied_seats.len()` selects from the ascending
/// tied seats and records the tie-break metadata.
#[must_use]
pub(crate) fn battle_winner_seat(
    mode: BattleMode,
    seat_values: &[i64],
    seat_outcome_vectors: &[Vec<i64>],
    tie_roll: Option<u64>,
) -> (u8, Option<BattleTieBreakWire>) {
    if seat_values.is_empty() {
        return (0, None);
    }
    let seat_count = seat_values.len();
    let sorted_vectors: Vec<Vec<i64>> = (0..seat_count)
        .map(|index| {
            let mut vector = seat_outcome_vectors.get(index).cloned().unwrap_or_default();
            vector.sort_unstable_by(|left, right| right.cmp(left));
            vector
        })
        .collect();
    let best_total = match mode {
        BattleMode::Highest => seat_values.iter().copied().max().unwrap_or(0),
        BattleMode::Underdog => seat_values.iter().copied().min().unwrap_or(0),
    };
    let candidates: Vec<usize> = (0..seat_count)
        .filter(|index| seat_values.get(*index).copied().unwrap_or(0) == best_total)
        .collect();
    let Some(&first) = candidates.first() else {
        return (0, None);
    };
    let mut best_index = first;
    for &index in candidates.iter().skip(1) {
        let ordering = sorted_vectors
            .get(index)
            .cmp(&sorted_vectors.get(best_index));
        let better = match mode {
            BattleMode::Highest => ordering == Ordering::Greater,
            BattleMode::Underdog => ordering == Ordering::Less,
        };
        if better {
            best_index = index;
        }
    }
    let tied: Vec<usize> = candidates
        .into_iter()
        .filter(|index| sorted_vectors.get(*index) == sorted_vectors.get(best_index))
        .collect();
    if tied.len() <= 1 {
        let winner = u8::try_from(best_index).unwrap_or(0);
        return (winner, None);
    }
    let tied_seats: Vec<u8> = tied
        .iter()
        .map(|index| u8::try_from(*index).unwrap_or(0))
        .collect();
    let tied_len = u64::try_from(tied.len()).unwrap_or(1).max(1);
    let raw_roll = tie_roll.unwrap_or(0);
    let roll = raw_roll % tied_len;
    let selected = usize::try_from(roll).unwrap_or(0);
    let winner = tied_seats.get(selected).copied().unwrap_or(0);
    (
        winner,
        Some(BattleTieBreakWire {
            tied_seats,
            roll_bps: i64::try_from(raw_roll).unwrap_or(i64::MAX),
            winner_seat: winner,
        }),
    )
}

/// Allocates the winner's entry fee across minted outcomes using
/// deterministic largest-remainder proportional allocation.
///
/// Values `<= 0` in total assign the whole fee to the first outcome and zero
/// to the rest. Bases are nonnegative and always sum exactly to the fee.
#[must_use]
pub(crate) fn allocate_battle_basis(entry_fee_cents: i64, outcome_values: &[i64]) -> Vec<i64> {
    let count = outcome_values.len();
    if count == 0 {
        return Vec::new();
    }
    let fee = i128::from(entry_fee_cents.max(0));
    if fee == 0 {
        return vec![0; count];
    }
    let values: Vec<i128> = outcome_values
        .iter()
        .map(|value| i128::from((*value).max(0)))
        .collect();
    let total: i128 = values.iter().copied().sum();
    if total <= 0 {
        let mut bases = vec![0_i64; count];
        bases[0] = entry_fee_cents.max(0);
        return bases;
    }
    let mut bases: Vec<i128> = Vec::with_capacity(count);
    let mut remainders: Vec<(i128, usize)> = Vec::with_capacity(count);
    let mut assigned: i128 = 0;
    for (index, value) in values.into_iter().enumerate() {
        let product = fee.checked_mul(value).unwrap_or(i128::MAX);
        let base = product / total;
        let remainder = product % total;
        bases.push(base);
        remainders.push((remainder, index));
        assigned = assigned.saturating_add(base);
    }
    let mut leftover = fee.saturating_sub(assigned);
    remainders.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    for (_, index) in remainders {
        if leftover <= 0 {
            break;
        }
        if let Some(slot) = bases.get_mut(index) {
            *slot = slot.saturating_add(1);
            leftover -= 1;
        }
    }
    bases
        .into_iter()
        .map(|base| i64::try_from(base).unwrap_or(i64::MAX))
        .collect()
}
