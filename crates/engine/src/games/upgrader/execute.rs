use domain::format_usd_cents;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::alerts::{GamePrizeAlert, emit_game_alerts};
use crate::games::prizes::{UniqueCollisionSet, mint_exact_sku_prize};
use crate::games::state::{
    CompactOutcome, GameFeedEntry, GameOutcomeWire, GameRecord, UpgradeInputRecord,
    UpgradeStepRecord,
};
use crate::games::validation::{
    apply_upgrade_stake_consumption, plan_upgrade_stake, resolve_upgrade_steps,
    validate_and_price_upgrade_steps,
};
use crate::world::World;
use domain::games::GAME_HISTORY_RECORD_MAX_BYTES;
use domain::rng::StreamRng;

use super::metrics::UpgradeInputSummary;
use super::preview::UpgradeRequest;

/// Per-step execution result including the audit roll.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeStepResult {
    /// One-based step number.
    pub step: u8,
    /// Target SKU for this step.
    pub target_sku: String,
    /// Stake intrinsic value for this step in cents.
    pub stake_value_cents: i64,
    /// Target expected intrinsic prize value in cents.
    pub target_expected_value_cents: i64,
    /// Raw computed chance in bps.
    pub raw_chance_bps: i64,
    /// Effective capped chance in bps.
    pub chance_bps: i64,
    /// Expected step prize value in cents.
    pub expected_prize_value_cents: i64,
    /// Roll in bps when the step was attempted.
    pub roll_bps: Option<i64>,
    /// Whether the step won when attempted.
    pub won: Option<bool>,
}

/// Result of an executed single or all-or-nothing ladder Upgrader request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeResult {
    /// Persisted history record id (`game_000001`).
    pub record_id: String,
    /// Global game mutation serial used for RNG derivation.
    pub serial: u64,
    /// Whether the plan reached a terminal win.
    pub won: bool,
    /// Stake input summaries consumed.
    pub input_summaries: Vec<UpgradeInputSummary>,
    /// Initial intrinsic stake value in cents.
    pub stake_value_cents: i64,
    /// Expected carried cost basis in cents.
    pub expected_basis_cents: i64,
    /// Consumed stake cost basis in cents.
    pub consumed_basis_cents: i64,
    /// All planned steps in order (unattempted steps have `None` roll/won).
    pub steps: Vec<UpgradeStepResult>,
    /// Winning terminal step number, when won.
    pub terminal_step: Option<u8>,
    /// Delivered target outcome wire on win.
    pub delivered: Option<GameOutcomeWire>,
    /// Terminal target expected value on win.
    pub delivered_expected_value_cents: Option<i64>,
    /// Actual delivered intrinsic value on win.
    pub delivered_actual_intrinsic_value_cents: Option<i64>,
    /// Bounded summary message.
    pub message: String,
    /// Opt-in saved-preference auto-sell summary, absent when off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_sell: Option<crate::games::GameAutoSellResult>,
}

impl World {
    /// Executes a single or all-or-nothing 1..=5-step Upgrader request.
    ///
    /// All stake, plan, target, pricing and plan-shape validation happens
    /// before mutation. Execution runs on a trial clone and commits only on
    /// success; the serial increments once and step rolls are drawn
    /// sequentially from `StreamRng::derive(seed, "games_upgrade", serial)`.
    /// Only a terminal win on the final step mints the final target SKU; any
    /// loss forfeits all stake inputs and mints nothing.
    ///
    /// # Errors
    ///
    /// Returns profile/games availability errors, [`WorldError::InvalidGameRequest`],
    /// [`WorldError::InvalidUpgradePlan`], target/cheap/chance-floor/unit/item
    /// validation errors, and valuation/mint errors without mutating `self`.
    #[allow(clippy::too_many_lines)]
    pub fn execute_upgrade(
        &mut self,
        profile_id: &str,
        request: &UpgradeRequest,
        now_ms: i64,
    ) -> Result<UpgradeResult, WorldError> {
        let actor = self.ensure_active_games_actor(profile_id)?;
        let actor_id = actor.id.clone();
        let step_requests = resolve_upgrade_steps(self, request)?;
        let plan = plan_upgrade_stake(self, &actor_id, request)?;
        let resolved =
            validate_and_price_upgrade_steps(self, plan.stake_value_cents, &step_requests)?;
        let (final_target_sku, final_target_expected, final_step_number) = resolved
            .last()
            .map(|step| {
                (
                    step.target_sku.clone(),
                    step.target_expected_value_cents,
                    step.step,
                )
            })
            .ok_or_else(|| WorldError::InvalidUpgradePlan("upgrade plan is empty".to_string()))?;

        let mut trial = self.clone();
        let world_time_ms = trial.world_time_ms;
        let serial = trial.games.next_serial;
        let next_serial = serial
            .checked_add(1)
            .ok_or_else(|| WorldError::InvalidGameRequest("game serial overflow".to_string()))?;
        let record_id = format!("game_{serial:06}");
        let actor_name = actor.name.clone();
        let mut rng = StreamRng::derive(trial.seed, "games_upgrade", serial);

        apply_upgrade_stake_consumption(&mut trial, &actor_id, &plan)?;

        let mut step_results: Vec<UpgradeStepResult> = Vec::with_capacity(resolved.len());
        let mut still_winning = true;
        for step in &resolved {
            if still_winning {
                let roll = i64::try_from(rng.below(10_000)).map_err(|_| {
                    WorldError::InvalidGameRequest("upgrade roll overflow".to_string())
                })?;
                let won_step = roll < step.chance_bps;
                still_winning = won_step;
                step_results.push(UpgradeStepResult {
                    step: step.step,
                    target_sku: step.target_sku.clone(),
                    stake_value_cents: step.stake_value_cents,
                    target_expected_value_cents: step.target_expected_value_cents,
                    raw_chance_bps: step.raw_chance_bps,
                    chance_bps: step.chance_bps,
                    expected_prize_value_cents: step.expected_prize_value_cents,
                    roll_bps: Some(roll),
                    won: Some(won_step),
                });
            } else {
                step_results.push(UpgradeStepResult {
                    step: step.step,
                    target_sku: step.target_sku.clone(),
                    stake_value_cents: step.stake_value_cents,
                    target_expected_value_cents: step.target_expected_value_cents,
                    raw_chance_bps: step.raw_chance_bps,
                    chance_bps: step.chance_bps,
                    expected_prize_value_cents: step.expected_prize_value_cents,
                    roll_bps: None,
                    won: None,
                });
            }
        }
        let won = still_winning;
        let attempted_steps = step_results
            .iter()
            .filter(|step| step.roll_bps.is_some())
            .count();

        let mut delivered_wire: Option<GameOutcomeWire> = None;
        let mut delivered_expected: Option<i64> = None;
        let mut delivered_actual: Option<i64> = None;
        let mut delivered_big_pull = false;
        if won {
            let terminal_roll = step_results
                .last()
                .and_then(|step| step.roll_bps)
                .unwrap_or(0);
            let big_pull_threshold = Some(trial.rules.crafting.containers.big_pull_threshold_cents);
            let note = format!(
                "{actor_id} won upgrader target {final_target_sku} in {} step(s)",
                resolved.len()
            );
            let mut collisions =
                UniqueCollisionSet::from_inventory_for_skus(&trial, vec![final_target_sku.clone()]);
            let prize = mint_exact_sku_prize(
                &mut trial,
                &mut rng,
                &actor_id,
                &final_target_sku,
                plan.consumed_basis_cents,
                "upgrader",
                "game_upgrader",
                &note,
                big_pull_threshold,
                actor.bot_safe(),
                &mut collisions,
            )?;
            delivered_big_pull = prize.big_pull;
            delivered_expected = Some(final_target_expected);
            delivered_actual = Some(prize.estimated_value_cents);
            let display_name = trial.catalog.display_name_for_sku(&prize.sku);
            delivered_wire = Some(GameOutcomeWire {
                kind: prize.kind,
                item_id: prize.item_id,
                sku: prize.sku,
                display_name,
                estimated_value_cents: prize.estimated_value_cents,
                roll_bps: terminal_roll,
                float_micro: prize.float_micro,
                pattern_tier: prize.pattern_tier,
                pattern_seed: prize.pattern_seed,
            });
        }
        let terminal_step = if won { Some(final_step_number) } else { None };

        let input_records: Vec<UpgradeInputRecord> = plan
            .input_summaries
            .iter()
            .map(|summary| UpgradeInputRecord {
                kind: summary.kind,
                item_id: summary.item_id.clone(),
                stack_id: summary.stack_id.clone(),
                sku: summary.sku.clone(),
                qty: summary.qty,
                total_intrinsic_value_cents: summary.total_intrinsic_value_cents,
                cost_basis_cents: summary.cost_basis_cents,
            })
            .collect();
        let step_records: Vec<UpgradeStepRecord> = step_results
            .iter()
            .map(|step| UpgradeStepRecord {
                step: step.step,
                target_sku: step.target_sku.clone(),
                stake_value_cents: step.stake_value_cents,
                target_expected_value_cents: step.target_expected_value_cents,
                raw_chance_bps: step.raw_chance_bps,
                chance_bps: step.chance_bps,
                roll_bps: step.roll_bps,
                won: step.won,
            })
            .collect();
        let record = GameRecord::Upgrade {
            id: record_id.clone(),
            serial,
            at_ms: now_ms,
            world_time_ms,
            input_summaries: input_records,
            stake_value_cents: plan.stake_value_cents,
            consumed_basis_cents: plan.consumed_basis_cents,
            steps: step_records,
            won,
            terminal_step,
            delivered: delivered_wire.as_ref().map(CompactOutcome::from_wire),
            delivered_expected_value_cents: delivered_expected,
            delivered_actual_value_cents: delivered_actual,
        };
        if record.serialized_len() > GAME_HISTORY_RECORD_MAX_BYTES {
            return Err(WorldError::InvalidGameRequest(format!(
                "upgrade history record exceeds {GAME_HISTORY_RECORD_MAX_BYTES} bytes"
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
                "upgrade history record exceeds {GAME_HISTORY_RECORD_MAX_BYTES} bytes"
            )));
        }
        if actor.is_profile() {
            let games_profile = trial.games.profile_mut_or_insert(&actor_id);
            crate::games::progression::ensure_current_season_on_write(games_profile, world_time_ms);
            games_profile.record_upgrade(
                plan.stake_value_cents,
                resolved.len(),
                won,
                delivered_expected.unwrap_or(0),
                delivered_actual.unwrap_or(0),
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
            npc.stats.record_upgrade(
                plan.stake_value_cents,
                resolved.len(),
                won,
                delivered_expected.unwrap_or(0),
                delivered_actual.unwrap_or(0),
                world_time_ms,
            );
        }
        if won && actor.is_profile() {
            trial.games.push_feed(GameFeedEntry {
                id: format!("game_feed_{serial}_0"),
                at_ms: now_ms,
                world_time_ms,
                kind: "upgrader_win".to_string(),
                actor_id: actor_id.clone(),
                actor_kind: "profile".to_string(),
                actor_name,
                case_id: None,
                case_rarity: None,
                pool_type: None,
                sku: Some(final_target_sku.clone()),
                value_cents: delivered_actual.unwrap_or(0),
                mode: None,
                big_pull: delivered_big_pull,
            });
        }
        let final_target_name = trial.player_item_name(&final_target_sku);
        let message = if won {
            format!(
                "Upgrader won {final_target_name} worth {} in {} step(s)",
                format_usd_cents(delivered_actual.unwrap_or(0)),
                resolved.len()
            )
        } else {
            format!(
                "Upgrader lost at step {} of {}; forfeited {} intrinsic stake",
                attempted_steps.max(1),
                resolved.len(),
                format_usd_cents(plan.stake_value_cents)
            )
        };
        if actor.is_profile()
            && let Some(profile) = trial.profile_mut(&actor_id)
        {
            if won {
                let summary = format!(
                    "Won {final_target_name} worth {} from {} stake in {} step(s) (basis {})",
                    format_usd_cents(delivered_actual.unwrap_or(0)),
                    format_usd_cents(plan.stake_value_cents),
                    resolved.len(),
                    format_usd_cents(plan.consumed_basis_cents)
                );
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "game_upgrade_win",
                    "Upgrader win",
                    &summary,
                );
                profile.push_journal(now_ms, world_time_ms, "game_upgrade_win", &summary);
            } else {
                let summary = format!(
                    "Lost at step {} of {}; forfeited {} intrinsic stake (basis {})",
                    attempted_steps.max(1),
                    resolved.len(),
                    format_usd_cents(plan.stake_value_cents),
                    format_usd_cents(plan.consumed_basis_cents)
                );
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "game_upgrade_loss",
                    "Upgrader loss",
                    &summary,
                );
                profile.push_journal(now_ms, world_time_ms, "game_upgrade_loss", &summary);
            }
        }
        if actor.is_profile()
            && let Some(delivered) = &delivered_wire
        {
            let alerts = [GamePrizeAlert {
                kind: delivered.kind,
                item_id: delivered.item_id.clone(),
                sku: delivered.sku.clone(),
            }];
            emit_game_alerts(&mut trial, &actor_id, &alerts, now_ms);
        }
        let auto_sell = if actor.is_profile() {
            trial.auto_sell_game_results(&actor_id, delivered_wire.as_slice(), now_ms)?
        } else {
            None
        };
        trial.revision = trial.revision.saturating_add(1);
        *self = trial;

        Ok(UpgradeResult {
            record_id,
            serial,
            won,
            input_summaries: plan.input_summaries,
            stake_value_cents: plan.stake_value_cents,
            expected_basis_cents: plan.consumed_basis_cents,
            consumed_basis_cents: plan.consumed_basis_cents,
            steps: step_results,
            terminal_step,
            delivered: delivered_wire,
            delivered_expected_value_cents: delivered_expected,
            delivered_actual_intrinsic_value_cents: delivered_actual,
            message,
            auto_sell,
        })
    }
}
