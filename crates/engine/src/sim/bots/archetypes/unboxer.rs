#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    pub(crate) fn bot_unboxer(&mut self, firm: &BotFirm, _hot: &[String], now_ms: i64) {
        // Container/Key buying when EV is favorable.
        let mut containers: Vec<String> = self
            .catalog
            .containers_by_sku
            .values()
            .map(|container| container.sku.clone())
            .collect();
        containers.sort();
        containers.dedup();
        let stamp = usize::try_from(u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0))
            .unwrap_or(0);
        if !containers.is_empty() {
            let frenzy_pick = containers
                .iter()
                .find(|sku| self.boom_opening_frenzy_for(sku))
                .cloned();
            let sku = frenzy_pick.unwrap_or_else(|| containers[stamp % containers.len()].clone());
            let frenzy = self.boom_opening_frenzy_for(&sku) || self.boom_fomo_bps_for_sku(&sku) > 0;
            let Some(container) = self.catalog.container_by_sku(&sku).cloned() else {
                return;
            };
            let owned = self
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == firm.actor_id && stack.sku == sku)
                .map(|stack| stack.qty)
                .sum::<u64>();
            let key_owned = container.key_sku.as_deref().map_or(1, |key| {
                self.inventory
                    .stacks
                    .values()
                    .filter(|stack| stack.owner_id == firm.actor_id && stack.sku == key)
                    .map(|stack| stack.qty)
                    .sum::<u64>()
            });
            if owned == 0 || (container.requires_key && key_owned == 0) {
                let Ok(quote) = crate::vault::pricing::sku_quote(self, &sku, None) else {
                    return;
                };
                let buy_qty = if frenzy { 3 } else { 2 };
                if self.bot_buy_vault_sku(&firm.id, &sku, buy_qty, now_ms)
                    && let Some(key) = &container.key_sku
                {
                    let _ = self.bot_buy_vault_sku(&firm.id, key, buy_qty, now_ms);
                }
                let _ = quote;
            }
            let request = ContainerOpenRequest {
                sku: sku.clone(),
                qty: None,
                all_possible: Some(true),
            };
            if let Ok(preview) = self.preview_container_open(&firm.actor_id, &request)
                && preview.can_open
                && preview.max_opens > 0
            {
                let key_price = container
                    .key_sku
                    .as_deref()
                    .map_or(0, |key| self.sku_fvm_cents(key).max(0));
                let container_price = self.sku_fvm_cents(&sku).max(1);
                let cost = container_price.saturating_add(key_price);
                let ev_threshold = if frenzy { 9_000 } else { 10_000 };
                if preview.ev_per_open_cents >= mul_div_sat(cost, ev_threshold, 10_000) {
                    let qty = preview.max_opens.min(if frenzy { 3 } else { 2 });
                    let _ = self.open_containers(
                        &firm.actor_id,
                        &ContainerOpenRequest {
                            sku: sku.clone(),
                            qty: Some(qty),
                            all_possible: None,
                        },
                        now_ms,
                    );
                    let _ = crate::progression::armory::earn_armory_xp(
                        self,
                        &firm.actor_id,
                        "opening",
                        crate::progression::armory::XP_CONTAINER_OPEN * qty,
                        now_ms,
                    );
                    self.bot_note_action(&firm.id, now_ms);
                }
            }
        }
        self.bot_alchemist_tradeup(firm, now_ms);
        self.bot_sticker_craft(firm, now_ms);
        self.bot_list_outputs(firm, now_ms);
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
                    && !instance.is_locked(self.world_time_ms)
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
                    && !stack.is_locked(self.world_time_ms)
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
                    && !instance.is_locked(self.world_time_ms)
                    && instance.stickers.len() < 4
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

    pub(super) fn bot_list_outputs(&mut self, firm: &BotFirm, now_ms: i64) {
        let mut listed = 0usize;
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
        let mut stacks: Vec<(String, u64)> = owned_stacks
            .into_iter()
            .filter(|stack| {
                stack.qty > 0
                    && !stack.is_locked(self.world_time_ms)
                    && !stack.is_collateral()
                    && !self.market.orders.values().any(|order| {
                        order.owner_id == firm.actor_id
                            && order.sku == stack.sku
                            && order.side == crate::market::OrderSide::Sell
                            && order.status.is_open()
                    })
            })
            .map(|stack| (stack.sku.clone(), stack.qty))
            .collect();
        stacks.sort();
        for (sku, qty) in stacks.into_iter().take(2) {
            if listed >= 2 {
                break;
            }
            let fvm = self.sku_fvm_cents(&sku).max(1);
            let price = mul_div_sat(fvm, 10_300, 10_000).max(1);
            let request = crate::market::requests::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku,
                price_cents: Some(price),
                qty: i64::try_from(qty.min(2)).unwrap_or(1),
                ..Default::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                listed += 1;
            }
        }
    }
}
