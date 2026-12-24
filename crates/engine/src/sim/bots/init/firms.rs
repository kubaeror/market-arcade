#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    pub(super) fn bots_seed_firms_for_difficulty(&self, difficulty: &str) -> Vec<SeedFirm> {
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

    pub(super) fn bot_focus_skus(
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
            .filter(|(id, meta)| {
                self.is_sku_tradable(id)
                    && (home_categories.is_empty()
                        || home_categories.iter().any(|cat| cat == &meta.category))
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
                if !self.is_sku_tradable(sku) {
                    continue;
                }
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

    pub(super) fn bot_capital_for_tier(&self, tier: u8, difficulty: &str, salt: u64) -> i64 {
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
}
