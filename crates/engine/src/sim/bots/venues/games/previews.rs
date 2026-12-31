use std::collections::BTreeMap;

use domain::rng::splitmix64;

use super::super::super::{BotFirm, fnv1a_local};
use super::types::{CASE_SCAN_LIMIT, GameDemandAction};
use crate::games::{UpgradeRequest, UpgradeStackInput};
use crate::items::containers::ContainerOpenRequest;
use crate::items::stickers::{StickerCraftRequest, StickerLineRequest, StickerScrapeRequest};
use crate::items::tradeup::TradeUpRequest;
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
    pub(super) fn demand_attention_bonus(&self, firm: &BotFirm, skus: &[String]) -> i64 {
        let now = self.world_time_ms;
        let mut bonus = 0_i64;
        let any_boom = self
            .world_events
            .active_booms
            .iter()
            .any(|boom| boom.is_active_at(now));
        let any_promo = self.vault.promos.iter().any(|promo| promo.is_active(now));
        for sku in skus {
            let focus = firm.focus_skus.iter().any(|focus_sku| focus_sku == sku);
            let hot = self.bots.hot_skus.iter().any(|hot_sku| hot_sku == sku);
            let promo = self
                .vault
                .promos
                .iter()
                .any(|promo| promo.is_active(now) && promo.sku == *sku);
            let boom = self
                .world_events
                .active_booms
                .iter()
                .any(|boom| boom.is_active_at(now) && boom.targets.iter().any(|t| t == sku));
            if focus || hot || promo || boom {
                bonus = bonus.saturating_add(900);
            }
            if promo {
                bonus = bonus.saturating_add(600);
            }
            if boom {
                bonus = bonus.saturating_add(600);
            }
            let pressure = self.fundamental_pressure_bps(sku);
            bonus = bonus.saturating_add((pressure / 4).clamp(-500, 500));
        }
        if bonus == 0 && !skus.is_empty() && (any_boom || any_promo) {
            bonus = 250;
        }
        bonus
    }

    pub(super) fn demand_best_case(
        &self,
        firm: &BotFirm,
        action: GameDemandAction,
        tick: u64,
    ) -> Option<(String, i64, i64)> {
        if !self.games_catalog.is_available() {
            return None;
        }
        let cfg = &self.rules.simulation.game_demand;
        let max_price = cfg.max_spend_per_action_cents.max(1);
        let mut best: Option<(i64, String, i64, i64)> = None;
        for (offset, case) in self
            .games_catalog
            .cases()
            .iter()
            .take(CASE_SCAN_LIMIT)
            .enumerate()
        {
            if !self.games_catalog.case_availability(self, case).available
                || case.price_cents <= 0
                || case.price_cents > max_price
            {
                continue;
            }
            let Ok(economics) = self.games_catalog.live_case_economics(self, case) else {
                continue;
            };
            let drop_skus: Vec<String> = case
                .drop_table
                .iter()
                .map(|entry| entry.sku.clone())
                .collect();
            let mut attention = self.demand_attention_bonus(firm, &drop_skus);
            if case.event_tag.is_some() {
                attention = attention.saturating_add(500);
            }
            // Small deterministic tick rotation avoids every agent selecting
            // the exact same case forever while remaining fully reproducible.
            let rotation = i64::try_from(
                splitmix64(
                    self.seed
                        ^ fnv1a_local(firm.id.as_bytes())
                        ^ fnv1a_local(action.as_str().as_bytes())
                        ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
                ) % 251,
            )
            .unwrap_or(0);
            let total = economics
                .live_rtp_bps
                .saturating_add(attention)
                .saturating_add(rotation.saturating_sub(125));
            let better = match &best {
                None => true,
                Some((best_total, best_id, _, _)) => {
                    total > *best_total || (total == *best_total && case.id < *best_id)
                }
            };
            if better {
                best = Some((total, case.id.clone(), economics.live_rtp_bps, attention));
            }
            let _ = offset;
        }
        best.map(|(_, id, rtp, attention)| (id, rtp, attention))
    }

    pub(super) fn demand_container_score_inputs(
        &self,
        firm: &BotFirm,
        tick: u64,
        hot: &[String],
    ) -> Option<(String, i64, i64, i64)> {
        let candidates = self.bot_unboxer_container_candidates(firm, hot, tick);
        let sku = candidates.first()?.clone();
        let preview = self
            .preview_container_open_ev(
                &firm.actor_id,
                &ContainerOpenRequest {
                    sku: sku.clone(),
                    qty: None,
                    all_possible: Some(true),
                },
            )
            .ok()?;
        let container = self.catalog.container_by_sku(&sku);
        let key_sku = container.and_then(|meta| meta.key_sku.clone());
        let requires_key = container.is_some_and(|meta| meta.requires_key);
        let need_container = preview.container_qty == 0;
        let need_key = requires_key && preview.key_qty == 0;
        // Owned/free pieces carry no replacement cost; only missing pieces
        // bought from Vault count toward EV and estimated ticket spend.
        let container_cost = if need_container {
            self.bot_container_cost_cents(&sku)
        } else {
            0
        };
        let key_cost = if need_key {
            key_sku
                .as_deref()
                .map_or(0, |key| self.bot_container_cost_cents(key))
        } else {
            0
        };
        let replacement = container_cost.saturating_add(key_cost).max(1);
        let ev_ratio = mul_div_sat(preview.ev_per_open_cents.max(0), 10_000, replacement);
        let buy_container_qty = if need_container { 2 } else { 0 };
        let buy_key_qty = if need_key {
            buy_container_qty.max(1)
        } else {
            0
        };
        let estimated_spend = container_cost
            .saturating_mul(buy_container_qty)
            .saturating_add(key_cost.saturating_mul(buy_key_qty));
        let mut skus = vec![sku.clone()];
        if let Some(key) = key_sku {
            skus.push(key);
        }
        let bonus = self.demand_attention_bonus(firm, &skus);
        Some((sku, ev_ratio, bonus, estimated_spend))
    }

    pub(super) fn demand_tradeup_preview(
        &self,
        firm: &BotFirm,
    ) -> Option<(TradeUpRequest, i64, i64)> {
        let mut groups: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        let owned_instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(index_ids) = self.visible_indexed_owned_instance_ids(&firm.actor_id) {
                index_ids
                    .filter_map(|id| self.inventory.instances.get(id))
                    .collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == firm.actor_id)
                    .collect()
            };
        let mut ids: Vec<(String, String)> = owned_instances
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance
                        .is_locked_for(self.world_time_ms, domain::enums::TradePlatform::NonMarket)
                    && instance.stickers.is_empty()
            })
            .map(|instance| (instance.id.clone(), instance.sku.clone()))
            .collect();
        ids.sort();
        for (id, sku) in ids {
            let Some(meta) = self.catalog.sku(&sku) else {
                continue;
            };
            if matches!(meta.category.as_str(), "knives" | "gloves") {
                continue;
            }
            let edition = meta.edition.clone().unwrap_or_default();
            groups
                .entry((meta.rarity.clone(), edition))
                .or_default()
                .push(id);
        }
        let mut attempts = 0usize;
        for (_key, group_ids) in groups {
            if attempts >= 2 {
                break;
            }
            for size in [10usize, 5usize] {
                if group_ids.len() < size {
                    continue;
                }
                let request = TradeUpRequest {
                    instance_ids: group_ids.iter().take(size).cloned().collect(),
                };
                if let Ok(preview) = self.preview_trade_up(&firm.actor_id, &request) {
                    let ratio = if preview.input_cost_basis_cents > 0 {
                        mul_div_sat(
                            preview.ev_cents.max(0),
                            10_000,
                            preview.input_cost_basis_cents,
                        )
                    } else {
                        10_000
                    };
                    return Some((request, ratio, preview.input_cost_basis_cents.max(0)));
                }
                attempts += 1;
            }
        }
        None
    }

    pub(super) fn demand_sticker_preview(
        &self,
        firm: &BotFirm,
    ) -> Option<(String, StickerCraftRequest, i64, i64)> {
        let owned_stacks: Vec<&crate::inventory::ItemStack> =
            if let Some(ids) = self.visible_indexed_owned_stack_ids(&firm.actor_id) {
                ids.filter_map(|id| self.inventory.stacks.get(id)).collect()
            } else {
                self.inventory
                    .stacks
                    .values()
                    .filter(|stack| stack.owner_id == firm.actor_id)
                    .collect()
            };
        let sticker_sku = owned_stacks
            .into_iter()
            .filter(|stack| {
                stack.qty > 0
                    && !stack
                        .is_locked_for(self.world_time_ms, domain::enums::TradePlatform::NonMarket)
                    && !stack.is_collateral()
                    && self
                        .catalog
                        .sku(&stack.sku)
                        .is_some_and(|meta| meta.category == "stickers")
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .map(|stack| stack.sku.clone())?;
        let owned_instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(ids) = self.visible_indexed_owned_instance_ids(&firm.actor_id) {
                ids.filter_map(|id| self.inventory.instances.get(id))
                    .collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == firm.actor_id)
                    .collect()
            };
        let instance_id = owned_instances
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance
                        .is_locked_for(self.world_time_ms, domain::enums::TradePlatform::NonMarket)
                    && {
                        let slots = crate::items::stickers::sticker_slots_for_sku(
                            &self.catalog,
                            &instance.sku,
                        );
                        slots > 0
                            && crate::items::stickers::sticker_slots_used(self, instance) < slots
                    }
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .map(|instance| instance.id.clone())?;
        let request = StickerCraftRequest {
            stickers: vec![StickerLineRequest {
                sku: sticker_sku.clone(),
                qty: 1,
            }],
        };
        let preview = self
            .preview_sticker_craft(&firm.actor_id, &instance_id, &request)
            .ok()?;
        let denominator = preview
            .current_value_cents
            .saturating_add(preview.sticker_cost_basis_cents)
            .max(1);
        let ratio = mul_div_sat(preview.new_value_cents.max(0), 10_000, denominator);
        Some((
            instance_id,
            request,
            ratio,
            preview.sticker_cost_basis_cents.max(0),
        ))
    }

    pub(super) fn demand_sticker_scrape_preview(
        &self,
        firm: &BotFirm,
    ) -> Option<(String, StickerScrapeRequest, i64, i64)> {
        let owned_instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(ids) = self.visible_indexed_owned_instance_ids(&firm.actor_id) {
                ids.filter_map(|id| self.inventory.instances.get(id))
                    .collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == firm.actor_id)
                    .collect()
            };
        let (instance_id, slot, consumed_basis) = owned_instances
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance
                        .is_locked_for(self.world_time_ms, domain::enums::TradePlatform::NonMarket)
                    && !instance.stickers.is_empty()
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .and_then(|instance| {
                let sticker = instance.stickers.first()?;
                Some((
                    instance.id.clone(),
                    sticker.slot,
                    sticker.cost_basis_cents.max(0),
                ))
            })?;
        let request = StickerScrapeRequest { slot };
        let ratio = self
            .fundamental_pressure_bps(
                self.inventory
                    .instances
                    .get(&instance_id)
                    .map_or("", |instance| instance.sku.as_str()),
            )
            .clamp(0, 500)
            .saturating_add(8_900);
        Some((instance_id, request, ratio, consumed_basis))
    }

    pub(super) fn demand_upgrader_stake(&self, firm: &BotFirm) -> Option<(String, i64)> {
        let owned = self.bot_owned_skus_bounded(&firm.actor_id, 8);
        for sku in owned {
            let Some(meta) = self.catalog.sku(&sku) else {
                continue;
            };
            if !meta.stackable || !crate::games::is_games_eligible_sku(self, &sku) {
                continue;
            }
            let Some(reference) = crate::games::world_usable_reference_price_cents(self, &sku)
            else {
                continue;
            };
            let stake_value = crate::games::expected_intrinsic_sku_value_cents(
                &self.catalog,
                &self.rules.crafting,
                &sku,
                reference,
            )
            .unwrap_or(reference)
            .max(1);
            return Some((sku, stake_value));
        }
        None
    }

    pub(super) fn demand_upgrader_plan(&self, firm: &BotFirm) -> Option<(UpgradeRequest, i64)> {
        let (stake_sku, stake_value) = self.demand_upgrader_stake(firm)?;
        let max_value = stake_value.checked_mul(95)?;
        let pool = self.games_catalog.upgrader_demand_pool().ok()?;
        let mut best: Option<(i64, String)> = None;
        for candidate in pool.iter() {
            self.games_catalog.note_upgrader_demand_candidate_check();
            if candidate.sku == stake_sku {
                continue;
            }
            let Some(meta) = self.catalog.sku(&candidate.sku) else {
                continue;
            };
            if !self.is_sku_tradable(&candidate.sku) {
                continue;
            }
            let Some(reference) =
                crate::games::world_usable_reference_price_cents(self, &candidate.sku)
            else {
                continue;
            };
            let expected = if meta.stackable {
                reference
            } else {
                let Ok((float_num, float_den, pattern_num, pattern_den)) = self
                    .games_catalog
                    .cached_expected_premiums_bps_exact(&self.rules.crafting, &candidate.sku)
                else {
                    continue;
                };
                let Ok(value) = crate::games::value::expected_intrinsic_value_cents_from_premiums(
                    &self.rules.crafting,
                    reference,
                    (float_num, float_den),
                    (pattern_num, pattern_den),
                ) else {
                    continue;
                };
                value
            };
            if expected <= stake_value || expected > max_value {
                continue;
            }
            let better = match &best {
                None => true,
                Some((best_value, best_sku)) => {
                    expected < *best_value || (expected == *best_value && candidate.sku < *best_sku)
                }
            };
            if better {
                best = Some((expected, candidate.sku.clone()));
            }
        }
        let (_, target_sku) = best?;
        let request = UpgradeRequest {
            stacks: vec![UpgradeStackInput {
                sku: stake_sku,
                qty: 1,
            }],
            target_sku: Some(target_sku),
            ..UpgradeRequest::default()
        };
        Some((request, stake_value))
    }
}
