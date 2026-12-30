//! Event-kind effect dispatch for flash/macro event instances.

use domain::rng::StreamRng;

use super::super::super::content::{param_i64, param_string_list};
use super::super::super::state::{EventEffects, WorldEvent};
use super::super::now_anchor;
use crate::world::World;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn event_kind_effects(
        &mut self,
        event: &WorldEvent,
        event_id: &str,
        rng: &mut StreamRng,
    ) -> (EventEffects, Vec<String>, Vec<String>, String) {
        let mut effects = EventEffects::default();
        let mut targets: Vec<String> = Vec::new();
        let mut categories: Vec<String> = Vec::new();
        let mut summary = event.description.clone();
        let params = event.params.clone();
        match event.kind.as_str() {
            "vault_clearance_sale" => {
                super::effects_market::vault_clearance_sale(
                    self,
                    event,
                    rng,
                    &mut effects,
                    &mut targets,
                    &mut summary,
                );
            }
            "capsule_flood" => {
                super::effects_market::capsule_flood(
                    self,
                    event,
                    event_id,
                    rng,
                    &mut effects,
                    &mut targets,
                    &mut summary,
                );
            }
            "bankruptcy_wave" => {
                super::effects_market::bankruptcy_wave(
                    self,
                    event,
                    rng,
                    &mut effects,
                    &mut summary,
                );
            }
            "streamer_hype" => {
                let spike = param_i64(&params, "attention_spike_bps").unwrap_or(3_000);
                targets = self.pick_skus(rng, &[], 1, None);
                effects.attention_bps = spike;
                effects.demand_bps = spike / 2;
                effects.reference_shock_bps = (spike / 30).clamp(30, 300);
                effects.flags.push("streamer_hype".to_string());
                summary = "Streamer attention and FOMO demand spike on one SKU, then cool off."
                    .to_string();
            }

            "case_discontinued" => {
                let cats = vec!["cases_capsules".to_string()];
                let mut candidates = self.collect_skus(&cats, None);
                candidates.retain(|sku| {
                    self.catalog.sku(sku).is_some_and(|m| m.stackable)
                        && !self.vault_discontinued_supply(sku)
                        && !self.vault_finite_or_scarce_supply(sku)
                        && self.vault_stock_units(sku) > 0
                });
                if !candidates.is_empty() {
                    let index = usize::try_from(rng.below(candidates.len() as u64)).unwrap_or(0);
                    let sku = candidates[index.min(candidates.len() - 1)].clone();
                    let stock = self.vault_stock_units(&sku);
                    self.world_events
                        .discontinued_containers
                        .insert(sku.clone());
                    if stock > 0 {
                        self.vault_adjust_stock(&sku, -i64::try_from(stock).unwrap_or(i64::MAX));
                    }
                    targets.push(sku);
                }
                effects.reference_shock_bps = 300;
                effects.demand_bps = 800;
                effects.attention_bps = 1_500;
                effects.flags.push("case_discontinued".to_string());
                summary = match targets.first() {
                    Some(sku) => format!(
                        "{sku} left the active drop pool permanently; new supply stopped and remaining VAULT730 stock withdrawn."
                    ),
                    None => {
                        "No active non-scarce case or capsule remained to discontinue.".to_string()
                    }
                };
            }
            "weapon_balance_patch" => {
                let shift = param_i64(&params, "category_demand_shift_bps").unwrap_or(1_500);
                let magnitude = shift.abs().max(1);
                let all: Vec<String> = self
                    .pick_categories()
                    .into_iter()
                    .filter(|category| {
                        self.catalog
                            .skus_in_category(category)
                            .iter()
                            .any(|sku| self.is_sku_tradable(sku))
                    })
                    .collect();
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
                let buff_targets = self.pick_skus(rng, std::slice::from_ref(&buff), 2, None);
                let nerf_targets = self.pick_skus(rng, std::slice::from_ref(&nerf), 2, None);
                let buff_count = i64::try_from(buff_targets.len()).unwrap_or(i64::MAX);
                let nerf_count = i64::try_from(nerf_targets.len()).unwrap_or(i64::MAX);
                targets = buff_targets;
                targets.extend(nerf_targets);
                effects.demand_bps = magnitude;
                effects.attention_bps = 1_200;
                effects.reference_shock_bps = 150;
                effects.flags.push("weapon_balance_patch".to_string());
                effects.extra_ints.insert("buff_category".to_string(), 0);
                effects.extra_ints.insert("nerf_category".to_string(), 1);
                effects
                    .extra_ints
                    .insert("buff_target_count".to_string(), buff_count);
                effects
                    .extra_ints
                    .insert("nerf_target_count".to_string(), nerf_count);
                effects
                    .extra_ints
                    .insert("buff_demand_shift_bps".to_string(), magnitude);
                effects
                    .extra_ints
                    .insert("nerf_demand_shift_bps".to_string(), -magnitude);
                effects.extra_ints.insert(
                    "buff_reference_shock_bps".to_string(),
                    effects.reference_shock_bps,
                );
                effects.extra_ints.insert(
                    "nerf_reference_shock_bps".to_string(),
                    -effects.reference_shock_bps,
                );
                summary = format!("Balance patch shifts demand from {nerf} toward {buff}.");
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
                    self.publish_rumor_verdict_article(&rumor, event, now_anchor(event));
                } else {
                    targets = self.pick_skus(rng, &[], 1, None);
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
                targets = self.pick_skus(rng, &[], 3, None);
                let mut firm_ids: Vec<String> = self.active_agent_ids_by_archetypes(&["whale"]);
                if firm_ids.is_empty() {
                    firm_ids = self
                        .active_firm_profiles()
                        .into_iter()
                        .map(|firm| firm.id)
                        .collect();
                }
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
                let firm_label = self.firm_display_name(&firm_id);
                summary =
                    format!("{firm_label} began unloading a large portfolio into thin books.");
            }
            "trade_up_craze" => {
                let input_demand = param_i64(&params, "input_demand_bps").unwrap_or(2_000);
                categories = vec![
                    "pistols".to_string(),
                    "smgs".to_string(),
                    "stickers".to_string(),
                ];
                targets = self.pick_skus(rng, &categories, 4, None);
                effects.demand_bps = input_demand;
                effects.attention_bps = 1_500;
                effects.reference_shock_bps = 120;
                effects.flags.push("trade_up_craze".to_string());
                summary =
                    "An attractive trade-up path boosted demand for cheap inputs.".to_string();
            }
            "market_panic" => {
                targets = self.pick_skus(rng, &[], 5, Some("high"));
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
                targets = self.pick_skus(rng, &[], 5, Some("high"));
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

            "wholesale_shock" => {
                let shift = param_i64(&params, "wholesale_cost_shift_bps").unwrap_or(1_000);
                categories = vec!["cases_capsules".to_string(), "keys".to_string()];
                targets = self.pick_skus(rng, &categories, 3, None);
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
            "armory_drop" => {
                let attention = param_i64(&params, "drop_attention_bps").unwrap_or(2_800);
                effects.attention_bps = attention;
                effects.demand_bps = attention / 2;
                effects.reference_shock_bps = 80;
                effects.flags.push("armory_drop".to_string());
                let rotation = self.current_armory_rotation_index(event.start_at_ms);
                let mut offered: Vec<String> =
                    crate::progression::armory::armory_offers(self, rotation)
                        .into_iter()
                        .filter_map(|offer| {
                            self.catalog.sku(&offer.sku).map(|m| m.category.clone())
                        })
                        .collect();
                offered.sort();
                offered.dedup();
                offered.truncate(3);
                categories = offered;
                targets = self.pick_skus(rng, &categories, 4, None);
                summary = "A mid-rotation Armory spotlight lifted attention and demand for live rotation offer categories."
                    .to_string();
            }
            "vault_flash_sale" => {
                let duration = event
                    .end_at_ms
                    .saturating_sub(event.start_at_ms)
                    .max(3_600_000);
                let range =
                    crate::world_events::content::param_range_i64(&params, "discount_range_bps")
                        .unwrap_or((2_500, 5_500));
                let count = param_i64(&params, "sku_count").unwrap_or(3).clamp(1, 4);
                let capacity =
                    super::effects_market::event_promo_capacity(self, event.start_at_ms, true)
                        .min(usize::try_from(count).unwrap_or(3));
                let cats = vec![
                    "stickers".to_string(),
                    "cases_capsules".to_string(),
                    "rifles".to_string(),
                ];
                for sku in self.pick_skus(rng, &cats, usize::try_from(count).unwrap_or(3), None) {
                    if targets.len() >= capacity
                        || self.vault_finite_or_scarce_supply(&sku)
                        || !self.is_sku_promo_eligible(&sku)
                    {
                        continue;
                    }
                    let purchasable = self.vault_purchasable_stock_units(&sku);
                    if purchasable == 0 {
                        continue;
                    }
                    let discount = rng
                        .range_i64(range.0, range.1.saturating_add(1))
                        .clamp(500, 6_500);
                    let qty = purchasable.clamp(1, 120);
                    if let Ok(promo) = self.create_vault_promo(
                        &sku,
                        "clearance",
                        u64::try_from(discount).unwrap_or(2_500),
                        qty,
                        event.start_at_ms,
                        event.start_at_ms.saturating_add(duration),
                    ) {
                        effects.promo_ids.push(promo.id.clone());
                        if let Some(meta) = self.catalog.sku(&sku)
                            && !categories.contains(&meta.category)
                        {
                            categories.push(meta.category.clone());
                        }
                        targets.push(sku);
                    }
                }
                effects.attention_bps = 2_600;
                effects.demand_bps = 1_800;
                effects.reference_shock_bps = 60;
                effects.flags.push("vault_flash_sale".to_string());
                summary = format!(
                    "VAULT730 ran a limited flash sale across {} SKUs.",
                    targets.len()
                );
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
                let sku = self.pick_skus(rng, &cats, 1, None).into_iter().next();
                let capacity =
                    super::effects_market::event_promo_capacity(self, event.start_at_ms, false);
                if let Some(sku) = sku.filter(|sku| {
                    capacity > 0
                        && self.is_sku_promo_eligible(sku)
                        && !self.vault_finite_or_scarce_supply(sku)
                        && self.vault_purchasable_stock_units(sku) > 0
                }) {
                    let duration = event
                        .end_at_ms
                        .saturating_sub(event.start_at_ms)
                        .max(3_600_000);
                    let qty = self.vault_purchasable_stock_units(&sku).clamp(1, 50);
                    if let Ok(promo) = self.create_vault_promo(
                        &sku,
                        "scheduled",
                        u64::try_from(depth.clamp(500, 5_000)).unwrap_or(1_000),
                        qty,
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
                targets = self.pick_skus(rng, &categories, 4, None);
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
                targets = self.pick_skus(rng, &categories, 3, None);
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
                targets = self.pick_skus(rng, &categories, 3, None);
                summary = "A liquidity squeeze tightened credit, lowered intake quotas and widened spreads."
                    .to_string();
            }
            _ => {
                effects.attention_bps = 1_000;
                effects.flags.push(event.kind.clone());
            }
        }
        (effects, targets, categories, summary)
    }
}
