#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    pub(crate) fn bot_register(
        &mut self,
        seed: &SeedFirm,
        difficulty: &str,
        serial: u64,
        now_ms: i64,
    ) -> String {
        self.bot_register_with_pool(seed, difficulty, serial, now_ms, None)
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_register_with_pool(
        &mut self,
        seed: &SeedFirm,
        difficulty: &str,
        serial: u64,
        now_ms: i64,
        focus_pool: Option<&BotFocusPool>,
    ) -> String {
        let seed_id = seed.id.trim();
        if seed_id.is_empty() {
            return String::new();
        }
        let actor_id =
            super::super::accounts::canonical_actor_id(seed_id, seed.archetype == "analyst");
        // Duplicate guard runs before any account/funding/inventory mutation
        // (T27 deferred minor + T29 lifecycle safety).
        if self.bots.bots.contains_key(seed_id)
            || self.bots.former_agents.contains_key(seed_id)
            || self.bots.frozen_agents.contains_key(seed_id)
            || crate::venues::is_legacy_venue_seed_actor(&actor_id)
            || self
                .bots
                .bots
                .values()
                .any(|bot| bot.actor_id.trim() == actor_id)
            || self
                .bots
                .former_agents
                .values()
                .any(|former| former.actor_id.trim() == actor_id)
            || self
                .bots
                .frozen_agents
                .values()
                .any(|frozen| frozen.actor_id.trim() == actor_id)
            || self.venue_accounts.accounts.contains_key(&actor_id)
            || self.market.actor_cash.contains_key(&actor_id)
            || self
                .agent_alias_index
                .get(seed_id)
                .is_some_and(|owner| owner != seed_id)
            || self
                .agent_alias_index
                .get(&actor_id)
                .is_some_and(|owner| owner != seed_id)
        {
            return String::new();
        }
        let total_capital = self.bot_capital_for_tier(seed.capital_tier.max(1), difficulty, serial);
        let goods_pct = match seed.archetype.as_str() {
            "market_maker" => 3_000,
            "flipper" | "casual_cohort" => 2_000,
            "sniper" => 1_000,
            "collector_fund" => 4_500,
            "whale" => 3_500,
            "unboxer_alchemist" => 2_500,
            _ => 0,
        };
        let goods_budget = mul_div_sat(total_capital, goods_pct, 10_000).max(0);
        let compact_inventory = seed.id.starts_with("firm_");
        let focus = if let Some(pool) = focus_pool {
            self.bot_focus_skus_from_pool(
                &actor_id,
                &seed.home_categories,
                &seed.archetype,
                pool,
                compact_inventory,
            )
        } else {
            self.bot_focus_skus(&actor_id, &seed.home_categories, &seed.archetype)
        };
        let (market_basis, vault_basis) = self.bot_seed_inventory_with_containers(
            &actor_id,
            &seed.archetype,
            &focus,
            goods_budget,
            focus_pool.map(|pool| pool.containers.as_slice()),
            compact_inventory,
        );
        let goods_basis = market_basis.saturating_add(vault_basis);
        let cash = total_capital.saturating_sub(goods_basis).max(0);
        let (market_pct, _vault_pct) = match seed.archetype.as_str() {
            "market_maker" | "flipper" | "whale" => (7_000, 3_000),
            "sniper" => (8_000, 2_000),
            "collector_fund" | "unboxer_alchemist" => (3_000, 7_000),
            "analyst" => (0, 10_000),
            _ => (5_000, 5_000),
        };
        let market_cash = mul_div_sat(cash, market_pct, 10_000)
            .saturating_sub(0)
            .max(0);
        let vault_cash = cash.saturating_sub(market_cash).max(0);
        if crate::economy::open_venue_account(self, &actor_id).is_err() {
            return String::new();
        }
        let target_market = market_cash.max(0);
        let target_vault = vault_cash.max(0);
        let current_market = self.venue_balance(&actor_id, domain::enums::Wallet::Market);
        let current_vault = self.venue_balance(&actor_id, domain::enums::Wallet::Vault);
        let fresh_account = current_market == 0 && current_vault == 0;
        let now = now_ms;
        if fresh_account {
            let market_funding = target_market.saturating_add(goods_basis.max(0));
            if market_funding > 0
                && crate::economy::fund_external_contribution(
                    self,
                    &actor_id,
                    domain::enums::Wallet::Market,
                    market_funding,
                    crate::economy::ExternalFundingKind::EntrantCapital,
                    Some(format!("bot_entrant:{actor_id}")),
                    "Autonomous agent initial capital",
                    now,
                )
                .is_err()
            {
                return String::new();
            }
            if target_vault > 0
                && crate::economy::fund_external_contribution(
                    self,
                    &actor_id,
                    domain::enums::Wallet::Vault,
                    target_vault,
                    crate::economy::ExternalFundingKind::EntrantCapital,
                    Some(format!("bot_entrant:{actor_id}")),
                    "Autonomous agent initial Vault capital",
                    now,
                )
                .is_err()
            {
                return String::new();
            }
            if goods_basis > 0
                && crate::economy::remit_to_external(
                    self,
                    &actor_id,
                    domain::enums::Wallet::Market,
                    goods_basis.max(0),
                    "Seeded agent inventory purchase",
                    now,
                )
                .is_err()
            {
                return String::new();
            }
            self.economy.minted_entrant_inventory_basis_cents = self
                .economy
                .minted_entrant_inventory_basis_cents
                .saturating_add(goods_basis.max(0));
        } else {
            // Existing/shared legacy account: reconcile the target cash by
            // tracked external funding/remittance rather than overwriting.
            let reconcile = |world: &mut crate::world::World,
                             wallet: domain::enums::Wallet,
                             target: i64,
                             current: i64|
             -> bool {
                match target.cmp(&current) {
                    std::cmp::Ordering::Greater => crate::economy::fund_external_contribution(
                        world,
                        &actor_id,
                        wallet,
                        target - current,
                        crate::economy::ExternalFundingKind::EntrantCapital,
                        Some(format!("bot_entrant:{actor_id}")),
                        "Autonomous agent capital reconciliation",
                        now,
                    )
                    .is_ok(),
                    std::cmp::Ordering::Less => crate::economy::remit_to_external(
                        world,
                        &actor_id,
                        wallet,
                        current - target,
                        "Autonomous agent capital reconciliation",
                        now,
                    )
                    .is_ok(),
                    std::cmp::Ordering::Equal => true,
                }
            };
            if !reconcile(
                self,
                domain::enums::Wallet::Market,
                target_market,
                current_market,
            ) || !reconcile(
                self,
                domain::enums::Wallet::Vault,
                target_vault,
                current_vault,
            ) {
                return String::new();
            }
        }
        let market_balance = self.venue_balance(&actor_id, domain::enums::Wallet::Market);
        self.market
            .actor_cash
            .insert(actor_id.clone(), market_balance);
        let week = crate::progression::time::week_index(now_ms);
        let weekly_budget = mul_div_sat(total_capital.max(1), 3_000, 10_000).max(1_000);
        let bias_bps = hash_range(
            self.seed,
            "bot_bias",
            fnv1a(actor_id.as_bytes()),
            serial,
            -350,
            350,
        );
        let (default_style, default_risk_tolerance, default_horizon) =
            crate::sim::bots::personality_metadata_for_id(&seed.id, &seed.archetype);
        let strategy_style = if seed.strategy_style.trim().is_empty() {
            default_style
        } else {
            seed.strategy_style.clone()
        };
        let risk_tolerance_bps = if seed.risk_tolerance_bps == 0 {
            default_risk_tolerance
        } else {
            seed.risk_tolerance_bps
        };
        let horizon_ticks = if seed.horizon_ticks == 0 {
            default_horizon
        } else {
            seed.horizon_ticks
        };
        let bot = BotFirm {
            id: seed.id.clone(),
            actor_id: actor_id.clone(),
            name: seed.name.clone(),
            archetype: seed.archetype.clone(),
            initials: seed.initials.clone(),
            avatar_color: seed.color.clone(),
            slug: seed.slug.clone(),
            tagline: seed.tagline.clone(),
            bio: seed.bio.clone(),
            strategy_traits: seed.strategy_traits.clone(),
            home_categories: seed.home_categories.clone(),
            risk_profile: seed.risk_profile.clone(),
            capital_tier: seed.capital_tier.max(1),
            strategy_style,
            risk_tolerance_bps,
            horizon_ticks,
            career_tier: 1,
            promotions: 0,
            demotions: 0,
            trust_bps: crate::sim::bots::default_trust_bps(),
            last_reputation_day: None,
            last_reputation_realized_pnl_cents: 0,
            last_career_review_day: None,
            lineage_root_id: String::new(),
            spin_off_generation: 0,
            former_names: Vec::new(),
            former_slugs: Vec::new(),
            rebrand_history: Vec::new(),
            career_history: Vec::new(),
            status: "active".to_string(),
            initial_capital_cents: total_capital,
            realized_pnl_cents: 0,
            fees_cents: 0,
            external_inflow_cents: total_capital,
            weekly_budget_cents: weekly_budget,
            weekly_spent_cents: 0,
            week_index: week,
            focus_skus: focus,
            memory: BotMemory {
                bias_bps,
                last_action_tick: None,
                observations: 0,
                last_regime: String::new(),
                distress_ticks: 0,
                war_intensity: 0,
                cert_day: 0,
                cert_today: 0,
            },
            reputation: 0,
            obituary_issued: false,
            became_former_at_ms: None,
            is_analyst: seed.archetype == "analyst",
            last_supply_week: 0,
            week_start_net_worth_cents: total_capital,
            week_start_external_inflow_cents: total_capital,
            last_net_worth_cents: total_capital,
            last_unrealized_pnl_cents: 0,
            last_report_week: 0,
            computed_weekly_budget_cents: weekly_budget,
            high_water_net_worth_cents: total_capital,
            weekly_budget_overridden: false,
            joined_at_ms: now_ms,
            parent_firm_id: None,
            model_state: crate::sim::bots::AgentModelState::default(),
        };
        let key = bot.id.clone();
        let is_analyst = bot.is_analyst;
        let archetype = bot.archetype.clone();
        self.bots.bots.insert(key.clone(), bot);
        self.index_bot_aliases(seed_id, &actor_id, is_analyst);
        let tick_index = u64::try_from(now_ms.div_euclid(self.rules.tick_ms.max(1))).unwrap_or(0);
        self.scheduler_register_agent(&key, &archetype, tick_index);
        let _ = self.refresh_agent_accounting(&actor_id);
        actor_id
    }

    /// Initializes the full bot ecosystem deterministically for the current
    /// difficulty (active profile's difficulty, fallback standard).
    ///
    /// When `simulation.population.enabled` is true this seeds the configured
    /// population bands; otherwise it keeps the legacy static `bots.counts`
    /// roster unchanged.
    pub fn ensure_bots_initialized(&mut self, now_ms: i64) {
        self.ensure_bots_initialized_internal(now_ms, false);
    }

    /// Explicitly initializes the enabled agent population (optionally with
    /// `stress_multiplier_bps`-scaled bands) when bots are not initialized yet.
    /// Returns `true` when initialization ran. Used by world init, tests and
    /// future scenario/operator controls; the staged default remains disabled.
    pub fn initialize_agent_population(&mut self, now_ms: i64, stress: bool) -> bool {
        if self.bots.initialized || !self.rules.simulation.population.enabled {
            return false;
        }
        self.ensure_bots_initialized_internal(now_ms, stress);
        true
    }

    fn ensure_bots_initialized_internal(&mut self, now_ms: i64, stress: bool) {
        if self.bots.initialized {
            return;
        }
        self.bots.initialized = true;
        self.bots.initialized_tick =
            Some(u64::try_from(now_ms.div_euclid(self.rules.tick_ms.max(1))).unwrap_or(0));
        let difficulty = self
            .active_profile()
            .map(|p| p.difficulty.as_str().to_string())
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|p| !p.retired)
                    .map(|p| p.difficulty.as_str().to_string())
            })
            .unwrap_or_else(|| "standard".to_string());
        self.bots.difficulty.clone_from(&difficulty);
        if self.rules.simulation.population.enabled {
            self.bots_seed_population_firms(&difficulty, now_ms, stress);
        } else {
            let firms = self.bots_seed_firms_for_difficulty(&difficulty);
            let mut serial = 0u64;
            for firm in &firms {
                serial = serial.saturating_add(1);
                let _ = self.bot_register(firm, &difficulty, serial, now_ms);
            }
        }
        self.bots.regime.current = self.market_regime_label().to_string();
        self.bots.regime.metrics = crate::sim::bots::RegimeMetrics {
            index_value_micros: self.market_index_summary(now_ms).index_value_micros,
            change_24h_bps: self.market_index_summary(now_ms).change_24h_bps,
            breadth_bps: self.market_index_summary(now_ms).breadth_bps,
            volume_gross_cents: self.market_index_summary(now_ms).volume_gross_cents,
            change_7d_bps: self.market_index_summary(now_ms).change_7d_bps,
            ..crate::sim::bots::RegimeMetrics::default()
        };
        self.rebuild_liquidity_index();
        self.bots_seed_initial_liquidity(now_ms);
        self.rebuild_agent_alias_indexes();
        let tick_index = u64::try_from(now_ms.div_euclid(self.rules.tick_ms.max(1))).unwrap_or(0);
        let _ = self.rebuild_scheduler_agent_index(tick_index);
        self.revision = self.revision.saturating_add(1);
    }
}
