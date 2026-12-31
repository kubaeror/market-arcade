//! Shared deterministic NPC game/container/craft/armory demand planner (T54).
//!
//! The planner is the single selection/gating entry point routed by:
//! - the unboxer/alchemist primary craft cycle (`bot_unboxer`);
//! - the Armory venue action (`bot_armory_activity`);
//! - the Games venue action (`bot_games_venue_action`).
//!
//! When `simulation.game_demand.enabled` is false every path delegates to the
//! exact legacy execution with no demand state/metrics written, so snapshots
//! and APIs stay byte-identical. When enabled, OCR-free deterministic
//! per-archetype propensities driven by EV/prices/fundamentals/supply/regime/
//! promos/events/attention gate real engine execution paths with per-tick,
//! per-actor/day and spend caps. Player game EV/RTP/odds/house edge and player
//! budgets/state are never modified.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::Wallet;
use domain::rng::splitmix64;

use super::super::scheduler::BotActionOutcome;
use super::super::{BotFirm, GAME_DEMAND_ACTOR_DAY_MAX, fnv1a_local, regime_risk_multiplier_bps};
use crate::games::{
    BattleRequest, GameActorKind, OpenGameCasesRequest, UpgradeRequest, UpgradeStackInput,
};
use crate::items::containers::ContainerOpenRequest;
use crate::items::stickers::{StickerCraftRequest, StickerLineRequest, StickerScrapeRequest};
use crate::items::tradeup::TradeUpRequest;
use crate::progression::time::day_index;
use crate::valuation::mul_div_sat;
use crate::world::World;

const EV_RATIO_BASELINE_BPS: i64 = 8_500;
const CASE_SCAN_LIMIT: usize = 100;
const MAX_DEMAND_SCORE_BPS: i64 = 10_000;

/// One NPC demand action family. Ordered canonically for deterministic gating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GameDemandAction {
    /// Open one or bulk game cases.
    CaseOpen,
    /// Execute a case battle.
    Battle,
    /// Execute an Upgrader attempt.
    Upgrader,
    /// Open/consume containers and keys.
    ContainerOpen,
    /// Execute a trade-up contract.
    TradeUp,
    /// Craft/apply stickers.
    StickerCraft,
    /// Scrape an applied sticker.
    StickerScrape,
    /// Buy an Armory Pass.
    ArmoryPass,
    /// Redeem an Armory offer.
    ArmoryRedeem,
}

impl GameDemandAction {
    /// Stable `snake_case` action key used in scoring/metrics/tests.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CaseOpen => "case_open",
            Self::Battle => "battle",
            Self::Upgrader => "upgrader",
            Self::ContainerOpen => "container_open",
            Self::TradeUp => "trade_up",
            Self::StickerCraft => "sticker_craft",
            Self::StickerScrape => "sticker_scrape",
            Self::ArmoryPass => "armory_pass",
            Self::ArmoryRedeem => "armory_redeem",
        }
    }

    /// Parses a stable action key.
    #[must_use]
    pub fn parse(action: &str) -> Option<Self> {
        match action.trim() {
            "case_open" | "case" | "cases" => Some(Self::CaseOpen),
            "battle" | "battles" => Some(Self::Battle),
            "upgrader" | "upgrade" => Some(Self::Upgrader),
            "container_open" | "container" | "containers" => Some(Self::ContainerOpen),
            "trade_up" | "tradeup" => Some(Self::TradeUp),
            "sticker_craft" | "sticker" => Some(Self::StickerCraft),
            "sticker_scrape" | "scrape" => Some(Self::StickerScrape),
            "armory_pass" | "armory" => Some(Self::ArmoryPass),
            "armory_redeem" | "redeem" => Some(Self::ArmoryRedeem),
            _ => None,
        }
    }

    fn config_enabled(self, cfg: &domain::content::SimulationGameDemandConfig) -> bool {
        if !cfg.enabled {
            return false;
        }
        match self {
            Self::CaseOpen => cfg.cases_enabled,
            Self::Battle => cfg.battles_enabled,
            Self::Upgrader => cfg.upgrader_enabled,
            Self::ContainerOpen
            | Self::TradeUp
            | Self::StickerCraft
            | Self::StickerScrape
            | Self::ArmoryPass
            | Self::ArmoryRedeem => true,
        }
    }
}

#[derive(Debug, Clone)]
struct DemandTicket {
    actor_id: String,
    action: GameDemandAction,
    day: u64,
    before_balance_cents: i64,
    before_revision: u64,
    inventory_value_cents: i64,
}

#[derive(Debug, Clone, Copy, Default)]
struct DemandExecution {
    succeeded: bool,
    spend_cents: i64,
}

fn base_propensity_bps(archetype: &str, action: GameDemandAction) -> i64 {
    match archetype {
        "unboxer_alchemist" => match action {
            GameDemandAction::ContainerOpen => 7_400,
            GameDemandAction::TradeUp => 5_800,
            GameDemandAction::StickerCraft => 5_000,
            GameDemandAction::StickerScrape => 1_400,
            GameDemandAction::CaseOpen => 4_400,
            GameDemandAction::Battle => 2_200,
            GameDemandAction::Upgrader => 3_600,
            GameDemandAction::ArmoryPass | GameDemandAction::ArmoryRedeem => 2_400,
        },
        "casual_cohort" => match action {
            GameDemandAction::CaseOpen => 6_400,
            GameDemandAction::Battle => 5_800,
            GameDemandAction::Upgrader => 2_400,
            GameDemandAction::ContainerOpen | GameDemandAction::StickerCraft => 1_800,
            GameDemandAction::TradeUp => 1_200,
            GameDemandAction::StickerScrape => 800,
            GameDemandAction::ArmoryPass | GameDemandAction::ArmoryRedeem => 2_200,
        },
        "collector_fund" => match action {
            GameDemandAction::CaseOpen => 4_800,
            GameDemandAction::Battle | GameDemandAction::Upgrader => 3_400,
            GameDemandAction::ContainerOpen => 2_600,
            GameDemandAction::TradeUp
            | GameDemandAction::ArmoryPass
            | GameDemandAction::ArmoryRedeem => 2_800,
            GameDemandAction::StickerCraft => 2_700,
            GameDemandAction::StickerScrape => 700,
        },
        "whale" => match action {
            GameDemandAction::CaseOpen => 5_600,
            GameDemandAction::Battle => 5_000,
            GameDemandAction::Upgrader => 4_200,
            GameDemandAction::ContainerOpen => 2_200,
            GameDemandAction::TradeUp => 2_000,
            GameDemandAction::StickerCraft => 2_400,
            GameDemandAction::StickerScrape => 600,
            GameDemandAction::ArmoryPass | GameDemandAction::ArmoryRedeem => 3_200,
        },
        "flipper" => match action {
            GameDemandAction::CaseOpen | GameDemandAction::Battle => 2_600,
            GameDemandAction::Upgrader => 2_800,
            GameDemandAction::ContainerOpen => 1_600,
            GameDemandAction::TradeUp
            | GameDemandAction::ArmoryPass
            | GameDemandAction::ArmoryRedeem => 2_000,
            GameDemandAction::StickerCraft => 2_200,
            GameDemandAction::StickerScrape => 600,
        },
        "sniper" => match action {
            GameDemandAction::CaseOpen | GameDemandAction::Battle => 2_000,
            GameDemandAction::Upgrader => 2_400,
            GameDemandAction::ContainerOpen => 1_200,
            GameDemandAction::TradeUp => 1_500,
            GameDemandAction::StickerCraft
            | GameDemandAction::ArmoryPass
            | GameDemandAction::ArmoryRedeem => 1_600,
            GameDemandAction::StickerScrape => 500,
        },
        "market_maker" => match action {
            GameDemandAction::CaseOpen => 700,
            GameDemandAction::Battle => 800,
            GameDemandAction::Upgrader => 600,
            GameDemandAction::ContainerOpen
            | GameDemandAction::TradeUp
            | GameDemandAction::StickerCraft => 500,
            GameDemandAction::StickerScrape => 300,
            GameDemandAction::ArmoryPass | GameDemandAction::ArmoryRedeem => 1_200,
        },
        "analyst" => match action {
            GameDemandAction::CaseOpen | GameDemandAction::Battle | GameDemandAction::Upgrader => {
                500
            }
            GameDemandAction::ContainerOpen
            | GameDemandAction::TradeUp
            | GameDemandAction::StickerCraft => 400,
            GameDemandAction::StickerScrape => 200,
            GameDemandAction::ArmoryPass | GameDemandAction::ArmoryRedeem => 900,
        },
        _ => 1_000,
    }
}

fn demand_roll(seed: u64, firm_id: &str, action: GameDemandAction, tick: u64) -> i64 {
    let mixed = seed
        ^ fnv1a_local(firm_id.as_bytes())
        ^ fnv1a_local(action.as_str().as_bytes()).rotate_left(17)
        ^ splitmix64(tick.wrapping_add(0x9E37_79B9_7F4A_7C15));
    i64::try_from(splitmix64(mixed) % 10_000).unwrap_or(9_999)
}

impl World {
    /// Bounded cumulative NPC game-demand metrics (zero when never enabled).
    #[must_use]
    pub fn game_demand_metrics(&self) -> &super::super::BotGameDemandMetrics {
        &self.bots.game_demand.metrics
    }

    /// Tick-boundary end timestamp for `tick_index` (`(tick_index + 1) * tick_ms`),
    /// matching the scheduler's `now_ms = tick_end_ms` convention.
    #[must_use]
    pub fn game_demand_tick_end_ms(&self, tick_index: u64) -> i64 {
        i64::try_from(tick_index.saturating_add(1))
            .unwrap_or(i64::MAX)
            .saturating_mul(self.rules.tick_ms.max(1))
    }

    /// Deterministic NPC demand score in bps for `actor_id` / action key at
    /// tick boundary `tick_index` (`now_ms = (tick_index + 1) * tick_ms`).
    /// Returns `None` when `simulation.game_demand.enabled` is false or the
    /// actor/action is unknown. Read-only diagnostic hook (T50/T58/T54).
    #[must_use]
    pub fn game_demand_score_bps(
        &self,
        actor_id: &str,
        action: &str,
        tick_index: u64,
    ) -> Option<i64> {
        self.game_demand_score_bps_at(
            actor_id,
            action,
            tick_index,
            self.game_demand_tick_end_ms(tick_index),
        )
    }

    /// Deterministic NPC demand score with explicit game time `now_ms`
    /// (normally the tick boundary end passed by the scheduler/action hooks).
    /// Returns `None` when game demand is disabled or actor/action is unknown.
    #[must_use]
    pub fn game_demand_score_bps_at(
        &self,
        actor_id: &str,
        action: &str,
        tick_index: u64,
        now_ms: i64,
    ) -> Option<i64> {
        if !self.rules.simulation.game_demand.enabled {
            return None;
        }
        let action = GameDemandAction::parse(action)?;
        let actor = self.resolve_game_actor(actor_id).ok()?;
        let firm_id = actor.firm_id?;
        let firm = self.bots.bots.get(&firm_id)?;
        if !firm.is_active() {
            return None;
        }
        let hot = self.bots.hot_skus.clone();
        Some(self.compute_game_demand_score(firm, action, tick_index, now_ms, &hot))
    }

    /// Calendar activity multiplier actually used by the Games demand path for
    /// `actor_id` at tick boundary `tick_index` (`now_ms = tick_end_ms`).
    #[must_use]
    pub fn game_demand_calendar_multiplier_bps(
        &self,
        actor_id: &str,
        tick_index: u64,
    ) -> Option<i64> {
        if !self.rules.simulation.game_demand.enabled {
            return None;
        }
        let actor = self.resolve_game_actor(actor_id).ok()?;
        let firm_id = actor.firm_id?;
        let firm = self.bots.bots.get(&firm_id)?;
        if !firm.is_active() {
            return None;
        }
        Some(self.calendar_activity_multiplier_bps(
            self.game_demand_tick_end_ms(tick_index),
            Some(&firm.archetype),
            Some("games"),
        ))
    }

    fn demand_attention_bonus(&self, firm: &BotFirm, skus: &[String]) -> i64 {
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

    fn demand_best_case(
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

    fn demand_container_score_inputs(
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

    fn demand_tradeup_preview(&self, firm: &BotFirm) -> Option<(TradeUpRequest, i64, i64)> {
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

    fn demand_sticker_preview(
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

    fn demand_sticker_scrape_preview(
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

    fn demand_upgrader_stake(&self, firm: &BotFirm) -> Option<(String, i64)> {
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

    fn demand_upgrader_plan(&self, firm: &BotFirm) -> Option<(UpgradeRequest, i64)> {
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

    #[allow(clippy::too_many_lines)]
    fn demand_score_inputs(
        &self,
        firm: &BotFirm,
        action: GameDemandAction,
        tick: u64,
        hot: &[String],
    ) -> (i64, i64) {
        match action {
            GameDemandAction::CaseOpen | GameDemandAction::Battle => {
                if let Some((_case_id, rtp, attention)) = self.demand_best_case(firm, action, tick)
                {
                    (rtp, attention)
                } else {
                    (0, 0)
                }
            }
            GameDemandAction::ContainerOpen => {
                if let Some((_sku, rtp, attention, _estimated)) =
                    self.demand_container_score_inputs(firm, tick, hot)
                {
                    (rtp, attention)
                } else {
                    (0, 0)
                }
            }
            GameDemandAction::TradeUp => {
                if let Some((request, ratio, _basis)) = self.demand_tradeup_preview(firm) {
                    let skus: Vec<String> = request
                        .instance_ids
                        .iter()
                        .filter_map(|id| self.inventory.instances.get(id))
                        .map(|instance| instance.sku.clone())
                        .collect();
                    (ratio, self.demand_attention_bonus(firm, &skus))
                } else {
                    (0, 0)
                }
            }
            GameDemandAction::StickerCraft => {
                if let Some((instance_id, request, ratio, _basis)) =
                    self.demand_sticker_preview(firm)
                {
                    let mut skus: Vec<String> = request
                        .stickers
                        .iter()
                        .map(|line| line.sku.clone())
                        .collect();
                    if let Some(instance) = self.inventory.instances.get(&instance_id) {
                        skus.push(instance.sku.clone());
                    }
                    (ratio, self.demand_attention_bonus(firm, &skus))
                } else {
                    (0, 0)
                }
            }
            GameDemandAction::StickerScrape => {
                if let Some((instance_id, _request, ratio, _basis)) =
                    self.demand_sticker_scrape_preview(firm)
                {
                    let skus: Vec<String> = self
                        .inventory
                        .instances
                        .get(&instance_id)
                        .map(|instance| vec![instance.sku.clone()])
                        .unwrap_or_default();
                    (ratio, self.demand_attention_bonus(firm, &skus))
                } else {
                    (0, 0)
                }
            }
            GameDemandAction::ArmoryPass | GameDemandAction::ArmoryRedeem => {
                let price = self.rules.armory.pass_price_cents.max(1);
                let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
                let credits = self.armory_credits_for(&firm.actor_id);
                let rotation = crate::progression::armory::current_rotation_index(self);
                let affordable_offer =
                    if let Some(offers) = self.armory_offer_cache.offers_for(self, rotation) {
                        offers.iter().any(|offer| {
                            i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits
                        })
                    } else {
                        crate::progression::armory::armory_offers(self, rotation)
                            .iter()
                            .any(|offer| {
                                i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits
                            })
                    };
                match action {
                    GameDemandAction::ArmoryPass => (
                        if balance >= price.saturating_add(5_000) {
                            9_800
                        } else {
                            0
                        },
                        0,
                    ),
                    _ => (if affordable_offer { 10_200 } else { 0 }, 0),
                }
            }
            GameDemandAction::Upgrader => {
                if let Some((stake_sku, _stake_value)) = self.demand_upgrader_stake(firm) {
                    let attention =
                        self.demand_attention_bonus(firm, std::slice::from_ref(&stake_sku));
                    (9_500, attention)
                } else {
                    (0, 0)
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_game_demand_score(
        &self,
        firm: &BotFirm,
        action: GameDemandAction,
        tick: u64,
        now_ms: i64,
        hot: &[String],
    ) -> i64 {
        let cfg = &self.rules.simulation.game_demand;
        if !cfg.enabled || !action.config_enabled(cfg) {
            return 0;
        }
        let base = base_propensity_bps(&firm.archetype, action);
        if base <= 0 {
            return 0;
        }
        let (ev_ratio, attention_bonus) = self.demand_score_inputs(firm, action, tick, hot);
        self.game_demand_score_formula(firm, action, now_ms, base, ev_ratio, attention_bonus)
    }

    fn game_demand_score_with_inputs(
        &self,
        firm: &BotFirm,
        action: GameDemandAction,
        now_ms: i64,
        ev_ratio: i64,
        attention_bonus: i64,
    ) -> i64 {
        let cfg = &self.rules.simulation.game_demand;
        if !cfg.enabled || !action.config_enabled(cfg) {
            return 0;
        }
        let base = base_propensity_bps(&firm.archetype, action);
        if base <= 0 {
            return 0;
        }
        self.game_demand_score_formula(firm, action, now_ms, base, ev_ratio, attention_bonus)
    }

    #[allow(clippy::too_many_arguments)]
    fn game_demand_score_formula(
        &self,
        firm: &BotFirm,
        action: GameDemandAction,
        now_ms: i64,
        base: i64,
        ev_ratio: i64,
        attention_bonus: i64,
    ) -> i64 {
        let cfg = &self.rules.simulation.game_demand;
        if !cfg.enabled || !action.config_enabled(cfg) || ev_ratio <= 0 {
            return 0;
        }
        let min_edge = i64::try_from(cfg.min_ev_edge_bps).unwrap_or(i64::MAX);
        let edge = ev_ratio.saturating_sub(EV_RATIO_BASELINE_BPS);
        if edge < min_edge {
            return 0;
        }
        let extra_edge = edge.saturating_sub(min_edge).clamp(0, 4_000);
        let ev_factor = 8_000_i64.saturating_add(extra_edge);
        let mut score = mul_div_sat(base, ev_factor, 10_000);
        let calibration = i64::try_from(cfg.ev_calibration_micro).unwrap_or(1_000_000);
        score = mul_div_sat(score, calibration, 1_000_000);
        score = mul_div_sat(
            score,
            regime_risk_multiplier_bps(self.sim_regime_label_ref()),
            10_000,
        );
        if self.rules.simulation.agent_models.enabled {
            let profile = self.bot_behavior_profile(firm);
            let attention = i64::from(profile.attention_limit.clamp(1, 16));
            let attention_factor = 8_000_i64.saturating_add(attention.saturating_mul(250));
            let risk_factor = 10_000_i64
                .saturating_add(((profile.risk_aversion_bps - 5_000) / 20).clamp(-1_500, 1_500));
            score = mul_div_sat(score, attention_factor, 10_000);
            score = mul_div_sat(score, risk_factor, 10_000);
        }
        let calendar_multiplier =
            self.calendar_activity_multiplier_bps(now_ms, Some(&firm.archetype), Some("games"));
        score = mul_div_sat(score, calendar_multiplier, 10_000);
        // Scale attention boosts by remaining headroom (or current score for
        // negative pressure) so high base propensity/calibration cannot mask
        // event/fundamental/promo boosts by saturating the additive term. A
        // pre-boost score already clamped at MAX_DEMAND_SCORE_BPS has zero
        // remaining headroom and stays saturated at the destination ceiling;
        // that edge is accepted because the final score is always 0..=MAX.
        let base_score = score.clamp(0, MAX_DEMAND_SCORE_BPS);
        let boost = attention_bonus.clamp(-MAX_DEMAND_SCORE_BPS, MAX_DEMAND_SCORE_BPS);
        let adjusted = if boost >= 0 {
            base_score.saturating_add(mul_div_sat(
                MAX_DEMAND_SCORE_BPS - base_score,
                boost,
                MAX_DEMAND_SCORE_BPS,
            ))
        } else {
            base_score.saturating_sub(mul_div_sat(base_score, -boost, MAX_DEMAND_SCORE_BPS))
        };
        adjusted.clamp(0, MAX_DEMAND_SCORE_BPS)
    }

    #[allow(clippy::too_many_arguments)]
    fn demand_ticket(
        &mut self,
        firm: &BotFirm,
        action: GameDemandAction,
        tick: u64,
        now_ms: i64,
        estimated_cost_cents: i64,
        estimated_inventory_cents: i64,
        score: i64,
    ) -> Option<DemandTicket> {
        if self.bots.game_demand.metrics.gated_skips == u64::MAX {
            return None;
        }
        let roll = demand_roll(self.seed, &firm.id, action, tick);
        if roll >= score {
            self.record_gated_skip();
            return None;
        }
        let cfg = self.rules.simulation.game_demand.clone();
        let estimated_total = estimated_cost_cents
            .max(0)
            .saturating_add(estimated_inventory_cents.max(0));
        if estimated_total > cfg.max_spend_per_action_cents {
            self.record_cap_skip();
            return None;
        }
        let day = day_index(now_ms);
        {
            let bots = &mut *self.bots;
            let state = &mut bots.game_demand;
            if state.last_tick != Some(tick) {
                state.last_tick = Some(tick);
                state.tick_actions = 0;
            }
            if state.tick_actions >= cfg.max_npc_actions_per_tick {
                state.metrics.cap_skips = state.metrics.cap_skips.saturating_add(1);
                return None;
            }
            let active: BTreeSet<String> = if !state.actor_days.contains_key(&firm.actor_id)
                && state.actor_days.len() >= GAME_DEMAND_ACTOR_DAY_MAX
            {
                bots.bots
                    .values()
                    .filter(|bot| bot.is_active())
                    .map(|bot| bot.actor_id.clone())
                    .collect()
            } else {
                BTreeSet::new()
            };
            let entry = state.prepare_actor_day(&firm.actor_id, &active, day);
            let daily_action_cap = u32::from(cfg.max_actions_per_agent_per_day.max(1));
            if entry.actions >= daily_action_cap {
                state.metrics.cap_skips = state.metrics.cap_skips.saturating_add(1);
                return None;
            }
            if entry.spent_cents.saturating_add(estimated_total) > cfg.max_daily_spend_cents {
                state.metrics.cap_skips = state.metrics.cap_skips.saturating_add(1);
                return None;
            }
            entry.actions = entry.actions.saturating_add(1);
            state.tick_actions = state.tick_actions.saturating_add(1);
            state.metrics.attempted = state.metrics.attempted.saturating_add(1);
        }
        Some(DemandTicket {
            actor_id: firm.actor_id.clone(),
            action,
            day,
            before_balance_cents: self.venue_balance(&firm.actor_id, Wallet::Vault),
            before_revision: self.revision,
            inventory_value_cents: estimated_inventory_cents.max(0),
        })
    }

    fn record_gated_skip(&mut self) {
        let metrics = &mut self.bots.game_demand.metrics;
        metrics.gated_skips = metrics.gated_skips.saturating_add(1);
    }

    fn record_cap_skip(&mut self) {
        let metrics = &mut self.bots.game_demand.metrics;
        metrics.cap_skips = metrics.cap_skips.saturating_add(1);
    }

    fn finish_demand_ticket(&mut self, ticket: &DemandTicket, succeeded: bool) -> DemandExecution {
        let after_balance = self.venue_balance(&ticket.actor_id, Wallet::Vault);
        let spend = ticket
            .before_balance_cents
            .saturating_sub(after_balance)
            .max(0);
        let inventory_spend = if succeeded {
            ticket.inventory_value_cents
        } else {
            0
        };
        let total_spend = spend.saturating_add(inventory_spend);
        let state = &mut self.bots.game_demand;
        if let Some(entry) = state.actor_days.get_mut(&ticket.actor_id)
            && entry.day == ticket.day
        {
            entry.spent_cents = entry.spent_cents.saturating_add(total_spend);
            entry.inventory_spent_cents =
                entry.inventory_spent_cents.saturating_add(inventory_spend);
        }
        state.metrics.spend_cents = state.metrics.spend_cents.saturating_add(spend);
        state.metrics.inventory_spend_cents = state
            .metrics
            .inventory_spend_cents
            .saturating_add(inventory_spend);
        if succeeded {
            state.metrics.succeeded = state.metrics.succeeded.saturating_add(1);
        } else {
            state.metrics.failed = state.metrics.failed.saturating_add(1);
        }
        let _ = ticket.action;
        DemandExecution {
            succeeded,
            spend_cents: spend,
        }
    }

    fn demand_action_score(
        &self,
        firm: &BotFirm,
        action: GameDemandAction,
        tick: u64,
        now_ms: i64,
        hot: &[String],
    ) -> i64 {
        self.compute_game_demand_score(firm, action, tick, now_ms, hot)
    }

    /// Single shared unboxer/alchemist primary craft cycle entry point.
    pub(crate) fn bot_game_demand_craft_cycle(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        now_ms: i64,
    ) {
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        if !self.rules.simulation.game_demand.enabled {
            let _ = self.bot_unboxer_containers_deep(firm, hot, tick, now_ms);
            let _ = self.bot_unboxer_specialist_buy(firm, hot, tick, now_ms);
            self.bot_alchemist_tradeup(firm, now_ms);
            self.bot_sticker_craft(firm, now_ms);
            let _ = self.bot_unboxer_list_outputs_deep(firm, now_ms);
            return;
        }
        self.demand_craft_container_action(firm, hot, tick, now_ms);
        self.demand_craft_tradeup_action(firm, tick, now_ms);
        self.demand_craft_sticker_action(firm, tick, now_ms);
        self.demand_craft_scrape_action(firm, tick, now_ms);
        let _ = self.bot_unboxer_specialist_buy(firm, hot, tick, now_ms);
        let _ = self.bot_unboxer_list_outputs_deep(firm, now_ms);
    }

    fn demand_craft_container_action(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
    ) {
        let inputs = self.demand_container_score_inputs(firm, tick, hot);
        let (ev_ratio, attention_bonus) = inputs
            .as_ref()
            .map_or((0, 0), |(_, ratio, bonus, _)| (*ratio, *bonus));
        let score = self.game_demand_score_with_inputs(
            firm,
            GameDemandAction::ContainerOpen,
            now_ms,
            ev_ratio,
            attention_bonus,
        );
        if score <= 0 {
            self.record_gated_skip();
            return;
        }
        let estimated = inputs.map_or(0, |(_, _, _, estimated)| estimated);
        let Some(ticket) = self.demand_ticket(
            firm,
            GameDemandAction::ContainerOpen,
            tick,
            now_ms,
            estimated,
            0,
            score,
        ) else {
            return;
        };
        let opened = self.bot_unboxer_containers_deep(firm, hot, tick, now_ms);
        let succeeded = opened.opened() && self.revision != ticket.before_revision;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.container_opens = metrics.container_opens.saturating_add(opened.opened_qty);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(opened.outcomes);
            metrics.container_spend_cents = metrics
                .container_spend_cents
                .saturating_add(execution.spend_cents);
        }
    }

    fn demand_craft_tradeup_action(&mut self, firm: &BotFirm, tick: u64, now_ms: i64) {
        let _ = tick;
        let preview = self.demand_tradeup_preview(firm);
        let (ratio, attention_bonus) = preview.as_ref().map_or((0, 0), |(request, ratio, _)| {
            let skus: Vec<String> = request
                .instance_ids
                .iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .map(|instance| instance.sku.clone())
                .collect();
            (*ratio, self.demand_attention_bonus(firm, &skus))
        });
        let score = self.game_demand_score_with_inputs(
            firm,
            GameDemandAction::TradeUp,
            now_ms,
            ratio,
            attention_bonus,
        );
        if score <= 0 {
            self.record_gated_skip();
            return;
        }
        let Some((_request, _ratio, estimated_basis)) = preview else {
            self.record_gated_skip();
            return;
        };
        let Some(ticket) = self.demand_ticket(
            firm,
            GameDemandAction::TradeUp,
            tick,
            now_ms,
            0,
            estimated_basis,
            score,
        ) else {
            return;
        };
        self.bot_alchemist_tradeup(firm, now_ms);
        let succeeded = self.revision != ticket.before_revision;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.trade_ups = metrics.trade_ups.saturating_add(1);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(1);
        }
    }

    fn demand_craft_sticker_action(&mut self, firm: &BotFirm, tick: u64, now_ms: i64) {
        let _ = tick;
        let preview = self.demand_sticker_preview(firm);
        let (ratio, attention_bonus) =
            preview
                .as_ref()
                .map_or((0, 0), |(instance_id, request, ratio, _)| {
                    let mut skus: Vec<String> = request
                        .stickers
                        .iter()
                        .map(|line| line.sku.clone())
                        .collect();
                    if let Some(instance) = self.inventory.instances.get(instance_id) {
                        skus.push(instance.sku.clone());
                    }
                    (*ratio, self.demand_attention_bonus(firm, &skus))
                });
        let score = self.game_demand_score_with_inputs(
            firm,
            GameDemandAction::StickerCraft,
            now_ms,
            ratio,
            attention_bonus,
        );
        if score <= 0 {
            self.record_gated_skip();
            return;
        }
        let Some((_instance_id, _request, _ratio, estimated_basis)) = preview else {
            self.record_gated_skip();
            return;
        };
        let Some(ticket) = self.demand_ticket(
            firm,
            GameDemandAction::StickerCraft,
            tick,
            now_ms,
            0,
            estimated_basis,
            score,
        ) else {
            return;
        };
        self.bot_sticker_craft(firm, now_ms);
        let succeeded = self.revision != ticket.before_revision;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.sticker_crafts = metrics.sticker_crafts.saturating_add(1);
        }
    }

    fn demand_craft_scrape_action(&mut self, firm: &BotFirm, tick: u64, now_ms: i64) {
        let _ = tick;
        let preview = self.demand_sticker_scrape_preview(firm);
        let (ratio, attention_bonus) =
            preview
                .as_ref()
                .map_or((0, 0), |(instance_id, _, ratio, _)| {
                    let skus: Vec<String> = self
                        .inventory
                        .instances
                        .get(instance_id)
                        .map(|instance| vec![instance.sku.clone()])
                        .unwrap_or_default();
                    (*ratio, self.demand_attention_bonus(firm, &skus))
                });
        let score = self.game_demand_score_with_inputs(
            firm,
            GameDemandAction::StickerScrape,
            now_ms,
            ratio,
            attention_bonus,
        );
        if score <= 0 {
            self.record_gated_skip();
            return;
        }
        let Some((instance_id, request, _ratio, consumed_basis)) = preview else {
            self.record_gated_skip();
            return;
        };
        let Some(ticket) = self.demand_ticket(
            firm,
            GameDemandAction::StickerScrape,
            tick,
            now_ms,
            0,
            consumed_basis,
            score,
        ) else {
            return;
        };
        let result = self.scrape_sticker(&firm.actor_id, &instance_id, &request, now_ms);
        let succeeded = result.is_ok() && self.revision != ticket.before_revision;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.sticker_scrapes = metrics.sticker_scrapes.saturating_add(1);
        }
    }

    /// Shared Armory venue action. Returns `true` when a real mutation happened.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_game_demand_armory_action(&mut self, firm_id: &str, now_ms: i64) -> bool {
        let Some(firm) = self.bot_firm_snapshot(firm_id) else {
            return false;
        };

        if !firm.is_active() {
            return false;
        }
        let actor_id = firm.actor_id.clone();
        if !self.rules.simulation.game_demand.enabled {
            return self.bot_armory_activity_legacy(&firm, now_ms);
        }
        let tick = u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0);
        let mut acted = false;
        let price = self.rules.armory.pass_price_cents.max(1);
        let balance = self.venue_balance(&actor_id, Wallet::Vault);
        let active_passes = self.armory_state_for(&actor_id).map_or(
            0,
            crate::progression::state::PlayerArmoryState::active_pass_count,
        );
        let max_passes = usize::from(self.rules.armory.max_active_passes.max(1));
        let pass_score =
            self.demand_action_score(&firm, GameDemandAction::ArmoryPass, tick, now_ms, &[]);
        if pass_score > 0
            && active_passes < max_passes
            && balance >= price.saturating_add(5_000)
            && let Some(ticket) = self.demand_ticket(
                &firm,
                GameDemandAction::ArmoryPass,
                tick,
                now_ms,
                price,
                0,
                pass_score,
            )
        {
            let result = crate::progression::armory::buy_armory_pass(self, &actor_id, now_ms);
            let succeeded = result.is_ok() && self.revision != ticket.before_revision;
            let execution = self.finish_demand_ticket(&ticket, succeeded);
            if execution.succeeded {
                let metrics = &mut self.bots.game_demand.metrics;
                metrics.armory_passes_bought = metrics.armory_passes_bought.saturating_add(1);
                metrics.armory_spend_cents = metrics
                    .armory_spend_cents
                    .saturating_add(execution.spend_cents);
                acted = true;
            }
        }
        let credits = self.armory_credits_for(&actor_id);
        if credits > 0 {
            let views = self.armory_offer_views(&actor_id);
            let chosen_offer = views
                .iter()
                .filter(|view| view.can_redeem)
                .min_by_key(|view| (view.offer.cost_credits, view.offer.id.as_str()))
                .map(|view| (view.offer.id.clone(), view.offer.cost_credits));
            if let Some((offer_id, offer_cost_credits)) = chosen_offer {
                let redeem_score = self.demand_action_score(
                    &firm,
                    GameDemandAction::ArmoryRedeem,
                    tick,
                    now_ms,
                    &[],
                );
                let credit_value = crate::progression::armory::armory_credit_value_cents(self);
                let redemption_value = i64::try_from(offer_cost_credits)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(credit_value)
                    .max(0);
                if redeem_score > 0
                    && let Some(ticket) = self.demand_ticket(
                        &firm,
                        GameDemandAction::ArmoryRedeem,
                        tick,
                        now_ms,
                        0,
                        redemption_value,
                        redeem_score,
                    )
                {
                    let result = crate::progression::armory::redeem_armory_offer(
                        self, &actor_id, &offer_id, now_ms,
                    );
                    let succeeded = result.is_ok() && self.revision != ticket.before_revision;
                    let execution = self.finish_demand_ticket(&ticket, succeeded);
                    if execution.succeeded {
                        let metrics = &mut self.bots.game_demand.metrics;
                        metrics.armory_redemptions = metrics.armory_redemptions.saturating_add(1);
                        metrics.prizes_minted = metrics.prizes_minted.saturating_add(1);
                        acted = true;
                    }
                }
            }
        }
        acted
    }

    fn bot_armory_activity_legacy(&mut self, firm: &BotFirm, now_ms: i64) -> bool {
        let mut acted = false;
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        let price = self.rules.armory.pass_price_cents.max(1);
        let active_passes = self.armory_state_for(&firm.actor_id).map_or(
            0,
            crate::progression::state::PlayerArmoryState::active_pass_count,
        );
        let max_passes = usize::from(self.rules.armory.max_active_passes.max(1));
        if active_passes < max_passes
            && balance >= price.saturating_add(5_000)
            && crate::progression::armory::buy_armory_pass(self, &firm.actor_id, now_ms).is_ok()
        {
            acted = true;
        }
        let credits = self.armory_credits_for(&firm.actor_id);
        if credits > 0 {
            let views = self.armory_offer_views(&firm.actor_id);
            let chosen = views
                .iter()
                .filter(|view| view.can_redeem)
                .min_by(|left, right| {
                    (left.offer.cost_credits, left.offer.id.as_str())
                        .cmp(&(right.offer.cost_credits, right.offer.id.as_str()))
                })
                .map(|view| (view.offer.id.clone(), view.offer.cost_credits));
            if let Some((offer_id, _offer_cost_credits)) = chosen
                && crate::progression::armory::redeem_armory_offer(
                    self,
                    &firm.actor_id,
                    &offer_id,
                    now_ms,
                )
                .is_ok()
            {
                acted = true;
            }
        }
        acted
    }

    /// Shared Games venue action (profile or autonomous agent) with optional
    /// deterministic demand gating. Disabled mode preserves the legacy
    /// profile-only 3-phase hook exactly.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_game_demand_games_action(
        &mut self,
        firm: &BotFirm,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if !self.rules.simulation.game_demand.enabled {
            return self.bot_games_venue_action_legacy(firm, tick_index, now_ms);
        }
        if !self.games_catalog.is_available() {
            return BotActionOutcome::Skipped;
        }
        let hot = self.bots.hot_skus.clone();
        let mut actions = Vec::new();
        if self.rules.simulation.game_demand.cases_enabled {
            actions.push(GameDemandAction::CaseOpen);
        }
        if self.rules.simulation.game_demand.battles_enabled {
            actions.push(GameDemandAction::Battle);
        }
        if self.rules.simulation.game_demand.upgrader_enabled {
            actions.push(GameDemandAction::Upgrader);
        }
        if actions.is_empty() {
            return BotActionOutcome::Skipped;
        }
        let start = usize::try_from(tick_index.wrapping_add(fnv1a_local(firm.id.as_bytes())))
            .unwrap_or(0)
            % actions.len();
        let mut attempted = false;
        for step in 0..actions.len() {
            let action = actions[(start + step) % actions.len()];
            let outcome = match action {
                GameDemandAction::CaseOpen => {
                    self.demand_games_case_action(firm, tick_index, now_ms, &hot)
                }
                GameDemandAction::Battle => {
                    self.demand_games_battle_action(firm, tick_index, now_ms)
                }
                GameDemandAction::Upgrader => {
                    self.demand_games_upgrader_action(firm, tick_index, now_ms)
                }
                _ => None,
            };
            if let Some(succeeded) = outcome {
                attempted = true;
                if succeeded {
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

    fn demand_games_case_action(
        &mut self,
        firm: &BotFirm,
        tick: u64,
        now_ms: i64,
        hot: &[String],
    ) -> Option<bool> {
        let score = self.demand_action_score(firm, GameDemandAction::CaseOpen, tick, now_ms, hot);
        if score <= 0 {
            self.record_gated_skip();
            return None;
        }
        let (case_id, _rtp, _attention) =
            self.demand_best_case(firm, GameDemandAction::CaseOpen, tick)?;
        let case = self.games_catalog.case(&case_id)?.clone();
        let cfg = &self.rules.simulation.game_demand;
        let mut qty =
            if matches!(firm.archetype.as_str(), "whale" | "collector_fund") || score >= 8_500 {
                2_u32
            } else {
                1_u32
            };
        let mut cost = case.price_cents.saturating_mul(i64::from(qty));
        if cost > cfg.max_spend_per_action_cents || cost <= 0 {
            qty = 1;
            cost = case.price_cents;
        }
        if cost > cfg.max_spend_per_action_cents {
            self.record_cap_skip();
            return None;
        }
        let ticket = self.demand_ticket(
            firm,
            GameDemandAction::CaseOpen,
            tick,
            now_ms,
            cost,
            0,
            score,
        )?;
        let result = self.open_game_cases(
            &firm.actor_id,
            &case_id,
            &OpenGameCasesRequest { qty: Some(qty) },
            now_ms,
        );
        let (succeeded, opened_qty, spend, value) = match &result {
            Ok(res) if self.revision != ticket.before_revision => (
                true,
                res.qty,
                res.total_cost_cents,
                res.total_estimated_value_cents,
            ),
            _ => (false, 0, 0, 0),
        };
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.case_open_requests = metrics.case_open_requests.saturating_add(1);
            metrics.cases_opened = metrics.cases_opened.saturating_add(u64::from(opened_qty));
            metrics.case_spend_cents = metrics.case_spend_cents.saturating_add(spend);
            metrics.case_value_cents = metrics.case_value_cents.saturating_add(value);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(u64::from(opened_qty));
        }
        Some(execution.succeeded)
    }

    fn demand_games_battle_action(
        &mut self,
        firm: &BotFirm,
        tick: u64,
        now_ms: i64,
    ) -> Option<bool> {
        let score = self.demand_action_score(firm, GameDemandAction::Battle, tick, now_ms, &[]);
        if score <= 0 {
            self.record_gated_skip();
            return None;
        }
        let (case_id, _rtp, _attention) =
            self.demand_best_case(firm, GameDemandAction::Battle, tick)?;
        let request = BattleRequest {
            case_ids: vec![case_id],
            opponents: 1,
            mode: domain::games::BattleMode::default(),
        };
        let fee = match self.battle_quote(&firm.actor_id, &request) {
            Ok(quote) if quote.can_execute => quote.entry_fee_cents.unwrap_or(0),
            _ => return None,
        };
        if fee <= 0 {
            return None;
        }
        let ticket =
            self.demand_ticket(firm, GameDemandAction::Battle, tick, now_ms, fee, 0, score)?;
        let result = self.execute_case_battle(&firm.actor_id, &request, now_ms);
        let (succeeded, value, prize_count) = match &result {
            Ok(res) if self.revision != ticket.before_revision => (
                true,
                res.total_outcome_value_cents,
                u64::try_from(
                    res.seats
                        .iter()
                        .map(|seat| seat.outcomes.len())
                        .sum::<usize>(),
                )
                .unwrap_or(0),
            ),
            _ => (false, 0, 0),
        };
        let _ = value;
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.battles_played = metrics.battles_played.saturating_add(1);
            metrics.battle_entry_spend_cents = metrics
                .battle_entry_spend_cents
                .saturating_add(execution.spend_cents);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(prize_count);
        }
        Some(execution.succeeded)
    }

    fn demand_games_upgrader_action(
        &mut self,
        firm: &BotFirm,
        tick: u64,
        now_ms: i64,
    ) -> Option<bool> {
        let score = self.demand_action_score(firm, GameDemandAction::Upgrader, tick, now_ms, &[]);
        if score <= 0 {
            self.record_gated_skip();
            return None;
        }
        let Some((request, stake_value)) = self.demand_upgrader_plan(firm) else {
            self.record_gated_skip();
            return None;
        };
        let ticket = self.demand_ticket(
            firm,
            GameDemandAction::Upgrader,
            tick,
            now_ms,
            stake_value,
            0,
            score,
        )?;
        let result = self.execute_upgrade(&firm.actor_id, &request, now_ms);
        let (succeeded, won, delivered_count) = match &result {
            Ok(res) if self.revision != ticket.before_revision => {
                (true, res.won, u64::from(res.delivered.is_some()))
            }
            _ => (false, false, 0),
        };
        let execution = self.finish_demand_ticket(&ticket, succeeded);
        if execution.succeeded {
            let metrics = &mut self.bots.game_demand.metrics;
            metrics.upgrades_attempted = metrics.upgrades_attempted.saturating_add(1);
            if won {
                metrics.upgrades_won = metrics.upgrades_won.saturating_add(1);
            }
            metrics.upgrade_stake_value_cents = metrics
                .upgrade_stake_value_cents
                .saturating_add(stake_value);
            metrics.prizes_minted = metrics.prizes_minted.saturating_add(delivered_count);
        }
        Some(execution.succeeded)
    }

    #[allow(clippy::too_many_lines)]
    fn bot_games_venue_action_legacy(
        &mut self,
        firm: &BotFirm,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        if self.profile(&firm.actor_id).is_none() {
            return BotActionOutcome::Skipped;
        }
        if !self.games_catalog.is_available() {
            return BotActionOutcome::Skipped;
        }
        let phase = tick_index
            .wrapping_add(fnv1a_local(firm.id.as_bytes()))
            .wrapping_rem(3);
        let cases: Vec<String> = self
            .games_catalog
            .cases()
            .iter()
            .filter(|case| self.games_catalog.case_availability(self, case).available)
            .map(|case| case.id.clone())
            .collect();
        let Some(case_id) = cases
            .get(usize::try_from(phase).unwrap_or(0) % cases.len().max(1))
            .cloned()
        else {
            return BotActionOutcome::Skipped;
        };
        let revision_before = self.revision;
        match phase {
            0 => {
                let Ok(result) = self.open_game_cases(
                    &firm.actor_id,
                    &case_id,
                    &crate::games::OpenGameCasesRequest { qty: Some(1) },
                    now_ms,
                ) else {
                    return BotActionOutcome::Skipped;
                };
                let _ = result;
            }
            1 => {
                let quote = self.battle_quote(
                    &firm.actor_id,
                    &crate::games::BattleRequest {
                        case_ids: vec![case_id.clone()],
                        opponents: 1,
                        mode: crate::games::BattleMode::default(),
                    },
                );
                let Ok(quote) = quote else {
                    return BotActionOutcome::Skipped;
                };
                if !quote.can_execute
                    || quote.entry_fee_cents.is_none_or(|fee| {
                        self.venue_balance(&firm.actor_id, domain::enums::Wallet::Vault) < fee
                    })
                {
                    return BotActionOutcome::Skipped;
                }
                let Ok(result) = self.execute_case_battle(
                    &firm.actor_id,
                    &crate::games::BattleRequest {
                        case_ids: vec![case_id],
                        opponents: 1,
                        mode: crate::games::BattleMode::default(),
                    },
                    now_ms,
                ) else {
                    return BotActionOutcome::Skipped;
                };
                let _ = result;
            }
            _ => {
                let input = self
                    .bot_owned_skus_bounded(&firm.actor_id, 8)
                    .into_iter()
                    .find(|sku| {
                        self.catalog.sku(sku).is_some_and(|meta| meta.stackable)
                            && crate::games::is_games_eligible_sku(self, sku)
                    });
                let Some(input_sku) = input else {
                    return BotActionOutcome::Skipped;
                };
                let Ok(page) = self.upgrader_targets(
                    Some(&firm.actor_id),
                    &crate::games::UpgraderTargetRequest {
                        limit: Some(5),
                        ..Default::default()
                    },
                ) else {
                    return BotActionOutcome::Skipped;
                };
                for target in page.items.into_iter().take(5) {
                    if target.sku == input_sku {
                        continue;
                    }
                    let request = crate::games::UpgradeRequest {
                        stacks: vec![crate::games::UpgradeStackInput {
                            sku: input_sku.clone(),
                            qty: 1,
                        }],
                        target_sku: Some(target.sku),
                        ..Default::default()
                    };
                    let Ok(preview) = self.preview_upgrade(&firm.actor_id, &request) else {
                        continue;
                    };
                    if !preview.valid {
                        continue;
                    }
                    if self
                        .execute_upgrade(&firm.actor_id, &request, now_ms)
                        .is_ok()
                    {
                        break;
                    }
                }
            }
        }
        if self.revision == revision_before {
            BotActionOutcome::Skipped
        } else {
            BotActionOutcome::Success
        }
    }

    /// Whether an active autonomous agent is eligible for Games venue demand
    /// scheduling when `game_demand.enabled` is on.
    #[must_use]
    pub(crate) fn bot_game_demand_agent_eligible(&self, firm: &BotFirm) -> bool {
        firm.is_active()
            && !firm.is_analyst
            && self.rules.simulation.game_demand.enabled
            && (self.rules.simulation.game_demand.cases_enabled
                || self.rules.simulation.game_demand.battles_enabled
                || self.rules.simulation.game_demand.upgrader_enabled)
    }

    /// Deterministic per-archetype demand score for diagnostics (used by tests
    /// and future T50/T58 read models) without mutating state.
    #[must_use]
    pub fn npc_game_demand_score_bps(
        &self,
        actor_id: &str,
        action: GameDemandAction,
        tick_index: u64,
    ) -> Option<i64> {
        let actor = self.resolve_game_actor(actor_id).ok()?;
        if actor.kind != GameActorKind::Agent {
            return None;
        }
        let firm_id = actor.firm_id?;
        let firm = self.bots.bots.get(&firm_id)?;
        if !firm.is_active() || !self.rules.simulation.game_demand.enabled {
            return None;
        }
        let hot = self.bots.hot_skus.clone();
        Some(self.compute_game_demand_score(
            firm,
            action,
            tick_index,
            self.game_demand_tick_end_ms(tick_index),
            &hot,
        ))
    }
}
