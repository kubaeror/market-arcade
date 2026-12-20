//! Typed subset of `data/content/config.json` used by the world bootstrap.
//!
//! The config file carries many sections consumed by later tasks. This module
//! deserializes the envelope and the sections the world clock, sessions,
//! difficulties, lockers and codes need now; unknown sections are ignored so
//! the engine never rejects data added for a later subsystem. Later tasks
//! extend this struct with the sections they own.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::enums::{Difficulty, Wallet};
use crate::error::DomainError;
use crate::money::{Bps, Micro, Money};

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
    pub fees: FeeRules,
}

/// `clock` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockConfig {
    /// Length of one game tick in milliseconds (300 000 = 5 minutes).
    pub tick_ms: u64,
    /// Allowed online speed multipliers (1, 5, 10, 25, 100, 250, 1000).
    pub speed_presets: Vec<u64>,
    /// Default speed when a session starts.
    #[serde(default = "default_speed")]
    pub default_speed: u64,
    /// Offline catch-up speed (always 1).
    #[serde(default = "default_speed")]
    pub offline_catchup_speed: u64,
}

const fn default_speed() -> u64 {
    1
}

/// `session` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionConfig {
    /// Expected heartbeat interval in real seconds.
    pub heartbeat_seconds: u64,
    /// Session ends after this many real seconds without a heartbeat.
    pub inactive_end_seconds: u64,
}

/// `locks` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocksConfig {
    /// Purchase lock in game milliseconds.
    pub purchase_lock_ms: u64,
    /// Reward/container/trade-up/armory lock in game milliseconds.
    pub reward_lock_ms: u64,
    /// Offer expiry in game milliseconds.
    pub offer_expiry_ms: u64,
    /// Default trade lock multiplier in bps (10 000 = 1.0).
    pub trade_lock_multiplier_default_bps: u64,
}

/// One seller-fee tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeeTier {
    /// Upper gross bound in cents (exclusive); `None` means unbounded.
    pub below_gross_cents: Option<i64>,
    /// Fee rate in basis points.
    pub rate_bps: u64,
}

/// Per-difficulty profile from `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DifficultyProfile {
    /// Display name.
    pub name: String,
    /// Short English description shown in the profile picker.
    pub description: String,
    /// Starting Market Balance in cents.
    pub starting_market_cents: i64,
    /// Starting Vault Balance in cents.
    pub starting_vault_cents: i64,
    /// Ordered seller-fee tiers; the first tier whose bound exceeds gross wins.
    pub seller_fee_tiers: Vec<FeeTier>,
    /// VAULT730 listing markup over Steam Price in bps.
    pub vault_base_markup_bps: u64,
    /// VAULT730 buyback margin in bps.
    pub vault_base_buyback_margin_bps: u64,
    /// Bot activity multiplier in micro-units.
    pub bot_activity_multiplier_micro: u64,
    /// Market volatility multiplier in micro-units.
    pub volatility_multiplier_micro: u64,
    /// Event frequency multiplier in micro-units.
    pub event_frequency_multiplier_micro: u64,
    /// Inclusive promo discount range in bps.
    pub promo_discount_range_bps: Vec<u64>,
    /// Promo stock multiplier in micro-units.
    pub promo_stock_multiplier_micro: u64,
    /// Quest cash reward multiplier in micro-units.
    pub quest_cash_reward_multiplier_micro: u64,
    /// Contact trust threshold multiplier in micro-units.
    pub trust_threshold_multiplier_micro: u64,
    /// Vault intake capacity multiplier in micro-units.
    pub intake_capacity_multiplier_micro: u64,
}

impl DifficultyProfile {
    /// Starting balance for `wallet` in cents.
    #[must_use]
    pub const fn starting_balance(&self, wallet: Wallet) -> Money {
        match wallet {
            Wallet::Market => Money::from_cents(self.starting_market_cents),
            Wallet::Vault => Money::from_cents(self.starting_vault_cents),
        }
    }

    /// Seller fee rate for a gross sale of `gross_cents`.
    #[must_use]
    pub fn seller_fee_bps(&self, gross_cents: i64) -> Bps {
        for tier in &self.seller_fee_tiers {
            if tier
                .below_gross_cents
                .is_none_or(|bound| gross_cents < bound)
            {
                return Bps::from_bps(i64::try_from(tier.rate_bps).unwrap_or(i64::MAX));
            }
        }
        Bps::ZERO
    }

    /// Quest cash reward after the difficulty multiplier (half-up cents).
    #[must_use]
    pub fn quest_cash_reward(&self, base_cents: Money) -> Option<Money> {
        base_cents.apply_micro(Micro::from_micro(
            i64::try_from(self.quest_cash_reward_multiplier_micro).ok()?,
        ))
    }

    /// Scales a base trust threshold by the difficulty multiplier.
    #[must_use]
    pub fn trust_threshold(&self, base_xp: i64) -> Option<i64> {
        Micro::from_micro(i64::try_from(self.trust_threshold_multiplier_micro).ok()?)
            .apply_i64(base_xp)
    }
}

/// Default locker templates and limits from `lockers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockerRules {
    /// Default lockers created for every new profile.
    pub default_lockers: Vec<LockerTemplate>,
    /// Maximum lockers per profile.
    pub max_lockers: u32,
    /// Maximum auto-file rules per profile.
    pub max_auto_file_rules: u32,
    /// Default auto-file rules (currently empty).
    #[serde(default)]
    pub default_auto_file_rules: Vec<Value>,
}

/// One default locker template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockerTemplate {
    /// Display name.
    pub name: String,
    /// Icon key.
    pub icon: String,
    /// `#rrggbb` accent color.
    pub color: String,
}

/// `fees` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeeRules {
    /// Exchange commission in bps.
    pub exchange_commission_bps: u64,
    /// Wanted Board commission in bps.
    pub wanted_commission_bps: u64,
    /// Inclusive OTC commission range in bps.
    pub otc_commission_range_bps: Vec<u64>,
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
