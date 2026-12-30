#![allow(clippy::wildcard_imports)]

use super::*;
use domain::enums::TradePlatform;

impl World {
    pub(super) fn bot_create_wanted(
        &mut self,
        firm_id: &str,
        sku: &str,
        price_cents: i64,
        now_ms: i64,
    ) -> bool {
        let criteria = WantedCriteria {
            sku: Some(sku.to_string()),
            ..WantedCriteria::default()
        };
        self.bot_create_wanted_criteria(
            firm_id,
            &criteria,
            1,
            price_cents,
            "Collector wanted",
            now_ms,
        )
    }

    /// Creates a funded bot Wanted ad with arbitrary supported criteria
    /// (souvenir edition, pattern tier, float bounds, craft flags, stackables).
    /// Charges the weekly budget and lets the real Wanted engine escrow from
    /// the bot's finite Vault wallet; every failure refunds the budget charge.
    pub(crate) fn bot_create_wanted_criteria(
        &mut self,
        firm_id: &str,
        criteria: &WantedCriteria,
        quantity: u64,
        price_cents: i64,
        title: &str,
        now_ms: i64,
    ) -> bool {
        let Some(actor_id) = self.bot_active_actor_id(firm_id) else {
            return false;
        };
        if price_cents <= 0 || quantity == 0 {
            return false;
        }
        let Some(sku) = criteria.sku.as_deref() else {
            return false;
        };
        if self.catalog.sku(sku).is_none() || !self.is_sku_tradable(sku) {
            return false;
        }
        let price_cents = self.bot_promo_aware_max_buy_price(sku, price_cents);
        if price_cents <= 0 {
            return false;
        }
        let total = price_cents.saturating_mul(i64::try_from(quantity).unwrap_or(i64::MAX));
        if total <= 0 {
            return false;
        }
        let remaining = self.bot_budget_remaining_fresh(firm_id, now_ms);
        let vault_cash = self.venue_balance(&actor_id, Wallet::Vault);
        if remaining < total || vault_cash < total || !self.bot_charge_budget(firm_id, total) {
            return false;
        }
        let request = WantedAdRequest {
            criteria: criteria.clone(),
            quantity,
            price_per_unit_cents: price_cents,
            partial_fill: false,
            duration_ms: Some(DAY_MS),
            title: title.to_string(),
        };
        if self
            .create_actor_wanted_ad(&actor_id, &request, now_ms)
            .is_ok()
        {
            true
        } else {
            self.bot_refund_budget(firm_id, total);
            false
        }
    }

    pub(crate) fn bot_collector_initial_wanted(&mut self, firm_id: &str, now_ms: i64) {
        let Some(firm) = self.bot_firm_snapshot(firm_id) else {
            return;
        };
        let sku = firm
            .focus_skus
            .iter()
            .find(|sku| {
                self.is_sku_tradable(sku)
                    && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
            })
            .cloned();
        let Some(sku) = sku else {
            return;
        };
        let fvm = self.sku_fvm_cents(&sku).max(1);
        let price = self
            .bot_model_quote(&firm, &sku, 0, 2, now_ms, 0)
            .map_or_else(
                || mul_div_sat(fvm, 11_200, 10_000).max(1),
                |model| model.fair_cents,
            );
        let _ = self.bot_create_wanted(firm_id, &sku, price, now_ms);
    }

    pub(crate) fn bot_collector(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        // Deterministic targeted demand across focus/souvenir/collection/rare
        // crafts/boosters, bounded wanted ads funded from the firm's wallet.
        let _ = self.bot_collector_targeted_demand(firm, hot, tick, now_ms);
        let _ = self.bot_collector_trim_duplicates(firm, now_ms);
        // Collectors occasionally take rare items from the market at FVM or
        // their bounded model reservation price.
        let attention = if self.rules.simulation.agent_models.enabled {
            usize::from(self.bot_behavior_profile(firm).attention_limit)
        } else {
            3
        };
        let mut candidates = Vec::new();
        if let Some(sku) = firm.focus_skus.iter().find(|sku| {
            self.is_sku_tradable(sku) && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
        }) {
            candidates.push(sku.clone());
        }
        for sku in hot.iter().take(attention.min(3)) {
            if self.is_sku_tradable(sku) && !candidates.contains(sku) {
                candidates.push(sku.clone());
            }
        }
        let mut taken = 0usize;
        for sku in candidates {
            if taken >= 1 {
                break;
            }
            if let Ok(quote) = self.quote_core(&sku, Some(&firm.actor_id))
                && let Some(ask) = quote.best_ask_cents
            {
                let owned = self.bot_owned_units_indexed(&firm.actor_id, &sku);
                let threshold = self
                    .bot_model_quote(firm, &sku, owned, 2, now_ms, 0)
                    .map_or(quote.fvm_cents, |model| {
                        model.fair_cents.max(quote.fvm_cents.min(model.ask_cents))
                    });
                if ask <= threshold && self.bot_market_take(&firm.id, "buy", &sku, 1, ask, now_ms) {
                    taken += 1;
                }
            }
        }
        self.bot_maybe_borrow(firm, now_ms);
    }

    pub(crate) fn bot_whale(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        let regime = self.sim_regime_label();
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let attention = if self.rules.simulation.agent_models.enabled {
            usize::from(self.bot_behavior_profile(firm).attention_limit).max(1)
        } else {
            firm.focus_skus.len().max(1)
        };
        let mut target = firm.focus_skus.iter().take(attention).next().cloned();
        if target.is_none() {
            target = hot.first().cloned();
        }
        if let Some(sku) = target {
            let regime_index = u64::try_from(hash_index(&regime, 6)).unwrap_or(0);
            if tick % 6 == regime_index {
                // Spot the focus list so whales do not only touch one SKU.
                let focus_spot = usize::try_from(tick / 6 % firm.focus_skus.len().max(1) as u64)
                    .unwrap_or(0)
                    .min(attention.saturating_sub(1));
                if let Some(alt) = firm.focus_skus.get(focus_spot) {
                    let alt = alt.clone();
                    self.bot_whale_trade(firm, &alt, &regime, now_ms);
                } else {
                    self.bot_whale_trade(firm, &sku, &regime, now_ms);
                }
            } else {
                self.bot_whale_trade(firm, &sku, &regime, now_ms);
            }
        }
        let _ = self.bot_whale_targeted_demand(firm, hot, tick, now_ms);
        self.bot_maybe_borrow(firm, now_ms);
        // Directional prediction bets are dispatched by the scheduler
        // Predictions venue (T30) instead of inside the Market strategy.
    }

    pub(super) fn bot_whale_trade(&mut self, firm: &BotFirm, sku: &str, regime: &str, now_ms: i64) {
        let Ok(quote) = self.quote_core(sku, Some(&firm.actor_id)) else {
            return;
        };
        let fvm = quote.fvm_cents.max(1);
        let owned = self.bot_available_units(&firm.actor_id, sku);
        let fomo = self.boom_fomo_bps_for_sku(sku);
        let model_quote = self.bot_model_quote(firm, sku, owned, 2, now_ms, fomo / 4);
        let unwind = fomo < 0;
        let distribute = owned > 0
            && (unwind
                || (matches!(regime, "euphoria" | "bull" | "fear" | "crash")
                    && (self.sim_regime_label_ref() == "euphoria"
                        || self.sim_regime_label_ref() == "fear")));
        if distribute {
            let Some(bid) = quote.best_bid_cents else {
                return;
            };
            if let Some(model) = model_quote
                && model.ask_cents > bid
            {
                return;
            }
            let qty = owned.min(if owned > 3 { 2 } else { 1 });
            if qty > 0 {
                let limit = mul_div_sat(bid, 9_900, 10_000).max(1);
                if self.bot_market_take(&firm.id, "sell", sku, qty, limit, now_ms)
                    && let Some(bot) = self.bots.bots.get_mut(&firm.id)
                {
                    bot.reputation = bot.reputation.saturating_add(1);
                }
            }
            return;
        }
        if fomo <= 0 && !matches!(regime, "bull" | "euphoria" | "recovery" | "calm") {
            return;
        }
        let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
        if cash < fvm.saturating_mul(2) {
            return;
        }
        let base_qty = if fomo > 0 || matches!(regime, "euphoria" | "bull") {
            2
        } else {
            1
        };
        let risk_cap = model_quote.map_or(10_000, |model| model.risk_cap_bps);
        let qty = u64::try_from((base_qty * risk_cap / 10_000).max(1)).unwrap_or(1);
        let limit_price = match (model_quote, quote.best_ask_cents) {
            (Some(model), Some(ask)) => {
                if model.bid_cents < ask {
                    return;
                }
                model.bid_cents.min(ask.saturating_add(1)).max(ask)
            }
            (Some(model), None) => model.bid_cents,
            (None, Some(ask)) => ask.saturating_add(1),
            (None, None) => mul_div_sat(fvm, 10_100, 10_000).max(1),
        };
        let _ = self.bot_market_take(&firm.id, "buy", sku, qty, limit_price, now_ms);
    }

    pub(super) fn bot_maybe_borrow(&mut self, firm: &BotFirm, now_ms: i64) {
        let has_loan = self
            .credit
            .accounts
            .get(&firm.actor_id)
            .is_some_and(|account| account.loan.is_some());
        if has_loan {
            return;
        }
        let (market, vault) = self.bot_balances_cents(&firm.actor_id);
        let threshold = mul_div_sat(firm.initial_capital_cents.max(1), 1_500, 10_000).max(1_000);
        if market.saturating_add(vault) >= threshold {
            return;
        }
        let mut owned_instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(ids) = self.visible_indexed_owned_instance_ids(&firm.actor_id) {
                ids.filter_map(|id| self.inventory.instances.get(id))
                    .collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == firm.actor_id)
                    .collect()
            };
        owned_instances.sort_by(|a, b| a.id.cmp(&b.id));
        let mut instance_ids = Vec::new();
        let mut stacks = Vec::new();
        for instance in owned_instances {
            if !instance.is_escrowed()
                && !instance.is_locked_for(self.world_time_ms, TradePlatform::Market)
                && instance_ids.len() < 2
            {
                instance_ids.push(instance.id.clone());
            }
        }
        if instance_ids.is_empty() {
            let mut owned_stacks: Vec<&crate::inventory::ItemStack> =
                if let Some(ids) = self.visible_indexed_owned_stack_ids(&firm.actor_id) {
                    ids.filter_map(|id| self.inventory.stacks.get(id)).collect()
                } else {
                    self.inventory
                        .stacks
                        .values()
                        .filter(|stack| stack.owner_id == firm.actor_id)
                        .collect()
                };
            owned_stacks.sort_by(|a, b| a.id.cmp(&b.id));
            for stack in owned_stacks {
                if !stack.is_collateral()
                    && !stack.is_locked_for(self.world_time_ms, TradePlatform::Market)
                    && stack.qty > 0
                {
                    stacks.push(StackLine {
                        sku: stack.sku.clone(),
                        qty: 1,
                    });
                    if stacks.len() >= 2 {
                        break;
                    }
                }
            }
        }
        if instance_ids.is_empty() && stacks.is_empty() {
            return;
        }
        let request = CreditCollateralRequest {
            instance_ids: instance_ids.clone(),
            stacks: stacks.clone(),
        };
        if self
            .preview_credit_collateral_add(&firm.actor_id, &request)
            .is_err()
        {
            return;
        }
        let summary = self.credit_summary(&firm.actor_id);
        let extra = self
            .credit_validate_extra_collateral(&firm.actor_id, &instance_ids, &stacks)
            .unwrap_or(0);
        let max_ltv = self.credit_effective_params(&firm.actor_id).0;
        let limit = mul_div_sat(
            summary.collateral_value_cents.saturating_add(extra),
            max_ltv,
            10_000,
        )
        .min(self.credit_house_available_cents());
        let desired = mul_div_sat(limit.max(1), 3_500, 10_000).max(1_000);
        if desired > limit || desired <= 0 {
            return;
        }
        let _ = self.borrow_credit(
            &firm.actor_id,
            &CreditBorrowRequest {
                principal_cents: desired,
                instance_ids,
                stacks,
            },
            now_ms,
        );
    }

    pub(super) fn bot_care_package(&mut self, firm_id: &str, now_ms: i64) {
        let week = crate::progression::time::week_index(now_ms);
        let Some((actor_id, last_supply_week)) = self
            .bots
            .bots
            .get(firm_id)
            .map(|bot| (bot.actor_id.clone(), bot.last_supply_week))
        else {
            return;
        };
        if last_supply_week == week {
            return;
        }
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.last_supply_week = week;
        }
        let mut rng = StreamRng::derive(
            self.seed,
            "care_package",
            fnv1a_local(firm_id.as_bytes()).wrapping_add(week.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        );
        let lock_ms = self
            .purchase_lock_ms()
            .max(i64::try_from(self.rules.reward_lock_ms.min(21_600_000)).unwrap_or(21_600_000));
        let unlock_at = self.world_time_ms.saturating_add(lock_ms);
        // Pick both care-package items without cloning the full category
        // pools (cases/stickers/keys contain thousands of tradable SKUs per
        // first-week casual action).
        let categories = ["cases_capsules", "stickers", "keys"];
        let mut pools: Vec<(usize, &[String])> = Vec::with_capacity(categories.len());
        let mut total_options = 0u64;
        for category in categories {
            let slice = self.catalog.tradable_skus_in_category(category);
            let count = slice.len();
            if count > 0 {
                pools.push((count, slice));
                total_options =
                    total_options.saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
            }
        }
        let mut picks: Vec<(String, u64)> = Vec::with_capacity(2);
        if total_options > 0 {
            for _ in 0..2 {
                let mut pick = rng.below(total_options);
                let mut chosen: Option<String> = None;
                for (count, slice) in &pools {
                    let len = u64::try_from(*count).unwrap_or(u64::MAX);
                    if pick < len {
                        let mut remaining = usize::try_from(pick).unwrap_or(0);
                        for sku in *slice {
                            if remaining == 0 {
                                chosen = Some(sku.clone());
                                break;
                            }
                            remaining -= 1;
                        }
                        break;
                    }
                    pick = pick.saturating_sub(len);
                }
                let Some(sku) = chosen else {
                    break;
                };
                let qty = 2u64 + rng.below(4);
                picks.push((sku, qty));
            }
        }
        drop(pools);
        let mut external = 0i64;
        for (sku, qty) in picks {
            let unit = self.sku_fvm_cents(&sku).max(1);
            let basis = unit.saturating_mul(i64::try_from(qty).unwrap_or(1));
            if self
                .mint_stack_scoped(
                    &actor_id,
                    &sku,
                    qty,
                    basis,
                    "care_package",
                    Some(unlock_at),
                    Some(LockKind::Reward),
                    TradePlatform::NonMarket.acquisition_lock_scope(),
                )
                .is_ok()
            {
                external = external.saturating_add(basis);
            }
        }
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.external_inflow_cents = bot.external_inflow_cents.saturating_add(external);
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_casual(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        self.bot_care_package(&firm.id, now_ms);
        // List unlocked supplies slightly under FVM.
        let stamp = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let mut owned_stack_refs: Vec<&crate::inventory::ItemStack> =
            if let Some(ids) = self.visible_indexed_owned_stack_ids(&firm.actor_id) {
                ids.filter_map(|id| self.inventory.stacks.get(id)).collect()
            } else {
                self.inventory
                    .stacks
                    .values()
                    .filter(|stack| stack.owner_id == firm.actor_id)
                    .collect()
            };
        owned_stack_refs.sort_by(|a, b| a.id.cmp(&b.id));
        let owned_stacks: Vec<(String, u64)> = owned_stack_refs
            .into_iter()
            .filter(|stack| {
                stack.qty > 0
                    && !stack.is_locked_for(self.world_time_ms, TradePlatform::Market)
                    && !stack.is_collateral()
            })
            .map(|stack| (stack.sku.clone(), stack.qty))
            .collect();
        let attention = if self.rules.simulation.agent_models.enabled {
            usize::from(self.bot_behavior_profile(firm).attention_limit).max(1)
        } else {
            usize::MAX
        };
        let mut listed = 0usize;
        for (sku, qty) in owned_stacks.into_iter().take(attention.min(4)) {
            if listed >= 2 {
                break;
            }
            let has_sell = self.market.book_index.has_open_order_for(
                &self.market.orders,
                &firm.actor_id,
                &sku,
                crate::market::OrderSide::Sell,
            );
            if has_sell {
                continue;
            }
            let fvm = self.sku_fvm_cents(&sku).max(1);
            let price = self
                .bot_model_quote(firm, &sku, qty, 6, now_ms, 0)
                .map_or_else(
                    || mul_div_sat(fvm, 9_300, 10_000).max(1),
                    |model| {
                        crate::valuation::mul_div_sat(model.fair_cents.max(1), 9_800, 10_000).max(1)
                    },
                );
            let request = crate::market::requests::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku,
                price_cents: Some(price),
                qty: i64::try_from(qty.min(2)).unwrap_or(1),
                ..Default::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                listed += 1;
            }
        }
        // Casual demand: buy cheap liked items from market or a promo; booms
        // make casuals chase hot targets with FOMO.
        if stamp % 3 == 0 {
            let mut sku = hot
                .iter()
                .take(attention)
                .find(|sku| self.boom_fomo_bps_for_sku(sku) > 0)
                .cloned();
            if sku.is_none() {
                sku = firm.focus_skus.iter().take(attention).next().cloned();
            }
            if sku.is_none() {
                sku = hot.first().cloned();
            }
            if let Some(sku) = sku
                && let Ok(quote) = self.quote_core(&sku, Some(&firm.actor_id))
                && let Some(ask) = quote.best_ask_cents
            {
                let fomo = self.boom_fomo_bps_for_sku(&sku);
                let owned = self.bot_available_units(&firm.actor_id, &sku);
                let model_quote = self.bot_model_quote(firm, &sku, owned, 6, now_ms, fomo / 4);
                let threshold = if let Some(model) = model_quote {
                    model.bid_cents
                } else if fomo > 0 {
                    mul_div_sat(quote.fvm_cents.max(1), 10_000 + fomo / 2, 10_000)
                } else {
                    mul_div_sat(quote.fvm_cents.max(1), 9_200, 10_000)
                };
                if ask < threshold {
                    let base_qty =
                        if fomo > 0 && self.catalog.sku(&sku).is_some_and(|m| m.stackable) {
                            2
                        } else {
                            1
                        };
                    let risk_cap = model_quote.map_or(10_000, |model| model.risk_cap_bps);
                    let qty = u64::try_from((base_qty * risk_cap / 10_000).max(1)).unwrap_or(1);
                    let _ = self.bot_market_take(&firm.id, "buy", &sku, qty, ask, now_ms);
                }
            }
        }
    }
}
