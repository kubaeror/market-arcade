use domain::enums::Wallet;

use super::super::super::scheduler::BotActionOutcome;
use super::super::super::{BotFirm, fnv1a_local};
use super::types::GameDemandAction;
use crate::games::{BattleRequest, OpenGameCasesRequest};
use crate::world::World;

impl World {
    /// Single shared unboxer/alchemist primary craft cycle entry point.
    pub(crate) fn bot_game_demand_craft_cycle(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        now_ms: i64,
    ) {
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        if !self.rules.simulation.game_demand.enabled {
            let _ = self.bot_unboxer_containers_deep(firm, hot, tick, now_ms);
            let _ = self.bot_unboxer_specialist_buy(firm, hot, tick, now_ms);
            self.bot_alchemist_tradeup(firm, now_ms);
            self.bot_sticker_craft(firm, now_ms);
            let _ = self.bot_unboxer_list_outputs_deep(firm, now_ms);
            return;
        }
        self.demand_craft_container_action(firm, hot, tick, now_ms);
        self.demand_craft_tradeup_action(firm, tick, now_ms);
        self.demand_craft_sticker_action(firm, tick, now_ms);
        self.demand_craft_scrape_action(firm, tick, now_ms);
        let _ = self.bot_unboxer_specialist_buy(firm, hot, tick, now_ms);
        let _ = self.bot_unboxer_list_outputs_deep(firm, now_ms);
    }

    fn demand_craft_container_action(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) {
        let inputs = self.demand_container_score_inputs(firm, tick, hot);
        let (ev_ratio, attention_bonus) = inputs
            .as_ref()
            .map_or((0, 0), |(_, ratio, bonus)| (*ratio, *bonus));
        let score = self.game_demand_score_with_inputs(
            firm,
            GameDemandAction::ContainerOpen,
            now_ms,
            ev_ratio,
            attention_bonus,
        );
        if score <= 0 {
            self.record_gated_skip();
            return;
        }
        let estimated = inputs.map_or(0, |(sku, _, _)| {
            let container_cost = self.bot_container_cost_cents(&sku);
            let key_cost = self
                .catalog
                .container_by_sku(&sku)
                .and_then(|container| container.key_sku.clone())
                .map_or(0, |key| self.bot_container_cost_cents(&key));
            container_cost
                .saturating_mul(2)
                .saturating_add(key_cost.saturating_mul(2))
        });
        let Some(ticket) = self.demand_ticket(
            firm,
            GameDemandAction::ContainerOpen,
            tick,
            now_ms,
            estimated,
            0,
            score,
        ) else {
            return;
        };
        let opened = self.bot_unboxer_containers_deep(firm, hot, tick, now_ms);
        let succeeded = opened.opened() && self.revision != ticket.before_revision;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.container_opens = metrics.container_opens.saturating_add(opened.opened_qty);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(opened.outcomes);
            metrics.container_spend_cents = metrics
                .container_spend_cents
                .saturating_add(execution.spend_cents);
        }
    }

    fn demand_craft_tradeup_action(&mut self, firm: &BotFirm, tick: u64, now_ms: i64) {
        let _ = tick;
        let preview = self.demand_tradeup_preview(firm);
        let (ratio, attention_bonus) = preview.as_ref().map_or((0, 0), |(request, ratio, _)| {
            let skus: Vec<String> = request
                .instance_ids
                .iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .map(|instance| instance.sku.clone())
                .collect();
            (*ratio, self.demand_attention_bonus(firm, &skus))
        });
        let score = self.game_demand_score_with_inputs(
            firm,
            GameDemandAction::TradeUp,
            now_ms,
            ratio,
            attention_bonus,
        );
        if score <= 0 {
            self.record_gated_skip();
            return;
        }
        let Some((_request, _ratio, estimated_basis)) = preview else {
            self.record_gated_skip();
            return;
        };
        let Some(ticket) = self.demand_ticket(
            firm,
            GameDemandAction::TradeUp,
            tick,
            now_ms,
            0,
            estimated_basis,
            score,
        ) else {
            return;
        };
        self.bot_alchemist_tradeup(firm, now_ms);
        let succeeded = self.revision != ticket.before_revision;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.trade_ups = metrics.trade_ups.saturating_add(1);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(1);
        }
    }

    fn demand_craft_sticker_action(&mut self, firm: &BotFirm, tick: u64, now_ms: i64) {
        let _ = tick;
        let preview = self.demand_sticker_preview(firm);
        let (ratio, attention_bonus) =
            preview
                .as_ref()
                .map_or((0, 0), |(instance_id, request, ratio, _)| {
                    let mut skus: Vec<String> = request
                        .stickers
                        .iter()
                        .map(|line| line.sku.clone())
                        .collect();
                    if let Some(instance) = self.inventory.instances.get(instance_id) {
                        skus.push(instance.sku.clone());
                    }
                    (*ratio, self.demand_attention_bonus(firm, &skus))
                });
        let score = self.game_demand_score_with_inputs(
            firm,
            GameDemandAction::StickerCraft,
            now_ms,
            ratio,
            attention_bonus,
        );
        if score <= 0 {
            self.record_gated_skip();
            return;
        }
        let Some((_instance_id, _request, _ratio, estimated_basis)) = preview else {
            self.record_gated_skip();
            return;
        };
        let Some(ticket) = self.demand_ticket(
            firm,
            GameDemandAction::StickerCraft,
            tick,
            now_ms,
            0,
            estimated_basis,
            score,
        ) else {
            return;
        };
        self.bot_sticker_craft(firm, now_ms);
        let succeeded = self.revision != ticket.before_revision;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.sticker_crafts = metrics.sticker_crafts.saturating_add(1);
        }
    }

    fn demand_craft_scrape_action(&mut self, firm: &BotFirm, tick: u64, now_ms: i64) {
        let _ = tick;
        let preview = self.demand_sticker_scrape_preview(firm);
        let (ratio, attention_bonus) =
            preview
                .as_ref()
                .map_or((0, 0), |(instance_id, _, ratio, _)| {
                    let skus: Vec<String> = self
                        .inventory
                        .instances
                        .get(instance_id)
                        .map(|instance| vec![instance.sku.clone()])
                        .unwrap_or_default();
                    (*ratio, self.demand_attention_bonus(firm, &skus))
                });
        let score = self.game_demand_score_with_inputs(
            firm,
            GameDemandAction::StickerScrape,
            now_ms,
            ratio,
            attention_bonus,
        );
        if score <= 0 {
            self.record_gated_skip();
            return;
        }
        let Some((instance_id, request, _ratio, consumed_basis)) = preview else {
            self.record_gated_skip();
            return;
        };
        let Some(ticket) = self.demand_ticket(
            firm,
            GameDemandAction::StickerScrape,
            tick,
            now_ms,
            0,
            consumed_basis,
            score,
        ) else {
            return;
        };
        let result = self.scrape_sticker(&firm.actor_id, &instance_id, &request, now_ms);
        let succeeded = result.is_ok() && self.revision != ticket.before_revision;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.sticker_scrapes = metrics.sticker_scrapes.saturating_add(1);
        }
    }

    /// Shared Armory venue action. Returns `true` when a real mutation happened.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_game_demand_armory_action(&mut self, firm_id: &str, now_ms: i64) -> bool {
        let Some(firm) = self.bot_firm_snapshot(firm_id) else {
            return false;
        };

        if !firm.is_active() {
            return false;
        }
        let actor_id = firm.actor_id.clone();
        if !self.rules.simulation.game_demand.enabled {
            return self.bot_armory_activity_legacy(&firm, now_ms);
        }
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let mut acted = false;
        let price = self.rules.armory.pass_price_cents.max(1);
        let balance = self.venue_balance(&actor_id, Wallet::Vault);
        let active_passes = self.armory_state_for(&actor_id).map_or(
            0,
            crate::progression::state::PlayerArmoryState::active_pass_count,
        );
        let max_passes = usize::from(self.rules.armory.max_active_passes.max(1));
        let pass_score =
            self.demand_action_score(&firm, GameDemandAction::ArmoryPass, tick, now_ms, &[]);
        if pass_score > 0
            && active_passes < max_passes
            && balance >= price.saturating_add(5_000)
            && let Some(ticket) = self.demand_ticket(
                &firm,
                GameDemandAction::ArmoryPass,
                tick,
                now_ms,
                price,
                0,
                pass_score,
            )
        {
            let result = crate::progression::armory::buy_armory_pass(self, &actor_id, now_ms);
            let succeeded = result.is_ok() && self.revision != ticket.before_revision;
            let execution = self.finish_demand_ticket(&ticket, succeeded);
            if execution.succeeded {
                let metrics = &mut self.bots.game_demand.metrics;
                metrics.armory_passes_bought = metrics.armory_passes_bought.saturating_add(1);
                metrics.armory_spend_cents = metrics
                    .armory_spend_cents
                    .saturating_add(execution.spend_cents);
                acted = true;
            }
        }
        let credits = self.armory_credits_for(&actor_id);
        if credits > 0 {
            let rotation = crate::progression::armory::current_rotation_index(self);
            let chosen_offer = {
                let cached = self.armory_offer_cache.offers_for(self, rotation);
                if let Some(offers) = cached {
                    offers
                        .iter()
                        .filter(|offer| {
                            i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits
                        })
                        .min_by_key(|offer| (offer.cost_credits, offer.id.as_str()))
                        .map(|offer| (offer.id.clone(), offer.cost_credits))
                } else {
                    let offers = crate::progression::armory::armory_offers(self, rotation);
                    offers
                        .iter()
                        .filter(|offer| {
                            i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits
                        })
                        .min_by_key(|offer| (offer.cost_credits, offer.id.as_str()))
                        .map(|offer| (offer.id.clone(), offer.cost_credits))
                }
            };
            if let Some((offer_id, offer_cost_credits)) = chosen_offer {
                let redeem_score = self.demand_action_score(
                    &firm,
                    GameDemandAction::ArmoryRedeem,
                    tick,
                    now_ms,
                    &[],
                );
                let credit_value = crate::progression::armory::armory_credit_value_cents(self);
                let redemption_value = i64::try_from(offer_cost_credits)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(credit_value)
                    .max(0);
                if redeem_score > 0
                    && let Some(ticket) = self.demand_ticket(
                        &firm,
                        GameDemandAction::ArmoryRedeem,
                        tick,
                        now_ms,
                        0,
                        redemption_value,
                        redeem_score,
                    )
                {
                    let result = crate::progression::armory::redeem_armory_offer(
                        self, &actor_id, &offer_id, now_ms,
                    );
                    let succeeded = result.is_ok() && self.revision != ticket.before_revision;
                    let execution = self.finish_demand_ticket(&ticket, succeeded);
                    if execution.succeeded {
                        let metrics = &mut self.bots.game_demand.metrics;
                        metrics.armory_redemptions = metrics.armory_redemptions.saturating_add(1);
                        metrics.prizes_minted = metrics.prizes_minted.saturating_add(1);
                        acted = true;
                    }
                }
            }
        }
        acted
    }

    fn bot_armory_activity_legacy(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
        let mut acted = false;
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        let price = self.rules.armory.pass_price_cents.max(1);
        let active_passes = self.armory_state_for(&firm.actor_id).map_or(
            0,
            crate::progression::state::PlayerArmoryState::active_pass_count,
        );
        let max_passes = usize::from(self.rules.armory.max_active_passes.max(1));
        if active_passes < max_passes
            && balance >= price.saturating_add(5_000)
            && crate::progression::armory::buy_armory_pass(self, &firm.actor_id, now_ms).is_ok()
        {
            acted = true;
        }
        let credits = self.armory_credits_for(&firm.actor_id);
        if credits > 0 {
            let rotation = crate::progression::armory::current_rotation_index(self);
            let generated;
            let offers = if let Some(offers) = self.armory_offer_cache.offers_for(self, rotation) {
                offers
            } else {
                generated = crate::progression::armory::armory_offers(self, rotation);
                &generated
            };
            let chosen = offers
                .iter()
                .filter(|offer| i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits)
                .min_by(|left, right| {
                    (left.cost_credits, left.id.as_str())
                        .cmp(&(right.cost_credits, right.id.as_str()))
                })
                .map(|offer| (offer.id.clone(), offer.cost_credits));
            if let Some((offer_id, _offer_cost_credits)) = chosen
                && crate::progression::armory::redeem_armory_offer(
                    self,
                    &firm.actor_id,
                    &offer_id,
                    now_ms,
                )
                .is_ok()
            {
                acted = true;
            }
        }
        acted
    }

    /// Shared Games venue action (profile or autonomous agent) with optional
    /// deterministic demand gating. Disabled mode preserves the legacy
    /// profile-only 3-phase hook exactly.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_game_demand_games_action(
        &mut self,
        firm: &BotFirm,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !self.rules.simulation.game_demand.enabled {
            return self.bot_games_venue_action_legacy(firm, tick_index, now_ms);
        }
        if !self.games_catalog.is_available() {
            return BotActionOutcome::Skipped;
        }
        let hot = self.bots.hot_skus.clone();
        let mut actions = Vec::new();
        if self.rules.simulation.game_demand.cases_enabled {
            actions.push(GameDemandAction::CaseOpen);
        }
        if self.rules.simulation.game_demand.battles_enabled {
            actions.push(GameDemandAction::Battle);
        }
        if self.rules.simulation.game_demand.upgrader_enabled {
            actions.push(GameDemandAction::Upgrader);
        }
        if actions.is_empty() {
            return BotActionOutcome::Skipped;
        }
        let start = usize::try_from(tick_index.wrapping_add(fnv1a_local(firm.id.as_bytes())))
            .unwrap_or(0)
            % actions.len();
        let mut attempted = false;
        for step in 0..actions.len() {
            let action = actions[(start + step) % actions.len()];
            let outcome = match action {
                GameDemandAction::CaseOpen => {
                    self.demand_games_case_action(firm, tick_index, now_ms, &hot)
                }
                GameDemandAction::Battle => {
                    self.demand_games_battle_action(firm, tick_index, now_ms)
                }
                GameDemandAction::Upgrader => {
                    self.demand_games_upgrader_action(firm, tick_index, now_ms)
                }
                _ => None,
            };
            if let Some(succeeded) = outcome {
                attempted = true;
                if succeeded {
                    return BotActionOutcome::Success;
                }
            }
        }
        if attempted {
            BotActionOutcome::Failed
        } else {
            BotActionOutcome::Skipped
        }
    }

    fn demand_games_case_action(
        &mut self,
        firm: &BotFirm,
        tick: u64,
        now_ms: i64,
        hot: &[String],
    ) -> Option<bool> {
        let score = self.demand_action_score(firm, GameDemandAction::CaseOpen, tick, now_ms, hot);
        if score <= 0 {
            self.record_gated_skip();
            return None;
        }
        let (case_id, _rtp, _attention) =
            self.demand_best_case(firm, GameDemandAction::CaseOpen, tick)?;
        let case = self.games_catalog.case(&case_id)?.clone();
        let cfg = &self.rules.simulation.game_demand;
        let mut qty =
            if matches!(firm.archetype.as_str(), "whale" | "collector_fund") || score >= 8_500 {
                2_u32
            } else {
                1_u32
            };
        let mut cost = case.price_cents.saturating_mul(i64::from(qty));
        if cost > cfg.max_spend_per_action_cents || cost <= 0 {
            qty = 1;
            cost = case.price_cents;
        }
        if cost > cfg.max_spend_per_action_cents {
            self.record_cap_skip();
            return None;
        }
        let ticket = self.demand_ticket(
            firm,
            GameDemandAction::CaseOpen,
            tick,
            now_ms,
            cost,
            0,
            score,
        )?;
        let result = self.open_game_cases(
            &firm.actor_id,
            &case_id,
            &OpenGameCasesRequest { qty: Some(qty) },
            now_ms,
        );
        let (succeeded, opened_qty, spend, value) = match &result {
            Ok(res) if self.revision != ticket.before_revision => (
                true,
                res.qty,
                res.total_cost_cents,
                res.total_estimated_value_cents,
            ),
            _ => (false, 0, 0, 0),
        };
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.case_open_requests = metrics.case_open_requests.saturating_add(1);
            metrics.cases_opened = metrics.cases_opened.saturating_add(u64::from(opened_qty));
            metrics.case_spend_cents = metrics.case_spend_cents.saturating_add(spend);
            metrics.case_value_cents = metrics.case_value_cents.saturating_add(value);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(u64::from(opened_qty));
        }
        Some(execution.succeeded)
    }

    fn demand_games_battle_action(
        &mut self,
        firm: &BotFirm,
        tick: u64,
        now_ms: i64,
    ) -> Option<bool> {
        let score = self.demand_action_score(firm, GameDemandAction::Battle, tick, now_ms, &[]);
        if score <= 0 {
            self.record_gated_skip();
            return None;
        }
        let (case_id, _rtp, _attention) =
            self.demand_best_case(firm, GameDemandAction::Battle, tick)?;
        let request = BattleRequest {
            case_ids: vec![case_id],
            opponents: 1,
            mode: domain::games::BattleMode::default(),
        };
        let fee = match self.battle_quote(&firm.actor_id, &request) {
            Ok(quote) if quote.can_execute => quote.entry_fee_cents.unwrap_or(0),
            _ => return None,
        };
        if fee <= 0 {
            return None;
        }
        let ticket =
            self.demand_ticket(firm, GameDemandAction::Battle, tick, now_ms, fee, 0, score)?;
        let result = self.execute_case_battle(&firm.actor_id, &request, now_ms);
        let (succeeded, value, prize_count) = match &result {
            Ok(res) if self.revision != ticket.before_revision => (
                true,
                res.total_outcome_value_cents,
                u64::try_from(
                    res.seats
                        .iter()
                        .map(|seat| seat.outcomes.len())
                        .sum::<usize>(),
                )
                .unwrap_or(0),
            ),
            _ => (false, 0, 0),
        };
        let _ = value;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.battles_played = metrics.battles_played.saturating_add(1);
            metrics.battle_entry_spend_cents = metrics
                .battle_entry_spend_cents
                .saturating_add(execution.spend_cents);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(prize_count);
        }
        Some(execution.succeeded)
    }

    fn demand_games_upgrader_action(
        &mut self,
        firm: &BotFirm,
        tick: u64,
        now_ms: i64,
    ) -> Option<bool> {
        let score = self.demand_action_score(firm, GameDemandAction::Upgrader, tick, now_ms, &[]);
        if score <= 0 {
            self.record_gated_skip();
            return None;
        }
        let Some((request, stake_value)) = self.demand_upgrader_plan(firm) else {
            self.record_gated_skip();
            return None;
        };
        let ticket = self.demand_ticket(
            firm,
            GameDemandAction::Upgrader,
            tick,
            now_ms,
            stake_value,
            0,
            score,
        )?;
        let result = self.execute_upgrade(&firm.actor_id, &request, now_ms);
        let (succeeded, won, delivered_count) = match &result {
            Ok(res) if self.revision != ticket.before_revision => {
                (true, res.won, u64::from(res.delivered.is_some()))
            }
            _ => (false, false, 0),
        };
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.upgrades_attempted = metrics.upgrades_attempted.saturating_add(1);
            if won {
                metrics.upgrades_won = metrics.upgrades_won.saturating_add(1);
            }
            metrics.upgrade_stake_value_cents = metrics
                .upgrade_stake_value_cents
                .saturating_add(stake_value);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(delivered_count);
        }
        Some(execution.succeeded)
    }

    #[allow(clippy::too_many_lines)]
    fn bot_games_venue_action_legacy(
        &mut self,
        firm: &BotFirm,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if self.profile(&firm.actor_id).is_none() {
            return BotActionOutcome::Skipped;
        }
        if !self.games_catalog.is_available() {
            return BotActionOutcome::Skipped;
        }
        let phase = tick_index
            .wrapping_add(fnv1a_local(firm.id.as_bytes()))
            .wrapping_rem(3);
        let cases: Vec<String> = self
            .games_catalog
            .cases()
            .iter()
            .filter(|case| self.games_catalog.case_availability(self, case).available)
            .map(|case| case.id.clone())
            .collect();
        let Some(case_id) = cases
            .get(usize::try_from(phase).unwrap_or(0) % cases.len().max(1))
            .cloned()
        else {
            return BotActionOutcome::Skipped;
        };
        let revision_before = self.revision;
        match phase {
            0 => {
                let Ok(result) = self.open_game_cases(
                    &firm.actor_id,
                    &case_id,
                    &crate::games::OpenGameCasesRequest { qty: Some(1) },
                    now_ms,
                ) else {
                    return BotActionOutcome::Skipped;
                };
                let _ = result;
            }
            1 => {
                let quote = self.battle_quote(
                    &firm.actor_id,
                    &crate::games::BattleRequest {
                        case_ids: vec![case_id.clone()],
                        opponents: 1,
                        mode: crate::games::BattleMode::default(),
                    },
                );
                let Ok(quote) = quote else {
                    return BotActionOutcome::Skipped;
                };
                if !quote.can_execute
                    || quote.entry_fee_cents.is_none_or(|fee| {
                        self.venue_balance(&firm.actor_id, domain::enums::Wallet::Vault) < fee
                    })
                {
                    return BotActionOutcome::Skipped;
                }
                let Ok(result) = self.execute_case_battle(
                    &firm.actor_id,
                    &crate::games::BattleRequest {
                        case_ids: vec![case_id],
                        opponents: 1,
                        mode: crate::games::BattleMode::default(),
                    },
                    now_ms,
                ) else {
                    return BotActionOutcome::Skipped;
                };
                let _ = result;
            }
            _ => {
                let input = self
                    .bot_owned_skus_bounded(&firm.actor_id, 8)
                    .into_iter()
                    .find(|sku| {
                        self.catalog.sku(sku).is_some_and(|meta| meta.stackable)
                            && crate::games::is_games_eligible_sku(self, sku)
                    });
                let Some(input_sku) = input else {
                    return BotActionOutcome::Skipped;
                };
                let Ok(page) = self.upgrader_targets(
                    Some(&firm.actor_id),
                    &crate::games::UpgraderTargetRequest {
                        limit: Some(5),
                        ..Default::default()
                    },
                ) else {
                    return BotActionOutcome::Skipped;
                };
                for target in page.items.into_iter().take(5) {
                    if target.sku == input_sku {
                        continue;
                    }
                    let request = crate::games::UpgradeRequest {
                        stacks: vec![crate::games::UpgradeStackInput {
                            sku: input_sku.clone(),
                            qty: 1,
                        }],
                        target_sku: Some(target.sku),
                        ..Default::default()
                    };
                    let Ok(preview) = self.preview_upgrade(&firm.actor_id, &request) else {
                        continue;
                    };
                    if !preview.valid {
                        continue;
                    }
                    if self
                        .execute_upgrade(&firm.actor_id, &request, now_ms)
                        .is_ok()
                    {
                        break;
                    }
                }
            }
        }
        if self.revision == revision_before {
            BotActionOutcome::Skipped
        } else {
            BotActionOutcome::Success
        }
    }
}
