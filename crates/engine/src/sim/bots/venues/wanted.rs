//! Agent Wanted Board participation: bounded create, fulfill and cancel using
//! real engine operations, owner index and per-tick opportunity queues.

#![allow(clippy::wildcard_imports)]

use super::super::fnv1a_local;
use super::super::scheduler::{BotActionOutcome, BotOpportunityQueues};
use super::*;
use crate::wanted::{
    WantedCriteria, WantedFulfillRequest, WantedStatus, instance_matches_criteria,
    sku_matches_criteria,
};
use domain::enums::TradePlatform;

const WANTED_OWNED_SCAN_LIMIT: usize = 64;
const WANTED_MAX_OPEN_ADS_CREATOR: usize = 5;
const WANTED_MAX_OPEN_ADS_OTHER: usize = 2;

impl World {
    #[allow(clippy::too_many_lines)]
    fn bot_wanted_fulfill(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        now_ms: i64,
    ) -> BotActionOutcome {
        let mut attempted = false;
        for ad in opp.wanted_open_ads.iter().take(32) {
            if ad.status != WantedStatus::Open
                || ad.poster_id == firm.actor_id
                || ad.poster_profile_id.is_some()
                || ad.remaining == 0
                || ad.expires_at_ms <= self.world_time_ms
            {
                continue;
            }
            let tradable = ad
                .criteria
                .sku
                .as_deref()
                .is_none_or(|sku| self.is_sku_tradable(sku));
            if !tradable {
                continue;
            }
            let stack_path = !ad.criteria.requires_unique()
                && ad
                    .criteria
                    .sku
                    .as_deref()
                    .and_then(|sku| self.catalog.sku(sku))
                    .is_some_and(|meta| meta.stackable);
            if stack_path {
                let mut stacks: Vec<(String, u64)> =
                    if let Some(ids) = self.visible_indexed_owned_stack_ids(&firm.actor_id) {
                        ids.take(WANTED_OWNED_SCAN_LIMIT)
                            .filter_map(|id| self.inventory.stacks.get(id))
                            .filter(|stack| {
                                stack.qty > 0
                                    && !stack.is_collateral()
                                    && !stack
                                        .is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                                    && self.is_sku_tradable(&stack.sku)
                                    && sku_matches_criteria(self, &stack.sku, &ad.criteria)
                            })
                            .map(|stack| (stack.sku.clone(), stack.qty))
                            .collect()
                    } else {
                        Vec::new()
                    };
                stacks.sort();
                let Some((sku, owned_qty)) = stacks.first().cloned() else {
                    continue;
                };
                let needed = if ad.partial_fill {
                    ad.remaining.min(owned_qty).max(1)
                } else {
                    ad.remaining
                };
                if owned_qty < needed {
                    continue;
                }
                let request = WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![StackLine { sku, qty: needed }],
                };
                attempted = true;
                if self
                    .fulfill_wanted_ad_as(&firm.actor_id, &ad.id, &request, now_ms)
                    .is_ok()
                {
                    let _ = crate::progression::armory::earn_armory_xp(
                        self,
                        &firm.actor_id,
                        "trade",
                        crate::progression::armory::XP_VAULT_TRADE,
                        now_ms,
                    );
                    return BotActionOutcome::Success;
                }
            } else {
                let mut ids: Vec<String> = if let Some(index_ids) =
                    self.visible_indexed_owned_instance_ids(&firm.actor_id)
                {
                    index_ids
                        .take(WANTED_OWNED_SCAN_LIMIT)
                        .filter_map(|id| self.inventory.instances.get(id))
                        .filter(|instance| {
                            instance.owner_id == firm.actor_id
                                && !instance.is_escrowed()
                                && !instance
                                    .is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                                && instance_matches_criteria(self, instance, &ad.criteria)
                        })
                        .map(|instance| instance.id.clone())
                        .collect()
                } else {
                    Vec::new()
                };
                ids.sort();
                let available = u64::try_from(ids.len()).unwrap_or(0);
                let needed = if ad.partial_fill {
                    ad.remaining.min(available).max(1)
                } else {
                    ad.remaining
                };
                if available < needed || needed == 0 {
                    continue;
                }
                ids.truncate(usize::try_from(needed).unwrap_or(usize::MAX));
                let request = WantedFulfillRequest {
                    instance_ids: ids,
                    stacks: Vec::new(),
                };
                attempted = true;
                if self
                    .fulfill_wanted_ad_as(&firm.actor_id, &ad.id, &request, now_ms)
                    .is_ok()
                {
                    let _ = crate::progression::armory::earn_armory_xp(
                        self,
                        &firm.actor_id,
                        "trade",
                        crate::progression::armory::XP_VAULT_TRADE,
                        now_ms,
                    );
                    return BotActionOutcome::Success;
                }
            }
        }
        if attempted {
            BotActionOutcome::Failed
        } else {
            BotActionOutcome::Skipped
        }
    }

    fn bot_wanted_create(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        now_ms: i64,
    ) -> BotActionOutcome {
        let own_open = opp
            .wanted_open_ads
            .iter()
            .filter(|ad| ad.poster_id == firm.actor_id && ad.status == WantedStatus::Open)
            .count();
        let limit = if matches!(
            firm.archetype.as_str(),
            "collector_fund" | "whale" | "flipper"
        ) {
            WANTED_MAX_OPEN_ADS_CREATOR
        } else {
            WANTED_MAX_OPEN_ADS_OTHER
        };
        if own_open >= limit {
            return BotActionOutcome::Skipped;
        }
        let mut candidates: Vec<String> = firm
            .focus_skus
            .iter()
            .chain(opp.hot_skus.iter())
            .chain(opp.gap_skus.iter())
            .filter(|sku| {
                self.is_sku_tradable(sku)
                    && self.catalog.sku(sku).is_some_and(|meta| meta.stackable)
            })
            .cloned()
            .collect();
        candidates.sort();
        candidates.dedup();
        candidates.sort_by_key(|sku| (self.sku_fvm_cents(sku), sku.clone()));
        for sku in candidates.into_iter().take(4) {
            let fair = self.sku_fvm_cents(&sku).max(1);
            let price = mul_div_sat(fair, 10_400, 10_000).max(1);
            let criteria = WantedCriteria {
                sku: Some(sku),
                ..WantedCriteria::default()
            };
            if self.bot_create_wanted_criteria(
                &firm.id,
                &criteria,
                1,
                price,
                "Agent wanted",
                now_ms,
            ) {
                return BotActionOutcome::Success;
            }
        }
        BotActionOutcome::Skipped
    }

    fn bot_wanted_cancel(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        now_ms: i64,
    ) -> Option<BotActionOutcome> {
        let tick_ms = self.rules.tick_ms.max(1);
        let min_age_ms = tick_ms.saturating_mul(12);
        let mut ids: Vec<String> = opp
            .wanted_open_ads
            .iter()
            .filter(|ad| {
                ad.poster_id == firm.actor_id
                    && ad.status == WantedStatus::Open
                    && ad.title == "Agent wanted"
                    && now_ms.saturating_sub(ad.created_at_ms) >= min_age_ms
            })
            .map(|ad| ad.id.clone())
            .collect();
        ids.sort();
        if let Some(ad_id) = ids.into_iter().take(2).next() {
            let refund = self
                .wanted
                .ads
                .get(&ad_id)
                .map_or(0, |ad| ad.escrow_remaining_cents.max(0));
            return Some(
                match self.cancel_actor_wanted_ad(&firm.actor_id, &ad_id, now_ms) {
                    Ok(_) => {
                        self.bot_refund_budget(&firm.id, refund);
                        BotActionOutcome::Success
                    }
                    Err(_) => BotActionOutcome::Failed,
                },
            );
        }
        None
    }

    pub(crate) fn bot_wanted_venue_action(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !firm.is_active() {
            return BotActionOutcome::Skipped;
        }
        let round = tick_index
            .wrapping_div(48)
            .wrapping_add(fnv1a_local(firm.id.as_bytes()));
        let phase = round.wrapping_rem(3);
        if phase == 2
            && let Some(outcome) = self.bot_wanted_cancel(firm, opp, now_ms)
        {
            return outcome;
        }
        if phase != 0 {
            let fulfill = self.bot_wanted_fulfill(firm, opp, now_ms);
            if fulfill == BotActionOutcome::Success {
                return fulfill;
            }
        }
        // Collector funds own richer targeted Wanted demand in their primary
        // Market strategy; the Wanted venue only creates generic ads for other
        // archetypes so the two paths never compete for the open-ad cap.
        let creator = matches!(
            firm.archetype.as_str(),
            "whale" | "flipper" | "casual_cohort"
        );
        if creator && matches!(phase, 0 | 2) {
            let created = self.bot_wanted_create(firm, opp, now_ms);
            if created != BotActionOutcome::Skipped {
                return created;
            }
        }
        if phase == 0 {
            let fulfill = self.bot_wanted_fulfill(firm, opp, now_ms);
            if fulfill != BotActionOutcome::Skipped {
                return fulfill;
            }
        }
        if creator {
            return self.bot_wanted_create(firm, opp, now_ms);
        }
        if let Some(outcome) = self.bot_wanted_cancel(firm, opp, now_ms) {
            return outcome;
        }
        BotActionOutcome::Skipped
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};

    use super::*;
    use crate::wanted::WantedAdRequest;
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;

    fn load_enabled_world() -> World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("read catalog");
        let catalog = parse_catalog(&catalog_text).expect("catalog parses");
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let mut content = parse_content(&documents).expect("content parses");
        let mut config = content.config.clone();
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = [
            "market_maker",
            "flipper",
            "sniper",
            "collector_fund",
            "whale",
            "casual_cohort",
            "unboxer_alchemist",
            "analyst",
        ]
        .into_iter()
        .map(|archetype| (archetype.to_string(), 2_u32))
        .collect();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 64;
        config.simulation.population.max_archived = 64;
        content.config = config.clone();
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    #[test]
    fn wanted_cancel_refunds_weekly_budget_and_vault_escrow() {
        let mut world = load_enabled_world();
        let firm_id = world
            .bots
            .bots
            .values()
            .find(|bot| bot.is_active())
            .map(|bot| bot.id.clone())
            .expect("active bot");
        if let Some(bot) = world.bots.bots.get_mut(&firm_id) {
            bot.weekly_spent_cents = 0;
            bot.weekly_budget_cents = 1_000_000_000;
        }
        let firm = world.bots.bots.get(&firm_id).expect("firm").clone();
        let sku = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
            .min_by_key(|(_, meta)| meta.seed_price_cents)
            .map(|(sku, _)| sku.clone())
            .expect("stackable sku");
        let price = mul_div_sat(world.sku_fvm_cents(&sku).max(1), 10_200, 10_000).max(1);
        let vault_before = world.venue_balance(&firm.actor_id, Wallet::Vault);
        let criteria = WantedCriteria {
            sku: Some(sku),
            ..WantedCriteria::default()
        };
        assert!(world.bot_create_wanted_criteria(
            &firm.id,
            &criteria,
            1,
            price,
            "Agent wanted",
            T0,
        ));
        let ad = world
            .wanted
            .ads
            .values()
            .find(|ad| ad.poster_id == firm.actor_id && ad.status == WantedStatus::Open)
            .cloned()
            .expect("created wanted ad");
        assert_eq!(ad.escrow_remaining_cents, price);
        assert_eq!(
            world
                .bots
                .bots
                .get(&firm_id)
                .expect("firm")
                .weekly_spent_cents,
            price
        );
        let cancel_now = T0 + world.rules.tick_ms.max(1).saturating_mul(12);
        let opp = BotOpportunityQueues {
            wanted_open_ads: vec![ad.clone()],
            ..BotOpportunityQueues::default()
        };
        assert_eq!(
            world.bot_wanted_cancel(&firm, &opp, cancel_now),
            Some(BotActionOutcome::Success)
        );
        let stored = world.wanted.ads.get(&ad.id).expect("stored ad");
        assert_eq!(stored.status, WantedStatus::Cancelled);
        assert_eq!(stored.escrow_remaining_cents, 0);
        assert_eq!(
            world
                .bots
                .bots
                .get(&firm_id)
                .expect("firm")
                .weekly_spent_cents,
            0,
            "cancel must refund the weekly budget charge"
        );
        assert_eq!(
            world.venue_balance(&firm.actor_id, Wallet::Vault),
            vault_before,
            "cancel must return the Vault escrow to the original balance"
        );
    }

    #[test]
    fn wanted_fulfill_honors_hidden_owner_index_until_cleared() {
        let mut world = load_enabled_world();
        let active: Vec<BotFirm> = world
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active())
            .cloned()
            .collect();
        assert!(active.len() >= 2, "need two active firms");
        let seller = active[0].clone();
        let poster = active
            .iter()
            .find(|bot| bot.actor_id != seller.actor_id)
            .cloned()
            .expect("distinct poster firm");
        let sku = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
            .min_by_key(|(_, meta)| meta.seed_price_cents)
            .map(|(sku, _)| sku.clone())
            .expect("stackable sku");
        world
            .mint_stack(&seller.actor_id, &sku, 1, 100, "test", None, None)
            .expect("mint wanted stack");
        let ad = world
            .create_actor_wanted_ad(
                &poster.actor_id,
                &WantedAdRequest {
                    criteria: WantedCriteria {
                        sku: Some(sku),
                        ..WantedCriteria::default()
                    },
                    quantity: 1,
                    price_per_unit_cents: 1,
                    ..WantedAdRequest::default()
                },
                T0,
            )
            .expect("poster wanted ad");
        world.inventory.ensure_owner_index();
        world.inventory.owner_index_hidden = true;
        let opp = BotOpportunityQueues {
            wanted_open_ads: vec![ad.clone()],
            ..BotOpportunityQueues::default()
        };
        assert_eq!(
            world.bot_wanted_fulfill(&seller, &opp, T0),
            BotActionOutcome::Skipped,
            "hidden index must make the legacy index-presence branch skip fulfillment"
        );
        assert_eq!(
            world.wanted.ads.get(&ad.id).expect("ad").remaining,
            1,
            "hidden-index skip must not consume the wanted ad"
        );

        world.inventory.ensure_owner_index();
        assert_eq!(
            world.bot_wanted_fulfill(&seller, &opp, T0),
            BotActionOutcome::Success,
            "cleared index must allow fulfillment as legacy indexed state"
        );
        assert_eq!(world.wanted.ads.get(&ad.id).expect("ad").remaining, 0);
    }
}
