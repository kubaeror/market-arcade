#![allow(clippy::wildcard_imports)]

use super::roles::BOT_SPECIALIST_CANDIDATE_LIMIT;
use super::*;

impl World {
    pub(crate) fn bot_unboxer_container_candidates(
        &self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
    ) -> Vec<String> {
        let attention = if self.rules.simulation.agent_models.enabled {
            usize::from(self.bot_behavior_profile(firm).attention_limit).clamp(1, 4)
        } else {
            4
        };
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let push = |sku: &str, out: &mut Vec<String>, seen: &mut BTreeSet<String>| {
            if out.len() >= attention
                || seen.contains(sku)
                || self.catalog.container_by_sku(sku).is_none()
            {
                return;
            }
            seen.insert(sku.to_string());
            out.push(sku.to_string());
        };
        for sku in firm.focus_skus.iter().take(attention) {
            push(sku, &mut out, &mut seen);
        }
        for sku in hot.iter().take(attention.min(3)) {
            push(sku, &mut out, &mut seen);
        }
        for sku in self.bot_owned_skus_bounded(&firm.actor_id, attention.min(3)) {
            push(&sku, &mut out, &mut seen);
        }
        let containers = self.catalog.container_sku_ids();
        if !containers.is_empty() && out.len() < attention {
            let mix = domain::rng::splitmix64(
                self.seed
                    ^ fnv1a_local(firm.id.as_bytes())
                    ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            );
            let start =
                usize::try_from(mix % u64::try_from(containers.len()).unwrap_or(1)).unwrap_or(0);
            for offset in 0..attention {
                if out.len() >= attention {
                    break;
                }
                let index = (start + offset * 17) % containers.len();
                if let Some(sku) = containers.get(index) {
                    push(sku, &mut out, &mut seen);
                }
            }
        }
        out
    }

    pub(crate) fn bot_container_cost_cents(&self, sku: &str) -> i64 {
        crate::vault::pricing::sku_normal_sale_cents(self, sku, None)
            .unwrap_or_else(|_| self.sku_fvm_cents(sku).max(1))
            .max(1)
    }

    #[allow(clippy::too_many_lines)]
    /// Unboxer specialist container cycle: bounded container/key selection,
    /// `PriceBook` supply tier and confidence aware EV thresholds, normal (non
    /// promo) replacement cost for EV margin, strict budget/wallet checks and
    /// one bounded open per tick per firm.
    pub(crate) fn bot_unboxer_containers_deep(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) -> ContainerDeepOutcome {
        let candidates = self.bot_unboxer_container_candidates(firm, hot, tick);
        let frenzy_any = hot.iter().any(|sku| self.boom_opening_frenzy_for(sku));
        for sku in candidates {
            let Some(container) = self.catalog.container_by_sku(&sku).cloned() else {
                continue;
            };
            let key_sku = container.key_sku.clone();
            let preview = ContainerOpenRequest {
                sku: sku.clone(),
                qty: None,
                all_possible: Some(true),
            };
            let Ok(preview) = self.preview_container_open_ev(&firm.actor_id, &preview) else {
                continue;
            };
            let need_container = preview.container_qty == 0;
            let need_key = container.requires_key && preview.key_qty == 0;
            let container_cost = if need_container {
                self.bot_container_cost_cents(&sku)
            } else {
                0
            };
            let key_cost = if need_key {
                key_sku
                    .as_deref()
                    .map_or(0, |key| self.bot_container_cost_cents(key))
            } else {
                0
            };
            // Required EV only charges pieces that must be bought from Vault;
            // owned/free inventory still needs positive EV via the max(1) floor.
            let replacement_cost = container_cost.saturating_add(key_cost).max(1);
            let finite = self.bot_finite_supply(&sku)
                || key_sku
                    .as_deref()
                    .is_some_and(|key| self.bot_finite_supply(key));
            let confidence_guard = self.bot_confidence_guard_bps(&sku).clamp(0, 400);
            let fundamental_guard = self.bot_fundamental_pressure_guard_bps(&sku);
            let risk_guard = if self.rules.simulation.agent_models.enabled {
                let profile = self.bot_behavior_profile(firm);
                ((profile.risk_aversion_bps - 5_000) / 50).clamp(-100, 100)
            } else {
                0
            };
            let frenzy = self.boom_opening_frenzy_for(&sku) || frenzy_any;
            let threshold_bps: i64 = if frenzy { 9_800_i64 } else { 10_400_i64 }
                .saturating_add(confidence_guard / 2)
                .saturating_add(fundamental_guard / 2)
                .saturating_add(risk_guard)
                .saturating_add(if finite { 1_500 } else { 0 });
            let required_ev = mul_div_sat(replacement_cost, threshold_bps, 10_000).max(1);
            if preview.ev_per_open_cents < required_ev {
                continue;
            }
            if !need_container && !need_key && !preview.can_open {
                continue;
            }
            let max_opens_now = preview.max_opens.max(u64::from(need_container || need_key));
            if max_opens_now == 0 {
                continue;
            }
            let mut buy_container_qty = 0u64;
            let mut buy_key_qty = 0u64;
            if need_container {
                buy_container_qty = if finite { 1 } else { 2 };
            }
            if need_key {
                buy_key_qty = buy_container_qty.max(u64::from(container.requires_key));
            }
            let quote_container = crate::vault::pricing::sku_quote(self, &sku, None)
                .map_or(i64::MAX, |q| q.sale_cents.max(1));
            let quote_key = key_sku.as_deref().map_or(0, |key| {
                crate::vault::pricing::sku_quote(self, key, None)
                    .map_or(i64::MAX, |q| q.sale_cents.max(1))
            });
            let purchase_total = i64::try_from(buy_container_qty)
                .unwrap_or(i64::MAX)
                .saturating_mul(quote_container)
                .saturating_add(
                    i64::try_from(buy_key_qty)
                        .unwrap_or(i64::MAX)
                        .saturating_mul(quote_key),
                );
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            if purchase_total > 0 {
                let vault_cash = self.venue_balance(&firm.actor_id, Wallet::Vault);
                if remaining < purchase_total || vault_cash < purchase_total {
                    continue;
                }
            } else if remaining <= 0 {
                // Zero-cost owned/free opens skip the purchase affordability
                // check above and are gated by this remaining > 0 check.
                continue;
            }
            if buy_container_qty > 0
                && !self.bot_buy_vault_sku(&firm.id, &sku, buy_container_qty, now_ms)
            {
                continue;
            }
            if buy_key_qty > 0
                && let Some(key) = key_sku.as_deref()
                && !self.bot_buy_vault_sku(&firm.id, key, buy_key_qty, now_ms)
            {
                continue;
            }
            let open_qty = if finite {
                1
            } else if frenzy {
                2
            } else {
                1
            }
            .min(preview.max_opens.max(1));
            let opened = self.open_containers(
                &firm.actor_id,
                &ContainerOpenRequest {
                    sku: sku.clone(),
                    qty: Some(open_qty),
                    all_possible: None,
                },
                now_ms,
            );
            if let Ok(result) = opened {
                let _ = crate::progression::armory::earn_armory_xp(
                    self,
                    &firm.actor_id,
                    "opening",
                    crate::progression::armory::XP_CONTAINER_OPEN * result.opened_qty,
                    now_ms,
                );
                return ContainerDeepOutcome {
                    opened_qty: result.opened_qty,
                    outcomes: u64::try_from(result.results.len()).unwrap_or(u64::MAX),
                };
            }
        }
        ContainerDeepOutcome::default()
    }

    /// Specialist market buying for stickers/charms/agents/collectibles
    /// (and other stackable specialist SKUs): bounded candidate sample,
    /// confidence/finite-supply discounts, promo-aware cap and budget/position
    /// limits.
    pub(crate) fn bot_unboxer_specialist_buy(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) -> usize {
        let categories = ["stickers", "charms", "agents", "collectibles"];
        let candidates = self.bot_candidate_skus(
            firm,
            hot,
            tick,
            &categories,
            true,
            BOT_SPECIALIST_CANDIDATE_LIMIT,
        );
        let mut bought = 0usize;
        let position_cap = if firm.capital_tier >= 3 { 6u64 } else { 4u64 };
        for sku in candidates {
            if bought >= 2 {
                break;
            }
            let Some(meta) = self.catalog.sku(&sku).cloned() else {
                continue;
            };
            if !meta.stackable
                || !matches!(
                    meta.category.as_str(),
                    "stickers" | "charms" | "agents" | "collectibles"
                )
            {
                continue;
            }
            if self.bot_owned_units_indexed(&firm.actor_id, &sku) >= position_cap {
                continue;
            }
            let Ok(quote) = self.quote_core(&sku, Some(&firm.actor_id)) else {
                continue;
            };
            let Some(ask) = quote.best_ask_cents else {
                continue;
            };
            // Fundamental valuation may tighten the specialist cap but must
            // never loosen it above the conservative FVM-derived bound.
            let fair = quote
                .fvm_cents
                .max(1)
                .min(self.bot_fundamental_fair_cents(&sku).max(1));
            let guard = self.bot_confidence_guard_bps(&sku);
            let tier_guard = self.bot_supply_tier_guard_bps(&sku);
            let fundamental_guard = self.bot_fundamental_pressure_guard_bps(&sku);
            let owned = self.bot_owned_units_indexed(&firm.actor_id, &sku);
            let model_quote = self.bot_model_quote(firm, &sku, owned, 6, now_ms, 0);
            // Model signals may only tighten the shared safety guards, never
            // loosen them past the conservative fee/tier/confidence bounds.
            let model_edge = model_quote.map_or(0, |model| (model.signal_bps / 40).clamp(0, 150));
            let risk_edge = if self.rules.simulation.agent_models.enabled {
                self.bot_behavior_profile(firm)
                    .risk_aversion_bps
                    .saturating_sub(5_000)
                    / 100
            } else {
                0
            };
            let edge_bps = (600
                + guard
                + tier_guard
                + fundamental_guard
                + model_edge
                + risk_edge.clamp(0, 150))
            .clamp(300, 2_700);
            let legacy_max = mul_div_sat(fair, (10_000 - edge_bps).max(1_000), 10_000).max(1);
            let max_buy = model_quote.map_or(legacy_max, |model| legacy_max.min(model.bid_cents));
            let max_buy = self.bot_promo_aware_max_buy_price(&sku, max_buy);
            if max_buy <= 0 || ask > max_buy {
                continue;
            }
            let listing_target = mul_div_sat(fair, 10_300, 10_000).max(1);
            let net_proceeds = listing_target
                .saturating_sub(self.seller_fee_cents(&firm.actor_id, listing_target));
            if ask >= net_proceeds {
                continue;
            }
            let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            if cash < ask || remaining < ask {
                continue;
            }
            let qty = if self.boom_fomo_bps_for_sku(&sku) > 0
                && cash >= ask.saturating_mul(2)
                && remaining >= ask.saturating_mul(2)
            {
                2
            } else {
                1
            };
            if self.bot_market_take(&firm.id, "buy", &sku, qty, ask, now_ms) {
                bought += 1;
            }
        }
        bought
    }

    /// Lists unlocked stack/instance outputs (duplicates included) on the
    /// Market at fee-aware targets, bounded per tick and respecting locks,
    /// escrow and collateral markers.
    pub(crate) fn bot_unboxer_list_outputs_deep(&mut self, firm: &BotFirm, now_ms: i64) -> usize {
        let open_sells = self.bot_open_order_skus(&firm.actor_id, OrderSide::Sell);
        let mut listed = 0usize;
        let stacks = self.bot_owned_unlocked_stacks_bounded(&firm.actor_id, 8);
        for stack in stacks {
            if listed >= 2 || open_sells.contains(&stack.sku) || !self.is_sku_tradable(&stack.sku) {
                continue;
            }
            let fvm = self.sku_fvm_cents(&stack.sku).max(1);
            let qty = stack.qty.clamp(1, 2);
            let prorated_basis =
                Self::bot_prorated_basis_cents(stack.cost_basis_total_cents, qty, stack.qty);
            let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, prorated_basis);
            let fundamental_bias = self.fundamental_pressure_bps(&stack.sku).clamp(-200, 200);
            let desired = self
                .bot_model_quote(firm, &stack.sku, stack.qty, 6, now_ms, 0)
                .map_or_else(
                    || mul_div_sat(fvm, 10_300 + fundamental_bias, 10_000),
                    |model| model.ask_cents,
                )
                .max(fee_floor);
            let target = self.bot_fee_aware_target(&firm.actor_id, desired, prorated_basis);
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: stack.sku.clone(),
                price_cents: Some(target),
                qty: i64::try_from(qty).unwrap_or(1),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                listed += 1;
            }
        }
        if listed < 2 {
            let instances = self.bot_owned_unlocked_instances_bounded(&firm.actor_id, 6);
            for instance in instances {
                if listed >= 2
                    || open_sells.contains(&instance.sku)
                    || !self.is_sku_tradable(&instance.sku)
                    || (self.sku_is_provenance_eligible(&instance.sku)
                        && instance.provenance.certificate.is_none())
                {
                    continue;
                }
                let fair = crate::vault::pricing::instance_value_cents(self, &instance).max(1);
                let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, instance.cost_basis_cents);
                let fundamental_bias = self
                    .fundamental_pressure_bps(&instance.sku)
                    .clamp(-200, 200);
                let desired = self
                    .bot_model_quote(firm, &instance.sku, 1, 2, now_ms, 0)
                    .map_or_else(
                        || mul_div_sat(fair, 10_300 + fundamental_bias, 10_000),
                        |model| model.ask_cents,
                    )
                    .max(fee_floor);
                let target =
                    self.bot_fee_aware_target(&firm.actor_id, desired, instance.cost_basis_cents);
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "sell".to_string(),
                    sku: instance.sku.clone(),
                    price_cents: Some(target),
                    qty: 1,
                    instance_ids: Some(vec![instance.id.clone()]),
                    ..OrderRequest::default()
                };
                if self.bot_place_resting(&firm.id, &request, now_ms) {
                    listed += 1;
                }
            }
        }
        listed
    }
}
