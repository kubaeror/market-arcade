#![allow(clippy::wildcard_imports)]

use super::*;
use domain::enums::TradePlatform;

impl World {
    /// Rival capital-war behavior: when a profile outbids a rival it tries to
    /// borrow or sell assets to stay in, and backs off with a ledger entry
    /// when the budget is exhausted.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_compete_rivals(&mut self, firm_id: &str, now_ms: i64) {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return;
        };
        if !firm.is_active()
            || !matches!(
                firm.archetype.as_str(),
                "flipper" | "sniper" | "whale" | "collector_fund"
            )
        {
            return;
        }
        let mut rival_profiles: Vec<String> = Vec::new();
        for (profile_id, assignments) in &self.leagues.rival_assignments {
            if assignments
                .iter()
                .any(|assignment| assignment.firm_id == firm.id)
            {
                rival_profiles.push(profile_id.clone());
            }
        }
        if rival_profiles.is_empty() {
            return;
        }
        for profile_id in rival_profiles {
            let ads: Vec<crate::wanted::WantedAd> = self
                .wanted
                .ads
                .values()
                .filter(|ad| {
                    ad.status == crate::wanted::WantedStatus::Open
                        && ad.poster_profile_id.as_deref() == Some(profile_id.as_str())
                        && ad.criteria.sku.is_some()
                })
                .cloned()
                .collect();
            for ad in ads {
                let Some(sku) = ad.criteria.sku.clone() else {
                    continue;
                };
                let my_best = self
                    .wanted
                    .ads
                    .values()
                    .filter(|mine| {
                        mine.poster_id == firm.actor_id
                            && mine.status == crate::wanted::WantedStatus::Open
                            && mine.criteria.sku.as_deref() == Some(sku.as_str())
                    })
                    .map(|mine| mine.price_per_unit_cents)
                    .max()
                    .unwrap_or(0);
                if my_best > ad.price_per_unit_cents {
                    continue;
                }
                let target = mul_div_sat(
                    ad.price_per_unit_cents,
                    10_500 + i64::from(firm.capital_tier) * 100,
                    10_000,
                )
                .max(ad.price_per_unit_cents.saturating_add(1));
                if firm.memory.war_intensity == target {
                    continue;
                }
                let mut balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                if balance < target {
                    self.bot_maybe_borrow(&firm, now_ms);
                    balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                }
                if balance < target {
                    // Sell an unlocked stack to VAULT730 to raise capital.
                    let stack_sku = self
                        .inventory
                        .stacks
                        .values()
                        .filter(|stack| {
                            stack.owner_id == firm.actor_id
                                && stack.qty > 0
                                && !stack
                                    .is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                                && !stack.is_collateral()
                        })
                        .min_by(|a, b| a.id.cmp(&b.id))
                        .map(|stack| (stack.sku.clone(), stack.qty));
                    if let Some((sku_sell, qty)) = stack_sku {
                        self.bot_sell_vault_sku(&firm.id, &sku_sell, qty.min(2), now_ms);
                        balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                    }
                }
                if balance >= target && self.bot_create_wanted(&firm.id, &sku, target, now_ms) {
                    self.record_rival_activity(
                        Some(&profile_id),
                        &firm.id,
                        "outbid",
                        Some(&sku),
                        target,
                        &format!(
                            "{} raised its wanted bid on {} to {}.",
                            firm.name,
                            self.player_item_name(&sku),
                            domain::format_usd_cents(target)
                        ),
                        now_ms,
                    );
                    if let Some(bot) = self.bots.bots.get_mut(&firm.id) {
                        bot.memory.war_intensity = target;
                    }
                } else {
                    self.record_rival_outbid(
                        &profile_id,
                        &firm.id,
                        "wanted",
                        Some(&sku),
                        target,
                        now_ms,
                    );
                    self.record_rival_activity(
                        None,
                        &firm.id,
                        "back_off",
                        Some(&sku),
                        target,
                        &format!(
                            "{} backed off: budget exhausted at {}.",
                            firm.name,
                            domain::format_usd_cents(target)
                        ),
                        now_ms,
                    );
                    if let Some(bot) = self.bots.bots.get_mut(&firm.id) {
                        bot.memory.war_intensity = target;
                    }
                }
                break;
            }
        }
    }

    /// Bot credit repayment: accumulates a cash buffer after borrowing and
    /// repays full or partial debt through the real credit engine method.
    pub(crate) fn bot_maybe_repay_credit(&mut self, firm: &BotFirm, now_ms: i64) {
        if !firm.is_active() {
            return;
        }
        let has_loan = self
            .credit
            .accounts
            .get(&firm.actor_id)
            .is_some_and(|account| account.loan.is_some());
        if !has_loan {
            return;
        }
        self.credit_sync_actor(&firm.actor_id, now_ms);
        let Some(loan) = self
            .credit
            .accounts
            .get(&firm.actor_id)
            .and_then(|account| account.loan.clone())
        else {
            return;
        };
        let debt = loan.debt_cents();
        if debt <= 0 {
            return;
        }
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        let buffer = mul_div_sat(firm.initial_capital_cents.max(1), 400, 10_000).max(2_000);
        let amount = if balance >= debt.saturating_add(buffer) || balance >= debt {
            debt
        } else if now_ms.saturating_sub(loan.opened_at_ms) >= DAY_MS
            && balance > buffer.saturating_add(1_000)
        {
            debt.min(mul_div_sat(debt, 5_000, 10_000).max(1_000))
                .min(balance.saturating_sub(buffer))
        } else {
            0
        };
        if amount > 0 {
            let _ = self.repay_credit(
                &firm.actor_id,
                &crate::credit::CreditRepayRequest {
                    amount_cents: Some(amount),
                },
                now_ms,
            );
        }
    }

    /// Bankruptcy checks and replacement entrants (called periodically).
    #[allow(clippy::too_many_lines)]
    pub fn on_sim_bots_maintenance(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if tick_index % 72 != 0 || self.bots.last_maintenance_tick == Some(tick_index) {
            return;
        }
        self.bots.last_maintenance_tick = Some(tick_index);
        let ids: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active())
            .map(|bot| bot.id.clone())
            .collect();
        for firm_id in ids {
            let Some(firm) = self.bots.bots.get(&firm_id).cloned() else {
                continue;
            };
            let net_worth = self.bot_net_worth_cents(&firm.actor_id);
            let unrealized = self
                .bot_inventory_value_cents(&firm.actor_id)
                .saturating_add(self.prediction_position_value_cents(&firm.actor_id))
                .saturating_sub(self.offline_profile_inventory_cost_basis(&firm.actor_id));
            let week = crate::progression::time::week_index(tick_end_ms);
            if let Some(bot) = self.bots.bots.get_mut(&firm_id) {
                bot.last_net_worth_cents = net_worth;
                bot.last_unrealized_pnl_cents = unrealized;
                bot.realized_pnl_cents = net_worth.saturating_sub(bot.external_inflow_cents);
            }
            let external = self
                .bots
                .bots
                .get(&firm_id)
                .map_or(0, |bot| bot.external_inflow_cents);
            let liquidation_value = net_worth.max(0);
            let drawdown_bps = if firm.initial_capital_cents > 0 {
                mul_div_sat(
                    firm.initial_capital_cents.saturating_sub(net_worth).max(0),
                    10_000,
                    firm.initial_capital_cents,
                )
                .clamp(0, 100_000)
            } else {
                0
            };
            self.update_league_bot_snapshot(
                &firm.id,
                net_worth,
                external,
                liquidation_value,
                drawdown_bps,
                tick_end_ms,
            );
            let start_worth = self
                .bots
                .bots
                .get(&firm_id)
                .map_or(firm.initial_capital_cents, |bot| {
                    bot.week_start_net_worth_cents
                });
            let start_external = self
                .bots
                .bots
                .get(&firm_id)
                .map_or(external, |bot| bot.week_start_external_inflow_cents);
            let delta = net_worth.saturating_sub(start_worth);
            let ext_delta = external.saturating_sub(start_external).max(0);
            let score = delta.saturating_sub(ext_delta);
            self.record_league_bot_week_result(
                &firm.id,
                week,
                start_worth,
                net_worth,
                ext_delta,
                liquidation_value,
                drawdown_bps,
                score,
            );
            let needs_report = self
                .bots
                .bots
                .get(&firm_id)
                .is_some_and(|bot| bot.last_report_week != week);
            if needs_report && self.leagues.content.firm(&firm.id).is_some() {
                if let Some(bot) = self.bots.bots.get_mut(&firm_id) {
                    bot.last_report_week = week;
                }
                let top_positions: Vec<String> = firm.focus_skus.iter().take(3).cloned().collect();
                let _ = self.submit_firm_report(
                    crate::world_events::FirmReportInput {
                        firm_id: firm.id.clone(),
                        title: String::new(),
                        body: String::new(),
                        net_worth_change_cents: net_worth
                            .saturating_sub(firm.initial_capital_cents),
                        realized_pnl_cents: firm.realized_pnl_cents,
                        unrealized_pnl_cents: unrealized,
                        top_positions,
                        largest_trades: Vec::new(),
                        strategy: firm.archetype.replace('_', " "),
                        outlook: format!("Regime {}", self.sim_regime_label()),
                    },
                    tick_end_ms,
                );
            }
            let threshold = mul_div_sat(firm.initial_capital_cents.max(1), 1_000, 10_000);
            let distress = net_worth < threshold;
            let mut trigger = net_worth <= 0;
            if let Some(bot) = self.bots.bots.get_mut(&firm_id) {
                if distress {
                    bot.memory.distress_ticks = bot.memory.distress_ticks.saturating_add(1);
                } else {
                    bot.memory.distress_ticks = 0;
                }
                if bot.memory.distress_ticks >= 6 {
                    trigger = true;
                }
            }
            if trigger {
                self.bot_bankrupt(&firm_id, tick_end_ms);
            }
        }
        // Spawn replacement entrants for former firms after 7 game days.
        let formers: Vec<(String, String, Option<i64>)> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.status == "former" && bot.obituary_issued)
            .map(|bot| {
                (
                    bot.id.clone(),
                    bot.archetype.clone(),
                    bot.became_former_at_ms,
                )
            })
            .collect();
        for (firm_id, archetype, became) in formers {
            if became.is_some_and(|at| tick_end_ms.saturating_sub(at) >= 7 * DAY_MS) {
                let _ = self.spawn_bot_entrant(&archetype, tick_end_ms);
                if let Some(bot) = self.bots.bots.get_mut(&firm_id) {
                    bot.became_former_at_ms = None;
                }
            }
        }
    }

    pub(super) fn bot_bankrupt(&mut self, firm_id: &str, now_ms: i64) {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return;
        };
        if !firm.is_active() {
            return;
        }
        self.bot_cancel_all_orders(firm_id, now_ms);
        let has_loan = self
            .credit
            .accounts
            .get(&firm.actor_id)
            .is_some_and(|account| account.loan.is_some());
        if has_loan {
            self.credit_liquidate_actor(&firm.actor_id, now_ms);
        }
        // Liquidate unlocked stackables via VAULT730 buyback (respects quotas).
        let stacks: Vec<(String, u64)> = self
            .inventory
            .stacks
            .values()
            .filter(|stack| {
                stack.owner_id == firm.actor_id
                    && stack.qty > 0
                    && !stack.is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                    && !stack.is_collateral()
                    && self.is_sku_tradable(&stack.sku)
            })
            .map(|stack| (stack.sku.clone(), stack.qty))
            .collect();
        for (sku, qty) in stacks.into_iter().take(6) {
            let _ = self.bot_sell_vault_sku(firm_id, &sku, qty.min(5), now_ms);
        }
        // Unique items go to House Liquidation lots.
        let unique_ids: Vec<String> = self
            .inventory
            .instances
            .values()
            .filter(|instance| {
                instance.owner_id == firm.actor_id
                    && !instance.is_escrowed()
                    && !instance.is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                    && self.is_sku_tradable(&instance.sku)
            })
            .map(|instance| instance.id.clone())
            .take(4)
            .collect();
        let mut lots_pending = 0u64;
        if !unique_ids.is_empty() {
            let fvm_sum: i64 = unique_ids
                .iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .map(|instance| {
                    crate::vault::pricing::instance_cashout_value_cents(self, instance).max(1)
                })
                .fold(0, i64::saturating_add);
            let start = mul_div_sat(fvm_sum, 5_000, 10_000).max(1);
            let buy_now = mul_div_sat(fvm_sum, 8_000, 10_000).max(start);
            let duration = i64::try_from(
                self.rules
                    .lot_house
                    .auction_durations_ms
                    .first()
                    .copied()
                    .unwrap_or(21_600_000),
            )
            .unwrap_or(21_600_000)
            .max(60_000);
            let request = crate::lots::CreateLiquidationRequest {
                title: format!("{} liquidation", firm.name),
                description: "Failed firm inventory sold by the House Liquidation Desk."
                    .to_string(),
                instances: unique_ids,
                start_price_cents: start,
                reserve_price_cents: None,
                buy_now_cents: Some(buy_now),
                duration_ms: duration,
                source: "liquidation:firm".to_string(),
                stacks: Vec::new(),
            };
            if self
                .create_liquidation_lot(&firm.actor_id, &request, now_ms)
                .is_ok()
            {
                lots_pending = 1;
            }
        }
        self.record_firm_bankruptcy(&firm.id, lots_pending, now_ms);
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.status = "former".to_string();
            bot.became_former_at_ms = Some(now_ms);
            bot.obituary_issued = true;
        }
        self.bots.total_bankruptcies = self.bots.total_bankruptcies.saturating_add(1);
    }
}
