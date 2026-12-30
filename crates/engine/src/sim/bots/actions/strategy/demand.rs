#![allow(clippy::wildcard_imports)]

use super::*;

/// Maximum wanted ads the collector keeps open.
const COLLECTOR_MAX_OPEN_WANTED: usize = 5;
/// Maximum open targeted buy orders a whale keeps.
const WHALE_MAX_OPEN_TARGET_ORDERS: usize = 3;

#[derive(Debug, Clone)]
struct DemandTarget {
    sku: String,
    criteria: WantedCriteria,
    premium_bps: i64,
    title: String,
    goal: &'static str,
}

impl World {
    fn bot_collection_target(
        &self,
        firm: &BotFirm,
        owned_skus: &[String],
        hot: &[String],
        tick: u64,
    ) -> Option<(String, String)> {
        let mut owned_collections: BTreeSet<String> = BTreeSet::new();
        let mut owned_by_collection: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for sku in owned_skus {
            if let Some(meta) = self.catalog.sku(sku)
                && let Some(collection) = &meta.collection
            {
                if self.catalog.skus_in_collection(collection).len() >= 2 {
                    owned_collections.insert(collection.clone());
                }
                owned_by_collection
                    .entry(collection.clone())
                    .or_default()
                    .insert(sku.clone());
            }
        }
        let mut collections = owned_collections;
        if collections.is_empty() {
            for sku in firm.focus_skus.iter().chain(hot.iter()).take(8) {
                if let Some(meta) = self.catalog.sku(sku)
                    && let Some(collection) = &meta.collection
                {
                    collections.insert(collection.clone());
                }
            }
        }
        if collections.is_empty() {
            return None;
        }
        let list: Vec<String> = collections.into_iter().collect();
        let mix = domain::rng::splitmix64(
            self.seed ^ fnv1a_local(firm.id.as_bytes()) ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        let start = usize::try_from(mix % u64::try_from(list.len()).unwrap_or(1)).unwrap_or(0);
        for offset in 0..list.len().min(16) {
            let collection = &list[(start + offset) % list.len()];
            let pool = self.catalog.skus_in_collection(collection);
            if pool.is_empty() {
                continue;
            }
            let owned_set = owned_by_collection
                .get(collection)
                .cloned()
                .unwrap_or_default();
            let pstart = usize::try_from(
                domain::rng::splitmix64(mix ^ fnv1a_local(collection.as_bytes()))
                    % u64::try_from(pool.len()).unwrap_or(1),
            )
            .unwrap_or(0);
            for step in 0..pool.len().min(64) {
                let sku = &pool[(pstart + step) % pool.len()];
                if owned_set.contains(sku) {
                    continue;
                }
                if self.catalog.sku(sku).is_some() && self.is_sku_tradable(sku) {
                    return Some((sku.clone(), collection.clone()));
                }
            }
        }
        None
    }

    fn bot_rare_craft_target(
        &self,
        firm: &BotFirm,
        hot: &[String],
        owned_skus: &[String],
        tick: u64,
    ) -> Option<(String, WantedCriteria)> {
        let mut candidates: Vec<String> = Vec::new();
        let mut seen = BTreeSet::new();
        for sku in firm
            .focus_skus
            .iter()
            .chain(hot.iter())
            .chain(owned_skus.iter())
        {
            if candidates.len() >= 8 {
                break;
            }
            if self.is_sku_tradable(sku)
                && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
                && seen.insert(sku.clone())
            {
                candidates.push(sku.clone());
            }
        }
        if candidates.is_empty() {
            let categories = ["knives", "gloves", "rifles", "pistols"];
            let mix = domain::rng::splitmix64(
                self.seed
                    ^ fnv1a_local(firm.id.as_bytes())
                    ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            );
            for category in categories {
                let pool = self.catalog.skus_in_category(category);
                if pool.is_empty() {
                    continue;
                }
                let start = usize::try_from(
                    domain::rng::splitmix64(mix ^ fnv1a_local(category.as_bytes()))
                        % u64::try_from(pool.len()).unwrap_or(1),
                )
                .unwrap_or(0);
                for step in 0..pool.len().min(16) {
                    let sku = &pool[(start + step) % pool.len()];
                    if self.is_sku_tradable(sku)
                        && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
                    {
                        if seen.insert(sku.clone()) {
                            candidates.push(sku.clone());
                        }
                        break;
                    }
                }
                if candidates.len() >= 4 {
                    break;
                }
            }
        }
        let sku = candidates.into_iter().next()?;
        let meta = self.catalog.sku(&sku)?.clone();
        let base = self.catalog.base(&meta.base_id);
        let phase = meta
            .phase
            .as_deref()
            .or_else(|| base.and_then(|value| value.phase.as_deref()));
        let mut criteria = WantedCriteria {
            sku: Some(sku.clone()),
            ..WantedCriteria::default()
        };
        let phased = phase.and_then(pattern_from_phase);
        if let Some((Some(tier), _)) = phased {
            criteria.pattern_tier = Some(tier);
        } else {
            let pattern = base
                .and_then(|value| value.pattern.as_deref())
                .unwrap_or("");
            let name = base.map_or("", |value| value.name.as_str());
            let known = if phased.is_some() {
                None
            } else if pattern.contains("Doppler") || name.contains("Doppler") {
                Some("ruby")
            } else if pattern.contains("Case Hardened") || name.contains("Case Hardened") {
                Some("blue_gem")
            } else if pattern.contains("Fade") || name.contains("Fade") {
                Some("fade")
            } else if pattern.contains("Crimson Web") || name.contains("Crimson Web") {
                Some("crimson_web")
            } else {
                None
            };
            if let Some(tier) = known {
                criteria.pattern_tier = Some(tier.to_string());
            } else {
                let min = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
                let max = meta
                    .max_float_micro
                    .unwrap_or(1_000_000)
                    .clamp(min, 1_000_000);
                let span = max.saturating_sub(min);
                let low = min.saturating_add(mul_div_sat(span, 2_000, 10_000));
                criteria.float_max_micro = Some(low.clamp(0, 1_000_000));
            }
        }
        Some((sku, criteria))
    }

    fn bot_booster_target(
        &self,
        firm: &BotFirm,
        hot: &[String],
        owned_skus: &[String],
        tick: u64,
    ) -> Option<String> {
        for sku in firm
            .focus_skus
            .iter()
            .chain(hot.iter())
            .chain(owned_skus.iter())
        {
            if self.catalog.container_by_sku(sku).is_some() {
                return Some(sku.clone());
            }
        }
        let containers = self.catalog.container_sku_ids();
        if containers.is_empty() {
            return None;
        }
        let mix = domain::rng::splitmix64(
            self.seed ^ fnv1a_local(firm.id.as_bytes()) ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        let start =
            usize::try_from(mix % u64::try_from(containers.len()).unwrap_or(1)).unwrap_or(0);
        for step in 0..containers.len().min(8) {
            let sku = &containers[(start + step) % containers.len()];
            if self.catalog.container_by_sku(sku).is_some() {
                return Some(sku.clone());
            }
        }
        None
    }

    #[allow(clippy::too_many_lines)]
    fn bot_demand_targets(
        &self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        include_criteria_goals: bool,
    ) -> Vec<DemandTarget> {
        let owned_skus = self.bot_owned_skus_bounded(&firm.actor_id, 48);
        let mut targets = Vec::new();
        let desired_premium = 11_000 + i64::from(firm.capital_tier) * 150;

        // Preserve the original collector priority: visible focus/hot unique.
        let generic = firm
            .focus_skus
            .iter()
            .find(|sku| {
                self.is_sku_tradable(sku)
                    && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
            })
            .or_else(|| {
                hot.iter().find(|sku| {
                    self.is_sku_tradable(sku)
                        && self.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
                })
            })
            .cloned();
        let mut generic_with_souvenir = false;
        if let Some(sku) = generic {
            let mut criteria = WantedCriteria {
                sku: Some(sku.clone()),
                ..WantedCriteria::default()
            };
            if self
                .catalog
                .sku(&sku)
                .is_some_and(|meta| meta.edition.as_deref() == Some("souvenir"))
            {
                criteria.edition = Some("souvenir".to_string());
                generic_with_souvenir = true;
            }
            targets.push(DemandTarget {
                sku,
                criteria,
                premium_bps: desired_premium,
                title: "Collector wanted".to_string(),
                goal: "focus",
            });
        }

        if include_criteria_goals {
            // Focus/hot booster containers get demand before random samples.
            let focus_container = firm
                .focus_skus
                .iter()
                .chain(hot.iter())
                .find(|sku| self.catalog.container_by_sku(sku).is_some())
                .cloned();
            if let Some(sku) = focus_container {
                targets.push(DemandTarget {
                    sku: sku.clone(),
                    criteria: WantedCriteria {
                        sku: Some(sku),
                        ..WantedCriteria::default()
                    },
                    premium_bps: 9_700,
                    title: "Booster pack demand".to_string(),
                    goal: "booster",
                });
            }

            // Souvenir demand: visible souvenir first, else bounded sample.
            if !generic_with_souvenir {
                let explicit_souvenir = firm
                    .focus_skus
                    .iter()
                    .chain(hot.iter())
                    .chain(owned_skus.iter())
                    .find(|sku| {
                        self.is_sku_tradable(sku)
                            && self
                                .catalog
                                .sku(sku)
                                .is_some_and(|meta| meta.edition.as_deref() == Some("souvenir"))
                    })
                    .cloned();
                let souvenir = explicit_souvenir.or_else(|| {
                    let pool = self.catalog.tradable_skus_in_edition("souvenir");
                    if pool.is_empty() {
                        return None;
                    }
                    let mix = domain::rng::splitmix64(
                        self.seed
                            ^ fnv1a_local(firm.id.as_bytes())
                            ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
                    );
                    let index =
                        usize::try_from(mix % u64::try_from(pool.len()).unwrap_or(1)).unwrap_or(0);
                    pool.get(index).cloned()
                });
                if let Some(sku) = souvenir
                    && !targets.iter().any(|target| target.sku == sku)
                {
                    targets.push(DemandTarget {
                        sku: sku.clone(),
                        criteria: WantedCriteria {
                            sku: Some(sku),
                            edition: Some("souvenir".to_string()),
                            ..WantedCriteria::default()
                        },
                        premium_bps: 11_800 + i64::from(firm.capital_tier) * 150,
                        title: "Souvenir demand".to_string(),
                        goal: "souvenir",
                    });
                }
            }

            // Collection completion: missing SKU from an owned/focus collection.
            if let Some((sku, _collection)) =
                self.bot_collection_target(firm, &owned_skus, hot, tick)
                && !targets.iter().any(|target| target.sku == sku)
            {
                targets.push(DemandTarget {
                    sku: sku.clone(),
                    criteria: WantedCriteria {
                        sku: Some(sku),
                        ..WantedCriteria::default()
                    },
                    premium_bps: 11_300 + i64::from(firm.capital_tier) * 150,
                    title: "Collection completion".to_string(),
                    goal: "collection",
                });
            }

            // Rare craft / pattern / low-float demand.
            if let Some((sku, criteria)) = self.bot_rare_craft_target(firm, hot, &owned_skus, tick)
                && !targets
                    .iter()
                    .any(|target| target.sku == sku && target.goal == "rare_craft")
            {
                targets.push(DemandTarget {
                    sku,
                    criteria,
                    premium_bps: 11_900 + i64::from(firm.capital_tier) * 200,
                    title: "Rare craft demand".to_string(),
                    goal: "rare_craft",
                });
            }

            // Sampled booster/container demand when none was in focus/hot.
            if !targets.iter().any(|target| target.goal == "booster")
                && let Some(sku) = self.bot_booster_target(firm, hot, &owned_skus, tick)
            {
                targets.push(DemandTarget {
                    sku: sku.clone(),
                    criteria: WantedCriteria {
                        sku: Some(sku),
                        ..WantedCriteria::default()
                    },
                    premium_bps: 9_700,
                    title: "Booster pack demand".to_string(),
                    goal: "booster",
                });
            }
        }
        targets
    }

    /// Collector targeted demand: bounded wanted ads across focus, souvenir,
    /// collection completion, rare crafts and booster/containers, funded from
    /// the firm's own budget and Vault wallet and capped promo-aware.
    pub(crate) fn bot_collector_targeted_demand(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) -> bool {
        let mut open_ads: Vec<(String, String)> = self
            .wanted
            .ads
            .values()
            .filter(|ad| ad.poster_id == firm.actor_id && ad.status == WantedStatus::Open)
            .map(|ad| {
                (
                    ad.criteria.sku.clone().unwrap_or_default(),
                    ad.title.clone(),
                )
            })
            .collect();
        let max_ads = if self.rules.simulation.agent_models.enabled {
            let profile = self.bot_behavior_profile(firm);
            COLLECTOR_MAX_OPEN_WANTED.min(usize::from(profile.attention_limit).max(1))
        } else {
            COLLECTOR_MAX_OPEN_WANTED
        };
        if open_ads.len() >= max_ads {
            return false;
        }
        let targets = self.bot_demand_targets(firm, hot, tick, true);
        let mut created = 0usize;
        let mut any = false;
        for target in targets {
            if created >= 2 || open_ads.len() >= max_ads {
                break;
            }
            if open_ads.iter().any(|(sku, title)| {
                title == &target.title || (target.goal == "focus" && sku == &target.sku)
            }) {
                continue;
            }
            let price = self.bot_target_price_cents(firm, &target.sku, target.premium_bps);
            if price <= 0 {
                continue;
            }
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let vault_cash = self.venue_balance(&firm.actor_id, Wallet::Vault);
            if remaining < price || vault_cash < price {
                continue;
            }
            if self.bot_create_wanted_criteria(
                &firm.id,
                &target.criteria,
                1,
                price,
                &target.title,
                now_ms,
            ) {
                created += 1;
                any = true;
                open_ads.push((target.sku.clone(), target.title.clone()));
            }
        }
        any
    }

    /// Collector specialist duplicate disposal: lists bounded excess
    /// specialist stacks on the Market at fee-aware targets (one listing per
    /// tick), respecting locks, collateral and existing sell orders.
    pub(crate) fn bot_collector_trim_duplicates(&mut self, firm: &BotFirm, now_ms: i64) -> usize {
        let open_sells = self.bot_open_order_skus(&firm.actor_id, OrderSide::Sell);
        let stacks = self.bot_owned_unlocked_stacks_bounded(&firm.actor_id, 10);
        for stack in stacks {
            if open_sells.contains(&stack.sku) || !self.is_sku_tradable(&stack.sku) {
                continue;
            }
            let Some(meta) = self.catalog.sku(&stack.sku) else {
                continue;
            };
            if !matches!(
                meta.category.as_str(),
                "stickers" | "cases_capsules" | "charms" | "agents" | "collectibles" | "keys"
            ) {
                continue;
            }
            let keep = if self.bot_finite_supply(&stack.sku) {
                2
            } else {
                3
            };
            if stack.qty <= keep {
                continue;
            }
            let qty = (stack.qty - keep).clamp(1, 2);
            let fvm = self.sku_fvm_cents(&stack.sku).max(1);
            let prorated_basis =
                Self::bot_prorated_basis_cents(stack.cost_basis_total_cents, qty, stack.qty);
            let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, prorated_basis);
            let desired = self
                .bot_model_quote(firm, &stack.sku, stack.qty, 6, now_ms, 0)
                .map_or_else(|| mul_div_sat(fvm, 10_400, 10_000), |model| model.ask_cents)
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
                return 1;
            }
        }
        0
    }

    /// Whale targeted demand: deterministic resting Market bids on
    /// souvenir/collection/rare/booster targets within finite Market cash,
    /// weekly budget and open-order caps; promo-aware capped and never
    /// crossing its own asks (engine self-match guard applies).
    pub(crate) fn bot_whale_targeted_demand(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) -> bool {
        if self.bot_open_order_count(&firm.actor_id, Some(OrderSide::Buy))
            >= WHALE_MAX_OPEN_TARGET_ORDERS
        {
            return false;
        }
        let open_buys = self.bot_open_order_skus(&firm.actor_id, OrderSide::Buy);
        let targets = self.bot_demand_targets(firm, hot, tick, true);
        for target in targets {
            if open_buys.contains(&target.sku) {
                continue;
            }
            let fvm = self.sku_fvm_cents(&target.sku).max(1);
            let mut premium = if target.goal == "booster" {
                9_800
            } else if target.goal == "souvenir" {
                10_200 + i64::from(firm.capital_tier) * 100
            } else if target.goal == "rare_craft" {
                10_100 + i64::from(firm.capital_tier) * 100
            } else {
                9_900 + i64::from(firm.capital_tier) * 100
            };
            if self.bot_finite_supply(&target.sku) && target.goal != "booster" {
                premium += self.bot_scarcity_premium_bps(&target.sku);
            }
            let fair = self
                .bot_model_quote(firm, &target.sku, 0, 2, now_ms, 0)
                .map_or(fvm, |model| model.fair_cents.max(1));
            let price = mul_div_sat(fair, premium, 10_000).max(1);
            let price = self.bot_promo_aware_max_buy_price(&target.sku, price);
            if price <= 0 {
                continue;
            }
            let qty = 1u64;
            let notional = price.saturating_mul(i64::try_from(qty).unwrap_or(1));
            let remaining = self.bot_budget_remaining_fresh(&firm.id, now_ms);
            let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
            if remaining < notional || cash < notional {
                continue;
            }
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: target.sku.clone(),
                price_cents: Some(price),
                qty: i64::try_from(qty).unwrap_or(1),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                return true;
            }
        }
        false
    }
}
