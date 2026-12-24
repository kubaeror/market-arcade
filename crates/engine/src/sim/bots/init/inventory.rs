#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn bot_seed_inventory(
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
                .filter(|(sku, meta)| {
                    meta.stackable && meta.category == "cases_capsules" && self.is_sku_tradable(sku)
                })
                .map(|(sku, _)| sku.clone())
                .collect();
            let mut keys: Vec<String> = self
                .catalog
                .skus
                .iter()
                .filter(|(sku, meta)| {
                    meta.stackable && meta.category == "keys" && self.is_sku_tradable(sku)
                })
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
            if !self.is_sku_tradable(&sku) || !seen.insert(sku.clone()) {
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
                let mut seen_attrs: std::collections::BTreeSet<(i64, u32)> =
                    std::collections::BTreeSet::new();
                for _ in 0..count {
                    if remaining < price {
                        break;
                    }
                    let (float_micro, pattern_seed) =
                        crate::vault::floats::draw_unique_float_attributes(
                            &mut rng,
                            meta.min_float_micro,
                            meta.max_float_micro,
                            meta.wear.as_deref(),
                            |float, seed| seen_attrs.contains(&(float, seed)),
                        );
                    seen_attrs.insert((float_micro, pattern_seed));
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

    pub(super) fn bot_existing_inventory_basis(&self, actor_id: &str) -> i64 {
        let mut total = 0i64;
        for instance in self.inventory.instances.values() {
            if instance.owner_id == actor_id {
                total = total.saturating_add(instance.cost_basis_cents.max(0));
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == actor_id && stack.qty > 0 {
                total = total.saturating_add(stack.cost_basis_total_cents.max(0));
            }
        }
        total
    }

    pub(super) fn bot_seeded_partner_actor(&self, archetype: &str) -> Option<String> {
        let candidate = match archetype {
            "collector_fund" => "bot_collector",
            "flipper" => "bot_flipper",
            "whale" => "bot_whale",
            "sniper" => "bot_sniper",
            _ => return None,
        };
        if self.venue_accounts.accounts.contains_key(candidate)
            && !self.bots.bots.values().any(|bot| bot.actor_id == candidate)
        {
            Some(candidate.to_string())
        } else {
            None
        }
    }
}
