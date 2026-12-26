#![allow(clippy::wildcard_imports)]

use super::*;
use domain::enums::TradePlatform;

impl World {
    pub(crate) fn bot_unboxer(&mut self, firm: &BotFirm, hot: &[String], now_ms: i64) {
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        // Bounded specialist container cycle (EV/caps/budget/tier aware),
        // specialist market deals and duplicate/output listings.
        let _ = self.bot_unboxer_containers_deep(firm, hot, tick, now_ms);
        let _ = self.bot_unboxer_specialist_buy(firm, hot, tick, now_ms);
        self.bot_alchemist_tradeup(firm, now_ms);
        self.bot_sticker_craft(firm, now_ms);
        let _ = self.bot_unboxer_list_outputs_deep(firm, now_ms);
    }

    pub(super) fn bot_alchemist_tradeup(&mut self, firm: &BotFirm, now_ms: i64) {
        let mut groups: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        let owned_instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(index_ids) = self.indexed_owned_instance_ids(&firm.actor_id) {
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
                    && !instance.is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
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
                let input: Vec<String> = group_ids.iter().take(size).cloned().collect();
                let request = TradeUpRequest {
                    instance_ids: input,
                };
                if let Ok(preview) = self.preview_trade_up(&firm.actor_id, &request) {
                    if preview.ev_cents.saturating_mul(10_000)
                        >= preview.input_cost_basis_cents.saturating_mul(9_500)
                        && self
                            .execute_trade_up(&firm.actor_id, &request, now_ms)
                            .is_ok()
                    {
                        let _ = crate::progression::armory::earn_armory_xp(
                            self,
                            &firm.actor_id,
                            "trade_up",
                            crate::progression::armory::XP_TRADE_UP,
                            now_ms,
                        );
                        self.bot_note_action(&firm.id, now_ms);
                    }
                    attempts += 1;
                    break;
                }
            }
        }
    }

    pub(super) fn bot_sticker_craft(&mut self, firm: &BotFirm, now_ms: i64) {
        let owned_stacks: Vec<&crate::inventory::ItemStack> =
            if let Some(ids) = self.indexed_owned_stack_ids(&firm.actor_id) {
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
                    && !stack.is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                    && !stack.is_collateral()
                    && self
                        .catalog
                        .sku(&stack.sku)
                        .is_some_and(|meta| meta.category == "stickers")
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .map(|stack| stack.sku.clone());
        let Some(sticker_sku) = sticker_sku else {
            return;
        };
        let owned_instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(ids) = self.indexed_owned_instance_ids(&firm.actor_id) {
                ids.filter_map(|id| self.inventory.instances.get(id))
                    .collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == firm.actor_id)
                    .collect()
            };
        let target = owned_instances
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance.is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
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
            .map(|instance| instance.id.clone());
        let Some(instance_id) = target else {
            return;
        };
        let request = StickerCraftRequest {
            stickers: vec![StickerLineRequest {
                sku: sticker_sku,
                qty: 1,
            }],
        };
        if let Ok(preview) = self.preview_sticker_craft(&firm.actor_id, &instance_id, &request)
            && preview.sticker_uplift_cents > 0
            && preview.new_value_cents
                >= preview.current_value_cents.saturating_add(mul_div_sat(
                    preview.sticker_cost_basis_cents,
                    5_000,
                    10_000,
                ))
            && self
                .apply_sticker_craft(&firm.actor_id, &instance_id, &request, now_ms)
                .is_ok()
        {
            self.bot_note_action(&firm.id, now_ms);
        }
    }
}
