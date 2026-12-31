use std::collections::BTreeSet;

use domain::enums::Wallet;
use domain::format_usd_cents;
use domain::games::{
    BattleMode, GAME_BATTLE_MAX_CASES, GAME_BATTLE_MAX_OPPONENTS, GAME_HISTORY_RECORD_MAX_BYTES,
    GameCaseDef,
};
use domain::rng::StreamRng;
use serde::{Deserialize, Serialize};

use super::helpers::{
    allocate_battle_basis, battle_entry_fee, battle_winner_seat, case_info,
    eligible_battle_bots_read_only, select_battle_bots,
};
use super::quote::{BattleBotView, BattleCaseInfo, BattleRequest};
use crate::error::WorldError;
use crate::games::alerts::{GamePrizeAlert, emit_game_alerts};
use crate::games::cases::select_case_drop_entry;
use crate::games::prizes::{
    GamePrizeOutcome, RolledPrizeAttrs, UniqueCollisionSet, mint_exact_sku_prize_prepared,
    roll_exact_sku_prize_attrs,
};
use crate::games::state::{
    BattleOutcomeRecord, BattleSeatRecord, BattleTieBreakRecord, CompactOutcome, GameFeedEntry,
    GameOutcomeWire, GameRecord,
};
use crate::games::value::{
    intrinsic_instance_value_cents_for_meta, unique_authored_bounds,
    world_usable_reference_price_cents,
};
use crate::ledger::LedgerKind;
use crate::progression::time::week_index;
use crate::vault::floats::resolve_float_bounds;
use crate::vault::unique::pattern_for_catalog;
use crate::world::World;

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

impl World {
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
