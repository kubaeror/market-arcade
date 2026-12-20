//! Deterministic bot ecosystem initialization from `firms.json` and config:
//! named firms per archetype + analyst personas, finite capital split across
//! Market/Vault, seeded inventory, focus SKUs, weekly budgets and initial
//! market-maker liquidity.

use std::collections::BTreeSet;

use domain::rng::StreamRng;

use super::{BotFirm, BotMemory};
use crate::valuation::mul_div_sat;
use crate::world::World;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn hash_range(seed: u64, label: &str, a: u64, b: u64, low: i64, high: i64) -> i64 {
    let low = low.min(high);
    let high = high.max(low);
    let mixed = domain::rng::splitmix64(
        seed ^ fnv1a(label.as_bytes())
            ^ domain::rng::splitmix64(a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b),
    );
    let span = u128::try_from(i128::from(high) - i128::from(low) + 1).unwrap_or(u128::MAX);
    let offset = u128::from(mixed) % span.max(1);
    low.saturating_add(i64::try_from(offset).unwrap_or(0))
}

struct SeedFirm {
    id: String,
    name: String,
    archetype: String,
    initials: String,
    color: String,
    home_categories: Vec<String>,
    risk_profile: String,
    capital_tier: u8,
}

impl World {
    fn bots_seed_firms_for_difficulty(&self, difficulty: &str) -> Vec<SeedFirm> {
        let counts = self
            .rules
            .bots
            .counts
            .get(difficulty)
            .or_else(|| self.rules.bots.counts.get("standard"))
            .cloned()
            .unwrap_or_default();
        let mut firms: Vec<crate::world_events::content::FirmProfile> =
            self.leagues.content.firms.clone();
        firms.sort_by(|a, b| a.id.cmp(&b.id));
        let archetypes = [
            "market_maker",
            "flipper",
            "sniper",
            "collector_fund",
            "whale",
            "casual_cohort",
            "unboxer_alchemist",
        ];
        let mut selected: Vec<SeedFirm> = Vec::new();
        for archetype in archetypes {
            let desired = counts.get(archetype).copied().map_or(0, usize::from);
            if desired == 0 {
                continue;
            }
            let mut pool: Vec<&crate::world_events::content::FirmProfile> = firms
                .iter()
                .filter(|firm| firm.archetype == archetype)
                .collect();
            if pool.len() > desired {
                pool.sort_by_key(|firm| {
                    hash_range(
                        self.seed,
                        "bot_pick",
                        fnv1a(firm.id.as_bytes()),
                        fnv1a(difficulty.as_bytes()),
                        0,
                        i64::MAX,
                    )
                });
                pool.truncate(desired);
                pool.sort_by(|a, b| a.id.cmp(&b.id));
            }
            let mut chosen: Vec<SeedFirm> = pool
                .iter()
                .map(|firm| seed_firm_from_profile(firm))
                .collect();
            if chosen.len() < desired {
                // Deterministically create named second desks for higher
                // difficulty counts when the roster has fewer firms.
                let base = pool.clone();
                let mut cycle = 0usize;
                while chosen.len() < desired && !base.is_empty() {
                    let firm = base[cycle % base.len()];
                    cycle += 1;
                    let suffix = cycle + 1;
                    let mut seed = seed_firm_from_profile(firm);
                    seed.id = format!("{}_{suffix}", firm.id);
                    seed.name = format!("{} {}", firm.name, roman_suffix(suffix));
                    chosen.push(seed);
                }
            }
            selected.extend(chosen);
        }
        // Analyst personas (prediction/liquidity bots).
        let mut analysts: Vec<&crate::world_events::content::AnalystPersona> =
            self.leagues.content.analysts.iter().collect();
        analysts.sort_by(|a, b| a.id.cmp(&b.id));
        for analyst in analysts.into_iter().take(6) {
            selected.push(SeedFirm {
                id: analyst.id.clone(),
                name: analyst.name.clone(),
                archetype: "analyst".to_string(),
                initials: analyst.initials.clone(),
                color: analyst.avatar_color.clone(),
                home_categories: analyst.home_categories.clone(),
                risk_profile: "balanced".to_string(),
                capital_tier: 1,
            });
        }
        // Deterministic order by archetype then id keeps JSON/state stable.
        selected.sort_by(|a, b| a.archetype.cmp(&b.archetype).then_with(|| a.id.cmp(&b.id)));
        selected
    }

    fn bot_focus_skus(
        &self,
        actor_id: &str,
        home_categories: &[String],
        archetype: &str,
    ) -> Vec<String> {
        let want = match archetype {
            "market_maker" | "flipper" | "sniper" | "collector_fund" | "casual_cohort" => 5,
            "unboxer_alchemist" => 6,
            _ => 4,
        };
        let mut pool: Vec<(u8, String)> = self
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| {
                home_categories.is_empty()
                    || home_categories.iter().any(|cat| cat == &meta.category)
            })
            .map(|(sku, meta)| {
                let rank = match meta.liquidity_tier.as_str() {
                    "high" => 0,
                    "medium" => 1,
                    _ => 2,
                };
                let rank = if archetype == "collector_fund" && !meta.stackable {
                    rank.min(1)
                } else {
                    rank
                };
                (rank, sku.clone())
            })
            .collect();
        if pool.len() < want {
            for (sku, meta) in &self.catalog.skus {
                if !pool.iter().any(|(_, existing)| existing == sku) {
                    let rank = match meta.liquidity_tier.as_str() {
                        "high" => 2,
                        "medium" => 3,
                        _ => 4,
                    };
                    pool.push((rank, sku.clone()));
                }
            }
        }
        pool.sort_by(|a, b| {
            let ha = hash_range(
                self.seed,
                "bot_focus",
                fnv1a(actor_id.as_bytes()),
                fnv1a(a.1.as_bytes()),
                0,
                i64::MAX,
            );
            let hb = hash_range(
                self.seed,
                "bot_focus",
                fnv1a(actor_id.as_bytes()),
                fnv1a(b.1.as_bytes()),
                0,
                i64::MAX,
            );
            a.0.cmp(&b.0)
                .then_with(|| ha.cmp(&hb))
                .then_with(|| a.1.cmp(&b.1))
        });
        pool.into_iter().take(want).map(|(_, sku)| sku).collect()
    }

    fn bot_capital_for_tier(&self, tier: u8, difficulty: &str, salt: u64) -> i64 {
        let entry = self
            .rules
            .bots
            .capital_tiers
            .iter()
            .find(|tier_cfg| tier_cfg.tier == tier)
            .or_else(|| self.rules.bots.capital_tiers.first());
        let (min, max) = entry.map_or((200_000, 500_000), |cfg| (cfg.min_cents, cfg.max_cents));
        let multiplier = entry
            .and_then(|cfg| cfg.difficulty_multiplier_micro.get(difficulty).copied())
            .map_or(1_000_000, |value| i64::try_from(value).unwrap_or(1_000_000));
        let mid = (min.saturating_add(max)) / 2;
        let scaled_mid = mul_div_sat(mid.max(1), multiplier, 1_000_000).max(1);
        let lower = mul_div_sat(min.max(1), multiplier, 1_000_000).max(1);
        let upper = mul_div_sat(max.max(1), multiplier, 1_000_000).max(lower);
        let variation = hash_range(self.seed, "bot_capital", salt, 0, -1200, 1200);
        let candidate = mul_div_sat(scaled_mid, 10_000 + variation, 10_000);
        candidate.clamp(lower, upper)
    }

    #[allow(clippy::too_many_lines)]
    fn bot_seed_inventory(
        &mut self,
        actor_id: &str,
        archetype: &str,
        focus: &[String],
        goods_budget_cents: i64,
    ) -> (i64, i64) {
        // Returns (market_basis, vault_basis) spent from the goods budget.
        let mut remaining = goods_budget_cents.max(0);
        let mut market_basis = 0i64;
        let mut vault_basis = 0i64;
        let mut rng = StreamRng::derive(self.seed, "bot_goods", fnv1a(actor_id.as_bytes()));
        let mut picks: Vec<String> = focus.to_vec();
        if matches!(archetype, "unboxer_alchemist" | "casual_cohort") {
            let mut containers: Vec<String> = self
                .catalog
                .skus
                .iter()
                .filter(|(_, meta)| meta.stackable && meta.category == "cases_capsules")
                .map(|(sku, _)| sku.clone())
                .collect();
            let mut keys: Vec<String> = self
                .catalog
                .skus
                .iter()
                .filter(|(_, meta)| meta.stackable && meta.category == "keys")
                .map(|(sku, _)| sku.clone())
                .collect();
            containers.sort();
            keys.sort();
            if let Some(sku) =
                containers.get(usize::try_from(rng.below(containers.len() as u64)).unwrap_or(0))
            {
                picks.insert(0, sku.clone());
            }
            if let Some(sku) = keys.get(usize::try_from(rng.below(keys.len() as u64)).unwrap_or(0))
            {
                picks.insert(1.min(picks.len()), sku.clone());
            }
        }
        let mut seen = BTreeSet::new();
        for sku in picks {
            if remaining < 50 {
                break;
            }
            if !seen.insert(sku.clone()) {
                continue;
            }
            let Some(meta) = self.catalog.sku(&sku).cloned() else {
                continue;
            };
            let price = meta.seed_price_cents.max(1);
            if meta.stackable {
                let max_affordable = (remaining / price.max(1)).max(0);
                if max_affordable <= 0 {
                    continue;
                }
                let desired = match archetype {
                    "unboxer_alchemist" if meta.category == "cases_capsules" => 2,
                    "unboxer_alchemist" if meta.category == "keys" => 4,
                    "casual_cohort" => rng.range_i64(2, 6),
                    "market_maker" => rng.range_i64(4, 9),
                    _ => rng.range_i64(1, 4),
                };
                let qty = desired.min(max_affordable).max(1);
                let basis = qty.saturating_mul(price);
                let qty_u64 = u64::try_from(qty).unwrap_or(1);
                if self
                    .mint_stack(actor_id, &sku, qty_u64, basis, "bot_initial", None, None)
                    .is_ok()
                {
                    remaining -= basis;
                    if matches!(meta.category.as_str(), "cases_capsules" | "keys")
                        || matches!(archetype, "collector_fund" | "casual_cohort")
                    {
                        vault_basis = vault_basis.saturating_add(basis);
                    } else {
                        market_basis = market_basis.saturating_add(basis);
                    }
                }
            } else {
                let count = if archetype == "market_maker"
                    || archetype == "collector_fund"
                    || archetype == "whale"
                {
                    2
                } else {
                    1
                };
                let max_affordable = (remaining / price.max(1)).max(0);
                let count = i64::from(count).min(max_affordable).max(0);
                for _ in 0..count {
                    if remaining < price {
                        break;
                    }
                    let min_f = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
                    let max_f = meta
                        .max_float_micro
                        .unwrap_or(1_000_000)
                        .clamp(min_f, 1_000_000);
                    let float_micro = rng
                        .range_i64(min_f, max_f.saturating_add(1))
                        .clamp(0, 1_000_000);
                    let pattern_seed = rng.next_u32();
                    let Ok(id) = self.mint_instance(
                        actor_id,
                        &sku,
                        float_micro,
                        meta.wear.clone(),
                        meta.edition.clone(),
                        price,
                        "bot_initial",
                        None,
                        None,
                    ) else {
                        continue;
                    };
                    remaining -= price;
                    let (tier, label) =
                        crate::vault::pricing::pattern_for(self, &sku, pattern_seed);
                    if let Some(instance) = self.inventory.instances.get_mut(&id) {
                        instance.pattern_seed = Some(pattern_seed);
                        instance.pattern_tier = tier;
                        instance.pattern_label = label;
                    }
                    if archetype == "collector_fund" || archetype == "casual_cohort" {
                        vault_basis = vault_basis.saturating_add(price);
                    } else {
                        market_basis = market_basis.saturating_add(price);
                    }
                }
            }
        }
        (market_basis, vault_basis)
    }

    fn bot_register(
        &mut self,
        seed: &SeedFirm,
        difficulty: &str,
        serial: u64,
        now_ms: i64,
    ) -> String {
        let actor_id = if seed.archetype == "analyst" {
            format!("bot_analyst_{}", seed.id)
        } else {
            format!("bot_{}", seed.id)
        };
        if self.venue_accounts.accounts.contains_key(&actor_id) {
            // Already registered (entrant/re-init safety).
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
        let focus = self.bot_focus_skus(&actor_id, &seed.home_categories, &seed.archetype);
        let (market_basis, vault_basis) =
            self.bot_seed_inventory(&actor_id, &seed.archetype, &focus, goods_budget);
        let goods_basis = market_basis.saturating_add(vault_basis);
        let cash = total_capital.saturating_sub(goods_basis).max(0);
        let (market_pct, vault_pct) = match seed.archetype.as_str() {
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
        let account = self
            .venue_accounts
            .accounts
            .entry(actor_id.clone())
            .or_default();
        account.market_cents = account.market_cents.max(market_cash);
        account.vault_cents = account.vault_cents.max(vault_cash);
        let market_balance = account.market_cents;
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
        };
        let key = bot.id.clone();
        self.bots.bots.insert(key, bot);
        let _ = vault_pct;
        actor_id
    }

    /// Initializes the full bot ecosystem deterministically for the current
    /// difficulty (active profile's difficulty, fallback standard).
    pub fn ensure_bots_initialized(&mut self, now_ms: i64) {
        if self.bots.initialized {
            return;
        }
        self.bots.initialized = true;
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
        self.bots.regime.metrics = super::RegimeMetrics {
            index_value_micros: self.market_index_summary(now_ms).index_value_micros,
            change_24h_bps: self.market_index_summary(now_ms).change_24h_bps,
            breadth_bps: self.market_index_summary(now_ms).breadth_bps,
            volume_gross_cents: self.market_index_summary(now_ms).volume_gross_cents,
            change_7d_bps: self.market_index_summary(now_ms).change_7d_bps,
            ..super::RegimeMetrics::default()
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

    /// Extra helpers for bot actions: mark budget spent and reset on week
    /// rollovers.
    pub(crate) fn bot_roll_week(&mut self, firm_id: &str, now_ms: i64) {
        let week = crate::progression::time::week_index(now_ms);
        let start_values = self
            .bots
            .bots
            .get(firm_id)
            .filter(|bot| bot.week_index != week)
            .map(|bot| {
                let net_worth = self.bot_net_worth_cents(&bot.actor_id);
                (net_worth, bot.external_inflow_cents)
            });
        if let Some((net_worth, external)) = start_values
            && let Some(bot) = self.bots.bots.get_mut(firm_id)
        {
            bot.week_index = week;
            bot.weekly_spent_cents = 0;
            bot.week_start_net_worth_cents = net_worth;
            bot.week_start_external_inflow_cents = external;
        }
    }

    pub(crate) fn bot_charge_budget(&mut self, firm_id: &str, amount_cents: i64) -> bool {
        let Some(bot) = self.bots.bots.get_mut(firm_id) else {
            return false;
        };
        if !bot.is_active() {
            return false;
        }
        if bot.weekly_spent_cents.saturating_add(amount_cents) > bot.weekly_budget_cents {
            return false;
        }
        bot.weekly_spent_cents = bot.weekly_spent_cents.saturating_add(amount_cents);
        true
    }
}

fn seed_firm_from_profile(firm: &crate::world_events::content::FirmProfile) -> SeedFirm {
    SeedFirm {
        id: firm.id.clone(),
        name: firm.name.clone(),
        archetype: firm.archetype.clone(),
        initials: firm.initials.clone(),
        color: firm.avatar_color.clone(),
        home_categories: firm.home_categories.clone(),
        risk_profile: firm.risk_profile.clone(),
        capital_tier: firm.capital_tier.max(1),
    }
}

fn roman_suffix(n: usize) -> &'static str {
    match n {
        2 => "II",
        3 => "III",
        4 => "IV",
        5 => "V",
        _ => "Desk",
    }
}

/// Lightweight balance helper used by views/tests.
impl World {
    /// Venue balances for a bot actor (Market, Vault).
    #[must_use]
    pub fn bot_balances_cents(&self, actor_id: &str) -> (i64, i64) {
        self.venue_accounts
            .accounts
            .get(actor_id)
            .map_or((0, 0), |account| {
                (account.market_cents, account.vault_cents)
            })
    }
}
