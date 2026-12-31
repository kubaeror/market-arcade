//! Prediction market lifecycle: template hydration, deterministic market
//! creation (3–6 active), temp window observation, closing and resolution.

use std::collections::BTreeSet;

use domain::content::ContentBundle;
use domain::rng::StreamRng;
use serde_json::Value;

use super::state::{
    PredictionMarket, PredictionMarketStatus, PredictionPricePoint, PredictionResolveParams,
    PredictionTemplate,
};
use crate::valuation::mul_div_sat;
use crate::world::World;
use std::collections::BTreeMap;

impl World {
    /// Parses prediction templates from `events.json` when the world was
    /// loaded from an older snapshot or freshly initialized.
    pub fn hydrate_predictions_content(&mut self, content: &ContentBundle) {
        if let Some(events) = content.raw("events")
            && let Some(array) = events.get("predictions").and_then(Value::as_array)
        {
            let mut by_id: BTreeMap<String, PredictionTemplate> = self
                .predictions
                .templates
                .drain(..)
                .map(|template| (template.id.clone(), template))
                .collect();
            for item in array {
                if let Ok(template) = serde_json::from_value::<PredictionTemplate>(item.clone())
                    && !template.id.is_empty()
                    && !template.resolve_kind.is_empty()
                {
                    by_id.insert(template.id.clone(), template);
                }
            }
            let mut templates: Vec<PredictionTemplate> = by_id.into_values().collect();
            templates.sort_by(|a, b| a.id.cmp(&b.id));
            self.predictions.templates = templates;
        }
        self.filter_prediction_templates_for_config();
    }

    fn filter_prediction_templates_for_config(&mut self) {
        if !self.market_events_enabled() {
            self.predictions
                .templates
                .retain(|template| template.resolve_kind != "market_event_outcome");
        }
    }

    fn prediction_category_list(&self) -> Vec<String> {
        let mut cats: BTreeSet<&str> = self
            .catalog
            .category_skus
            .keys()
            .map(String::as_str)
            .collect();
        for key in self.vault.category_states.keys() {
            cats.insert(key.as_str());
        }
        cats.into_iter().map(str::to_string).collect()
    }

    fn prediction_liquid_skus(&self) -> Vec<String> {
        // Seeds are already sorted by SKU, so bucket by liquidity tier and
        // take the first 80 without cloning/sorting all ~38k rows.
        let mut buckets: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for (sku, seed) in &self.market.seeds {
            let rank = match seed.liquidity_tier.as_str() {
                "high" => 0,
                "medium" => 1,
                _ => 2,
            };
            if buckets[rank].len() < 80 {
                buckets[rank].push(sku.clone());
            }
        }
        let mut out = Vec::with_capacity(80);
        for bucket in buckets {
            for sku in bucket {
                if out.len() >= 80 {
                    break;
                }
                out.push(sku);
            }
        }
        out
    }

    fn prediction_render_question(
        &self,
        template: &PredictionTemplate,
        params: &PredictionResolveParams,
        resolve_at_ms: i64,
    ) -> String {
        let item = params.sku.as_deref().map_or_else(
            || "the selected item".to_string(),
            |sku| self.item_display_name(sku),
        );
        let rival = params.rival_firm_id.as_deref().map_or_else(
            || "the rival firm".to_string(),
            |firm_id| self.firm_display_name(firm_id),
        );
        let threshold = params
            .threshold_cents
            .map_or_else(|| "$0.00".to_string(), crate::world_events::format_usd);
        let when = crate::world_events::format_time_ms(resolve_at_ms);
        let category = params
            .category
            .as_deref()
            .unwrap_or("selected")
            .replace('_', " ");
        let regime = params.regime.as_deref().unwrap_or("calm");
        let event_label = match params.event_kind.as_deref() {
            Some("tournament") => "esports tournament",
            Some("regulatory") => "regulatory",
            Some("narrative") => "narrative",
            _ => "scheduled",
        };
        template
            .question_template
            .replace("{category}", &category)
            .replace("{item}", &item)
            .replace("{threshold}", &threshold)
            .replace("{when}", &when)
            .replace("{event}", event_label)
            .replace("{rumor}", "the latest market rumor")
            .replace("{rival}", &rival)
            .replace("{regime}", regime)
    }

    #[allow(clippy::too_many_lines)]
    fn create_prediction_market(
        &mut self,
        serial: u64,
        now_ms: i64,
        categories: &[String],
        liquid: &[String],
    ) -> Option<String> {
        if self.predictions.templates.is_empty() {
            return None;
        }
        let active_kinds: BTreeSet<String> = self
            .predictions
            .markets
            .values()
            .filter(|market| {
                matches!(
                    market.status,
                    PredictionMarketStatus::Open | PredictionMarketStatus::Closed
                )
            })
            .map(|market| market.template_id.clone())
            .collect();
        let template_count = self.predictions.templates.len();
        let mut template_index = usize::try_from(serial).unwrap_or(0) % template_count.max(1);
        let mut template = None;
        for _ in 0..template_count {
            let candidate = self.predictions.templates.get(template_index)?.clone();
            if !active_kinds.contains(&candidate.id) {
                template = Some(candidate);
                break;
            }
            template_index = (template_index + 1) % template_count;
        }
        let mut template = template.or_else(|| self.predictions.templates.first().cloned())?;
        let has_profile = self.profiles.iter().any(|profile| !profile.retired);
        if template.resolve_kind == "profile_upper_half" && !has_profile {
            // Skip self markets until at least one profile exists.
            template_index = (template_index + 1) % template_count.max(1);
            template = self.predictions.templates.get(template_index)?.clone();
            if template.resolve_kind == "profile_upper_half" {
                return None;
            }
        }
        if matches!(
            template.resolve_kind.as_str(),
            "league_rank_top" | "profile_upper_half"
        ) && (!self.has_active_firm_profiles() || !has_profile)
        {
            return None;
        }
        let mut rng = StreamRng::derive(self.seed, "prediction_create", serial);
        let config = self.rules.predictions.clone();
        let min_days = i64::from(
            config
                .duration_days_range
                .first()
                .copied()
                .unwrap_or(1)
                .max(1),
        );
        let max_days = i64::from(
            config
                .duration_days_range
                .get(1)
                .copied()
                .unwrap_or(7)
                .max(u8::try_from(min_days).unwrap_or(1)),
        );
        let t_min = template
            .duration_range_days
            .first()
            .copied()
            .unwrap_or(1)
            .max(1);
        let t_max = template
            .duration_range_days
            .get(1)
            .copied()
            .unwrap_or(7)
            .max(t_min);
        let lo = min_days.max(t_min);
        let hi = max_days.min(t_max).max(lo);
        let days = rng.range_i64(lo, hi.saturating_add(1));
        let random_resolve_at_ms =
            now_ms.saturating_add(days.saturating_mul(crate::progression::time::DAY_MS));
        let weekly_kind = matches!(
            template.resolve_kind.as_str(),
            "category_intake_state"
                | "reference_price_above"
                | "league_rank_top"
                | "profile_upper_half"
        );
        let resolve_at_ms = if weekly_kind {
            crate::progression::time::week_start_ms(now_ms)
                .saturating_add(7 * crate::progression::time::DAY_MS)
                .max(now_ms.saturating_add(self.rules.tick_ms.max(1)))
        } else {
            random_resolve_at_ms
        };
        let close_at_ms = resolve_at_ms
            .saturating_sub(template.close_before_resolve_ms.max(0))
            .max(now_ms.saturating_add(self.rules.tick_ms.max(1)));
        let mut params = PredictionResolveParams {
            window_end_ms: Some(resolve_at_ms),
            ..Default::default()
        };
        match template.resolve_kind.as_str() {
            "category_intake_state" => {
                if categories.is_empty() {
                    return None;
                }
                let category = categories
                    .get(usize::try_from(rng.below(categories.len() as u64)).unwrap_or(0))
                    .cloned()?;
                params.category = Some(category);
                params.target_state = template
                    .resolve_params
                    .get("state")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| Some("full".to_string()));
            }
            "intake_reopen_before" => {
                if categories.is_empty() {
                    return None;
                }
                let category = categories
                    .get(usize::try_from(rng.below(categories.len() as u64)).unwrap_or(0))
                    .cloned()?;
                params.category = Some(category);
            }
            "reference_price_above" | "market_mid_above" => {
                if liquid.is_empty() {
                    return None;
                }
                let sku = liquid
                    .get(usize::try_from(rng.below(liquid.len() as u64)).unwrap_or(0))
                    .cloned()?;
                let reference = self.market.skus.get(&sku).map_or_else(
                    || self.sku_fvm_cents(&sku).max(1),
                    |state| state.reference_price_cents.max(1),
                );
                let offset_bps = rng.range_i64(-500, 501);
                let threshold =
                    mul_div_sat(reference, 10_000_i64.saturating_add(offset_bps), 10_000).max(1);
                params.sku = Some(sku);
                params.threshold_cents = Some(threshold);
            }
            "event_resolved" => {
                params.event_kind = template
                    .resolve_params
                    .get("event_kind")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| Some("rumor_confirmed".to_string()));
            }
            "league_rank_top" => {
                let mut firms: Vec<String> = if self.bots.bots.is_empty()
                    && self.bots.former_agents.is_empty()
                    && !self.bots.initialized
                {
                    self.leagues
                        .content
                        .firms
                        .iter()
                        .filter(|firm| !self.leagues.bankrupt_firms.contains(&firm.id))
                        .map(|firm| firm.id.clone())
                        .collect()
                } else {
                    self.bots
                        .bots
                        .values()
                        .filter(|bot| {
                            bot.agent_status().is_active()
                                && !self.leagues.bankrupt_firms.contains(&bot.id)
                        })
                        .map(|bot| bot.id.clone())
                        .collect()
                };
                firms.sort();
                if firms.is_empty() {
                    return None;
                }
                let firm = firms
                    .get(usize::try_from(rng.below(firms.len() as u64)).unwrap_or(0))
                    .cloned()?;
                params.rival_firm_id = Some(firm);
                params.league_week_index = Some(crate::progression::time::week_index(now_ms));
                params.rank = Some(
                    template
                        .resolve_params
                        .get("rank")
                        .and_then(Value::as_u64)
                        .and_then(|value| u32::try_from(value).ok())
                        .unwrap_or(5),
                );
            }
            "armory_rotation_contains" => {
                if categories.is_empty() {
                    return None;
                }
                let rotation = crate::progression::armory::current_rotation_index(self);
                let next_rotation = rotation.saturating_add(1);
                params.armory_rotation_index = Some(next_rotation);
                let offers = crate::progression::armory::armory_offers(self, next_rotation);
                let cats: Vec<String> = offers.iter().map(|offer| offer.category.clone()).collect();
                let category = if cats.is_empty() {
                    categories
                        .get(usize::try_from(rng.below(categories.len() as u64)).unwrap_or(0))
                        .cloned()?
                } else {
                    cats.get(usize::try_from(rng.below(cats.len() as u64)).unwrap_or(0))?
                        .clone()
                };
                params.category = Some(category);
            }
            "profile_upper_half" => {
                let profile = self
                    .profiles
                    .iter()
                    .filter(|profile| !profile.retired)
                    .map(|profile| profile.id.clone())
                    .next()?;
                params.profile_id = Some(profile);
                params.league_week_index = Some(crate::progression::time::week_index(now_ms));
            }
            "regime_equals" => {
                let regimes = ["calm", "bull", "euphoria", "fear", "crash", "recovery"];
                let regime = regimes
                    .get(usize::try_from(rng.below(regimes.len() as u64)).unwrap_or(0))
                    .copied()?;
                params.regime = Some(regime.to_string());
                params.regime_source = Some("sim_regime".to_string());
            }
            "market_event_outcome" => {
                let family = template
                    .resolve_params
                    .get("event_kind")
                    .and_then(Value::as_str)
                    .unwrap_or("tournament");
                if !self.market_events_enabled() {
                    return None;
                }
                params.event_kind = Some(family.to_string());
            }
            _ => {}
        }
        let max_payout = config.max_market_payout_cents.max(1);
        let active_now = self.predictions.active_count();
        let target = config.target_active_markets().max(1);
        let slots = i64::try_from(target.saturating_sub(active_now).max(1)).unwrap_or(1);
        // Active prediction bankrolls are physically escrowed out of the
        // House Treasury reserve at creation, so only liquid reserve above the
        // operating floor is available to fund a new market.
        let treasury = &self.vault.house.treasury;
        let available = treasury
            .reserve_cents
            .saturating_sub(treasury.min_operating_cents)
            .max(0);
        let funded_bankroll = max_payout.min(available / slots.max(1));
        if funded_bankroll <= 0 {
            return None;
        }
        self.vault.house.treasury.reserve_cents = self
            .vault
            .house
            .treasury
            .reserve_cents
            .saturating_sub(funded_bankroll);
        let reserve = max_payout.saturating_mul(10_000).max(1_000_000);
        let min_price = config.price_min_cents.max(1);
        let max_price = config.price_max_cents.max(min_price);
        let initial_price = super::cpmm::price_yes_cents(reserve, reserve, min_price, max_price);
        let id = format!("pred_{serial:06}");
        let question = self.prediction_render_question(&template, &params, resolve_at_ms);
        let market = PredictionMarket {
            id: id.clone(),
            serial,
            template_id: template.id.clone(),
            resolve_kind: template.resolve_kind.clone(),
            question,
            description: template.rules.clone(),
            rules: template.rules.clone(),
            category: template.category.clone(),
            created_at_ms: now_ms,
            close_at_ms,
            resolve_at_ms,
            status: PredictionMarketStatus::Open,
            fee_bps: i64::try_from(config.fee_bps).unwrap_or(100),
            yes_reserve_micro: reserve,
            no_reserve_micro: reserve,
            pool_cash_cents: 0,
            house_bankroll_cents: funded_bankroll,
            price_yes_cents: initial_price,
            last_price_cents: initial_price,
            total_volume_cents: 0,
            total_fees_cents: 0,
            trade_count: 0,
            params,
            observed_yes: false,
            saw_full: false,
            resolved_outcome: None,
            resolved_at_ms: None,
            resolution_detail: String::new(),
            total_payout_cents: 0,
            price_history: vec![PredictionPricePoint {
                at_ms: now_ms,
                price_yes_cents: initial_price,
                price_no_cents: 100 - initial_price,
                yes_reserve_micro: reserve,
                no_reserve_micro: reserve,
            }],
            positions: BTreeMap::new(),
        };
        self.predictions.markets.insert(id.clone(), market);
        self.predictions.next_market_serial = self
            .predictions
            .next_market_serial
            .max(serial.saturating_add(1));
        Some(id)
    }

    /// Ensures the configured number of active prediction markets exists.
    pub fn ensure_prediction_markets(&mut self, now_ms: i64) -> usize {
        let target = self.rules.predictions.target_active_markets();
        if self.predictions.active_count() >= target {
            return 0;
        }
        // Building the category/liquid SKU lists scans/sorts tens of thousands
        // of catalog/seeds entries; reuse one snapshot across every market
        // created in this tick.
        let categories = self.prediction_category_list();
        let liquid = self.prediction_liquid_skus();
        let mut created = 0usize;
        let mut guard = 0usize;
        while self.predictions.active_count() < target && guard < target.saturating_mul(2).max(1) {
            guard += 1;
            let serial = self.predictions.next_market_serial;
            if self
                .create_prediction_market(serial, now_ms, &categories, &liquid)
                .is_some()
            {
                created += 1;
            } else {
                self.predictions.next_market_serial = serial.saturating_add(1);
            }
        }
        created
    }

    /// Prediction tick hook: ensure active markets, observe rolling windows,
    /// close markets at `close_at`, settle at `resolve_at` and refresh marks.
    pub fn on_predictions_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.predictions.last_tick_index == Some(tick_index) {
            return;
        }
        self.predictions.last_tick_index = Some(tick_index);
        let now = tick_end_ms;
        let reserve_before = self.vault_reserve_cents();
        self.ensure_prediction_markets(now);
        let ids: Vec<String> = self.predictions.markets.keys().cloned().collect();
        for id in ids {
            if let Some(market) = self.predictions.markets.get_mut(&id)
                && market.status == PredictionMarketStatus::Open
                && now >= market.close_at_ms
            {
                market.status = PredictionMarketStatus::Closed;
            }
            self.observe_prediction_market(&id);
            let due = self.predictions.markets.get(&id).is_some_and(|market| {
                matches!(
                    market.status,
                    PredictionMarketStatus::Open | PredictionMarketStatus::Closed
                ) && now >= market.resolve_at_ms
            });
            if due {
                self.settle_prediction_market(&id, now);
            }
        }
        self.refresh_all_prediction_marks();
        // Settlement releases escrowed market bankroll back to the house
        // Treasury after the Market/WorldEvents sweeps have run. A higher
        // reserve can lift the Vault buyback step-down multiplier, so cancel
        // any automated ask that would now sit below the higher buyback.
        if self.vault_reserve_cents() > reserve_before {
            self.cancel_undervalued_automated_sell_orders_tick(now);
        }
    }
}
