use domain::enums::Wallet;
use domain::rng::splitmix64;

use super::super::super::{BotFirm, fnv1a_local, regime_risk_multiplier_bps};
use super::types::{EV_RATIO_BASELINE_BPS, GameDemandAction, MAX_DEMAND_SCORE_BPS};
use crate::valuation::mul_div_sat;
use crate::world::World;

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

pub(super) fn demand_roll(seed: u64, firm_id: &str, action: GameDemandAction, tick: u64) -> i64 {
    let mixed = seed
        ^ fnv1a_local(firm_id.as_bytes())
        ^ fnv1a_local(action.as_str().as_bytes()).rotate_left(17)
        ^ splitmix64(tick.wrapping_add(0x9E37_79B9_7F4A_7C15));
    i64::try_from(splitmix64(mixed) % 10_000).unwrap_or(9_999)
}

impl World {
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
    pub(super) fn compute_game_demand_score(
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

    pub(super) fn game_demand_score_with_inputs(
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

    pub(super) fn demand_action_score(
        &self,
        firm: &BotFirm,
        action: GameDemandAction,
        tick: u64,
        now_ms: i64,
        hot: &[String],
    ) -> i64 {
        self.compute_game_demand_score(firm, action, tick, now_ms, hot)
    }
}
