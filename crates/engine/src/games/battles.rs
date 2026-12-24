//! Case Battles: read-only quotes, bot eligibility/selection and atomic
//! Highest/Underdog battle execution.

use domain::enums::Wallet;
use domain::games::{
    BattleMode, GAME_BATTLE_MAX_CASES, GAME_BATTLE_MAX_OPPONENTS, GameCaseDef, GameCaseRarity,
    GameCaseTheme, PoolType,
};
use domain::rng::splitmix64;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::catalog::CaseUnavailableReason;
use crate::games::state::GameValidationIssue;
use crate::progression::time::week_index;
use crate::util::fnv1a;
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
        .map(|bot| {
            (
                battle_bot_rank(seed, planned_serial, &bot.actor_id),
                bot,
            )
        })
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
    pub fn battle_quote(
        &self,
        profile_id: &str,
        request: &BattleRequest,
    ) -> Result<BattleQuote, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }

        let mut errors = Vec::new();
        let case_count = request.case_ids.len();
        let cases_in_bounds = (1..=GAME_BATTLE_MAX_CASES).contains(&case_count);
        if !cases_in_bounds {
            errors.push(invalid_request_issue(
                format!(
                    "battle must contain 1..={GAME_BATTLE_MAX_CASES} cases, got {case_count}"
                ),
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
                match total.checked_add(i128::from(case.price_cents)) {
                    Some(next) => total = next,
                    None => {
                        cases_ok = false;
                        sum_ok = false;
                    }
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
            if opponents_in_bounds {
                selected_bots =
                    select_battle_bots(self, &eligible_bots, request.opponents, self.games.next_serial);
                let selected_count =
                    u32::try_from(selected_bots.len()).unwrap_or(u32::MAX);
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
    profile_id: &str,
    request: &BattleRequest,
) -> Result<(i64, Vec<BattleCaseInfo>, Vec<BattleBotView>), WorldError> {
    let profile = world
        .profile(profile_id)
        .ok_or(WorldError::ProfileNotFound)?;
    if profile.retired {
        return Err(WorldError::ProfileRetired);
    }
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
    let eligible = eligible_battle_bots_read_only(world, fee);
    let selected = select_battle_bots(world, &eligible, request.opponents, world.games.next_serial);
    if selected.len() < usize::try_from(request.opponents).unwrap_or(usize::MAX) {
        return Err(WorldError::InsufficientBattleBots {
            requested: request.opponents,
            available: u32::try_from(eligible.len()).unwrap_or(u32::MAX),
        });
    }
    Ok((fee, case_cards, selected))
}
