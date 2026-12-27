//! Game case read models and atomic case-opening execution.

use domain::enums::Wallet;
use domain::format_usd_cents;
use domain::games::{
    GAME_CASE_BULK_MAX, GAME_FEED_MIN_VALUE_CENTS, GAME_HISTORY_RECORD_MAX_BYTES, GameCaseDef,
    GameDropEntry,
};
use domain::rng::StreamRng;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::alerts::{GamePrizeAlert, emit_game_alerts};
use crate::games::catalog::{
    BattleRulesView, CaseUnavailableReason, GameCaseDetail, GameCaseQuery, GameCasesOverview,
    UpgraderRulesView,
};
use crate::games::prizes::{UniqueCollisionSet, mint_exact_sku_prize};
use crate::games::state::{CompactOutcome, GameFeedEntry, GameOutcomeWire, GameRecord};
use crate::ledger::LedgerKind;
use crate::world::World;

impl World {
    /// Public game case catalog overview with filters, sorting, availability,
    /// Case of the Day and live EV/RTP.
    ///
    /// When no games artifact is attached this returns the unavailable shape
    /// without requiring pricing data.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when an attached catalog has a
    /// case drop SKU without usable pricing, and valuation errors for invalid
    /// catalog metadata.
    pub fn games_overview(&self, query: &GameCaseQuery) -> Result<GameCasesOverview, WorldError> {
        if !self.games_catalog.is_available() {
            return Ok(GameCasesOverview {
                available: false,
                games_version: None,
                case_count: 0,
                current_season: None,
                case_of_day: None,
                cases: Vec::new(),
                upgrader_rules: UpgraderRulesView::default(),
                battle_rules: BattleRulesView::default(),
            });
        }
        self.games_catalog.overview(self, query)
    }

    /// Full detail for one game case, including unavailable locked cases.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] without an attached catalog,
    /// [`WorldError::GameCaseNotFound`] for unknown ids, and fail-closed
    /// pricing/valuation errors.
    pub fn game_case_detail(&self, case_id: &str) -> Result<GameCaseDetail, WorldError> {
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let case = self
            .games_catalog
            .case(case_id)
            .ok_or_else(|| WorldError::GameCaseNotFound(case_id.to_string()))?;
        self.games_catalog.case_detail(self, case)
    }

    /// Atomically opens 1..=100 game cases in one request.
    ///
    /// All validation and mutations run on an internal trial clone committed
    /// only on success, so failures leave the world byte-identical. The serial
    /// increments once per request and all outcome rolls share one deterministic
    /// stream derived from `(seed, "games_case_open", serial)`.
    ///
    /// # Errors
    ///
    /// Returns profile/games/case availability errors, [`WorldError::InvalidGameRequest`]
    /// for qty bounds/invalid tables/overflow/history budget,
    /// [`WorldError::InsufficientFunds`] before any debit, and
    /// [`WorldError::GamesUnavailable`] when any drop SKU lacks usable pricing.
    #[allow(clippy::too_many_lines)]
    pub fn open_game_cases(
        &mut self,
        profile_id: &str,
        case_id: &str,
        request: &OpenGameCasesRequest,
        now_ms: i64,
    ) -> Result<OpenGameCasesResult, WorldError> {
        let actor = self.resolve_game_actor(profile_id)?;
        let actor_id = actor.id.clone();
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let case = self
            .games_catalog
            .case(case_id)
            .cloned()
            .ok_or_else(|| WorldError::GameCaseNotFound(case_id.to_string()))?;
        if let Some(entry) = case
            .drop_table
            .iter()
            .find(|entry| self.catalog.sku_is_souvenir_only(&entry.sku))
        {
            return Err(WorldError::InvalidGameRequest(format!(
                "game case `{}` drop table contains souvenir-only SKU `{}`",
                case.id, entry.sku
            )));
        }
        let availability = self.games_catalog.case_availability(self, &case);
        match availability.reason {
            Some(CaseUnavailableReason::Season) => {
                return Err(WorldError::GameCaseUnavailableSeason(case_id.to_string()));
            }
            Some(CaseUnavailableReason::Event) => {
                return Err(WorldError::GameCaseUnavailableEvent(case_id.to_string()));
            }
            None => {}
        }
        if !availability.available {
            return Err(WorldError::GamesUnavailable);
        }
        let qty = request.qty.unwrap_or(1);
        if qty == 0 || usize::try_from(qty).map_or(true, |qty| qty > GAME_CASE_BULK_MAX) {
            return Err(WorldError::InvalidGameRequest(format!(
                "qty must be in 1..={GAME_CASE_BULK_MAX}, got {qty}"
            )));
        }
        // Fail closed on missing usable pricing for any drop SKU before debit.
        self.games_catalog.live_case_economics(self, &case)?;
        if case.price_cents <= 0 {
            return Err(WorldError::InvalidGameRequest(
                "case price must be positive".to_string(),
            ));
        }
        let total_cost_cents = i128::from(case.price_cents)
            .checked_mul(i128::from(qty))
            .and_then(|total| i64::try_from(total).ok())
            .ok_or_else(|| {
                WorldError::InvalidGameRequest("case open total cost overflow".to_string())
            })?;
        let available_cents = self.venue_balance(&actor_id, Wallet::Vault);
        if available_cents < total_cost_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: total_cost_cents,
                available_cents,
            });
        }

        let mut trial = self.clone();
        let world_time_ms = trial.world_time_ms;
        let serial = trial.games.next_serial;
        let record_id = format!("game_{serial:06}");
        let actor_name = actor.name.clone();
        let mut rng = StreamRng::derive(trial.seed, "games_case_open", serial);
        let unique_skus: Vec<String> = case
            .drop_table
            .iter()
            .filter(|entry| {
                trial
                    .catalog
                    .sku(&entry.sku)
                    .is_some_and(|meta| !meta.stackable)
            })
            .map(|entry| entry.sku.clone())
            .collect();
        let mut collisions = UniqueCollisionSet::from_inventory_for_skus(&trial, unique_skus);

        trial.debit_venue_wallet(
            &actor_id,
            Wallet::Vault,
            total_cost_cents,
            LedgerKind::GameCaseOpen,
            Some(record_id.clone()),
            "game case open",
            now_ms,
        )?;
        crate::economy::house_collect_fee(
            &mut trial,
            total_cost_cents,
            Some(record_id.clone()),
            "game case open",
            now_ms,
        )?;
        trial.record_fee_paid(&actor_id, total_cost_cents);

        let big_pull_threshold = Some(trial.rules.crafting.containers.big_pull_threshold_cents);
        let provenance_note = format!("{actor_id} opened {}", case.id);
        let mut outcomes: Vec<GameOutcomeWire> = Vec::with_capacity(qty as usize);
        let mut outcome_big_pull: Vec<bool> = Vec::with_capacity(qty as usize);
        let mut outcome_values: Vec<i64> = Vec::with_capacity(qty as usize);
        let mut total_value_i128: i128 = 0;
        let mut best_value_cents: i64 = 0;
        let mut big_pull_count: u32 = 0;
        for _ in 0..qty {
            let roll_bps = i64::try_from(rng.below(10_000)).map_err(|_| {
                WorldError::InvalidGameRequest("case open roll overflow".to_string())
            })?;
            let entry = select_case_drop_entry(&case, roll_bps)?;
            let prize = mint_exact_sku_prize(
                &mut trial,
                &mut rng,
                &actor_id,
                &entry.sku,
                case.price_cents,
                "game_case",
                "game_case",
                &provenance_note,
                big_pull_threshold,
                actor.bot_safe(),
                &mut collisions,
            )?;
            total_value_i128 = total_value_i128
                .checked_add(i128::from(prize.estimated_value_cents))
                .ok_or_else(|| {
                    WorldError::InvalidGameRequest("case open value overflow".to_string())
                })?;
            best_value_cents = best_value_cents.max(prize.estimated_value_cents);
            if prize.big_pull {
                big_pull_count = big_pull_count.saturating_add(1);
            }
            outcome_values.push(prize.estimated_value_cents);
            outcome_big_pull.push(prize.big_pull);
            let display_name = trial.catalog.display_name_for_sku(&prize.sku);
            outcomes.push(GameOutcomeWire {
                kind: prize.kind,
                item_id: prize.item_id,
                sku: prize.sku,
                display_name,
                estimated_value_cents: prize.estimated_value_cents,
                roll_bps,
                float_micro: prize.float_micro,
                pattern_tier: prize.pattern_tier,
                pattern_seed: prize.pattern_seed,
            });
        }
        let total_estimated_value_cents = i64::try_from(total_value_i128)
            .map_err(|_| WorldError::InvalidGameRequest("case open value overflow".to_string()))?;
        let compact_outcomes: Vec<CompactOutcome> =
            outcomes.iter().map(CompactOutcome::from_wire).collect();
        let record = GameRecord::CaseOpen {
            id: record_id.clone(),
            serial,
            at_ms: now_ms,
            world_time_ms,
            case_id: case.id.clone(),
            family: case.family,
            rarity: case.rarity,
            pool_type: case.pool_type,
            qty,
            price_per_open_cents: case.price_cents,
            total_cost_cents,
            outcomes: compact_outcomes,
            total_estimated_value_cents,
            best_value_cents,
            big_pull_count,
        };
        if record.serialized_len() > GAME_HISTORY_RECORD_MAX_BYTES {
            return Err(WorldError::InvalidGameRequest(format!(
                "case-open history record exceeds {GAME_HISTORY_RECORD_MAX_BYTES} bytes"
            )));
        }
        trial.games.next_serial = serial.saturating_add(1);
        let history_pushed = if actor.is_profile() {
            trial.games.push_history(&actor_id, record)
        } else {
            trial.games.prune_inactive_npc_actors(&trial.bots);
            trial.games.push_npc_history(&actor_id, record)
        };
        if !history_pushed {
            return Err(WorldError::InvalidGameRequest(format!(
                "case-open history record exceeds {GAME_HISTORY_RECORD_MAX_BYTES} bytes"
            )));
        }
        if actor.is_profile() {
            let games_profile = trial.games.profile_mut_or_insert(&actor_id);
            crate::games::progression::ensure_current_season_on_write(games_profile, world_time_ms);
            games_profile.record_case_open(
                case.family,
                case.pool_type,
                qty,
                total_cost_cents,
                &outcome_values,
                world_time_ms,
            );
            let _ = crate::games::progression::sync_lifetime_achievements(
                &mut trial,
                &actor_id,
                world_time_ms,
            );
        } else {
            let npc = trial
                .games
                .ensure_npc_actor_for_write(&actor_id, &trial.bots);
            npc.stats.record_case_open(
                case.family,
                case.pool_type,
                qty,
                total_cost_cents,
                outcome_values.iter().copied().sum(),
                &outcome_values,
                world_time_ms,
            );
        }
        if actor.is_profile() {
            for (index, (wire, big_pull)) in outcomes.iter().zip(&outcome_big_pull).enumerate() {
                if wire.estimated_value_cents >= GAME_FEED_MIN_VALUE_CENTS {
                    trial.games.push_feed(GameFeedEntry {
                        id: format!("game_feed_{serial}_{index}"),
                        at_ms: now_ms,
                        world_time_ms,
                        kind: "case_open".to_string(),
                        actor_id: actor_id.clone(),
                        actor_kind: "profile".to_string(),
                        actor_name: actor_name.clone(),
                        case_id: Some(case.id.clone()),
                        case_rarity: Some(case.rarity),
                        pool_type: Some(case.pool_type),
                        sku: Some(wire.sku.clone()),
                        value_cents: wire.estimated_value_cents,
                        mode: None,
                        big_pull: *big_pull,
                    });
                }
            }
            if let Some(profile) = trial.profile_mut(&actor_id) {
                let summary = format!(
                    "Opened {qty} x {} for {}",
                    case.name,
                    format_usd_cents(total_cost_cents)
                );
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "game_case_open",
                    "Game cases opened",
                    &summary,
                );
                profile.push_journal(now_ms, world_time_ms, "game_case_open", &summary);
            }
        }
        let alerts: Vec<GamePrizeAlert> = outcomes
            .iter()
            .map(|outcome| GamePrizeAlert {
                kind: outcome.kind,
                item_id: outcome.item_id.clone(),
                sku: outcome.sku.clone(),
            })
            .collect();
        if actor.is_profile() {
            emit_game_alerts(&mut trial, &actor_id, &alerts, now_ms);
        }
        let auto_sell = if actor.is_profile() {
            trial.auto_sell_game_results(&actor_id, &outcomes, now_ms)?
        } else {
            None
        };
        trial.revision = trial.revision.saturating_add(1);
        *self = trial;

        Ok(OpenGameCasesResult {
            record_id,
            serial,
            case_id: case.id.clone(),
            qty,
            price_per_open_cents: case.price_cents,
            total_cost_cents,
            outcomes,
            total_estimated_value_cents,
            best_value_cents,
            big_pull_count,
            message: format!(
                "Opened {qty} x {} for {}",
                case.name,
                format_usd_cents(total_cost_cents)
            ),
            auto_sell,
        })
    }
}

/// Request body for opening one or multiple game cases.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenGameCasesRequest {
    /// Number of opens in `1..=100`; omitted/null defaults to 1.
    #[serde(default)]
    pub qty: Option<u32>,
}

/// Result of a single or bulk case-open request with compact wire outcomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenGameCasesResult {
    /// Persisted history record id (`game_000001`).
    pub record_id: String,
    /// Global game mutation serial used for RNG derivation.
    pub serial: u64,
    /// Opened case id.
    pub case_id: String,
    /// Number of opened cases.
    pub qty: u32,
    /// Per-open price in cents.
    pub price_per_open_cents: i64,
    /// Total cost debited from Vault in cents.
    pub total_cost_cents: i64,
    /// Compact outcome wire entries in roll order.
    pub outcomes: Vec<GameOutcomeWire>,
    /// Sum of estimated intrinsic outcome values in cents.
    pub total_estimated_value_cents: i64,
    /// Highest single outcome estimated intrinsic value.
    pub best_value_cents: i64,
    /// Outcomes at/above the big-pull threshold.
    pub big_pull_count: u32,
    /// Bounded summary message.
    pub message: String,
    /// Opt-in saved-preference auto-sell summary, absent when off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_sell: Option<crate::games::GameAutoSellResult>,
}

/// Selects the first drop-table entry whose cumulative probability strictly
/// exceeds `roll_bps`.
///
/// # Errors
///
/// Returns [`WorldError::InvalidGameRequest`] for a roll outside
/// `0..10_000` or an invalid table (empty, non-positive probability or total
/// probability other than `10_000` bps).
#[allow(clippy::needless_lifetimes)]
pub fn select_case_drop_entry<'a>(
    case: &'a GameCaseDef,
    roll_bps: i64,
) -> Result<&'a GameDropEntry, WorldError> {
    if !(0..10_000).contains(&roll_bps) {
        return Err(WorldError::InvalidGameRequest(format!(
            "case roll must be in 0..10000, got {roll_bps}"
        )));
    }
    if case.drop_table.is_empty() {
        return Err(WorldError::InvalidGameRequest(
            "case drop table is empty".to_string(),
        ));
    }
    let mut total: i128 = 0;
    for entry in &case.drop_table {
        if entry.probability_bps <= 0 {
            return Err(WorldError::InvalidGameRequest(
                "case drop probability must be positive".to_string(),
            ));
        }
        total += i128::from(entry.probability_bps);
    }
    if total != 10_000 {
        return Err(WorldError::InvalidGameRequest(format!(
            "case drop probabilities must sum to 10000 bps, got {total}"
        )));
    }
    let mut cumulative: i128 = 0;
    for entry in &case.drop_table {
        cumulative += i128::from(entry.probability_bps);
        if cumulative > i128::from(roll_bps) {
            return Ok(entry);
        }
    }
    Err(WorldError::InvalidGameRequest(
        "case roll did not match any drop entry".to_string(),
    ))
}
