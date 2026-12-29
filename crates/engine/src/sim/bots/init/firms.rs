#![allow(clippy::wildcard_imports)]

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;

/// Precomputed tradable-SKU focus pools used when seeding large populations so
/// 1k/2k initialization never rescans/sorts the full catalog per agent.
pub(crate) struct BotFocusPool {
    by_category: BTreeMap<String, Vec<String>>,
    all: Vec<String>,
    pub(crate) containers: Vec<String>,
}

impl BotFocusPool {
    fn from_world(world: &World) -> Self {
        let mut by_category: BTreeMap<String, Vec<(u8, String)>> = BTreeMap::new();
        let mut all: Vec<(u8, String)> = Vec::new();
        let mut containers = Vec::new();
        for (sku, meta) in &world.catalog.skus {
            if !world.is_sku_tradable(sku) {
                continue;
            }
            let rank = match meta.liquidity_tier.as_str() {
                "high" => 0_u8,
                "medium" => 1_u8,
                _ => 2_u8,
            };
            by_category
                .entry(meta.category.clone())
                .or_default()
                .push((rank, sku.clone()));
            all.push((rank, sku.clone()));
            if meta.stackable && meta.category == "cases_capsules" {
                containers.push(sku.clone());
            }
        }
        let finalize = |mut items: Vec<(u8, String)>| -> Vec<String> {
            items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            items.into_iter().map(|(_, sku)| sku).collect()
        };
        let by_category = by_category
            .into_iter()
            .map(|(category, items)| (category, finalize(items)))
            .collect();
        containers.sort();
        Self {
            by_category,
            all: finalize(all),
            containers,
        }
    }
}

fn focus_sku_count(archetype: &str) -> usize {
    match archetype {
        "market_maker" | "flipper" | "sniper" | "collector_fund" | "casual_cohort" => 5,
        "unboxer_alchemist" => 6,
        _ => 4,
    }
}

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
                slug: String::new(),
                tagline: String::new(),
                bio: String::new(),
                strategy_traits: Vec::new(),
                home_categories: analyst.home_categories.clone(),
                risk_profile: "balanced".to_string(),
                capital_tier: 1,
                strategy_style: String::new(),
                risk_tolerance_bps: 0,
                horizon_ticks: 0,
            });
        }
        // Deterministic order by archetype then id keeps JSON/state stable.
        selected.sort_by(|a, b| a.archetype.cmp(&b.archetype).then_with(|| a.id.cmp(&b.id)));
        selected
    }

    pub(crate) fn bot_focus_pool(&self) -> Arc<BotFocusPool> {
        let mut cache = self
            .transient_caches
            .focus_pool
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((catalog, pool)) = cache.as_ref()
            && Arc::ptr_eq(catalog, &self.catalog)
        {
            return Arc::clone(pool);
        }
        let pool = Arc::new(BotFocusPool::from_world(self));
        *cache = Some((Arc::clone(&self.catalog), Arc::clone(&pool)));
        pool
    }

    fn select_focus_candidates(
        &self,
        picks: &mut Vec<String>,
        candidates: &[String],
        want: usize,
        actor_id: &str,
        label: &str,
    ) {
        if candidates.is_empty() || picks.len() >= want {
            return;
        }
        // Sample deterministically from the top-ranked bounded window instead
        // of hashing/sorting the whole catalog for every agent.
        let window_len = candidates.len().min(96);
        let upper = i64::try_from(window_len.saturating_sub(1)).unwrap_or(0);
        let start = usize::try_from(hash_range(
            self.seed,
            "bot_focus_pool",
            fnv1a(actor_id.as_bytes()),
            fnv1a(label.as_bytes()),
            0,
            upper,
        ))
        .unwrap_or(0)
        .min(window_len.saturating_sub(1));
        for step in 0..window_len {
            if picks.len() >= want {
                break;
            }
            let index = (start + step) % window_len;
            let sku = &candidates[index];
            if !picks.iter().any(|existing| existing == sku) {
                picks.push(sku.clone());
            }
        }
    }

    pub(super) fn bot_focus_skus_from_pool(
        &self,
        actor_id: &str,
        home_categories: &[String],
        archetype: &str,
        pool: &BotFocusPool,
        compact: bool,
    ) -> Vec<String> {
        // Generated 1k/2k agents keep a compact two-SKU focus so snapshots and
        // per-tick scans stay bounded; curated founders keep full focus.
        let want = if compact {
            focus_sku_count(archetype).min(2)
        } else {
            focus_sku_count(archetype)
        };
        let mut picks: Vec<String> = Vec::with_capacity(want);
        for category in home_categories {
            if picks.len() >= want {
                break;
            }
            if let Some(candidates) = pool.by_category.get(category) {
                self.select_focus_candidates(&mut picks, candidates, want, actor_id, category);
            }
        }
        if picks.len() < want {
            self.select_focus_candidates(&mut picks, &pool.all, want, actor_id, "all");
        }
        picks
    }

    pub(super) fn bot_focus_skus(
        &self,
        actor_id: &str,
        home_categories: &[String],
        archetype: &str,
    ) -> Vec<String> {
        let want = focus_sku_count(archetype);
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

#[cfg(test)]
mod tests {
    use crate::catalog_index::CatalogIndex;
    use crate::world::initialize_new_world;

    use super::*;

    const T0: i64 = 1_700_006_400_000;

    #[test]
    fn focus_pool_cache_hits_recomputes_on_clone_and_catalog_replacement() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let first = world.bot_focus_pool();
        let second = world.bot_focus_pool();
        assert!(
            Arc::ptr_eq(&first, &second),
            "repeated focus-pool lookups must hit the catalog-keyed cache"
        );

        // Clone resets transient caches; the recomputed pool must be
        // content-identical and world equality must ignore the cache.
        let cold = world.clone();
        assert_eq!(world, cold);
        let cold_pool = cold.bot_focus_pool();
        assert!(!Arc::ptr_eq(&first, &cold_pool));
        assert_eq!(first.all, cold_pool.all);
        assert_eq!(first.by_category, cold_pool.by_category);
        assert_eq!(first.containers, cold_pool.containers);

        // Replacing the catalog allocation invalidates the cached pool.
        world.catalog = Arc::new(CatalogIndex::from_catalog(&catalog));
        let replaced = world.bot_focus_pool();
        assert!(!Arc::ptr_eq(&first, &replaced));
        assert_eq!(replaced.all, first.all);
        assert_eq!(replaced.by_category, first.by_category);
        assert_eq!(replaced.containers, first.containers);

        // The transient cache never leaks into snapshot serialization.
        let snapshot = world.to_snapshot_value().expect("snapshot");
        assert!(snapshot.get("transient_caches").is_none());
        assert!(snapshot.get("focus_pool").is_none());
    }
}
