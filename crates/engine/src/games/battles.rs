//! Case Battles: read-only quotes, bot eligibility/selection and atomic
//! Highest/Underdog battle execution.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use domain::enums::Wallet;
use domain::format_usd_cents;
use domain::games::{
    BattleMode, GAME_BATTLE_MAX_CASES, GAME_BATTLE_MAX_OPPONENTS, GAME_HISTORY_RECORD_MAX_BYTES,
    GameCaseDef, GameCaseRarity, GameCaseTheme, PoolType,
};
use domain::rng::{StreamRng, splitmix64};
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::alerts::{GamePrizeAlert, emit_game_alerts};
use crate::games::cases::select_case_drop_entry;
use crate::games::catalog::CaseUnavailableReason;
use crate::games::prizes::{
    GamePrizeOutcome, RolledPrizeAttrs, UniqueCollisionSet, mint_exact_sku_prize_prepared,
    roll_exact_sku_prize_attrs,
};
use crate::games::state::{
    BattleOutcomeRecord, BattleSeatRecord, BattleTieBreakRecord, CompactOutcome, GameFeedEntry,
    GameOutcomeWire, GameRecord, GameValidationIssue,
};
use crate::games::value::{
    intrinsic_instance_value_cents_for_meta, unique_authored_bounds,
    world_usable_reference_price_cents,
};
use crate::ledger::LedgerKind;
use crate::progression::time::week_index;
use crate::util::fnv1a;
use crate::vault::floats::resolve_float_bounds;
use crate::vault::unique::pattern_for_catalog;
use crate::world::World;

/// Case Battle request: ordered case sequence repeated per seat, requested bot
/// opponents and winner mode (defaults to Highest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BattleRequest {
    /// Ordered case sequence (`1..=5`, repetition allowed).
    pub case_ids: Vec<String>,
    /// Number of bot opponents (`1..=3`; seats = 1 + opponents).
    pub opponents: u32,
    /// Winner determination mode (defaults to `highest`).
    #[serde(default)]
    pub mode: BattleMode,
}

/// Compact case metadata for a battle quote/result case sequence entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleCaseInfo {
    /// Stable case id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Fixed case price in cents.
    pub price_cents: i64,
    /// Case rarity tier.
    pub rarity: GameCaseRarity,
    /// Category focus.
    pub pool_type: PoolType,
    /// Derived availability at current world time/events.
    pub available: bool,
    /// Explicit unavailable reason when locked.
    pub unavailable_reason: Option<CaseUnavailableReason>,
    /// Presentation theme.
    pub theme: GameCaseTheme,
}

/// Eligible bot opponent view exposed in battle quotes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleBotView {
    /// Bot firm id (`BotsState::bots` key).
    pub firm_id: String,
    /// Bot actor id owning the venue account and inventory.
    pub actor_id: String,
    /// Display name.
    pub name: String,
    /// Bot archetype.
    pub archetype: String,
    /// Initials avatar fallback.
    pub initials: String,
    /// Avatar color hex.
    pub avatar_color: String,
    /// Current Vault venue balance in cents.
    pub vault_balance_cents: i64,
    /// Effective current-week weekly budget remaining in cents.
    pub weekly_budget_remaining_cents: i64,
}

/// Non-binding read-only Case Battle quote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleQuote {
    /// Whether the request passed business validation.
    pub valid: bool,
    /// Business validation issues when invalid.
    pub errors: Vec<GameValidationIssue>,
    /// Requested winner mode.
    pub mode: BattleMode,
    /// Ordered case id sequence.
    pub case_ids: Vec<String>,
    /// Case metadata cards for resolved cases.
    pub case_cards: Vec<BattleCaseInfo>,
    /// Entry fee per seat when cases are valid.
    pub entry_fee_cents: Option<i64>,
    /// Requested bot opponent count.
    pub opponents: u32,
    /// All eligible bots sorted by actor id (read-only, non-binding).
    pub eligible_bots: Vec<BattleBotView>,
    /// First `opponents` deterministically ranked bots.
    pub selected_bots: Vec<BattleBotView>,
    /// Whether an execute request could currently proceed.
    pub can_execute: bool,
}

/// One seat/case outcome delivered in the compact battle wire response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleOutcomeWire {
    /// Zero-based case sequence index.
    pub case_index: u8,
    /// Compact delivered outcome including its roll.
    pub outcome: GameOutcomeWire,
}

/// Per-seat battle result with compact outcomes and totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleSeatResult {
    /// Zero-based seat index (seat 0 = player, seats 1.. = bots).
    pub seat_index: u8,
    /// Actor id of the seat opener.
    pub actor_id: String,
    /// `profile` or `bot`.
    pub actor_kind: String,
    /// Actor display name.
    pub actor_name: String,
    /// Whether this seat won all outcomes.
    pub is_winner: bool,
    /// Entry fee paid by this seat in cents.
    pub entry_fee_cents: i64,
    /// Sum of this seat's outcome intrinsic values in cents.
    pub outcome_value_cents: i64,
    /// Per-case compact outcome wires in case sequence order.
    pub outcomes: Vec<BattleOutcomeWire>,
}

/// Uniform tie-break draw metadata for a battle result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleTieBreakWire {
    /// Tied seat indices in ascending order.
    pub tied_seats: Vec<u8>,
    /// Uniform tie-draw index (`0..tied_seats.len()`) in roll storage units.
    pub roll_bps: i64,
    /// Selected winner seat.
    pub winner_seat: u8,
}

/// Full executed Case Battle result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleResult {
    /// Persisted history record id (`game_000001`).
    pub record_id: String,
    /// Global game mutation serial used for RNG derivation.
    pub serial: u64,
    /// Winner determination mode.
    pub mode: BattleMode,
    /// Ordered case sequence.
    pub case_ids: Vec<String>,
    /// Ordered case metadata cards.
    pub case_cards: Vec<BattleCaseInfo>,
    /// Entry fee per seat in cents.
    pub entry_fee_cents: i64,
    /// All seats in seat-index order.
    pub seats: Vec<BattleSeatResult>,
    /// Winning seat index.
    pub winner_seat: u8,
    /// Tie-break draw metadata when required.
    pub tie_break: Option<BattleTieBreakWire>,
    /// Informational player net (`player_outcome_value_cents - entry_fee_cents`).
    pub player_net_cents: i64,
    /// Player outcome value (combined battle outcome value on win, else 0).
    pub player_outcome_value_cents: i64,
    /// Sum of all seats' outcome intrinsic values in cents.
    pub total_outcome_value_cents: i64,
    /// Bounded human-readable result summary.
    pub message: String,
    /// Opt-in saved-preference auto-sell summary for player-won outcomes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_sell: Option<crate::games::GameAutoSellResult>,
}

fn issue_from_error(err: &WorldError, field: Option<&str>) -> GameValidationIssue {
    GameValidationIssue {
        code: err.code().to_string(),
        message: err.to_string(),
        field: field.map(str::to_string),
    }
}

fn invalid_request_issue(message: String, field: &str) -> GameValidationIssue {
    GameValidationIssue {
        code: "invalid_game_request".to_string(),
        message,
        field: Some(field.to_string()),
    }
}

fn case_info(world: &World, case: &GameCaseDef) -> BattleCaseInfo {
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

fn select_battle_bots_ranked(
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

impl World {
    /// Builds a strictly read-only, non-binding Case Battle quote.
    ///
    /// Missing/retired profiles and an unavailable games catalog are surfaced
    /// as errors. Expected business validation failures return `Ok` with
    /// `valid == false`, structured `errors` and `can_execute == false`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`], [`WorldError::ProfileRetired`]
    /// or [`WorldError::GamesUnavailable`].
    #[allow(clippy::too_many_lines)]
    pub fn battle_quote(
        &self,
        profile_id: &str,
        request: &BattleRequest,
    ) -> Result<BattleQuote, WorldError> {
        let actor = self.resolve_game_actor(profile_id)?;
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }

        let mut errors = Vec::new();
        let case_count = request.case_ids.len();
        let cases_in_bounds = (1..=GAME_BATTLE_MAX_CASES).contains(&case_count);
        if !cases_in_bounds {
            errors.push(invalid_request_issue(
                format!("battle must contain 1..={GAME_BATTLE_MAX_CASES} cases, got {case_count}"),
                "case_ids",
            ));
        }
        let opponents_in_bounds = request.opponents >= 1
            && usize::try_from(request.opponents)
                .is_ok_and(|count| count <= GAME_BATTLE_MAX_OPPONENTS);
        if !opponents_in_bounds {
            errors.push(invalid_request_issue(
                format!(
                    "opponents must be in 1..={GAME_BATTLE_MAX_OPPONENTS}, got {}",
                    request.opponents
                ),
                "opponents",
            ));
        }

        let mut case_cards = Vec::new();
        let mut entry_fee_cents = None;
        if cases_in_bounds {
            let mut cases_ok = true;
            let mut total: i128 = 0;
            let mut sum_ok = true;
            for case_id in &request.case_ids {
                let Some(case) = self.games_catalog.case(case_id) else {
                    cases_ok = false;
                    errors.push(issue_from_error(
                        &WorldError::GameCaseNotFound(case_id.clone()),
                        Some("case_ids"),
                    ));
                    continue;
                };
                let card = case_info(self, case);
                let available = card.available;
                let reason = card.unavailable_reason;
                case_cards.push(card);
                if !available {
                    cases_ok = false;
                    let err = match reason {
                        Some(CaseUnavailableReason::Season) => {
                            WorldError::GameCaseUnavailableSeason(case_id.clone())
                        }
                        Some(CaseUnavailableReason::Event) => {
                            WorldError::GameCaseUnavailableEvent(case_id.clone())
                        }
                        None => WorldError::GamesUnavailable,
                    };
                    errors.push(issue_from_error(&err, Some("case_ids")));
                    continue;
                }
                if case.price_cents <= 0 {
                    cases_ok = false;
                    sum_ok = false;
                    errors.push(invalid_request_issue(
                        "case price must be positive".to_string(),
                        "case_ids",
                    ));
                    continue;
                }
                if let Some(next) = total.checked_add(i128::from(case.price_cents)) {
                    total = next;
                } else {
                    cases_ok = false;
                    sum_ok = false;
                }
            }
            if cases_ok && sum_ok {
                match i64::try_from(total) {
                    Ok(fee) => entry_fee_cents = Some(fee),
                    Err(_) => errors.push(invalid_request_issue(
                        "battle entry fee overflow".to_string(),
                        "case_ids",
                    )),
                }
            }
        }

        let mut eligible_bots = Vec::new();
        let mut selected_bots = Vec::new();
        if let Some(fee) = entry_fee_cents {
            eligible_bots = eligible_battle_bots_read_only(self, fee);
            if !actor.is_profile() {
                eligible_bots.retain(|bot| bot.actor_id != actor.id);
            }
            if opponents_in_bounds {
                selected_bots = select_battle_bots(
                    self,
                    &eligible_bots,
                    request.opponents,
                    self.games.next_serial,
                );
                let selected_count = u32::try_from(selected_bots.len()).unwrap_or(u32::MAX);
                if selected_count < request.opponents {
                    let available = u32::try_from(eligible_bots.len()).unwrap_or(u32::MAX);
                    errors.push(issue_from_error(
                        &WorldError::InsufficientBattleBots {
                            requested: request.opponents,
                            available,
                        },
                        Some("opponents"),
                    ));
                }
            }
        }
        let valid = errors.is_empty();
        let can_execute = valid
            && opponents_in_bounds
            && selected_bots.len() == usize::try_from(request.opponents).unwrap_or(usize::MAX);
        Ok(BattleQuote {
            valid,
            errors,
            mode: request.mode,
            case_ids: request.case_ids.clone(),
            case_cards,
            entry_fee_cents,
            opponents: request.opponents,
            eligible_bots,
            selected_bots,
            can_execute,
        })
    }

    /// Atomically executes a Case Battle against 1..=3 eligible bots.
    ///
    /// All validation, bot week/budget charging, wallet debits, outcome rolls,
    /// minting, history/feed/stats updates and revision bump run on an internal
    /// trial clone committed only on success, so failures leave the world
    /// byte-identical and consume no serial/RNG. Every seat opens every case in
    /// sequence order from one deterministic `games_battle` stream; the winner
    /// receives all minted outcomes with the winner's own entry fee allocated
    /// as cost basis.
    ///
    /// # Errors
    ///
    /// Returns profile/games errors, [`WorldError::InvalidGameRequest`] for
    /// request bounds/serial/record overflow, case availability and missing
    /// usable pricing errors before any mutation,
    /// [`WorldError::InsufficientBattleBots`] when eligible bots are
    /// insufficient or fail trial week/budget checks, and
    /// [`WorldError::InsufficientFunds`] when the player Vault lacks the entry
    /// fee.
    #[allow(clippy::too_many_lines)]
    pub fn execute_case_battle(
        &mut self,
        profile_id: &str,
        request: &BattleRequest,
        now_ms: i64,
    ) -> Result<BattleResult, WorldError> {
        let actor = self.resolve_game_actor(profile_id)?;
        let actor_id = actor.id.clone();
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let mut trial = self.clone();
        let world_time_ms = trial.world_time_ms;
        let serial = trial.games.next_serial;
        let next_serial = serial
            .checked_add(1)
            .ok_or_else(|| WorldError::InvalidGameRequest("game serial overflow".to_string()))?;
        let record_id = format!("game_{serial:06}");

        // 1-2. Shape/case/fee/bot selection and prevalidation on the trial.
        let (fee, case_cards, selected_bots) =
            ensure_battle_request_valid(&trial, &actor, request)?;
        let player_available = trial.venue_balance(&actor_id, Wallet::Vault);
        if player_available < fee {
            return Err(WorldError::InsufficientFunds {
                required_cents: fee,
                available_cents: player_available,
            });
        }
        let seat_count = 1 + selected_bots.len();
        let total_fee = fee
            .checked_mul(i64::try_from(seat_count).unwrap_or(i64::MAX))
            .ok_or_else(|| {
                WorldError::InvalidGameRequest("battle total fee overflow".to_string())
            })?;
        let mut cases: Vec<GameCaseDef> = Vec::with_capacity(request.case_ids.len());
        let mut unique_skus: BTreeSet<String> = BTreeSet::new();
        for case_id in &request.case_ids {
            let case = trial
                .games_catalog
                .case(case_id)
                .cloned()
                .ok_or_else(|| WorldError::GameCaseNotFound(case_id.clone()))?;
            select_case_drop_entry(&case, 0)?;
            for entry in &case.drop_table {
                let meta = trial
                    .catalog
                    .sku(&entry.sku)
                    .ok_or_else(|| WorldError::InvalidSku(entry.sku.clone()))?;
                if trial.catalog.base(&meta.base_id).is_none() {
                    return Err(WorldError::InvalidSku(entry.sku.clone()));
                }
                if world_usable_reference_price_cents(&trial, &entry.sku).is_none() {
                    return Err(WorldError::GamesUnavailable);
                }
                if !meta.stackable {
                    unique_authored_bounds(meta)?;
                    unique_skus.insert(entry.sku.clone());
                }
            }
            cases.push(case);
        }
        let mut collisions = UniqueCollisionSet::from_inventory_for_skus(&trial, unique_skus);

        // 3. Roll selected bot weeks on game time and charge weekly budgets
        // before any wallet debit; any failure aborts the whole request.
        for bot in &selected_bots {
            trial.bot_roll_week(&bot.firm_id, trial.world_time_ms);
        }
        let current_week = week_index(trial.world_time_ms);
        let mut chargeable: Vec<&BattleBotView> = Vec::with_capacity(selected_bots.len());
        for bot in &selected_bots {
            let Some(firm) = trial.bots.bots.get(&bot.firm_id) else {
                continue;
            };
            if !firm.is_active() || firm.is_analyst || firm.status != "active" {
                continue;
            }
            if firm.actor_id.trim().is_empty() || firm.actor_id != bot.actor_id {
                continue;
            }
            if !trial.venue_accounts.accounts.contains_key(&bot.actor_id) {
                continue;
            }
            if trial.venue_balance(&bot.actor_id, Wallet::Vault) < fee {
                continue;
            }
            let remaining = if firm.week_index == current_week {
                firm.weekly_budget_cents
                    .saturating_sub(firm.weekly_spent_cents)
                    .max(0)
            } else {
                firm.weekly_budget_cents.max(0)
            };
            if remaining < fee {
                continue;
            }
            chargeable.push(bot);
        }
        if chargeable.len() < selected_bots.len() {
            return Err(WorldError::InsufficientBattleBots {
                requested: request.opponents,
                available: u32::try_from(chargeable.len()).unwrap_or(u32::MAX),
            });
        }
        let mut charged = 0u32;
        for bot in &chargeable {
            if !trial.bot_charge_budget(&bot.firm_id, fee) {
                return Err(WorldError::InsufficientBattleBots {
                    requested: request.opponents,
                    available: charged,
                });
            }
            charged = charged.saturating_add(1);
        }

        // 4. Debit all seats and book the exact combined fee to the house.
        // Any later failure returns before the trial is committed, keeping
        // the whole battle atomic.
        let reference = Some(record_id.clone());
        trial.debit_venue_wallet(
            &actor_id,
            Wallet::Vault,
            fee,
            LedgerKind::GameBattleEntry,
            reference.clone(),
            "game battle entry",
            now_ms,
        )?;
        for bot in &selected_bots {
            trial.debit_venue_wallet(
                &bot.actor_id,
                Wallet::Vault,
                fee,
                LedgerKind::GameBattleEntry,
                reference.clone(),
                "game battle entry",
                now_ms,
            )?;
        }
        crate::economy::house_collect_fee(
            &mut trial,
            total_fee,
            Some(record_id.clone()),
            "game battle entry fee",
            now_ms,
        )?;
        trial.record_fee_paid(&actor_id, fee);
        for bot in &selected_bots {
            trial.record_fee_paid(&bot.actor_id, fee);
        }

        // 5. Roll every seat/case in documented deterministic order from one
        // shared stream and plan outcomes without minting yet.
        let big_pull_threshold = trial.rules.crafting.containers.big_pull_threshold_cents;
        let mut rng = StreamRng::derive(trial.seed, "games_battle", serial);
        let mut planned: Vec<PlannedBattleOutcome> = Vec::with_capacity(seat_count * cases.len());
        for seat_index in 0..seat_count {
            for (case_index, case) in cases.iter().enumerate() {
                let roll_bps = i64::try_from(rng.below(10_000)).unwrap_or(0);
                let entry = select_case_drop_entry(case, roll_bps)?;
                let Some(reference) = world_usable_reference_price_cents(&trial, &entry.sku) else {
                    return Err(WorldError::GamesUnavailable);
                };
                let attrs =
                    roll_exact_sku_prize_attrs(&trial, &mut rng, &entry.sku, &mut collisions)?;
                let value_cents = if let Some(rolled) = attrs {
                    let Some(meta) = trial.catalog.sku(&entry.sku) else {
                        return Err(WorldError::InvalidSku(entry.sku.clone()));
                    };
                    let (min, max) = unique_authored_bounds(meta)?;
                    let (lo, hi) = resolve_float_bounds(Some(min), Some(max), meta.wear.as_deref());
                    let float_micro = rolled.float_micro.clamp(lo, hi);
                    let (pattern_tier, _) =
                        pattern_for_catalog(&trial.catalog, &entry.sku, rolled.pattern_seed);
                    intrinsic_instance_value_cents_for_meta(
                        &trial.rules.crafting,
                        reference,
                        meta,
                        float_micro,
                        pattern_tier.as_deref(),
                    )
                } else {
                    reference
                };
                planned.push(PlannedBattleOutcome {
                    seat_index: u8::try_from(seat_index).unwrap_or(0),
                    case_index: u8::try_from(case_index).unwrap_or(0),
                    sku: entry.sku.clone(),
                    attrs,
                    roll_bps,
                    value_cents,
                });
            }
        }

        // 6. Compute seat totals/vectors and winner (tie draw happens after
        // all outcome rolls; no further draws follow).
        let mut seat_vectors: Vec<Vec<i64>> = (0..seat_count)
            .map(|_| Vec::with_capacity(cases.len()))
            .collect();
        for outcome in &planned {
            if let Some(vector) = seat_vectors.get_mut(usize::from(outcome.seat_index)) {
                vector.push(outcome.value_cents);
            }
        }
        let seat_values: Vec<i64> = seat_vectors
            .iter()
            .map(|vector| {
                vector
                    .iter()
                    .fold(0_i64, |acc, value| acc.saturating_add(*value))
            })
            .collect();
        let (mut winner_seat, mut tie_break) =
            battle_winner_seat(request.mode, &seat_values, &seat_vectors, None);
        if let Some(tie) = tie_break {
            let tied_len = u64::try_from(tie.tied_seats.len()).unwrap_or(1).max(1);
            let tie_draw = rng.below(tied_len);
            let (drawn_winner, drawn_tie_break) =
                battle_winner_seat(request.mode, &seat_values, &seat_vectors, Some(tie_draw));
            winner_seat = drawn_winner;
            tie_break = drawn_tie_break;
        }
        let winner_is_player = winner_seat == 0;

        // 7. Mint all planned outcomes directly to the winner with the
        // winner's own fee allocated across all outcomes in mint order.
        let mut seat_actors: Vec<SeatActor> = Vec::with_capacity(seat_count);
        seat_actors.push(SeatActor {
            id: actor_id.clone(),
            kind: actor.actor_kind_str().to_string(),
            name: actor.name.clone(),
        });
        for bot in &selected_bots {
            seat_actors.push(SeatActor {
                id: bot.actor_id.clone(),
                kind: "bot".to_string(),
                name: bot.name.clone(),
            });
        }
        let winner_actor = seat_actors
            .get(usize::from(winner_seat))
            .cloned()
            .unwrap_or(SeatActor {
                id: actor_id.clone(),
                kind: actor.actor_kind_str().to_string(),
                name: String::new(),
            });
        let winner_owner_id = winner_actor.id.clone();
        let winner_is_profile = winner_actor.kind == "profile";
        let planned_values: Vec<i64> = planned.iter().map(|outcome| outcome.value_cents).collect();
        let bases = allocate_battle_basis(fee, &planned_values);
        let mut minted: Vec<GamePrizeOutcome> = Vec::with_capacity(planned.len());
        for (index, outcome) in planned.iter().enumerate() {
            let case_id = cases
                .get(usize::from(outcome.case_index))
                .map_or_else(String::new, |case| case.id.clone());
            let opener_actor_id = seat_actors
                .get(usize::from(outcome.seat_index))
                .map_or_else(|| actor_id.clone(), |seat_actor| seat_actor.id.clone());
            let note = format!(
                "battle opener {} seat {} case {} winner {} mode {}",
                actor_id,
                opener_actor_id,
                case_id,
                winner_owner_id,
                request.mode.as_str()
            );
            let entry_basis = bases.get(index).copied().unwrap_or(0);
            let prize = mint_exact_sku_prize_prepared(
                &mut trial,
                &winner_owner_id,
                &outcome.sku,
                entry_basis,
                "game_battle",
                "game_battle",
                &note,
                Some(big_pull_threshold),
                !winner_is_profile,
                outcome.attrs,
            )?;
            minted.push(prize);
        }

        // 8. Build wire/record structures, increment serial once and push
        // bounded history.
        let mut wires_by_seat: Vec<Vec<BattleOutcomeWire>> = (0..seat_count)
            .map(|_| Vec::with_capacity(cases.len()))
            .collect();
        for (outcome, prize) in planned.iter().zip(&minted) {
            let wire = GameOutcomeWire {
                kind: prize.kind,
                item_id: prize.item_id.clone(),
                sku: prize.sku.clone(),
                display_name: trial.catalog.display_name_for_sku(&prize.sku),
                estimated_value_cents: prize.estimated_value_cents,
                roll_bps: outcome.roll_bps,
                float_micro: prize.float_micro,
                pattern_tier: prize.pattern_tier.clone(),
                pattern_seed: prize.pattern_seed,
            };
            if let Some(seat_outcomes) = wires_by_seat.get_mut(usize::from(outcome.seat_index)) {
                seat_outcomes.push(BattleOutcomeWire {
                    case_index: outcome.case_index,
                    outcome: wire,
                });
            }
        }
        let mut seats_result: Vec<BattleSeatResult> = Vec::with_capacity(seat_count);
        let mut seats_record: Vec<BattleSeatRecord> = Vec::with_capacity(seat_count);
        for (seat_index, actor) in seat_actors.iter().enumerate() {
            let outcomes = wires_by_seat.get(seat_index).cloned().unwrap_or_default();
            let outcome_value_cents = seat_values.get(seat_index).copied().unwrap_or(0);
            let seat_index_u8 = u8::try_from(seat_index).unwrap_or(0);
            seats_result.push(BattleSeatResult {
                seat_index: seat_index_u8,
                actor_id: actor.id.clone(),
                actor_kind: actor.kind.clone(),
                actor_name: actor.name.clone(),
                is_winner: seat_index_u8 == winner_seat,
                entry_fee_cents: fee,
                outcome_value_cents,
                outcomes: outcomes.clone(),
            });
            seats_record.push(BattleSeatRecord {
                seat_index: seat_index_u8,
                actor_id: actor.id.clone(),
                actor_kind: actor.kind.clone(),
                actor_name: actor.name.clone(),
                outcome_value_cents,
                outcomes: outcomes
                    .iter()
                    .map(|outcome| BattleOutcomeRecord {
                        case_index: outcome.case_index,
                        roll_bps: outcome.outcome.roll_bps,
                        outcome: CompactOutcome::from_wire(&outcome.outcome),
                    })
                    .collect(),
            });
        }
        let total_outcome_value_cents = seat_values
            .iter()
            .fold(0_i64, |acc, value| acc.saturating_add(*value));
        let player_outcome_value_cents = if winner_is_player {
            total_outcome_value_cents
        } else {
            0
        };
        let player_net_cents = player_outcome_value_cents.saturating_sub(fee);
        let tie_break_record = tie_break.as_ref().map(|tie| BattleTieBreakRecord {
            tied_seats: tie.tied_seats.clone(),
            roll_bps: tie.roll_bps,
            winner_seat: tie.winner_seat,
        });
        let record = GameRecord::Battle {
            id: record_id.clone(),
            serial,
            at_ms: now_ms,
            world_time_ms,
            mode: request.mode,
            case_ids: request.case_ids.clone(),
            entry_fee_cents: fee,
            seats: seats_record,
            winner_seat,
            tie_break: tie_break_record,
            player_net_cents,
            player_outcome_value_cents,
        };
        if record.serialized_len() > GAME_HISTORY_RECORD_MAX_BYTES {
            return Err(WorldError::InvalidGameRequest(format!(
                "battle history record exceeds {GAME_HISTORY_RECORD_MAX_BYTES} bytes"
            )));
        }
        trial.games.next_serial = next_serial;
        let history_pushed = if actor.is_profile() {
            trial.games.push_history(&actor_id, record)
        } else {
            trial.games.prune_inactive_npc_actors(&trial.bots);
            trial.games.push_npc_history(&actor_id, record)
        };
        if !history_pushed {
            return Err(WorldError::InvalidGameRequest(format!(
                "battle history record exceeds {GAME_HISTORY_RECORD_MAX_BYTES} bytes"
            )));
        }

        // 9. Stats, season progression, bot stats, feed and player
        // notification/journal updates.
        let minted_values: Vec<i64> = minted
            .iter()
            .map(|prize| prize.estimated_value_cents)
            .collect();
        let player_outcome_values: &[i64] = if winner_is_player {
            minted_values.as_slice()
        } else {
            &[]
        };
        if actor.is_profile() {
            let games_profile = trial.games.profile_mut_or_insert(&actor_id);
            crate::games::progression::ensure_current_season_on_write(games_profile, world_time_ms);
            games_profile.record_battle(
                request.mode,
                winner_is_player,
                fee,
                player_outcome_values,
                total_outcome_value_cents,
                world_time_ms,
            );
            let _ = crate::games::progression::sync_lifetime_achievements(
                &mut trial,
                &actor_id,
                world_time_ms,
            );
            trial.games.prune_inactive_bot_stats(&trial.bots);
            for (offset, bot) in selected_bots.iter().enumerate() {
                let bot_won = winner_seat == u8::try_from(offset + 1).unwrap_or(u8::MAX);
                trial
                    .games
                    .record_bot_battle(&bot.firm_id, request.mode, bot_won, world_time_ms);
            }
            let first_case = cases.first();
            trial.games.push_feed(GameFeedEntry {
                id: format!("game_feed_{serial}_0"),
                at_ms: now_ms,
                world_time_ms,
                kind: "battle_win".to_string(),
                actor_id: winner_actor.id.clone(),
                actor_kind: winner_actor.kind.clone(),
                actor_name: winner_actor.name.clone(),
                case_id: first_case.map(|case| case.id.clone()),
                case_rarity: first_case.map(|case| case.rarity),
                pool_type: first_case.map(|case| case.pool_type),
                sku: None,
                value_cents: total_outcome_value_cents,
                mode: Some(request.mode),
                big_pull: total_outcome_value_cents >= big_pull_threshold,
            });
        } else {
            let npc = trial
                .games
                .ensure_npc_actor_for_write(&actor_id, &trial.bots);
            npc.stats.record_battle(
                request.mode,
                winner_is_player,
                fee,
                player_outcome_values,
                total_outcome_value_cents,
                world_time_ms,
            );
        }
        let message = if winner_is_player {
            format!(
                "Won {seat_count}-seat {} case battle as winner {}: entry {}, outcomes worth {}",
                request.mode.as_str(),
                winner_actor.name,
                format_usd_cents(fee),
                format_usd_cents(total_outcome_value_cents)
            )
        } else {
            format!(
                "Lost {seat_count}-seat {} case battle to winner {}: entry {}, outcomes worth {}",
                request.mode.as_str(),
                winner_actor.name,
                format_usd_cents(fee),
                format_usd_cents(total_outcome_value_cents)
            )
        };
        if actor.is_profile()
            && let Some(profile) = trial.profile_mut(&actor_id)
        {
            let (kind, title) = if winner_is_player {
                ("game_battle_win", "Case battle win")
            } else {
                ("game_battle_loss", "Case battle loss")
            };
            profile.push_notification(now_ms, world_time_ms, kind, title, &message);
            profile.push_journal(now_ms, world_time_ms, kind, &message);
        }
        if actor.is_profile() && winner_is_player {
            let alerts: Vec<GamePrizeAlert> = minted
                .iter()
                .map(|prize| GamePrizeAlert {
                    kind: prize.kind,
                    item_id: prize.item_id.clone(),
                    sku: prize.sku.clone(),
                })
                .collect();
            emit_game_alerts(&mut trial, &actor_id, &alerts, now_ms);
        }

        // 10. Opt-in auto-sell of the player's won outcomes, then bump
        // revision and commit the trial atomically.
        let player_outcomes: Vec<crate::games::GameOutcomeWire> =
            if actor.is_profile() && winner_is_player {
                seats_result
                    .iter()
                    .flat_map(|seat| seat.outcomes.iter().map(|entry| entry.outcome.clone()))
                    .collect()
            } else {
                Vec::new()
            };
        let auto_sell = if actor.is_profile() {
            trial.auto_sell_game_results(&actor_id, &player_outcomes, now_ms)?
        } else {
            None
        };
        trial.revision = trial.revision.saturating_add(1);
        *self = trial;

        Ok(BattleResult {
            record_id,
            serial,
            mode: request.mode,
            case_ids: request.case_ids.clone(),
            case_cards,
            entry_fee_cents: fee,
            seats: seats_result,
            winner_seat,
            tie_break,
            player_net_cents,
            player_outcome_value_cents,
            total_outcome_value_cents,
            message,
            auto_sell,
        })
    }
}

struct PlannedBattleOutcome {
    seat_index: u8,
    case_index: u8,
    sku: String,
    attrs: Option<RolledPrizeAttrs>,
    roll_bps: i64,
    value_cents: i64,
}

#[derive(Clone)]
struct SeatActor {
    id: String,
    kind: String,
    name: String,
}

/// Validates a battle request for execution and returns the entry fee, case
/// cards and deterministically selected bots (read-only bot week evaluation).
///
/// # Errors
///
/// Returns profile/games errors, [`WorldError::InvalidGameRequest`] for bounds,
/// case availability errors, [`WorldError::InsufficientBattleBots`] when fewer
/// than `request.opponents` bots are eligible, and fee errors.
pub(crate) fn ensure_battle_request_valid(
    world: &World,
    actor: &crate::games::GameActor,
    request: &BattleRequest,
) -> Result<(i64, Vec<BattleCaseInfo>, Vec<BattleBotView>), WorldError> {
    if !world.games_catalog.is_available() {
        return Err(WorldError::GamesUnavailable);
    }
    if request.case_ids.is_empty() || request.case_ids.len() > GAME_BATTLE_MAX_CASES {
        return Err(WorldError::InvalidGameRequest(format!(
            "battle must contain 1..={GAME_BATTLE_MAX_CASES} cases, got {}",
            request.case_ids.len()
        )));
    }
    if request.opponents == 0
        || usize::try_from(request.opponents)
            .map_or(true, |count| count > GAME_BATTLE_MAX_OPPONENTS)
    {
        return Err(WorldError::InvalidGameRequest(format!(
            "opponents must be in 1..={GAME_BATTLE_MAX_OPPONENTS}, got {}",
            request.opponents
        )));
    }
    let fee = battle_entry_fee(world, &request.case_ids)?;
    let mut case_cards = Vec::with_capacity(request.case_ids.len());
    for case_id in &request.case_ids {
        let case = world
            .games_catalog
            .case(case_id)
            .ok_or_else(|| WorldError::GameCaseNotFound(case_id.clone()))?;
        case_cards.push(case_info(world, case));
    }
    let mut eligible = eligible_battle_bots_read_only(world, fee);
    if !actor.is_profile() {
        eligible.retain(|bot| bot.actor_id != actor.id);
    }
    let selected = select_battle_bots(world, &eligible, request.opponents, world.games.next_serial);
    if selected.len() < usize::try_from(request.opponents).unwrap_or(usize::MAX) {
        return Err(WorldError::InsufficientBattleBots {
            requested: request.opponents,
            available: u32::try_from(eligible.len()).unwrap_or(u32::MAX),
        });
    }
    Ok((fee, case_cards, selected))
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::games::{BattleMode, GameCaseRarity, GameCaseTheme, PoolType};
    use domain::rng::StreamRng;

    fn bot_view(actor_id: &str, vault_balance_cents: i64) -> BattleBotView {
        BattleBotView {
            firm_id: format!("firm_{actor_id}"),
            actor_id: actor_id.to_string(),
            name: format!("Bot {actor_id}"),
            archetype: "flipper".to_string(),
            initials: "BO".to_string(),
            avatar_color: "#000000".to_string(),
            vault_balance_cents,
            weekly_budget_remaining_cents: vault_balance_cents,
        }
    }

    #[test]
    fn battle_winner_seat_highest_underdog_and_vector_comparator() {
        let values = [100, 300, 200];
        let vectors = [vec![100], vec![300], vec![200]];
        let (highest, tie) = battle_winner_seat(BattleMode::Highest, &values, &vectors, None);
        assert_eq!(highest, 1);
        assert!(tie.is_none());
        let (underdog, tie) = battle_winner_seat(BattleMode::Underdog, &values, &vectors, None);
        assert_eq!(underdog, 0);
        assert!(tie.is_none());

        // Same totals; sorted-descending vectors break the tie in opposite
        // directions per mode. Input vectors are sorted internally.
        let tied_values = [20, 20, 20];
        let tied_vectors = [vec![10, 10], vec![20, 0], vec![15, 5]];
        let (highest, tie) =
            battle_winner_seat(BattleMode::Highest, &tied_values, &tied_vectors, None);
        assert_eq!(highest, 1);
        assert!(tie.is_none());
        let (underdog, tie) =
            battle_winner_seat(BattleMode::Underdog, &tied_values, &tied_vectors, None);
        assert_eq!(underdog, 0);
        assert!(tie.is_none());

        // Mixed zero/large crafted vectors with opposite mode winners.
        let vectors = [vec![0, 50], vec![45, 5], vec![20, 30]];
        let values = [50, 50, 50];
        assert_eq!(
            battle_winner_seat(BattleMode::Highest, &values, &vectors, Some(99)).0,
            0
        );
        assert_eq!(
            battle_winner_seat(BattleMode::Underdog, &values, &vectors, Some(99)).0,
            2
        );
    }

    #[test]
    fn battle_winner_seat_tie_explicit_and_uniform_ascending() {
        for seats in [2usize, 3, 4] {
            let values = vec![100_i64; seats];
            let vectors = vec![vec![100_i64]; seats];
            let expected_tied: Vec<u8> =
                (0..seats).map(|seat| u8::try_from(seat).unwrap()).collect();
            for roll in 0..seats as u64 {
                let (winner, tie) =
                    battle_winner_seat(BattleMode::Highest, &values, &vectors, Some(roll));
                let tie = tie.expect("tie-break metadata");
                assert_eq!(tie.tied_seats, expected_tied);
                assert_eq!(tie.roll_bps, i64::try_from(roll).unwrap());
                assert_eq!(usize::from(tie.winner_seat), usize::try_from(roll).unwrap());
                assert_eq!(winner, tie.winner_seat);
            }
            let (winner, tie) = battle_winner_seat(BattleMode::Underdog, &values, &vectors, None);
            let tie = tie.expect("tie-break metadata");
            assert_eq!(tie.roll_bps, 0);
            assert_eq!(winner, 0);
            assert_eq!(tie.winner_seat, 0);
        }

        // Uniform over many deterministic seeds for 4 tied seats.
        let values = vec![42_i64; 4];
        let vectors = vec![vec![42_i64]; 4];
        let mut counts = [0usize; 4];
        let draws = 4_000u64;
        for seed in 0..draws {
            let roll = StreamRng::derive(seed, "games_tie_test", 0).below(4);
            let (winner, tie) =
                battle_winner_seat(BattleMode::Underdog, &values, &vectors, Some(roll));
            assert_eq!(winner, u8::try_from(roll).unwrap());
            assert_eq!(tie.expect("tie").roll_bps, i64::try_from(roll).unwrap());
            counts[usize::try_from(roll).unwrap()] += 1;
        }
        for count in counts {
            let count_u64 = u64::try_from(count).unwrap();
            assert!(
                (800..=1_200).contains(&count_u64),
                "tie draw should be uniform, counts={counts:?}"
            );
        }
    }

    #[test]
    fn allocate_battle_basis_largest_remainder_exact() {
        assert!(allocate_battle_basis(0, &[]).is_empty());
        assert_eq!(allocate_battle_basis(100, &[0, 0, 0]), vec![100, 0, 0]);
        assert_eq!(allocate_battle_basis(100, &[1, 1, 1]), vec![34, 33, 33]);
        assert_eq!(allocate_battle_basis(10, &[1, 1, 1]), vec![4, 3, 3]);
        assert_eq!(allocate_battle_basis(10, &[1, 2, 5]), vec![1, 3, 6]);
        assert_eq!(allocate_battle_basis(7, &[1, 2, 4]), vec![1, 2, 4]);
        assert_eq!(allocate_battle_basis(100, &[1, 1, 4]), vec![17, 17, 66]);
        assert_eq!(allocate_battle_basis(5, &[2, 0, 3]), vec![2, 0, 3]);
        let values = [1_i64, 0, 3, 7, 11, 2, 19];
        let bases = allocate_battle_basis(12_345, &values);
        assert_eq!(bases.iter().copied().sum::<i64>(), 12_345);
        assert!(bases.iter().all(|base| *base >= 0));
        let huge_values = [1_i64, i64::MAX / 4, i64::MAX / 4, 0, 9];
        let huge_bases = allocate_battle_basis(999_999_999, &huge_values);
        assert_eq!(huge_bases.iter().copied().sum::<i64>(), 999_999_999);
        assert!(huge_bases.iter().all(|base| *base >= 0));
    }

    #[test]
    fn battle_bot_rank_matches_pinned_hash_formula_and_order() {
        let seed = 730_u64;
        let serial = 12_u64;
        let actor = "bot_firm_alpha";
        let expected = splitmix64(
            seed ^ fnv1a(actor.as_bytes()) ^ splitmix64(serial.wrapping_add(0x9E37_79B9_7F4A_7C15)),
        );
        assert_eq!(battle_bot_rank(seed, serial, actor), expected);

        let eligible = vec![
            bot_view("bot_c", 100),
            bot_view("bot_a", 100),
            bot_view("bot_d", 100),
            bot_view("bot_b", 100),
        ];
        let selected = select_battle_bots_ranked(seed, &eligible, 2, serial);
        assert_eq!(selected.len(), 2);
        let mut expected_order: Vec<BattleBotView> = eligible.clone();
        expected_order.sort_by(|left, right| {
            battle_bot_rank(seed, serial, &left.actor_id)
                .cmp(&battle_bot_rank(seed, serial, &right.actor_id))
                .then_with(|| left.actor_id.cmp(&right.actor_id))
        });
        assert_eq!(selected, expected_order[..2].to_vec());
        let repeated = select_battle_bots_ranked(seed, &eligible, 2, serial);
        assert_eq!(selected, repeated);
        let all = select_battle_bots_ranked(seed, &eligible, 10, serial);
        assert_eq!(all.len(), eligible.len());
        let ranks: Vec<u64> = all
            .iter()
            .map(|bot| battle_bot_rank(seed, serial, &bot.actor_id))
            .collect();
        assert!(ranks.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn battle_case_info_is_serializable_shape() {
        // Type/contract smoke check for BattleCaseInfo serialization fields.
        let info = BattleCaseInfo {
            id: "gcase_0001".to_string(),
            name: "Case".to_string(),
            price_cents: 100,
            rarity: GameCaseRarity::Common,
            pool_type: PoolType::Mixed,
            available: true,
            unavailable_reason: None,
            theme: GameCaseTheme {
                palette: "p".to_string(),
                icon: "i".to_string(),
                accent: "#000000".to_string(),
                hero_skus: vec![],
            },
        };
        let value = serde_json::to_value(&info).expect("case info serializes");
        assert_eq!(value["id"], "gcase_0001");
        assert_eq!(value["available"], true);
    }
}
