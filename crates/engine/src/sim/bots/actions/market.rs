#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_market_maker(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        if self.liquidity_executable_enabled() {
            // T35: market-maker accounts serve standing account-backed derived
            // mandates across the full shard; no cancel-all/order churn.
            let _ = (firm, hot, now_ms);
            return;
        }
        self.bot_cancel_all_orders(&firm.id, now_ms);
        let regime = self.sim_regime_label_ref();
        let spread_mult = regime_spread_multiplier_bps(regime);
        let risk_mult = regime_risk_multiplier_bps(regime);
        let attention = if self.rules.simulation.agent_models.enabled {
            usize::from(self.bot_behavior_profile(firm).attention_limit).clamp(1, 4)
        } else {
            4
        };
        let mut skus: Vec<String> = firm.focus_skus.iter().take(attention).cloned().collect();
        if skus.is_empty() {
            skus = hot.iter().take(attention).cloned().collect();
        }
        let volatility = self.bots.regime.metrics.volatility_bps;
        for sku in skus {
            if !self.is_sku_tradable(&sku) {
                continue;
            }
            let Ok(quote) = self.quote_core(&sku, Some(&firm.actor_id)) else {
                continue;
            };
            let fvm = quote.fvm_cents.max(1);
            let some_meta = self.catalog.sku(&sku).cloned();
            let Some(meta) = some_meta else {
                continue;
            };
            let stackable = meta.stackable;
            let spread_base: i64 = (150_i64)
                .saturating_add(i64::from(firm.capital_tier) * 60)
                .saturating_add((volatility / 8).clamp(0, 600));
            let min_spread = i64::try_from(self.rules.market_maker.min_spread_bps)
                .unwrap_or(60)
                .clamp(1, 3_500);
            let rivalry_tightening = self.npc_rivalry_spread_tightening_bps(&firm.id, &sku);
            let spread = mul_div_sat(spread_base, spread_mult, 10_000)
                .saturating_sub(rivalry_tightening)
                .clamp(min_spread, 3_500);
            let owned = if stackable {
                if let Some(by_sku) = self
                    .inventory
                    .owner_index
                    .as_ref()
                    .and_then(|index| index.stacks.get(&firm.actor_id))
                {
                    by_sku.get(&sku).map_or(0, |ids| {
                        ids.iter()
                            .filter_map(|id| self.inventory.stacks.get(id))
                            .map(|stack| stack.qty)
                            .sum::<u64>()
                    })
                } else {
                    self.inventory
                        .stacks
                        .values()
                        .filter(|stack| stack.owner_id == firm.actor_id && stack.sku == sku)
                        .map(|stack| stack.qty)
                        .sum::<u64>()
                }
            } else if let Some(by_sku) = self
                .inventory
                .owner_index
                .as_ref()
                .and_then(|index| index.instances.get(&firm.actor_id))
            {
                by_sku.get(&sku).map_or(0, |ids| {
                    ids.iter()
                        .filter(|id| self.inventory.instances.contains_key(*id))
                        .count() as u64
                })
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == firm.actor_id && instance.sku == sku)
                    .count() as u64
            };
            let target_units = if stackable { 6 } else { 2 };
            let model_quote = self.bot_model_quote(firm, &sku, owned, target_units, now_ms, 0);
            let (mut bid, mut ask) = if let Some(model) = model_quote {
                (model.bid_cents, model.ask_cents)
            } else {
                let owned_units = i64::try_from(owned).unwrap_or(0);
                let target = i64::try_from(target_units).unwrap_or(2);
                let skew = (-(owned_units - target) * 120).clamp(-450, 450);
                let bid =
                    mul_div_sat(fvm, (10_000 - spread + skew).clamp(1_000, 11_500), 10_000).max(1);
                let ask = mul_div_sat(fvm, (10_000 + spread + skew).clamp(1_000, 19_000), 10_000)
                    .max(bid + 1);
                (bid, ask)
            };
            if model_quote.is_some() {
                // Keep model-driven market-maker asks anchored around the
                // public derived mid so sells never print below reference.
                let reference_guard = self
                    .derived_market_state(&sku)
                    .map_or(fvm, |state| state.reference_cents.max(fvm));
                ask = ask.max(reference_guard.max(bid.saturating_add(1)));
            }
            bid = self.bot_promo_aware_max_buy_price(&sku, bid);
            if bid <= 0 {
                continue;
            }
            // Cap both sides consistently on promo-affected SKUs so spreads do
            // not explode while bots still refuse overpaying active/cooling promos.
            ask = self.bot_promo_aware_max_sell_price(&sku, ask).max(1);
            // Never cross the current public book.
            if let Some(best_ask) = quote.best_ask_cents {
                bid = bid.min(best_ask.saturating_sub(1).max(1));
            }
            if let Some(best_bid) = quote.best_bid_cents {
                ask = ask.max(best_bid.saturating_add(1));
            }
            if ask <= bid {
                ask = bid.saturating_add(1);
            }
            let base_qty = if stackable {
                (1 + i64::from(firm.capital_tier) / 2).clamp(1, 4)
            } else {
                1
            };
            let risk_cap_bps = model_quote.map_or(10_000, |model| model.risk_cap_bps);
            let qty = (base_qty * risk_mult / 10_000 * risk_cap_bps / 10_000).max(1);
            let qty_u64 = u64::try_from(qty).unwrap_or(1);
            let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
            let buy_notional = bid.saturating_mul(qty);
            if risk_mult >= 6_500 && cash >= buy_notional.saturating_mul(2).max(100) {
                let request = self
                    .bot_pegged_quote_request("buy", &sku, bid, qty)
                    .unwrap_or(OrderRequest {
                        kind: "limit".to_string(),
                        side: "buy".to_string(),
                        sku: sku.clone(),
                        price_cents: Some(bid),
                        qty,
                        ..OrderRequest::default()
                    });
                let _ = self.bot_place_resting(&firm.id, &request, now_ms);
            }
            let available = self.bot_available_units(&firm.actor_id, &sku);
            if available >= qty_u64 {
                let use_iceberg = stackable
                    && qty_u64 >= 2
                    && firm.capital_tier >= 3
                    && (u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0)
                        + fnv1a_local(sku.as_bytes()))
                    .is_multiple_of(5);
                let request = if use_iceberg {
                    OrderRequest {
                        kind: "iceberg".to_string(),
                        side: "sell".to_string(),
                        sku: sku.clone(),
                        price_cents: Some(ask),
                        qty,
                        tip_qty: Some((qty / 2).max(1)),
                        ..OrderRequest::default()
                    }
                } else {
                    self.bot_pegged_quote_request("sell", &sku, ask, qty)
                        .unwrap_or(OrderRequest {
                            kind: "limit".to_string(),
                            side: "sell".to_string(),
                            sku: sku.clone(),
                            price_cents: Some(ask),
                            qty,
                            ..OrderRequest::default()
                        })
                };
                let _ = self.bot_place_resting(&firm.id, &request, now_ms);
            }
        }
    }

    /// Builds a pegged/relative market-maker quote when the config-gated
    /// profile enables pegged orders; returns `None` (legacy limit quote) when
    /// disabled or when no reference price is available.
    fn bot_pegged_quote_request(
        &self,
        side: &str,
        sku: &str,
        desired_price_cents: i64,
        qty: i64,
    ) -> Option<OrderRequest> {
        let profile = &self.rules.simulation.order_profile;
        if !(profile.advanced_orders_enabled && profile.pegged_orders_enabled) {
            return None;
        }
        let reference = self
            .derived_market_state(sku)
            .ok()
            .map(|state| state.reference_cents)
            .filter(|reference| *reference > 0)?;
        let cap = i64::try_from(profile.max_pegged_offset_bps).unwrap_or(0);
        let raw_offset = crate::valuation::mul_div_sat(
            desired_price_cents.saturating_sub(reference),
            10_000,
            reference,
        );
        let offset_bps = raw_offset.clamp(-cap, cap);
        let order_side = if side == "buy" {
            crate::market::OrderSide::Buy
        } else {
            crate::market::OrderSide::Sell
        };
        self.bounded_pegged_price_cents(sku, order_side, reference, offset_bps, cap)?;
        Some(OrderRequest {
            kind: "pegged".to_string(),
            side: side.to_string(),
            sku: sku.to_string(),
            qty,
            peg_offset_bps: Some(offset_bps),
            ..OrderRequest::default()
        })
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_flipper(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        let regime = self.sim_regime_label_ref();
        let risk_mult = regime_risk_multiplier_bps(regime);
        let attention = if self.rules.simulation.agent_models.enabled {
            usize::from(self.bot_behavior_profile(firm).attention_limit).clamp(1, 3)
        } else {
            3
        };
        let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
        let mut candidates: Vec<String> = firm
            .focus_skus
            .iter()
            .filter(|sku| self.is_sku_tradable(sku))
            .take(attention)
            .cloned()
            .collect();
        for sku in hot.iter().take(attention) {
            if self.is_sku_tradable(sku) && !candidates.contains(sku) {
                candidates.push(sku.clone());
            }
        }
        let mut bought = 0usize;
        for sku in &candidates {
            if bought >= 2 {
                break;
            }
            let Ok(quote) = self.quote_core(sku, Some(&firm.actor_id)) else {
                continue;
            };
            let fvm = quote.fvm_cents.max(1);
            let Some(ask) = quote.best_ask_cents else {
                continue;
            };
            let fomo = self.boom_fomo_bps_for_sku(sku);
            let owned = self.bot_available_units(&firm.actor_id, sku);
            let target_units = if self.catalog.sku(sku).is_some_and(|m| m.stackable) {
                6
            } else {
                2
            };
            let model_quote =
                self.bot_model_quote(firm, sku, owned, target_units, now_ms, fomo / 4);
            let max_buy_price = if let Some(model) = model_quote {
                let bias = firm.memory.bias_bps.clamp(-150, 150);
                if self.liquidity_executable_enabled() {
                    model
                        .bid_cents
                        .max(mul_div_sat(fvm, 10_000_i64.saturating_add(bias) + 200, 10_000).max(1))
                } else {
                    model.bid_cents
                }
            } else {
                let discount_bps = mul_div_sat(600, risk_mult, 10_000).max(150);
                let base = if fomo > 0 {
                    mul_div_sat(fvm, 10_000 + fomo / 2, 10_000).max(1)
                } else {
                    mul_div_sat(fvm, (10_000 - discount_bps + fomo / 4).max(500), 10_000).max(1)
                };
                if self.liquidity_executable_enabled() {
                    let bias = firm.memory.bias_bps.clamp(-150, 150);
                    base.max(mul_div_sat(fvm, 10_300_i64.saturating_add(bias), 10_000).max(1))
                } else {
                    base
                }
            };
            if ask <= max_buy_price && cash >= ask.saturating_mul(2) {
                let base_qty = if self.catalog.sku(sku).is_some_and(|m| m.stackable) {
                    2
                } else {
                    1
                };
                let risk_cap = model_quote.map_or(10_000, |model| model.risk_cap_bps);
                let qty = (base_qty * risk_cap / 10_000).max(1);
                let limit = max_buy_price.min(ask.saturating_add(1));
                let qty = u64::try_from(qty.max(1)).unwrap_or(1);
                if self.bot_market_take(&firm.id, "buy", sku, qty, limit, now_ms) {
                    bought += 1;
                }
            }
        }
        // Buy active Vault promos when discounted enough.
        let promos = self.vault_active_promos();
        for promo in promos.iter().take(3) {
            if bought >= 2 {
                break;
            }
            let Some(meta) = self.catalog.sku(&promo.sku).cloned() else {
                continue;
            };
            if !meta.stackable {
                continue;
            }
            let Ok(quote) = crate::vault::pricing::sku_quote(self, &promo.sku, None) else {
                continue;
            };
            let fvm = self.sku_fvm_cents(&promo.sku).max(1);
            if quote.sale_cents < mul_div_sat(fvm, 9_200, 10_000) {
                let qty = promo.remaining().clamp(1, 3);
                if self.bot_buy_vault_sku(&firm.id, &promo.sku, qty, now_ms) {
                    bought += 1;
                }
            }
        }
        // Relist unlocked inventory with a target margin.
        let mut listed = 0usize;
        for sku in &candidates {
            if listed >= 2 {
                break;
            }
            let available = self.bot_available_units(&firm.actor_id, sku);
            if available == 0 {
                continue;
            }
            let has_sell = self.market.book_index.has_open_order_for(
                &self.market.orders,
                &firm.actor_id,
                sku,
                OrderSide::Sell,
            );
            if has_sell {
                continue;
            }
            let Ok(quote) = self.quote_core(sku, Some(&firm.actor_id)) else {
                continue;
            };
            let fvm = quote.fvm_cents.max(1);
            let target = if let Some(model) = self.bot_model_quote(
                firm,
                sku,
                available,
                if self.catalog.sku(sku).is_some_and(|m| m.stackable) {
                    6
                } else {
                    2
                },
                now_ms,
                0,
            ) {
                model.ask_cents
            } else {
                mul_div_sat(fvm, 11_500, 10_000).max(1)
            };
            let qty = if self.catalog.sku(sku).is_some_and(|m| m.stackable) {
                available.min(2)
            } else {
                1
            };
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(target),
                qty: i64::try_from(qty).unwrap_or(1),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                listed += 1;
            }
        }
    }

    pub(crate) fn bot_sniper(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        let regime = self.sim_regime_label_ref();
        let risk_mult = regime_risk_multiplier_bps(regime);
        let attention = if self.rules.simulation.agent_models.enabled {
            usize::from(self.bot_behavior_profile(firm).attention_limit)
        } else {
            usize::MAX
        };
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let mut candidates: Vec<String> = firm
            .focus_skus
            .iter()
            .filter(|sku| self.is_sku_tradable(sku))
            .take(attention.min(3))
            .cloned()
            .collect();
        for sku in hot.iter().take(attention.min(4)) {
            if self.is_sku_tradable(sku) && !candidates.contains(sku) {
                candidates.push(sku.clone());
            }
        }
        let mut bought = 0usize;
        for sku in &candidates {
            if bought >= 2 {
                break;
            }
            let Ok(quote) = self.quote_core(sku, Some(&firm.actor_id)) else {
                continue;
            };
            let fvm = quote.fvm_cents.max(1);
            let Some(ask) = quote.best_ask_cents else {
                continue;
            };
            if !self.catalog.sku(sku).is_some_and(|meta| meta.stackable) {
                // Unique variants are valued in the attribute-aware variant
                // pass below (float/pattern/sticker/edition/cashout limits).
                continue;
            }
            let edge_bps = mul_div_sat(900, risk_mult, 10_000).max(300);
            let fomo = self.boom_fomo_bps_for_sku(sku);
            let owned = self.bot_available_units(&firm.actor_id, sku);
            let model_quote = self.bot_model_quote(firm, sku, owned, 6, now_ms, fomo / 4);
            let legacy_threshold = if fomo > 0 {
                mul_div_sat(fvm, 10_000 + fomo / 2, 10_000).max(1)
            } else {
                mul_div_sat(fvm, (10_000 - edge_bps + fomo / 4).max(500), 10_000).max(1)
            };
            let threshold = model_quote.map_or(legacy_threshold, |model| {
                model.bid_cents.min(legacy_threshold)
            });
            if ask <= threshold {
                let base_qty = if fomo > 0 { 2 } else { 1 };
                let risk_cap = model_quote.map_or(10_000, |model| model.risk_cap_bps);
                let qty = u64::try_from((base_qty * risk_cap / 10_000).max(1)).unwrap_or(1);
                if self.bot_market_take(&firm.id, "buy", sku, qty, ask.saturating_add(1), now_ms) {
                    bought += 1;
                }
            }
        }
        let remaining = 2usize.saturating_sub(bought);
        bought =
            bought.saturating_add(self.bot_sniper_variant_buy(firm, hot, tick, now_ms, remaining));
        let _ = self.bot_sniper_relist(firm, now_ms);
        if bought == 0 {
            // Snag limited Vault promo stock.
            let promos = self.vault_active_promos();
            for promo in promos.iter().take(2) {
                let Some(meta) = self.catalog.sku(&promo.sku).cloned() else {
                    continue;
                };
                if !meta.stackable {
                    continue;
                }
                let Ok(quote) = crate::vault::pricing::sku_quote(self, &promo.sku, None) else {
                    continue;
                };
                let fvm = self.sku_fvm_cents(&promo.sku).max(1);
                if quote.sale_cents <= mul_div_sat(fvm, 9_000, 10_000) {
                    let qty = promo.remaining().clamp(1, 2);
                    if self.bot_buy_vault_sku(&firm.id, &promo.sku, qty, now_ms) {
                        break;
                    }
                }
            }
        }
    }
}
