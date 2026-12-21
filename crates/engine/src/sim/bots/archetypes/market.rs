#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    pub(super) fn bot_wanted_open_count(&self, actor_id: &str) -> usize {
        self.wanted
            .ads
            .values()
            .filter(|ad| ad.poster_id == actor_id && ad.status == crate::wanted::WantedStatus::Open)
            .count()
    }

    pub(super) fn bot_create_wanted(
        &mut self,
        firm_id: &str,
        sku: &str,
        price_cents: i64,
        now_ms: i64,
    ) -> bool {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !firm.is_active() || price_cents <= 0 {
            return false;
        }
        let price_cents = self.bot_promo_aware_max_buy_price(sku, price_cents);
        if price_cents <= 0 {
            return false;
        }
        let remaining = self.bot_budget_remaining_fresh(firm_id, now_ms);
        if remaining < price_cents || !self.bot_charge_budget(firm_id, price_cents) {
            return false;
        }
        let request = WantedAdRequest {
            criteria: WantedCriteria {
                sku: Some(sku.to_string()),
                ..WantedCriteria::default()
            },
            quantity: 1,
            price_per_unit_cents: price_cents,
            partial_fill: false,
            duration_ms: Some(DAY_MS),
            title: "Collector wanted".to_string(),
        };
        if self
            .create_actor_wanted_ad(&firm.actor_id, &request, now_ms)
            .is_ok()
        {
            self.bot_note_action(firm_id, now_ms);
            true
        } else {
            self.bot_refund_budget(firm_id, price_cents);
            false
        }
    }

    pub(crate) fn bot_collector_initial_wanted(&mut self, firm_id: &str, now_ms: i64) {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return;
        };
        let sku = firm
            .focus_skus
            .iter()
            .find(|sku| self.catalog.sku(sku).is_some_and(|meta| !meta.stackable))
            .cloned();
        let Some(sku) = sku else {
            return;
        };
        let fvm = self.sku_fvm_cents(&sku).max(1);
        let price = mul_div_sat(fvm, 11_200, 10_000).max(1);
        let _ = self.bot_create_wanted(firm_id, &sku, price, now_ms);
    }

    pub(crate) fn bot_collector(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        if self.bot_wanted_open_count(&firm.actor_id) >= 2 {
            return;
        }
        let mut sku = firm
            .focus_skus
            .iter()
            .find(|sku| self.catalog.sku(sku).is_some_and(|meta| !meta.stackable))
            .cloned();
        if sku.is_none() {
            sku = hot
                .iter()
                .find(|sku| self.catalog.sku(sku).is_some_and(|meta| !meta.stackable))
                .cloned();
        }
        let Some(sku) = sku else {
            return;
        };
        let fvm = self.sku_fvm_cents(&sku).max(1);
        let premium_bps = 11_000 + i64::from(firm.capital_tier) * 150;
        let price = mul_div_sat(fvm, premium_bps, 10_000).max(1);
        let _ = self.bot_create_wanted(&firm.id, &sku, price, now_ms);
        // Collectors occasionally take rare items from the market at FVM.
        if let Ok(quote) = self.quote_core(&sku, Some(&firm.actor_id))
            && let Some(ask) = quote.best_ask_cents
            && ask <= quote.fvm_cents
        {
            let _ = self.bot_market_take(&firm.id, "buy", &sku, 1, ask, now_ms);
        }
        self.bot_maybe_borrow(firm, now_ms);
    }

    pub(crate) fn bot_whale(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        let regime = self.sim_regime_label();
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let mut target = firm.focus_skus.first().cloned();
        if target.is_none() {
            target = hot.first().cloned();
        }
        let Some(sku) = target else {
            return;
        };
        let regime_index = u64::try_from(hash_index(&regime, 6)).unwrap_or(0);
        if tick % 6 == regime_index {
            // Spot the focus list so whales do not only touch one SKU.
            if let Some(alt) = firm
                .focus_skus
                .get(usize::try_from(tick / 6 % firm.focus_skus.len().max(1) as u64).unwrap_or(0))
            {
                let alt = alt.clone();
                self.bot_whale_trade(firm, &alt, &regime, now_ms);
            } else {
                self.bot_whale_trade(firm, &sku, &regime, now_ms);
            }
        } else {
            self.bot_whale_trade(firm, &sku, &regime, now_ms);
        }
        self.bot_maybe_borrow(firm, now_ms);
        // Whales also take directional prediction bets.
        self.bot_prediction_trade(firm, now_ms, true);
    }

    pub(super) fn bot_whale_trade(&mut self, firm: &BotFirm, sku: &str, regime: &str, now_ms: i64) {
        let Ok(quote) = self.quote_core(sku, Some(&firm.actor_id)) else {
            return;
        };
        let fvm = quote.fvm_cents.max(1);
        let owned = self.bot_available_units(&firm.actor_id, sku);
        let fomo = self.boom_fomo_bps_for_sku(sku);
        let unwind = fomo < 0;
        let distribute = owned > 0
            && (unwind
                || (matches!(regime, "euphoria" | "bull" | "fear" | "crash")
                    && (self.sim_regime_label() == "euphoria"
                        || self.sim_regime_label() == "fear")));
        if distribute {
            let Some(bid) = quote.best_bid_cents else {
                return;
            };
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
        let qty = if fomo > 0 || matches!(regime, "euphoria" | "bull") {
            2
        } else {
            1
        };
        let limit_price = quote.best_ask_cents.map_or_else(
            || mul_div_sat(fvm, 10_100, 10_000).max(1),
            |ask| ask.saturating_add(1),
        );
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
            if let Some(ids) = self.indexed_owned_instance_ids(&firm.actor_id) {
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
                && !instance.is_locked(self.world_time_ms)
                && instance_ids.len() < 2
            {
                instance_ids.push(instance.id.clone());
            }
        }
        if instance_ids.is_empty() {
            let mut owned_stacks: Vec<&crate::inventory::ItemStack> =
                if let Some(ids) = self.indexed_owned_stack_ids(&firm.actor_id) {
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
                if !stack.is_collateral() && !stack.is_locked(self.world_time_ms) && stack.qty > 0 {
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
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return;
        };
        if firm.last_supply_week == week {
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
        let mut stackable_pool: Vec<String> = self
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| {
                meta.stackable
                    && matches!(
                        meta.category.as_str(),
                        "cases_capsules" | "stickers" | "keys"
                    )
            })
            .map(|(sku, _)| sku.clone())
            .collect();
        stackable_pool.sort();
        let mut external = 0i64;
        let lock_ms = self
            .purchase_lock_ms()
            .max(i64::try_from(self.rules.reward_lock_ms.min(21_600_000)).unwrap_or(21_600_000));
        let unlock_at = self.world_time_ms.saturating_add(lock_ms);
        for _ in 0..2 {
            if stackable_pool.is_empty() {
                break;
            }
            let idx = usize::try_from(rng.below(stackable_pool.len() as u64)).unwrap_or(0);
            let sku = stackable_pool[idx].clone();
            let qty = 2u64 + rng.below(4);
            let unit = self.sku_fvm_cents(&sku).max(1);
            let basis = unit.saturating_mul(i64::try_from(qty).unwrap_or(1));
            if self
                .mint_stack(
                    &firm.actor_id,
                    &sku,
                    qty,
                    basis,
                    "care_package",
                    Some(unlock_at),
                    Some(LockKind::Reward),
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

    pub(crate) fn bot_casual(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        self.bot_care_package(&firm.id, now_ms);
        let fresh = self.bots.bots.get(&firm.id).cloned().unwrap_or_default();
        // List unlocked supplies slightly under FVM.
        let stamp = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let mut owned_stack_refs: Vec<&crate::inventory::ItemStack> =
            if let Some(ids) = self.indexed_owned_stack_ids(&firm.actor_id) {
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
                stack.qty > 0 && !stack.is_locked(self.world_time_ms) && !stack.is_collateral()
            })
            .map(|stack| (stack.sku.clone(), stack.qty))
            .collect();
        let mut listed = 0usize;
        for (sku, qty) in owned_stacks.into_iter().take(4) {
            if listed >= 2 {
                break;
            }
            let has_sell = self.market.orders.values().any(|order| {
                order.owner_id == firm.actor_id
                    && order.sku == sku
                    && order.side == crate::market::OrderSide::Sell
                    && order.status.is_open()
            });
            if has_sell {
                continue;
            }
            let fvm = self.sku_fvm_cents(&sku).max(1);
            let price = mul_div_sat(fvm, 9_300, 10_000).max(1);
            let request = crate::market::requests::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku,
                price_cents: Some(price),
                qty: i64::try_from(qty.min(2)).unwrap_or(1),
                ..Default::default()
            };
            if self.bot_place_resting(&fresh.id, &request, now_ms) {
                listed += 1;
            }
        }
        // Casual demand: buy cheap liked items from market or a promo; booms
        // make casuals chase hot targets with FOMO.
        if stamp % 3 == 0 {
            let mut sku = hot
                .iter()
                .find(|sku| self.boom_fomo_bps_for_sku(sku) > 0)
                .cloned();
            if sku.is_none() {
                sku = fresh.focus_skus.first().cloned();
            }
            if sku.is_none() {
                sku = hot.first().cloned();
            }
            if let Some(sku) = sku
                && let Ok(quote) = self.quote_core(&sku, Some(&firm.actor_id))
                && let Some(ask) = quote.best_ask_cents
            {
                let fomo = self.boom_fomo_bps_for_sku(&sku);
                let threshold = if fomo > 0 {
                    mul_div_sat(quote.fvm_cents.max(1), 10_000 + fomo / 2, 10_000)
                } else {
                    mul_div_sat(quote.fvm_cents.max(1), 9_200, 10_000)
                };
                if ask < threshold {
                    let qty = if fomo > 0 && self.catalog.sku(&sku).is_some_and(|m| m.stackable) {
                        2
                    } else {
                        1
                    };
                    let _ = self.bot_market_take(&fresh.id, "buy", &sku, qty, ask, now_ms);
                }
            }
        }
    }
}
