//! Archetype behaviors: collectors, whales, casual cohorts, unboxers /
//! alchemists, analysts (predictions) and rival capital-war responses.

use std::collections::BTreeMap;

use domain::Wallet;
use domain::enums::LockKind;
use domain::rng::StreamRng;

use super::{BotFirm, fnv1a_local};
use crate::credit::{CreditBorrowRequest, CreditCollateralRequest};
use crate::error::WorldError;
use crate::items::containers::ContainerOpenRequest;
use crate::items::stickers::{StickerCraftRequest, StickerLineRequest};
use crate::items::tradeup::TradeUpRequest;
use crate::predictions::{OutcomeSide, PredictionMarket, PredictionTradeRequest};
use crate::valuation::mul_div_sat;
use crate::venues::StackLine;
use crate::wanted::{WantedAdRequest, WantedCriteria};
use crate::world::World;

const DAY_MS: i64 = 86_400_000;

impl World {
    fn bot_wanted_open_count(&self, actor_id: &str) -> usize {
        self.wanted
            .ads
            .values()
            .filter(|ad| ad.poster_id == actor_id && ad.status == crate::wanted::WantedStatus::Open)
            .count()
    }

    fn bot_create_wanted(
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
        if firm.weekly_budget_remaining() < price_cents {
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
        match self.create_actor_wanted_ad(&firm.actor_id, &request, now_ms) {
            Ok(_) => {
                let _ = self.bot_charge_budget(firm_id, price_cents);
                self.bot_note_action(firm_id, now_ms);
                true
            }
            Err(_) => false,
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
        if let Ok(quote) = self.quote(&sku, Some(&firm.actor_id))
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

    fn bot_whale_trade(&mut self, firm: &BotFirm, sku: &str, regime: &str, now_ms: i64) {
        let Ok(quote) = self.quote(sku, Some(&firm.actor_id)) else {
            return;
        };
        let fvm = quote.fvm_cents.max(1);
        let owned = self.bot_available_units(&firm.actor_id, sku);
        let distribute = matches!(regime, "euphoria" | "bull" | "fear" | "crash")
            && owned > 0
            && (self.sim_regime_label() == "euphoria" || self.sim_regime_label() == "fear");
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
        if !matches!(regime, "bull" | "euphoria" | "recovery" | "calm") {
            return;
        }
        let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
        if cash < fvm.saturating_mul(2) {
            return;
        }
        let qty = if matches!(regime, "euphoria" | "bull") {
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

    fn bot_maybe_borrow(&mut self, firm: &BotFirm, now_ms: i64) {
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
        let mut instance_ids = Vec::new();
        let mut stacks = Vec::new();
        for instance in self.inventory.instances.values() {
            if instance.owner_id == firm.actor_id
                && !instance.is_escrowed()
                && !instance.is_locked(self.world_time_ms)
                && instance_ids.len() < 2
            {
                instance_ids.push(instance.id.clone());
            }
        }
        if instance_ids.is_empty() {
            for stack in self.inventory.stacks.values() {
                if stack.owner_id == firm.actor_id
                    && !stack.is_collateral()
                    && !stack.is_locked(self.world_time_ms)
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

    fn bot_care_package(&mut self, firm_id: &str, now_ms: i64) {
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
        let owned_stacks: Vec<(String, u64)> = self
            .inventory
            .stacks
            .values()
            .filter(|stack| {
                stack.owner_id == firm.actor_id
                    && stack.qty > 0
                    && !stack.is_locked(self.world_time_ms)
                    && !stack.is_collateral()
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
        // Casual demand: buy cheap liked items from market or a promo.
        if stamp % 3 == 0 {
            let mut sku = fresh.focus_skus.first().cloned();
            if sku.is_none() {
                sku = hot.first().cloned();
            }
            if let Some(sku) = sku
                && let Ok(quote) = self.quote(&sku, Some(&firm.actor_id))
                && let Some(ask) = quote.best_ask_cents
                && ask < mul_div_sat(quote.fvm_cents.max(1), 9_200, 10_000)
            {
                let _ = self.bot_market_take(&fresh.id, "buy", &sku, 1, ask, now_ms);
            }
        }
    }

    pub(crate) fn bot_unboxer(&mut self, firm: &BotFirm, _hot: &[String], now_ms: i64) {
        // Container/Key buying when EV is favorable.
        let mut containers: Vec<String> = self
            .catalog
            .containers_by_sku
            .values()
            .map(|container| container.sku.clone())
            .collect();
        containers.sort();
        containers.dedup();
        let stamp = usize::try_from(u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0))
            .unwrap_or(0);
        if !containers.is_empty() {
            let sku = containers[stamp % containers.len()].clone();
            let Some(container) = self.catalog.container_by_sku(&sku).cloned() else {
                return;
            };
            let owned = self
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == firm.actor_id && stack.sku == sku)
                .map(|stack| stack.qty)
                .sum::<u64>();
            let key_owned = container.key_sku.as_deref().map_or(1, |key| {
                self.inventory
                    .stacks
                    .values()
                    .filter(|stack| stack.owner_id == firm.actor_id && stack.sku == key)
                    .map(|stack| stack.qty)
                    .sum::<u64>()
            });
            if owned == 0 || (container.requires_key && key_owned == 0) {
                let Ok(quote) = crate::vault::pricing::sku_quote(self, &sku, None) else {
                    return;
                };
                if self.bot_buy_vault_sku(&firm.id, &sku, 2, now_ms)
                    && let Some(key) = &container.key_sku
                {
                    let _ = self.bot_buy_vault_sku(&firm.id, key, 2, now_ms);
                }
                let _ = quote;
            }
            let request = ContainerOpenRequest {
                sku: sku.clone(),
                qty: None,
                all_possible: Some(true),
            };
            if let Ok(preview) = self.preview_container_open(&firm.actor_id, &request)
                && preview.can_open
                && preview.max_opens > 0
            {
                let key_price = container
                    .key_sku
                    .as_deref()
                    .map_or(0, |key| self.sku_fvm_cents(key).max(0));
                let container_price = self.sku_fvm_cents(&sku).max(1);
                let cost = container_price.saturating_add(key_price);
                if preview.ev_per_open_cents >= mul_div_sat(cost, 10_000, 10_000) {
                    let qty = preview.max_opens.min(2);
                    let _ = self.open_containers(
                        &firm.actor_id,
                        &ContainerOpenRequest {
                            sku: sku.clone(),
                            qty: Some(qty),
                            all_possible: None,
                        },
                        now_ms,
                    );
                    let _ = crate::progression::armory::earn_armory_xp(
                        self,
                        &firm.actor_id,
                        "opening",
                        crate::progression::armory::XP_CONTAINER_OPEN * qty,
                        now_ms,
                    );
                    self.bot_note_action(&firm.id, now_ms);
                }
            }
        }
        self.bot_alchemist_tradeup(firm, now_ms);
        self.bot_sticker_craft(firm, now_ms);
        self.bot_list_outputs(firm, now_ms);
    }

    fn bot_alchemist_tradeup(&mut self, firm: &BotFirm, now_ms: i64) {
        let mut groups: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        let mut ids: Vec<(String, String)> = self
            .inventory
            .instances
            .values()
            .filter(|instance| {
                instance.owner_id == firm.actor_id
                    && !instance.is_escrowed()
                    && !instance.is_locked(self.world_time_ms)
                    && instance.stickers.is_empty()
            })
            .map(|instance| (instance.id.clone(), instance.sku.clone()))
            .collect();
        ids.sort();
        for (id, sku) in ids {
            let Some(meta) = self.catalog.sku(&sku) else {
                continue;
            };
            if matches!(meta.category.as_str(), "knives" | "gloves") {
                continue;
            }
            let edition = meta.edition.clone().unwrap_or_default();
            groups
                .entry((meta.rarity.clone(), edition))
                .or_default()
                .push(id);
        }
        let mut attempts = 0usize;
        for (_key, group_ids) in groups {
            if attempts >= 2 {
                break;
            }
            for size in [10usize, 5usize] {
                if group_ids.len() < size {
                    continue;
                }
                let input: Vec<String> = group_ids.iter().take(size).cloned().collect();
                let request = TradeUpRequest {
                    instance_ids: input,
                };
                if let Ok(preview) = self.preview_trade_up(&firm.actor_id, &request) {
                    if preview.ev_cents.saturating_mul(10_000)
                        >= preview.input_cost_basis_cents.saturating_mul(9_500)
                        && self
                            .execute_trade_up(&firm.actor_id, &request, now_ms)
                            .is_ok()
                    {
                        let _ = crate::progression::armory::earn_armory_xp(
                            self,
                            &firm.actor_id,
                            "trade_up",
                            crate::progression::armory::XP_TRADE_UP,
                            now_ms,
                        );
                        self.bot_note_action(&firm.id, now_ms);
                    }
                    attempts += 1;
                    break;
                }
            }
        }
    }

    fn bot_sticker_craft(&mut self, firm: &BotFirm, now_ms: i64) {
        let sticker_sku = self
            .inventory
            .stacks
            .values()
            .filter(|stack| {
                stack.owner_id == firm.actor_id
                    && stack.qty > 0
                    && !stack.is_locked(self.world_time_ms)
                    && !stack.is_collateral()
                    && self
                        .catalog
                        .sku(&stack.sku)
                        .is_some_and(|meta| meta.category == "stickers")
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .map(|stack| stack.sku.clone());
        let Some(sticker_sku) = sticker_sku else {
            return;
        };
        let target = self
            .inventory
            .instances
            .values()
            .filter(|instance| {
                instance.owner_id == firm.actor_id
                    && !instance.is_escrowed()
                    && !instance.is_locked(self.world_time_ms)
                    && instance.stickers.len() < 4
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .map(|instance| instance.id.clone());
        let Some(instance_id) = target else {
            return;
        };
        let request = StickerCraftRequest {
            stickers: vec![StickerLineRequest {
                sku: sticker_sku,
                qty: 1,
            }],
        };
        if let Ok(preview) = self.preview_sticker_craft(&firm.actor_id, &instance_id, &request)
            && preview.sticker_uplift_cents > 0
            && preview.new_value_cents
                >= preview.current_value_cents.saturating_add(mul_div_sat(
                    preview.sticker_cost_basis_cents,
                    5_000,
                    10_000,
                ))
            && self
                .apply_sticker_craft(&firm.actor_id, &instance_id, &request, now_ms)
                .is_ok()
        {
            self.bot_note_action(&firm.id, now_ms);
        }
    }

    fn bot_list_outputs(&mut self, firm: &BotFirm, now_ms: i64) {
        let mut listed = 0usize;
        let mut stacks: Vec<(String, u64)> = self
            .inventory
            .stacks
            .values()
            .filter(|stack| {
                stack.owner_id == firm.actor_id
                    && stack.qty > 0
                    && !stack.is_locked(self.world_time_ms)
                    && !stack.is_collateral()
                    && !self.market.orders.values().any(|order| {
                        order.owner_id == firm.actor_id
                            && order.sku == stack.sku
                            && order.side == crate::market::OrderSide::Sell
                            && order.status.is_open()
                    })
            })
            .map(|stack| (stack.sku.clone(), stack.qty))
            .collect();
        stacks.sort();
        for (sku, qty) in stacks.into_iter().take(2) {
            if listed >= 2 {
                break;
            }
            let fvm = self.sku_fvm_cents(&sku).max(1);
            let price = mul_div_sat(fvm, 10_300, 10_000).max(1);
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
    }

    fn prediction_probability_bps(
        &self,
        firm: &BotFirm,
        market: &PredictionMarket,
        tick: u64,
    ) -> i64 {
        let bias = firm.memory.bias_bps;
        let p = match market.resolve_kind.as_str() {
            "reference_price_above" | "market_mid_above" => {
                let (Some(sku), Some(threshold)) =
                    (&market.params.sku, market.params.threshold_cents)
                else {
                    return 5_000;
                };
                let current = if market.resolve_kind == "market_mid_above" {
                    self.market
                        .skus
                        .get(sku)
                        .and_then(|state| state.last_price_cents)
                        .unwrap_or_else(|| self.sku_fvm_cents(sku))
                } else {
                    self.market.skus.get(sku).map_or_else(
                        || self.sku_fvm_cents(sku),
                        |state| state.reference_price_cents,
                    )
                }
                .max(1);
                let expected_bps = self
                    .analyst_consensus_for_sku(sku, self.world_time_ms)
                    .map_or(0, |snapshot| snapshot.expected_change_bps / 3)
                    .clamp(-1_500, 1_500);
                let target = mul_div_sat(current, 10_000 + expected_bps, 10_000).max(1);
                let diff_bps =
                    mul_div_sat(target.saturating_sub(threshold), 10_000, threshold.max(1));
                (5_000 + diff_bps / 2).clamp(300, 9_700)
            }
            "regime_equals" => {
                let expected = market.params.regime.as_deref().unwrap_or("calm");
                self.bots
                    .regime
                    .probabilities_bps
                    .get(expected)
                    .copied()
                    .unwrap_or(1_667)
            }
            "category_intake_state" => {
                let Some(category) = &market.params.category else {
                    return 5_000;
                };
                let state = self
                    .vault
                    .category_states
                    .get(category)
                    .copied()
                    .unwrap_or_else(|| self.vault_category_state(category));
                if state.as_str() == "full" || market.observed_yes {
                    8_000
                } else if state.as_str() == "limited" {
                    5_000
                } else {
                    2_000
                }
            }
            "intake_reopen_before" => {
                if market.observed_yes {
                    8_500
                } else if market.saw_full {
                    6_000
                } else {
                    1_500
                }
            }
            "event_resolved" => {
                if market.observed_yes {
                    8_500
                } else {
                    2_000
                }
            }
            "profile_upper_half" => 5_500,
            "league_rank_top" => 4_500,
            _ => 5_000,
        };
        let noise = i64::try_from(
            domain::rng::splitmix64(
                self.seed
                    ^ fnv1a_local(firm.id.as_bytes())
                    ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            ) % 401,
        )
        .unwrap_or(0)
            - 200;
        (p + bias / 4 + noise).clamp(200, 9_800)
    }

    pub(crate) fn bot_analyst(&mut self, firm: &BotFirm, now_ms: i64) {
        self.bot_prediction_trade(firm, now_ms, false);
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_prediction_trade(&mut self, firm: &BotFirm, now_ms: i64, small: bool) {
        if !firm.is_active() {
            return;
        }
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let market_ids: Vec<String> = self.predictions.markets.keys().cloned().collect();
        let mut trades = 0usize;
        for market_id in market_ids {
            if trades >= 2 {
                break;
            }
            let Some(market) = self.predictions.markets.get(&market_id).cloned() else {
                continue;
            };
            if market.status != crate::predictions::PredictionMarketStatus::Open
                || now_ms >= market.close_at_ms
            {
                continue;
            }
            let model = self.prediction_probability_bps(firm, &market, tick);
            let yes_price_bps = market.price_yes_cents.saturating_mul(100);
            let edge_bps = model.saturating_sub(yes_price_bps);
            let position = market
                .positions
                .get(&firm.actor_id)
                .cloned()
                .unwrap_or_default();
            if position.yes_micro > 0 && edge_bps < -300 {
                let request = PredictionTradeRequest {
                    market_id: market_id.clone(),
                    side: "yes".to_string(),
                    action: "sell".to_string(),
                    sell_all: true,
                    ..Default::default()
                };
                if self
                    .execute_prediction_trade(&firm.actor_id, &request, now_ms)
                    .is_ok()
                {
                    self.bot_note_action(&firm.id, now_ms);
                    trades += 1;
                }
                continue;
            }
            if position.no_micro > 0 && edge_bps > 300 {
                let request = PredictionTradeRequest {
                    market_id: market_id.clone(),
                    side: "no".to_string(),
                    action: "sell".to_string(),
                    sell_all: true,
                    ..Default::default()
                };
                if self
                    .execute_prediction_trade(&firm.actor_id, &request, now_ms)
                    .is_ok()
                {
                    self.bot_note_action(&firm.id, now_ms);
                    trades += 1;
                }
                continue;
            }
            if edge_bps.abs() < 700 {
                continue;
            }
            let side = if edge_bps > 0 {
                OutcomeSide::Yes
            } else {
                OutcomeSide::No
            };
            let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
            let budget = firm.weekly_budget_remaining();
            let mut amount = mul_div_sat(balance.max(0), 1_200, 10_000)
                .min(mul_div_sat(budget, 2_000, 10_000))
                .min(if small { 5_000 } else { 25_000 })
                .max(0);
            if amount < 100 {
                continue;
            }
            for _ in 0..3 {
                let request = PredictionTradeRequest {
                    market_id: market_id.clone(),
                    side: side.as_str().to_string(),
                    action: "buy".to_string(),
                    amount_cents: Some(amount),
                    ..Default::default()
                };
                match self.preview_prediction_trade(&firm.actor_id, &request) {
                    Ok(preview) => {
                        if preview.total_debit_cents > budget || preview.total_debit_cents > balance
                        {
                            amount /= 2;
                            continue;
                        }
                        if let Ok(result) =
                            self.execute_prediction_trade(&firm.actor_id, &request, now_ms)
                        {
                            let debit = result.preview.total_debit_cents;
                            let _ = self.bot_charge_budget(&firm.id, debit);
                            self.bot_note_action(&firm.id, now_ms);
                            trades += 1;
                        }
                        break;
                    }
                    Err(WorldError::PredictionCapExceeded(_)) => {
                        amount /= 2;
                    }
                    Err(_) => break,
                }
            }
        }
    }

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
                                && !stack.is_locked(self.world_time_ms)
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
                            "{} raised its wanted bid on {sku} to {target} cents.",
                            firm.name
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
                            "{} backed off: budget exhausted at {target} cents.",
                            firm.name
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

    /// Bankruptcy checks and replacement entrants (called periodically).
    #[allow(clippy::too_many_lines)]
    pub fn on_sim_bots_maintenance(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if tick_index % 72 != 0 {
            return;
        }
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

    fn bot_bankrupt(&mut self, firm_id: &str, now_ms: i64) {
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
                    && !stack.is_locked(self.world_time_ms)
                    && !stack.is_collateral()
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
                    && !instance.is_locked(self.world_time_ms)
            })
            .map(|instance| instance.id.clone())
            .take(4)
            .collect();
        let mut lots_pending = 0u64;
        if !unique_ids.is_empty() {
            let fvm_sum: i64 = unique_ids
                .iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .map(|instance| crate::vault::pricing::instance_value_cents(self, instance).max(1))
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

fn hash_index(value: &str, modulo: usize) -> usize {
    if modulo == 0 {
        return 0;
    }
    usize::try_from(fnv1a_local(value.as_bytes()) % modulo as u64).unwrap_or(0)
}
