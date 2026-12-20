//! Real event channel execution: Vault stock/intake, meta, shocks, fees, locks, leaks, promos and triggers.

use super::now_anchor;

use domain::rng::StreamRng;

use super::super::content::{param_i64, param_range_i64, param_string_list};
use super::super::state::EventEffects;
use crate::mib::MibSignal;
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::world::World;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn apply_event_instance(&mut self, event_id: &str) {
        let Some(event) = self
            .world_events
            .events
            .iter()
            .find(|e| e.id == event_id)
            .cloned()
        else {
            return;
        };
        if event.tier == "world" {
            self.apply_world_event(&event);
            return;
        }
        let serial = self
            .world_events
            .next_event_serial
            .saturating_add(17)
            .wrapping_add(event.start_at_ms.cast_unsigned());
        let mut rng = StreamRng::derive(self.seed, "world_event_effects", serial);
        let mut effects = EventEffects::default();
        let mut targets: Vec<String> = Vec::new();
        let mut categories: Vec<String> = Vec::new();
        let mut summary = event.description.clone();
        let params = event.params.clone();
        match event.kind.as_str() {
            "streamer_hype" => {
                let spike = param_i64(&params, "attention_spike_bps").unwrap_or(3_000);
                targets = self.pick_skus(&mut rng, &[], 1, None);
                effects.attention_bps = spike;
                effects.demand_bps = spike / 2;
                effects.reference_shock_bps = (spike / 30).clamp(30, 300);
                effects.flags.push("streamer_hype".to_string());
                summary = "Streamer attention and FOMO demand spike on one SKU, then cool off."
                    .to_string();
            }
            "vault_clearance_sale" => {
                let range =
                    param_range_i64(&params, "discount_range_bps").unwrap_or((1_500, 4_500));
                let duration = event
                    .end_at_ms
                    .saturating_sub(event.start_at_ms)
                    .max(3_600_000);
                let mut candidates: Vec<String> = self
                    .vault_clearance_candidates()
                    .into_iter()
                    .map(|c| c.sku)
                    .collect();
                if candidates.is_empty() {
                    let cats = vec!["cases_capsules".to_string(), "rifles".to_string()];
                    candidates = self.pick_skus(&mut rng, &cats, 5, None);
                }
                for sku in candidates.into_iter().take(3) {
                    if self.vault_stock_units(&sku) == 0 {
                        continue;
                    }
                    let discount = rng
                        .range_i64(range.0, range.1.saturating_add(1))
                        .clamp(100, 9_000);
                    let qty = self.vault_stock_units(&sku).clamp(1, 200);
                    if let Ok(promo) = self.create_vault_promo(
                        &sku,
                        "clearance",
                        u64::try_from(discount).unwrap_or(1_500),
                        qty,
                        event.start_at_ms,
                        event.start_at_ms.saturating_add(duration),
                    ) {
                        effects.promo_ids.push(promo.id.clone());
                        targets.push(sku);
                    }
                }
                effects.attention_bps = 4_000;
                effects.demand_bps = 2_500;
                effects.flags.push("vault_clearance_sale".to_string());
                summary = format!(
                    "VAULT730 cleared overstock across {} SKUs with deep discounts.",
                    targets.len()
                );
            }
            "case_discontinued" => {
                let cats = vec!["cases_capsules".to_string()];
                let mut picked = self.pick_skus(&mut rng, &cats, 3, None);
                picked.retain(|sku| self.catalog.sku(sku).is_some_and(|m| m.stackable));
                picked.truncate(1);
                targets = picked;
                for sku in &targets {
                    self.world_events
                        .discontinued_containers
                        .insert(sku.clone());
                }
                effects.reference_shock_bps = 300;
                effects.demand_bps = 800;
                effects.attention_bps = 1_500;
                effects.flags.push("case_discontinued".to_string());
                summary =
                    "A case or capsule left the active drop pool permanently; new supply stops."
                        .to_string();
            }
            "weapon_balance_patch" => {
                let shift = param_i64(&params, "category_demand_shift_bps").unwrap_or(1_500);
                let all = self.pick_categories();
                let buff = all
                    .get(
                        usize::try_from(rng.below(all.len().max(1) as u64)).unwrap_or(0)
                            % all.len().max(1),
                    )
                    .cloned()
                    .unwrap_or_else(|| "rifles".to_string());
                let nerf = all
                    .iter()
                    .rev()
                    .find(|c| **c != buff)
                    .cloned()
                    .unwrap_or_else(|| "pistols".to_string());
                categories = vec![buff.clone(), nerf.clone()];
                targets = self.pick_skus(&mut rng, &categories, 4, None);
                effects.demand_bps = shift;
                effects.attention_bps = 1_200;
                effects.reference_shock_bps = 150;
                effects.flags.push("weapon_balance_patch".to_string());
                effects.extra_ints.insert("buff_category".to_string(), 0);
                summary = format!("Balance patch shifts demand from {nerf} toward {buff}.");
            }
            "capsule_flood" => {
                let multiplier =
                    param_i64(&params, "drop_rate_multiplier_micro").unwrap_or(3_000_000);
                let cats = vec!["cases_capsules".to_string()];
                let mut picked = self.pick_skus(&mut rng, &cats, 4, None);
                picked.retain(|sku| self.catalog.sku(sku).is_some_and(|m| m.stackable));
                picked.truncate(3);
                let base_qty = (multiplier / 1_000_000).clamp(1, 6).saturating_mul(30);
                let now = event.start_at_ms;
                for sku in picked {
                    let Some(meta) = self.catalog.sku(&sku).cloned() else {
                        continue;
                    };
                    let qty = u64::try_from(base_qty).unwrap_or(30).clamp(1, 120);
                    let basis = meta
                        .seed_price_cents
                        .max(1)
                        .saturating_mul(i64::try_from(qty).unwrap_or(1));
                    if self
                        .mint_stack(
                            HOUSE_RETAIL_ACTOR,
                            &sku,
                            qty,
                            basis,
                            "event_capsule_flood",
                            None,
                            None,
                        )
                        .is_ok()
                    {
                        self.vault_adjust_stock(&sku, i64::try_from(qty).unwrap_or(0));
                        let _ = self.refresh_vault_intake_sku(&sku, now);
                        if let Some(meta_inner) = self.catalog.sku(&sku).cloned() {
                            let _ = self.refresh_vault_category_state(&meta_inner.category);
                        }
                        effects.supply_injected_qty =
                            effects.supply_injected_qty.saturating_add(qty);
                        self.emit_mib(MibSignal::SupplyChange {
                            sku: sku.clone(),
                            delta_qty: i64::try_from(qty).unwrap_or(0),
                            source: "capsule_flood".to_string(),
                            related_id: Some(event_id.to_string()),
                        });
                        targets.push(sku);
                    }
                }
                effects.demand_bps = 2_500;
                effects.attention_bps = 2_200;
                effects.flags.push("capsule_flood".to_string());
                summary = format!(
                    "A cheap capsule flooded the drop pool: {} units entered VAULT730 stock.",
                    effects.supply_injected_qty
                );
            }
            "rumor_confirmed" | "rumor_denied" => {
                let confirmed = event.kind == "rumor_confirmed";
                let open_rumor = self
                    .world_events
                    .rumors
                    .iter()
                    .filter(|r| r.status == "open")
                    .max_by(|a, b| {
                        a.created_at_ms
                            .cmp(&b.created_at_ms)
                            .then_with(|| a.id.cmp(&b.id))
                    })
                    .cloned();
                if let Some(mut rumor) = open_rumor {
                    rumor.status = if confirmed { "confirmed" } else { "denied" }.to_string();
                    rumor.resolved_at_ms = Some(event.start_at_ms);
                    if let Some(sku) = rumor.target_sku.clone() {
                        targets.push(sku);
                    }
                    if let Some(cat) = rumor.target_category.clone() {
                        categories.push(cat);
                    }
                    let shock = (rumor.credibility_bps / 20).clamp(50, 500);
                    effects.reference_shock_bps = if confirmed { shock } else { -shock };
                    effects.demand_bps = if confirmed { shock } else { -shock };
                    effects.attention_bps = 2_000;
                    if let Some(stored) = self
                        .world_events
                        .rumors
                        .iter_mut()
                        .find(|r| r.id == rumor.id)
                    {
                        *stored = rumor.clone();
                    }
                    self.publish_rumor_verdict_article(&rumor, &event, now_anchor(&event));
                } else {
                    targets = self.pick_skus(&mut rng, &[], 1, None);
                    effects.reference_shock_bps = if confirmed { 120 } else { -120 };
                    effects.demand_bps = if confirmed { 200 } else { -200 };
                    effects.attention_bps = 1_200;
                }
                effects.flags.push(event.kind.clone());
                summary = if confirmed {
                    "A market rumor was confirmed; prices repriced toward the outcome.".to_string()
                } else {
                    "A market rumor was denied; speculative positions unwound.".to_string()
                };
            }
            "whale_liquidation" => {
                let dump_share = param_i64(&params, "dump_share_bps").unwrap_or(4_000);
                targets = self.pick_skus(&mut rng, &[], 3, None);
                let firm_ids: Vec<String> = self
                    .leagues
                    .content
                    .firms
                    .iter()
                    .filter(|firm| firm.archetype == "whale")
                    .map(|firm| firm.id.clone())
                    .collect();
                let firm_id = firm_ids
                    .get(
                        usize::try_from(rng.below(firm_ids.len().max(1) as u64)).unwrap_or(0)
                            % firm_ids.len().max(1),
                    )
                    .cloned()
                    .unwrap_or_else(|| "maelstrom_capital".to_string());
                effects.reference_shock_bps = -350;
                effects.demand_bps = -1_000;
                effects.attention_bps = 2_500;
                effects.flags.push("whale_liquidation".to_string());
                effects
                    .extra_ints
                    .insert("dump_share_bps".to_string(), dump_share);
                let trigger = self.new_bot_trigger(
                    "whale_liquidation",
                    Some(event.id.clone()),
                    event.start_at_ms,
                    serde_json::json!({ "firm_id": firm_id, "targets": targets, "dump_share_bps": dump_share }),
                );
                self.world_events.pending_bot_triggers.push(trigger);
                summary = format!("{firm_id} began unloading a large portfolio into thin books.");
            }
            "trade_up_craze" => {
                let input_demand = param_i64(&params, "input_demand_bps").unwrap_or(2_000);
                categories = vec![
                    "pistols".to_string(),
                    "smgs".to_string(),
                    "stickers".to_string(),
                ];
                targets = self.pick_skus(&mut rng, &categories, 4, None);
                effects.demand_bps = input_demand;
                effects.attention_bps = 1_500;
                effects.reference_shock_bps = 120;
                effects.flags.push("trade_up_craze".to_string());
                summary =
                    "An attractive trade-up path boosted demand for cheap inputs.".to_string();
            }
            "market_panic" => {
                targets = self.pick_skus(&mut rng, &[], 5, Some("high"));
                effects.reference_shock_bps = -600;
                effects.demand_bps = -2_000;
                effects.attention_bps = 3_500;
                effects
                    .extra_ints
                    .insert("sentiment_shift_bps".to_string(), -800);
                effects.liquidity_condition = Some("stress".to_string());
                effects.flags.push("market_panic".to_string());
                summary = "A macro shock sent sentiment toward Fear; spreads widened.".to_string();
            }
            "relief_rally" => {
                targets = self.pick_skus(&mut rng, &[], 5, Some("high"));
                effects.reference_shock_bps = 450;
                effects.demand_bps = 1_800;
                effects.attention_bps = 3_000;
                effects
                    .extra_ints
                    .insert("sentiment_shift_bps".to_string(), 650);
                effects.flags.push("relief_rally".to_string());
                summary =
                    "Good news reversed the mood: books deepened and prices recovered.".to_string();
            }
            "bankruptcy_wave" => {
                let range = param_range_i64(&params, "firms_affected_range").unwrap_or((2, 5));
                let n = rng
                    .range_i64(range.0.max(1), range.1.max(range.0).saturating_add(1))
                    .clamp(1, 10);
                let mut pool: Vec<String> = self
                    .leagues
                    .content
                    .firms
                    .iter()
                    .filter(|firm| {
                        matches!(
                            firm.archetype.as_str(),
                            "flipper" | "whale" | "sniper" | "collector_fund" | "unboxer_alchemist"
                        )
                    })
                    .map(|firm| firm.id.clone())
                    .collect();
                rng.shuffle(&mut pool);
                pool.truncate(usize::try_from(n).unwrap_or(2));
                effects.reference_shock_bps = -300;
                effects.demand_bps = -1_500;
                effects.attention_bps = 3_000;
                effects.flags.push("bankruptcy_wave".to_string());
                effects.extra_ints.insert("firms_affected".to_string(), n);
                let trigger = self.new_bot_trigger(
                    "bankruptcy_wave",
                    Some(event.id.clone()),
                    event.start_at_ms,
                    serde_json::json!({ "firms_affected": n, "firm_ids": pool }),
                );
                self.world_events.pending_bot_triggers.push(trigger);
                summary = format!("A bankruptcy wave hit {n} firms; forced sales hit the tape.");
            }
            "wholesale_shock" => {
                let shift = param_i64(&params, "wholesale_cost_shift_bps").unwrap_or(1_000);
                categories = vec!["cases_capsules".to_string(), "keys".to_string()];
                targets = self.pick_skus(&mut rng, &categories, 3, None);
                effects.reference_shock_bps = (shift / 4).clamp(50, 400);
                effects.demand_bps = -600;
                effects.attention_bps = 1_600;
                effects.flags.push("wholesale_shock".to_string());
                effects
                    .extra_ints
                    .insert("wholesale_cost_shift_bps".to_string(), shift);
                summary = "Wholesale cost and availability shifted for VAULT730 stock.".to_string();
            }
            "quiet_desk_expose" => {
                let multiplier = param_i64(&params, "leak_chance_multiplier_bps").unwrap_or(2_000);
                effects.leak_chance_multiplier_bps = 10_000 + multiplier.max(0);
                effects.attention_bps = 2_500;
                effects.flags.push("quiet_desk_expose".to_string());
                summary =
                    "A Quiet Desk exposé raised leak odds and Exposure penalties.".to_string();
            }
            "armory_reveal" => {
                let pass_demand = param_i64(&params, "pass_demand_bps").unwrap_or(2_500);
                effects.attention_bps = pass_demand;
                effects.demand_bps = pass_demand / 2;
                effects.flags.push("armory_reveal".to_string());
                let rotation = self.current_armory_rotation_index(event.start_at_ms);
                let offered: Vec<String> =
                    crate::progression::armory::armory_offers(self, rotation)
                        .into_iter()
                        .filter_map(|offer| {
                            self.catalog.sku(&offer.sku).map(|m| m.category.clone())
                        })
                        .collect();
                let mut unique = offered;
                unique.sort();
                unique.dedup();
                unique.truncate(3);
                categories = unique;
                summary =
                    "The next Armory rotation was teased; pass demand and theme attention rose."
                        .to_string();
            }
            "vault_awards" => {
                let boost = param_i64(&params, "attention_boost_bps").unwrap_or(1_500);
                effects.attention_bps = boost;
                effects.demand_bps = boost / 2;
                effects.flags.push("vault_awards".to_string());
                let best = self
                    .profiles
                    .iter()
                    .filter(|profile| !profile.retired)
                    .map(|profile| {
                        let realized = self
                            .player_progression(&profile.id)
                            .map_or(0, |state| state.stats.realized_profit_cents);
                        (realized, profile.id.clone())
                    })
                    .filter(|(realized, _)| *realized > 0)
                    .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
                    .map(|(_, id)| id);
                if let Some(profile_id) = best {
                    let _ = self.award_title(&profile_id, "title_vault_award", event.start_at_ms);
                }
                categories = self.pick_categories();
                summary =
                    "The annual Vault Awards gala celebrated the best flips, firms and crafts."
                        .to_string();
            }
            "vault_anniversary" => {
                let depth = param_i64(&params, "promo_depth_bps").unwrap_or(1_000);
                effects.attention_bps = 2_200;
                effects.demand_bps = 1_500;
                effects.flags.push("vault_anniversary".to_string());
                let cats = vec!["cases_capsules".to_string()];
                let sku = self.pick_skus(&mut rng, &cats, 1, None).into_iter().next();
                if let Some(sku) = sku {
                    let duration = event
                        .end_at_ms
                        .saturating_sub(event.start_at_ms)
                        .max(3_600_000);
                    if let Ok(promo) = self.create_vault_promo(
                        &sku,
                        "scheduled",
                        u64::try_from(depth.clamp(500, 5_000)).unwrap_or(1_000),
                        50,
                        event.start_at_ms,
                        event.start_at_ms.saturating_add(duration),
                    ) {
                        effects.promo_ids.push(promo.id);
                        targets.push(sku);
                    }
                }
                categories.push("cases_capsules".to_string());
                summary =
                    "Vault Anniversary promotions and celebratory capsules lifted the storefront."
                        .to_string();
            }
            "seasonal_demand_surge" => {
                let boost = param_i64(&params, "external_demand_multiplier_bps").unwrap_or(2_500);
                categories = param_string_list(&params, "categories");
                if categories.is_empty() {
                    categories = vec![
                        "knives".to_string(),
                        "rifles".to_string(),
                        "cases_capsules".to_string(),
                    ];
                }
                targets = self.pick_skus(&mut rng, &categories, 4, None);
                effects.external_demand_multiplier_bps = 10_000 + boost.max(0);
                effects.demand_bps = boost.clamp(500, 3_500);
                effects.attention_bps = 1_800;
                effects.reference_shock_bps = 120;
                effects.flags.push("seasonal_demand_surge".to_string());
                summary = format!(
                    "Seasonal external demand lifted {} with a {} bps uplift.",
                    categories.join(", "),
                    boost
                );
            }
            "sale_influx" => {
                let boost = param_i64(&params, "casual_supply_multiplier_bps").unwrap_or(2_000);
                effects.reference_shock_bps = -120;
                effects.demand_bps = -500;
                effects.attention_bps = 1_200;
                effects
                    .extra_ints
                    .insert("supply_multiplier_bps".to_string(), 10_000 + boost.max(0));
                effects.flags.push("sale_influx".to_string());
                categories = vec!["stickers".to_string(), "cases_capsules".to_string()];
                targets = self.pick_skus(&mut rng, &categories, 3, None);
                summary =
                    "A seasonal influx of sellers deepened supply; commons softened.".to_string();
            }
            "trade_hold_reform_fast" | "trade_hold_reform_protection" => {
                let multiplier = param_i64(&params, "trade_lock_multiplier_bps").unwrap_or(10_000);
                effects.trade_lock_multiplier_bps = multiplier.clamp(1_000, 100_000);
                effects.flags.push(event.kind.clone());
                effects.attention_bps = 1_000;
                summary = if event.kind.ends_with("fast") {
                    "Fast Markets: purchase locks shortened to 15 minutes, reward locks to 3 hours."
                        .to_string()
                } else {
                    "Trade Protection Week: purchase locks lengthened to 2 hours, reward locks to 24 hours."
                        .to_string()
                };
            }
            "fee_holiday" => {
                let market_cut = param_i64(&params, "market_fee_cut_bps").unwrap_or(200);
                let exchange_cut = param_i64(&params, "exchange_fee_cut_bps").unwrap_or(100);
                effects.market_fee_cut_bps = market_cut.max(0);
                effects.exchange_fee_cut_bps = exchange_cut.max(0);
                effects.attention_bps = 1_500;
                effects.flags.push("fee_holiday".to_string());
                categories = self.pick_categories();
                summary = format!(
                    "Fee Holiday: market seller fees cut by {market_cut} bps and Exchange commission by {exchange_cut} bps."
                );
            }
            "liquidity_squeeze" => {
                let quotes = param_i64(&params, "bot_quote_multiplier_bps").unwrap_or(6_000);
                let quota = param_i64(&params, "intake_quota_multiplier_bps").unwrap_or(5_000);
                effects.reference_shock_bps = -200;
                effects.demand_bps = -1_200;
                effects.attention_bps = 2_000;
                effects
                    .extra_ints
                    .insert("bot_quote_multiplier_bps".to_string(), quotes);
                effects
                    .extra_ints
                    .insert("intake_quota_multiplier_bps".to_string(), quota);
                effects
                    .extra_ints
                    .insert("sentiment_shift_bps".to_string(), -350);
                effects.liquidity_condition = Some("squeeze".to_string());
                effects.flags.push("liquidity_squeeze".to_string());
                categories = vec!["keys".to_string(), "cases_capsules".to_string()];
                targets = self.pick_skus(&mut rng, &categories, 3, None);
                summary = "A liquidity squeeze tightened credit, lowered intake quotas and widened spreads."
                    .to_string();
            }
            _ => {
                effects.attention_bps = 1_000;
                effects.flags.push(event.kind.clone());
            }
        }
        // Apply channels.
        for sku in &targets {
            if effects.reference_shock_bps != 0 {
                let _ = self.apply_reference_shock(sku, effects.reference_shock_bps);
            }
        }
        self.bump_meta_for_targets(&targets, &categories, effects.demand_bps / 4);
        let first_target = targets.first().cloned();
        if effects.attention_bps != 0 {
            self.emit_mib(MibSignal::AttentionSignal {
                sku: first_target.clone(),
                score_bps: effects.attention_bps.clamp(0, 10_000),
                reason: format!("world_event_{}", event.kind),
                related_id: Some(event.id.clone()),
            });
        }
        if effects.demand_bps != 0 {
            self.emit_mib(MibSignal::DemandSignal {
                sku: first_target,
                qty: 0,
                gross_cents: 0,
                side: None,
                source: format!("world_event_{}", event.kind),
                strength_bps: effects.demand_bps,
            });
        }
        // Update stored event + article.
        if let Some(stored) = self
            .world_events
            .events
            .iter_mut()
            .find(|e| e.id == event_id)
        {
            stored.effects = effects.clone();
            stored.targets.clone_from(&targets);
            stored.categories.clone_from(&categories);
            stored.summary.clone_from(&summary);
            stored.headline.clone_from(&event.name);
        }
        let updated = self
            .world_events
            .events
            .iter()
            .find(|e| e.id == event_id)
            .cloned();
        if let Some(updated_event) = updated {
            let _ = self.publish_event_article(&updated_event, event.start_at_ms);
        }
    }
}
