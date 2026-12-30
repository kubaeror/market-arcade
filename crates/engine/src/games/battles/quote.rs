use domain::games::{
    BattleMode, GAME_BATTLE_MAX_CASES, GAME_BATTLE_MAX_OPPONENTS, GameCaseRarity, GameCaseTheme,
    PoolType,
};
use serde::{Deserialize, Serialize};

use super::helpers::{
    case_info, eligible_battle_bots_read_only, invalid_request_issue, issue_from_error,
    select_battle_bots,
};
use crate::error::WorldError;
use crate::games::catalog::CaseUnavailableReason;
use crate::games::state::GameValidationIssue;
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
}
