#![allow(clippy::wildcard_imports)]

use super::*;
use domain::enums::TradePlatform;

impl World {
    /// Rival capital-war behavior: when a profile outbids a rival it tries to
    /// borrow or sell assets to stay in, and backs off with a ledger entry
    /// when the budget is exhausted.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_compete_rivals(&mut self, firm_id: &str, now_ms: i64) {
        if !self.bots.bots.get(firm_id).is_some_and(BotFirm::is_active) {
            return;
        }
        let mut rival_profiles: Vec<String> = Vec::new();
        for (profile_id, assignments) in &self.leagues.rival_assignments {
            if assignments
                .iter()
                .any(|assignment| assignment.firm_id == firm_id)
            {
                rival_profiles.push(profile_id.clone());
            }
        }
        if rival_profiles.is_empty() {
            return;
        }
        let Some(firm) = self.bot_firm_snapshot(firm_id) else {
            return;
        };
        for profile_id in rival_profiles {
            let mut my_best_by_sku: std::collections::BTreeMap<String, i64> =
                std::collections::BTreeMap::new();
            for mine in self.wanted.ads.values() {
                if mine.poster_id != firm.actor_id
                    || mine.status != crate::wanted::WantedStatus::Open
                {
                    continue;
                }
                let Some(sku) = mine.criteria.sku.as_ref() else {
                    continue;
                };
                let entry = my_best_by_sku
                    .entry(sku.clone())
                    .or_insert(mine.price_per_unit_cents);
                *entry = (*entry).max(mine.price_per_unit_cents);
            }
            let ads: Vec<(String, i64)> = self
                .wanted
                .ads
                .values()
                .filter(|ad| {
                    ad.status == crate::wanted::WantedStatus::Open
                        && ad.poster_profile_id.as_deref() == Some(profile_id.as_str())
                        && ad.criteria.sku.is_some()
                })
                .map(|ad| {
                    (
                        ad.criteria.sku.clone().unwrap_or_default(),
                        ad.price_per_unit_cents,
                    )
                })
                .collect();
            for (sku, rival_price_cents) in ads {
                let my_best = my_best_by_sku.get(&sku).copied().unwrap_or(0);
                if my_best > rival_price_cents {
                    continue;
                }
                let target = mul_div_sat(
                    rival_price_cents,
                    10_500 + i64::from(firm.capital_tier) * 100,
                    10_000,
                )
                .max(rival_price_cents.saturating_add(1));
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
        // T14 business cost/payroll/dividend hook (config-gated/no-op disabled).
        self.on_agent_business_tick(tick_end_ms);
        // T32 daily reputation/career refresh runs for any initialized active
        // agent roster (including the default legacy small world where the
        // generated-population flag is disabled).
        self.on_agent_realism_tick(tick_end_ms);
        // Lifecycle scheduler (cadences from T28a config) runs every tick;
        // the heavier accounting/bankruptcy maintenance below stays on its
        // 72-tick cadence.
        self.on_agent_lifecycle_tick(tick_end_ms);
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
        let valuation_memo = crate::economy::accounts::AccountingValuationMemo::default();
        for firm_id in ids {
            let Some(bot) = self.bots.bots.get(&firm_id) else {
                continue;
            };
            let actor_id = bot.actor_id.clone();
            let bot_record_id = bot.id.clone();
            let initial_capital_cents = bot.initial_capital_cents;
            let previous_realized = bot.realized_pnl_cents;
            let fin =
                self.refresh_agent_accounting_with_valuation_memo(&actor_id, Some(&valuation_memo));
            let net_worth = fin.map_or_else(
                || self.bot_net_worth_cents(&actor_id),
                |financials| financials.net_worth_cents,
            );
            let unrealized = fin.map_or(0, |financials| financials.unrealized_pnl_cents);
            let realized = fin.map_or(0, |financials| financials.realized_pnl_cents);
            let realized_delta = realized.saturating_sub(previous_realized);
            if realized_delta != 0 {
                let edge_bps = crate::valuation::mul_div_sat(
                    realized_delta,
                    10_000,
                    initial_capital_cents.max(1),
                )
                .clamp(-2_000, 2_000);
                let tick = tick_index;
                let _ = self.record_agent_realized_outcome(&firm_id, "", edge_bps, tick);
            }
            let week = crate::progression::time::week_index(tick_end_ms);
            let (external, start_worth, start_external) =
                self.bots
                    .bots
                    .get(&firm_id)
                    .map_or((0, initial_capital_cents, 0), |bot| {
                        (
                            bot.external_inflow_cents,
                            bot.week_start_net_worth_cents,
                            bot.week_start_external_inflow_cents,
                        )
                    });
            let liquidation_value = net_worth.max(0);
            let drawdown_bps = if initial_capital_cents > 0 {
                mul_div_sat(
                    initial_capital_cents.saturating_sub(net_worth).max(0),
                    10_000,
                    initial_capital_cents,
                )
                .clamp(0, 100_000)
            } else {
                0
            };
            let delta = net_worth.saturating_sub(start_worth);
            let ext_delta = external.saturating_sub(start_external).max(0);
            let score = delta.saturating_sub(ext_delta);
            self.record_league_bot_week_result(
                &bot_record_id,
                week,
                start_worth,
                net_worth,
                ext_delta,
                liquidation_value,
                drawdown_bps,
                score,
            );
            let report = self.bots.bots.get_mut(&firm_id).and_then(|bot| {
                if bot.last_report_week == week {
                    return None;
                }
                bot.last_report_week = week;
                Some((
                    bot.focus_skus
                        .iter()
                        .take(3)
                        .cloned()
                        .collect::<Vec<String>>(),
                    bot.archetype.replace('_', " "),
                ))
            });
            if let Some((top_positions, strategy)) = report {
                let _ = self.submit_firm_report(
                    crate::world_events::FirmReportInput {
                        firm_id: bot_record_id,
                        title: String::new(),
                        body: String::new(),
                        net_worth_change_cents: net_worth.saturating_sub(initial_capital_cents),
                        realized_pnl_cents: realized,
                        unrealized_pnl_cents: unrealized,
                        top_positions,
                        largest_trades: Vec::new(),
                        strategy,
                        outlook: format!("Regime {}", self.sim_regime_label_ref()),
                    },
                    tick_end_ms,
                );
                valuation_memo.clear();
            }
            let threshold = mul_div_sat(initial_capital_cents.max(1), 1_000, 10_000);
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
                let _ = self.bankrupt_agent(&firm_id, tick_end_ms);
                valuation_memo.clear();
            }
        }
    }
}
