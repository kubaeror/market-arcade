#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn bot_register(
        &mut self,
        seed: &SeedFirm,
        difficulty: &str,
        serial: u64,
        now_ms: i64,
    ) -> String {
        let seeded_partner = self.bot_seeded_partner_actor(&seed.archetype);
        let shared_seeded_actor = seeded_partner.is_some();
        let actor_id = if let Some(actor) = seeded_partner {
            actor
        } else if seed.archetype == "analyst" {
            format!("bot_analyst_{}", seed.id)
        } else {
            format!("bot_{}", seed.id)
        };
        let mut total_capital =
            self.bot_capital_for_tier(seed.capital_tier.max(1), difficulty, serial);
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
        let mut focus = self.bot_focus_skus(&actor_id, &seed.home_categories, &seed.archetype);
        let goods_basis = if shared_seeded_actor {
            // Reuse the Task 7 seeded venue actor's inventory and account
            // (R12). Merge its SKUs into focus and count inventory basis
            // against finite capital without re-seeding duplicate stock.
            let mut existing_skus: Vec<String> = self
                .inventory
                .instances
                .values()
                .filter(|instance| instance.owner_id == actor_id)
                .map(|instance| instance.sku.clone())
                .chain(
                    self.inventory
                        .stacks
                        .values()
                        .filter(|stack| stack.owner_id == actor_id && stack.qty > 0)
                        .map(|stack| stack.sku.clone()),
                )
                .collect();
            existing_skus.sort();
            existing_skus.dedup();
            for sku in existing_skus {
                if !focus.contains(&sku) && focus.len() < 12 {
                    focus.push(sku);
                }
            }
            let basis = self.bot_existing_inventory_basis(&actor_id);
            total_capital = total_capital.max(basis.saturating_add(10_000));
            basis
        } else {
            let (market_basis, vault_basis) =
                self.bot_seed_inventory(&actor_id, &seed.archetype, &focus, goods_budget);
            market_basis.saturating_add(vault_basis)
        };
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
        let fresh_account = current_market == 0 && current_vault == 0 && !shared_seeded_actor;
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
        let bot = BotFirm {
            id: seed.id.clone(),
            actor_id: actor_id.clone(),
            name: seed.name.clone(),
            archetype: seed.archetype.clone(),
            initials: seed.initials.clone(),
            avatar_color: seed.color.clone(),
            home_categories: seed.home_categories.clone(),
            risk_profile: seed.risk_profile.clone(),
            capital_tier: seed.capital_tier.max(1),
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
        };
        let key = bot.id.clone();
        self.bots.bots.insert(key, bot);
        let _ = self.refresh_agent_accounting(&actor_id);
        actor_id
    }

    /// Initializes the full bot ecosystem deterministically for the current
    /// difficulty (active profile's difficulty, fallback standard).
    pub fn ensure_bots_initialized(&mut self, now_ms: i64) {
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
        let firms = self.bots_seed_firms_for_difficulty(&difficulty);
        let mut serial = 0u64;
        for firm in &firms {
            serial = serial.saturating_add(1);
            let _ = self.bot_register(firm, &difficulty, serial, now_ms);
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
        self.bots_seed_initial_liquidity(now_ms);
        self.revision = self.revision.saturating_add(1);
    }

    /// Registers a deterministic replacement entrant after a bankruptcy.
    pub(crate) fn spawn_bot_entrant(&mut self, archetype: &str, now_ms: i64) -> Option<String> {
        let serial = self.bots.next_entrant_serial.saturating_add(1);
        self.bots.next_entrant_serial = serial;
        let existing = self
            .bots
            .bots
            .values()
            .find(|bot| bot.archetype == archetype && bot.is_active())
            .cloned();
        let tier = existing.as_ref().map_or(1, |bot| bot.capital_tier.min(2));
        let categories = existing
            .as_ref()
            .map(|bot| bot.home_categories.clone())
            .unwrap_or_default();
        let names = [
            "Phoenix", "Summit", "Cobalt", "Harbor", "Quartz", "Orbit", "Lantern", "Garnet",
        ];
        let label = names[usize::try_from(serial % names.len() as u64).unwrap_or(0)];
        let seed = SeedFirm {
            id: format!("entrant_{archetype}_{serial}"),
            name: format!("{label} {}", archetype.replace('_', " ")),
            archetype: archetype.to_string(),
            initials: label.chars().take(2).collect::<String>().to_uppercase(),
            color: "#4a6fa5".to_string(),
            home_categories: categories,
            risk_profile: "balanced".to_string(),
            capital_tier: tier,
        };
        let difficulty = self.bots.difficulty.clone();
        let actor = self.bot_register(&seed, &difficulty, 10_000 + serial, now_ms);
        if actor.is_empty() {
            None
        } else {
            Some(seed.id)
        }
    }
}
