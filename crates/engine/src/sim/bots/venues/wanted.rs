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
                    if let Some(ids) = self.indexed_owned_stack_ids(&firm.actor_id) {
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
                let mut ids: Vec<String> =
                    if let Some(index_ids) = self.indexed_owned_instance_ids(&firm.actor_id) {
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
            return Some(
                match self.cancel_actor_wanted_ad(&firm.actor_id, &ad_id, now_ms) {
                    Ok(_) => BotActionOutcome::Success,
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
