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
                    let fundamental_ok = if self.rules.simulation.fundamentals.enabled {
                        let fundamental_ev = preview
                            .possible_outputs
                            .iter()
                            .map(|output| {
                                mul_div_sat(
                                    self.fundamental_anchor(&output.sku).anchor_cents.max(1),
                                    output.probability_bps.clamp(0, 10_000),
                                    10_000,
                                )
                            })
                            .fold(0i64, i64::saturating_add);
                        fundamental_ev.saturating_mul(10_000)
                            >= preview.input_cost_basis_cents.saturating_mul(9_000)
                    } else {
                        true
                    };
                    if preview.ev_cents.saturating_mul(10_000)
                        >= preview.input_cost_basis_cents.saturating_mul(9_500)
                        && fundamental_ok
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
                sku: sticker_sku.clone(),
                qty: 1,
            }],
        };
        if let Ok(preview) = self.preview_sticker_craft(&firm.actor_id, &instance_id, &request) {
            let (fundamental_ok, margin_bps) = if self.rules.simulation.fundamentals.enabled {
                let sticker_anchor = self.fundamental_anchor(&sticker_sku);
                let target_sku = self
                    .inventory
                    .instances
                    .get(&instance_id)
                    .map_or_else(String::new, |instance| instance.sku.clone());
                let target_guard = self.bot_fundamental_pressure_guard_bps(&target_sku);
                (
                    sticker_anchor.sticker_uplift_cents > 0
                        && preview.sticker_uplift_cents
                            <= sticker_anchor.sticker_uplift_cents.saturating_mul(2),
                    5_000 + target_guard,
                )
            } else {
                (true, 5_000)
            };
            if preview.sticker_uplift_cents > 0
                && fundamental_ok
                && preview.new_value_cents
                    >= preview.current_value_cents.saturating_add(mul_div_sat(
                        preview.sticker_cost_basis_cents,
                        margin_bps,
                        10_000,
                    ))
            {
                let _ = self.apply_sticker_craft(&firm.actor_id, &instance_id, &request, now_ms);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};
    use domain::enums::Difficulty;

    use super::*;
    use crate::sim::bots::BotFirm;
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;
    const SKIN: &str = "skin-24736fc09703_fn_normal";
    const KNIFE: &str = "skin-41061f8a5cc4_fn_normal";
    const GLOVE: &str = "skin-82516a2fa315_fn_normal";
    const AGENT: &str = "agent-4619_stack";
    const STICKER: &str = "sticker-34_stack";

    fn load_world() -> World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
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
        let content = parse_content(&documents).expect("content parses");
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world")
    }

    fn mint_unique(world: &mut World, owner: &str, sku: &str) -> String {
        world
            .mint_instance(
                owner,
                sku,
                100_000,
                Some("fn".into()),
                Some("normal".into()),
                100,
                "test",
                None,
                None,
            )
            .expect("instance")
    }

    #[test]
    fn bot_sticker_craft_ignores_ineligible_and_caps_at_five_slots() {
        let mut world = load_world();
        // Focus this fixture on slot/eligibility enforcement; the separate
        // fundamentals test covers supply-chain gating.
        world.rules.simulation.fundamentals.enabled = false;
        let owner = world
            .create_profile("Bot Craft Target", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        let firm = BotFirm {
            id: "test_unboxer".to_string(),
            actor_id: owner.clone(),
            status: "active".to_string(),
            ..BotFirm::default()
        };
        world
            .mint_stack(&owner, STICKER, 10, 10, "test", None, None)
            .expect("sticker stack");
        let mut ineligible_ids = Vec::new();
        for sku in [KNIFE, GLOVE] {
            ineligible_ids.push((sku, mint_unique(&mut world, &owner, sku)));
        }
        // Agents are stackable SKUs: mint as a real stack so the supply-ledger
        // unique/stackable invariant stays valid while still verifying the bot
        // never treats an ineligible stack as a sticker-craft target.
        world
            .mint_stack(&owner, AGENT, 2, 100, "test", None, None)
            .expect("agent stack");

        let skin_id = mint_unique(&mut world, &owner, SKIN);

        for _ in 0..6 {
            world.bot_sticker_craft(&firm, T0);
        }

        for (sku, id) in ineligible_ids {
            let instance = world
                .inventory
                .instances
                .get(&id)
                .unwrap_or_else(|| panic!("{sku} instance"));
            assert!(
                instance.stickers.is_empty(),
                "bot crafted illegal sticker(s) on {sku}: {:?}",
                instance.stickers
            );
        }
        let agent_remaining: u64 = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == owner && stack.sku == AGENT)
            .map(|stack| stack.qty)
            .sum();
        assert_eq!(agent_remaining, 2, "ineligible agent stack stays intact");
        assert!(
            world
                .inventory
                .instances
                .values()
                .all(|instance| instance.owner_id != owner || instance.sku != AGENT),
            "no agent instance is crafted or minted"
        );
        let skin = world
            .inventory
            .instances
            .get(&skin_id)
            .expect("eligible skin");
        assert_eq!(skin.stickers.len(), 5);
        let slots: Vec<u8> = skin.stickers.iter().map(|sticker| sticker.slot).collect();
        assert_eq!(slots, vec![0, 1, 2, 3, 4]);
        let remaining: u64 = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == owner && stack.sku == STICKER)
            .map(|stack| stack.qty)
            .sum();
        assert_eq!(remaining, 5, "bot must stop at five applied stickers");
    }

    #[test]
    fn bot_unboxer_decisions_use_fundamentals_and_are_deterministic() {
        let mut world = load_world();
        let owner = world
            .create_profile("Bot Fundamental Target", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        let firm = BotFirm {
            id: "test_unboxer_fund".to_string(),
            actor_id: owner.clone(),
            status: "active".to_string(),
            ..BotFirm::default()
        };
        world
            .mint_stack(&owner, STICKER, 10, 10, "test", None, None)
            .expect("sticker stack");
        let skin_id = mint_unique(&mut world, &owner, SKIN);
        assert_eq!(world.bot_fundamental_pressure_guard_bps(STICKER), 0);
        let fair = world.bot_fundamental_fair_cents(STICKER);
        let fvm = world.sku_fvm_cents(STICKER).max(1);
        assert!(fair >= (fvm / 2).max(1) && fair <= fvm.saturating_mul(2));
        assert_eq!(fair, world.bot_fundamental_fair_cents(STICKER));
        let mut first = world.clone();
        let mut second = world.clone();
        first.bot_sticker_craft(&firm, T0);
        second.bot_sticker_craft(&firm, T0);
        assert_eq!(first.inventory, second.inventory);
        assert_eq!(first.supply_ledger, second.supply_ledger);
        assert_eq!(first.fundamentals, second.fundamentals);
        let skin = first
            .inventory
            .instances
            .get(&skin_id)
            .expect("eligible skin");
        assert_eq!(skin.stickers.len(), 1);
        // Tracked supply-chain burns produce deterministic positive pressure
        // and tighten the bot's fundamental guard.
        world.record_fundamental_flow(STICKER, 0, 2, 0);
        let pressure = world.fundamental_pressure_bps(STICKER);
        assert!(pressure > 0);
        assert!(world.bot_fundamental_pressure_guard_bps(STICKER) > 0);
        assert_eq!(pressure, world.fundamental_pressure_bps(STICKER));
        assert!(first.fundamental_pressure_bps(STICKER) > 0);

        // Disabled fundamentals skip flow state and keep bot decisions neutral.
        let mut disabled = load_world();
        disabled.rules.simulation.fundamentals.enabled = false;
        let disabled_owner = disabled
            .create_profile("Bot Disabled", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        let disabled_firm = BotFirm {
            id: "test_unboxer_disabled".to_string(),
            actor_id: disabled_owner.clone(),
            status: "active".to_string(),
            ..BotFirm::default()
        };
        disabled
            .mint_stack(&disabled_owner, STICKER, 5, 10, "test", None, None)
            .expect("sticker stack");
        let disabled_skin = mint_unique(&mut disabled, &disabled_owner, SKIN);
        let fvm = disabled.sku_fvm_cents(STICKER).max(1);
        assert_eq!(disabled.bot_fundamental_fair_cents(STICKER), fvm);
        disabled.record_fundamental_flow(STICKER, 0, 2, 0);
        assert!(disabled.fundamental_flow(STICKER).is_none());
        assert_eq!(disabled.bot_fundamental_pressure_guard_bps(STICKER), 0);
        disabled.bot_sticker_craft(&disabled_firm, T0);
        assert!(disabled.fundamentals.is_empty());
        assert_eq!(
            disabled
                .inventory
                .instances
                .get(&disabled_skin)
                .expect("skin")
                .stickers
                .len(),
            1
        );
    }
}
