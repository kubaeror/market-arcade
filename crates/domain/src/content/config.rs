//! Top-level `config.json` envelope and cross-section validation.
//!
//! Section types live in focused submodules and are re-exported here so
//! existing `content::config::*` imports stay stable. Unknown sections are
//! ignored so the engine never rejects data added for a later subsystem.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::enums::Difficulty;
use crate::error::DomainError;

#[path = "armory_config.rs"]
mod armory_config;
pub use armory_config::ArmoryConfig;

#[path = "bots_config.rs"]
mod bots_config;
pub use bots_config::{BotsConfig, CapitalTierConfig};

#[path = "difficulty_config.rs"]
mod difficulty_config;
pub use difficulty_config::{DifficultyProfile, FeeTier};

#[path = "leagues_config.rs"]
mod leagues_config;
pub use leagues_config::{LeagueDivisionConfig, LeaguesConfig};

#[path = "valuation_config.rs"]
mod valuation_config;
pub use valuation_config::{
    FvmValuation, MarketConfig, ReferenceValuation, TapeImpactValuation, ValuationConfig,
};

#[path = "world_config.rs"]
mod world_config;
pub use world_config::{
    ClockConfig, FeeRules, LockerRules, LockerTemplate, LocksConfig, RiskCapsConfig, SessionConfig,
};

pub use super::special_config::{CreditConfig, PredictionsConfig};
pub use super::vault_config::{
    BoomsConfig, CraftingConfig, PromoConfig, ProvenanceConfig, VaultConfig,
};
pub use super::venue_config::{
    LotHouseConfig, QuietDepthConfig, QuietDeskConfig, QuietExposureConfig, QuietLeakConfig,
    VenueFeesConfig,
};

/// Top-level `config.json` document (envelope plus Task 4 sections).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameConfig {
    /// Content schema version; must be `1`.
    pub schema_version: u32,
    /// Semantic content version (for example `1.0.0`).
    pub content_version: String,
    /// RFC 3339 generation timestamp.
    pub generated_at: String,
    /// Game name.
    #[serde(default)]
    pub game: String,
    /// Currency code; always `USD`.
    #[serde(default)]
    pub currency: String,
    /// Clock and speed presets.
    pub clock: ClockConfig,
    /// Session heartbeat and inactivity window.
    pub session: SessionConfig,
    /// Trade lock durations.
    pub locks: LocksConfig,
    /// Per-difficulty starting conditions and multipliers.
    pub difficulty: BTreeMap<String, DifficultyProfile>,
    /// Default locker definitions and limits.
    pub lockers: LockerRules,
    /// Commission rates.
    #[serde(default)]
    pub fees: VenueFeesConfig,
    /// Market order-book anchors (Task 5).
    #[serde(default)]
    pub market: MarketConfig,
    /// Reference price / FVM valuation parameters (Task 5).
    #[serde(default)]
    pub valuation: ValuationConfig,
    /// Risk/limit caps.
    #[serde(default)]
    pub risk_caps: RiskCapsConfig,
    /// VAULT730 pricing, intake and house anchors (Task 6).
    #[serde(default)]
    pub vault: VaultConfig,
    /// Promo defaults (Task 6) and hero campaign anchors (Batch P).
    #[serde(default)]
    pub promos: PromoConfig,
    /// Deterministic category/collection boom scheduler anchors (Batch P).
    #[serde(default)]
    pub booms: BoomsConfig,
    /// Provenance eligibility, premium caps and certification (Task 6).
    #[serde(default)]
    pub provenance: ProvenanceConfig,
    /// Container, trade-up, sticker craft and unique pricing config
    /// (Task 6).
    #[serde(default)]
    pub crafting: CraftingConfig,
    /// Quiet Desk anchors (Task 7).
    #[serde(default)]
    pub quiet_desk: QuietDeskConfig,
    /// Lot House anchors (Task 7).
    #[serde(default)]
    pub lot_house: LotHouseConfig,
    /// Armory Pass, credit and rotation anchors (Task 8).
    #[serde(default)]
    pub armory: ArmoryConfig,
    /// Trader league rules (Task 9).
    #[serde(default)]
    pub leagues: LeaguesConfig,
    /// Bot ecosystem capital tiers and counts (Task 9/11).
    #[serde(default)]
    pub bots: BotsConfig,
    /// Credit / Inventory Lombard anchors (Task 10).
    #[serde(default)]
    pub credit: CreditConfig,
    /// Prediction market anchors (Task 10).
    #[serde(default)]
    pub predictions: PredictionsConfig,
}

impl GameConfig {
    /// Validates the anchors the world depends on.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] when a required anchor is
    /// missing or inconsistent.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.schema_version != 1 {
            return Err(DomainError::InvalidConfig(format!(
                "unsupported content schema version {}",
                self.schema_version
            )));
        }
        if self.clock.tick_ms == 0 {
            return Err(DomainError::InvalidConfig(
                "clock.tick_ms must be positive".to_string(),
            ));
        }
        if self.clock.speed_presets.is_empty() {
            return Err(DomainError::InvalidConfig(
                "clock.speed_presets must not be empty".to_string(),
            ));
        }
        if !self.clock.speed_presets.contains(&1) {
            return Err(DomainError::InvalidConfig(
                "clock.speed_presets must include 1".to_string(),
            ));
        }
        if self
            .clock
            .speed_presets
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
        {
            return Err(DomainError::InvalidConfig(
                "clock.speed_presets must be strictly ascending".to_string(),
            ));
        }
        if self.clock.offline_catchup_speed != 1 {
            return Err(DomainError::InvalidConfig(
                "clock.offline_catchup_speed must be 1".to_string(),
            ));
        }
        if self.session.heartbeat_seconds == 0 {
            return Err(DomainError::InvalidConfig(
                "session.heartbeat_seconds must be positive".to_string(),
            ));
        }
        if self.session.inactive_end_seconds < self.session.heartbeat_seconds {
            return Err(DomainError::InvalidConfig(
                "session.inactive_end_seconds must be >= heartbeat_seconds".to_string(),
            ));
        }
        if self.market.tick_candle_history_ticks == 0
            || self.market.recent_trades_limit == 0
            || self.market.tape_history_entries == 0
            || self.market.big_print_threshold_cents <= 0
            || self.market.ladder_min_steps < 2
            || self.market.ladder_max_steps < self.market.ladder_min_steps
        {
            return Err(DomainError::InvalidConfig(
                "invalid market configuration anchors".to_string(),
            ));
        }
        if self.valuation.reference.min_price_cents <= 0
            || self.valuation.fvm.min_cents <= 0
            || self.valuation.tape_impact.min_impact_cents <= 0
        {
            return Err(DomainError::InvalidConfig(
                "valuation minimum prices must be positive".to_string(),
            ));
        }
        for difficulty in Difficulty::ALL {
            let Some(profile) = self.difficulty.get(difficulty.as_str()) else {
                return Err(DomainError::InvalidConfig(format!(
                    "difficulty `{difficulty}` missing from config"
                )));
            };
            if profile.starting_market_cents < 0 || profile.starting_vault_cents < 0 {
                return Err(DomainError::InvalidConfig(format!(
                    "difficulty `{difficulty}` has negative starting balances"
                )));
            }
            if profile.seller_fee_tiers.is_empty() {
                return Err(DomainError::InvalidConfig(format!(
                    "difficulty `{difficulty}` has no seller fee tiers"
                )));
            }
            if profile
                .seller_fee_tiers
                .last()
                .is_some_and(|tier| tier.below_gross_cents.is_some())
            {
                return Err(DomainError::InvalidConfig(format!(
                    "difficulty `{difficulty}` seller fee tiers must end with an unbounded tier"
                )));
            }
        }
        self.validate_vault_and_crafting()?;
        self.validate_armory()
    }

    fn validate_armory(&self) -> Result<(), DomainError> {
        let armory = &self.armory;
        if armory.pass_price_cents <= 0
            || armory.max_active_passes == 0
            || armory.credits_per_pass == 0
            || armory.xp_per_credit == 0
            || armory.rotation_weeks == 0
            || armory.redeem_lock_ms == 0
            || armory.offer_cost_credits_range.len() != 2
            || armory.offer_cost_credits_range[0] == 0
            || armory.offer_cost_credits_range[0] > armory.offer_cost_credits_range[1]
            || armory.offer_profile_limit_range.len() != 2
            || armory.offer_profile_limit_range[0] == 0
            || armory.offer_profile_limit_range[0] > armory.offer_profile_limit_range[1]
            || armory.bot_redemption_limit_per_offer == 0
            || armory.bot_redemption_limit_per_rotation == 0
        {
            return Err(DomainError::InvalidConfig(
                "invalid armory configuration anchors".to_string(),
            ));
        }
        for key in ["trade", "quest", "contract", "opening", "trade_up", "craft"] {
            if armory.xp_event_caps_per_day.get(key).copied().unwrap_or(0) == 0 {
                return Err(DomainError::InvalidConfig(format!(
                    "armory.xp_event_caps_per_day missing positive cap `{key}`"
                )));
            }
        }
        Ok(())
    }

    fn validate_vault_and_crafting(&self) -> Result<(), DomainError> {
        if self.vault.intake.k_soft_bps >= self.vault.intake.k_hard_bps {
            return Err(DomainError::InvalidConfig(
                "vault intake k_soft_bps must be below k_hard_bps".to_string(),
            ));
        }
        if self.vault.min_buyback_margin_bps >= 10_000 {
            return Err(DomainError::InvalidConfig(
                "vault min_buyback_margin_bps must be below 10000".to_string(),
            ));
        }
        if self.vault.intake.states.resume_threshold_bps >= 10_000 {
            return Err(DomainError::InvalidConfig(
                "vault resume_threshold_bps must be below 10000".to_string(),
            ));
        }
        if self.provenance.min_fvm_cents <= 0
            || self.crafting.containers.max_bulk_open == 0
            || self.crafting.trade_up.standard_inputs == 0
            || self.crafting.trade_up.covert_inputs == 0
            || self.crafting.stickers.max_slots == 0
            || self.crafting.stickers.apply_rate_bps >= 10_000
        {
            return Err(DomainError::InvalidConfig(
                "invalid Task 6 provenance/crafting anchors".to_string(),
            ));
        }
        let promos = &self.promos;
        if promos.max_concurrent == 0
            || promos.hero_min_active == 0
            || promos.hero_target_active < promos.hero_min_active
            || promos.max_hero_campaigns < promos.hero_target_active
            || promos.min_discount_bps == 0
            || promos.max_discount_bps < promos.min_discount_bps
            || promos.max_discount_bps >= 10_000
            || promos.clearance_discount_bps < promos.min_discount_bps
            || promos.clearance_discount_bps > promos.max_discount_bps
            || promos.duration_range_ms.len() != 2
            || promos.duration_range_ms[0] == 0
            || promos.duration_range_ms[0] >= promos.duration_range_ms[1]
            || promos.campaign_duration_range_ms.len() != 2
            || promos.campaign_duration_range_ms[0] == 0
            || promos.campaign_duration_range_ms[0] >= promos.campaign_duration_range_ms[1]
            || promos.stock_limit_range.len() != 2
            || promos.stock_limit_range[0] == 0
            || promos.stock_limit_range[0] > promos.stock_limit_range[1]
            || promos.featured_skus_range.len() != 2
            || promos.featured_skus_range[0] == 0
            || promos.featured_skus_range[0] > promos.featured_skus_range[1]
            || promos.promo_overhang_ms == 0
            || u64::from(promos.max_concurrent)
                < u64::from(promos.hero_min_active).saturating_mul(promos.featured_skus_range[0])
        {
            return Err(DomainError::InvalidConfig(
                "invalid promo/campaign configuration anchors".to_string(),
            ));
        }
        let booms = &self.booms;
        if booms.cadence_ms == 0
            || booms.max_active == 0
            || booms.duration_range_ms.len() != 2
            || booms.duration_range_ms[0] == 0
            || booms.duration_range_ms[0] >= booms.duration_range_ms[1]
            || booms.bust_chance_bps > 10_000
        {
            return Err(DomainError::InvalidConfig(
                "invalid booms configuration anchors".to_string(),
            ));
        }
        Ok(())
    }

    /// Returns the profile for `difficulty`, falling back to a validation
    /// error if the config was loaded without calling [`Self::validate`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] when the key is absent.
    pub fn difficulty_profile(
        &self,
        difficulty: Difficulty,
    ) -> Result<&DifficultyProfile, DomainError> {
        self.difficulty.get(difficulty.as_str()).ok_or_else(|| {
            DomainError::InvalidConfig(format!("difficulty `{difficulty}` missing from config"))
        })
    }

    /// Allowed online speeds.
    #[must_use]
    pub fn speed_presets(&self) -> &[u64] {
        &self.clock.speed_presets
    }

    /// Whether `speed` is an allowed preset.
    #[must_use]
    pub fn is_allowed_speed(&self, speed: u64) -> bool {
        self.clock.speed_presets.contains(&speed)
    }
}
