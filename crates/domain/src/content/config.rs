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

pub use super::special_config::{CreditConfig, PredictionsConfig};
pub use super::vault_config::{CraftingConfig, PromoConfig, ProvenanceConfig, VaultConfig};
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
    /// Promo defaults (Task 6).
    #[serde(default)]
    pub promos: PromoConfig,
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

/// `leagues` section (Task 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaguesConfig {
    /// Weeks in one season (8).
    #[serde(default = "default_season_weeks")]
    pub season_weeks: u8,
    /// Inclusive cohort size range (20..=30).
    #[serde(default = "default_cohort_range")]
    pub cohort_size_range: Vec<u16>,
    /// Fraction promoted each week in bps (2500 = top 25%).
    #[serde(default = "default_promote_ratio")]
    pub promote_ratio_bps: u32,
    /// Fraction demoted each week in bps (2000 = bottom 20%).
    #[serde(default = "default_demote_ratio")]
    pub demote_ratio_bps: u32,
    /// Minimum actions during a week to count as Active (1).
    #[serde(default = "default_inactivity_threshold")]
    pub inactivity_action_threshold: u32,
    /// Tiebreak order keys.
    #[serde(default = "default_tiebreak_order")]
    pub tiebreak_order: Vec<String>,
    /// Ordered divisions.
    #[serde(default = "default_league_divisions")]
    pub divisions: Vec<LeagueDivisionConfig>,
}

/// One league division entry from config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeagueDivisionConfig {
    /// Division id.
    pub id: String,
    /// Ascending display/skill order (1 = lowest).
    pub order: u32,
}

const fn default_season_weeks() -> u8 {
    8
}
fn default_cohort_range() -> Vec<u16> {
    vec![20, 30]
}
const fn default_promote_ratio() -> u32 {
    2_500
}
const fn default_demote_ratio() -> u32 {
    2_000
}
const fn default_inactivity_threshold() -> u32 {
    1
}
fn default_tiebreak_order() -> Vec<String> {
    vec![
        "liquidation_value".to_string(),
        "lower_drawdown".to_string(),
        "achieved_earlier".to_string(),
    ]
}
fn default_league_divisions() -> Vec<LeagueDivisionConfig> {
    [
        "bronze",
        "silver",
        "gold",
        "platinum",
        "diamond",
        "vault_elite",
    ]
    .into_iter()
    .enumerate()
    .map(|(index, id)| LeagueDivisionConfig {
        id: id.to_string(),
        order: u32::try_from(index + 1).unwrap_or(1),
    })
    .collect()
}

impl Default for LeaguesConfig {
    fn default() -> Self {
        Self {
            season_weeks: default_season_weeks(),
            cohort_size_range: default_cohort_range(),
            promote_ratio_bps: default_promote_ratio(),
            demote_ratio_bps: default_demote_ratio(),
            inactivity_action_threshold: default_inactivity_threshold(),
            tiebreak_order: default_tiebreak_order(),
            divisions: default_league_divisions(),
        }
    }
}

/// `bots` section: named ecosphere counts and finite capital tiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BotsConfig {
    /// Active counts keyed by difficulty then archetype.
    #[serde(default)]
    pub counts: BTreeMap<String, BTreeMap<String, u8>>,
    /// Capital tiers (tier, min/max cents, difficulty multiplier micro).
    #[serde(default)]
    pub capital_tiers: Vec<CapitalTierConfig>,
}

/// One bot capital tier entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapitalTierConfig {
    /// Tier number (1–4).
    pub tier: u8,
    /// Inclusive minimum net worth in cents.
    pub min_cents: i64,
    /// Inclusive maximum net worth in cents.
    pub max_cents: i64,
    /// Difficulty multiplier in micro-units.
    #[serde(default)]
    pub difficulty_multiplier_micro: BTreeMap<String, u64>,
}

/// `armory` section: pass price, credit math, rotation and XP caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryConfig {
    /// Armory Pass price in cents (default 999 = $9.99).
    #[serde(default = "default_armory_pass_price")]
    pub pass_price_cents: i64,
    /// Maximum concurrent active passes.
    #[serde(default = "default_armory_max_active")]
    pub max_active_passes: u8,
    /// Credits earned per completed pass.
    #[serde(default = "default_armory_credits")]
    pub credits_per_pass: u8,
    /// XP required per Armory credit.
    #[serde(default = "default_armory_xp_per_credit")]
    pub xp_per_credit: u64,
    /// Rotation length in weeks.
    #[serde(default = "default_armory_rotation_weeks")]
    pub rotation_weeks: u8,
    /// Inclusive offer cost range in credits.
    #[serde(default = "default_armory_cost_range")]
    pub offer_cost_credits_range: Vec<u8>,
    /// Inclusive per-profile redemption limit range.
    #[serde(default = "default_armory_limit_range")]
    pub offer_profile_limit_range: Vec<u8>,
    /// Reward lock applied to redeemed offers in game milliseconds.
    #[serde(default = "default_armory_redeem_lock")]
    pub redeem_lock_ms: u64,
    /// Daily XP caps per event type (`trade`, `quest`, `contract`, `opening`, `trade_up`, `craft`).
    #[serde(default = "default_armory_xp_caps")]
    pub xp_event_caps_per_day: BTreeMap<String, u64>,
    /// Per-offer redemption limit for non-profile actors/bots per rotation.
    #[serde(default = "default_bot_offer_limit")]
    pub bot_redemption_limit_per_offer: u8,
    /// Total redemption units per non-profile actor/bot per rotation.
    #[serde(default = "default_bot_rotation_limit")]
    pub bot_redemption_limit_per_rotation: u64,
}

const fn default_armory_pass_price() -> i64 {
    999
}
const fn default_armory_max_active() -> u8 {
    5
}
const fn default_armory_credits() -> u8 {
    40
}
const fn default_armory_xp_per_credit() -> u64 {
    100
}
const fn default_armory_rotation_weeks() -> u8 {
    4
}
fn default_armory_cost_range() -> Vec<u8> {
    vec![5, 40]
}
fn default_armory_limit_range() -> Vec<u8> {
    vec![5, 20]
}
const fn default_armory_redeem_lock() -> u64 {
    21_600_000
}
const fn default_bot_offer_limit() -> u8 {
    10
}
const fn default_bot_rotation_limit() -> u64 {
    40
}
fn default_armory_xp_caps() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("trade".to_string(), 1_000),
        ("quest".to_string(), 5_000),
        ("contract".to_string(), 3_000),
        ("opening".to_string(), 1_000),
        ("trade_up".to_string(), 1_000),
        ("craft".to_string(), 1_000),
    ])
}

impl Default for ArmoryConfig {
    fn default() -> Self {
        Self {
            pass_price_cents: default_armory_pass_price(),
            max_active_passes: default_armory_max_active(),
            credits_per_pass: default_armory_credits(),
            xp_per_credit: default_armory_xp_per_credit(),
            rotation_weeks: default_armory_rotation_weeks(),
            offer_cost_credits_range: default_armory_cost_range(),
            offer_profile_limit_range: default_armory_limit_range(),
            redeem_lock_ms: default_armory_redeem_lock(),
            xp_event_caps_per_day: default_armory_xp_caps(),
            bot_redemption_limit_per_offer: default_bot_offer_limit(),
            bot_redemption_limit_per_rotation: default_bot_rotation_limit(),
        }
    }
}

/// `risk_caps` section (market order/basket limits and position guards).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskCapsConfig {
    /// Max position share of float in bps.
    #[serde(default = "default_max_share")]
    pub max_position_share_of_float_bps: u64,
    /// Max units per order.
    #[serde(default = "default_max_order_units")]
    pub max_order_units: u64,
    /// Max basket legs.
    #[serde(default = "default_max_basket_legs")]
    pub max_basket_legs: u8,
    /// Max pending orders per owner.
    #[serde(default = "default_max_pending_orders")]
    pub max_pending_orders: u64,
    /// Liquidation net-worth hysteresis in bps.
    #[serde(default = "default_hysteresis")]
    pub liquidation_net_worth_hysteresis_bps: u64,
}

const fn default_max_share() -> u64 {
    9_000
}
const fn default_max_order_units() -> u64 {
    1_000
}
const fn default_max_basket_legs() -> u8 {
    10
}
const fn default_max_pending_orders() -> u64 {
    200
}
const fn default_hysteresis() -> u64 {
    8_000
}

impl Default for RiskCapsConfig {
    fn default() -> Self {
        Self {
            max_position_share_of_float_bps: default_max_share(),
            max_order_units: default_max_order_units(),
            max_basket_legs: default_max_basket_legs(),
            max_pending_orders: default_max_pending_orders(),
            liquidation_net_worth_hysteresis_bps: default_hysteresis(),
        }
    }
}

/// `market` section consumed by the order book, ladders and tape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketConfig {
    /// Notional threshold in cents at which a tape print gets `BIG PRINT`.
    pub big_print_threshold_cents: i64,
    /// Number of 5-minute tick candles retained per active SKU.
    pub tick_candle_history_ticks: u64,
    /// Minimum ladder steps.
    pub ladder_min_steps: u8,
    /// Maximum ladder steps.
    pub ladder_max_steps: u8,
    /// Recent trades retained per SKU.
    pub recent_trades_limit: u64,
    /// Bounded Global Tape history retained in the snapshot.
    pub tape_history_entries: u64,
    /// Default visible iceberg tip as bps of total size.
    pub iceberg_default_tip_bps: u64,
    /// Minimum iceberg tip quantity.
    pub iceberg_min_tip_qty: u64,
}

impl Default for MarketConfig {
    fn default() -> Self {
        Self {
            big_print_threshold_cents: 50_000,
            tick_candle_history_ticks: 500,
            ladder_min_steps: 2,
            ladder_max_steps: 10,
            recent_trades_limit: 100,
            tape_history_entries: 5_000,
            iceberg_default_tip_bps: 2_000,
            iceberg_min_tip_qty: 1,
        }
    }
}

/// Valuation configuration (Steam reference price, tape impact and FVM).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ValuationConfig {
    /// Reference price drift and mean-reversion parameters.
    #[serde(default)]
    pub reference: ReferenceValuation,
    /// Per-print impact parameters applied from Global Tape prints.
    #[serde(default)]
    pub tape_impact: TapeImpactValuation,
    /// Fair Value Mark blend parameters.
    #[serde(default)]
    pub fvm: FvmValuation,
}

/// Reference price (simulated Steam Price) parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceValuation {
    /// Minimum reference/FVM price in cents.
    pub min_price_cents: i64,
    /// Maximum symmetric daily anchor drift in bps.
    pub daily_drift_max_bps: i64,
    /// Daily anchor mean-reversion pull toward the catalog seed in bps.
    pub daily_mean_reversion_bps: i64,
    /// Per-tick reference pull toward the anchor in bps.
    pub tick_mean_reversion_bps: i64,
    /// Cap for a single event shock in bps.
    pub shock_max_bps: i64,
}

impl Default for ReferenceValuation {
    fn default() -> Self {
        Self {
            min_price_cents: 1,
            daily_drift_max_bps: 150,
            daily_mean_reversion_bps: 100,
            tick_mean_reversion_bps: 5,
            shock_max_bps: 5_000,
        }
    }
}

/// Per-print tape impact parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapeImpactValuation {
    /// Base impact as bps of the distance between trade price and reference.
    pub base_impact_bps: i64,
    /// Minimum move in cents for every public print (never zero).
    pub min_impact_cents: i64,
    /// Cap of a single print's move relative to the current reference (bps).
    pub max_print_impact_bps: i64,
    /// Cap of the notional-to-liquidity ratio in bps (50 000 = 5x).
    pub max_size_ratio_bps: i64,
    /// Liquidity proxy units per liquidity tier.
    pub size_reference_units: BTreeMap<String, i64>,
    /// Relative credibility/weight of each venue in bps (10 000 = 1.0).
    pub venue_weights_bps: BTreeMap<String, i64>,
}

impl Default for TapeImpactValuation {
    fn default() -> Self {
        Self {
            base_impact_bps: 2_500,
            min_impact_cents: 1,
            max_print_impact_bps: 250,
            max_size_ratio_bps: 50_000,
            size_reference_units: BTreeMap::from([
                ("high".to_string(), 200),
                ("medium".to_string(), 80),
                ("low".to_string(), 25),
            ]),
            venue_weights_bps: BTreeMap::from([
                ("market".to_string(), 10_000),
                ("vault_retail".to_string(), 8_000),
                ("vault_buyback".to_string(), 6_000),
                ("exchange".to_string(), 5_000),
                ("wanted".to_string(), 5_000),
                ("otc".to_string(), 4_000),
                ("quiet".to_string(), 0),
                ("bundle".to_string(), 4_000),
                ("auction".to_string(), 5_000),
                ("liquidation".to_string(), 6_000),
            ]),
        }
    }
}

/// Fair Value Mark blend parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FvmValuation {
    /// Minimum FVM price in cents.
    pub min_cents: i64,
    /// Maximum market weight (bps) per liquidity tier.
    pub liquidity_weights_bps: BTreeMap<String, i64>,
    /// Base confidence score (bps) per liquidity tier.
    pub liquidity_confidence_bps: BTreeMap<String, i64>,
    /// Relative weight of one-sided book quotes (bps of the two-sided weight).
    pub one_sided_quote_weight_bps: i64,
    /// Quote influence is clamped to this deviation from reference (bps).
    pub max_quote_deviation_bps: i64,
    /// Maximum FVM move per game tick (bps of the tick-start FVM).
    pub max_tick_move_bps: i64,
    /// Optional Vault quote weight (bps); ignored when the vault quote is absent.
    pub vault_weight_bps: i64,
    /// Hard cap for the attribute premium hook (bps).
    pub attribute_premium_cap_bps: i64,
}

impl Default for FvmValuation {
    fn default() -> Self {
        Self {
            min_cents: 1,
            liquidity_weights_bps: BTreeMap::from([
                ("high".to_string(), 4_000),
                ("medium".to_string(), 2_500),
                ("low".to_string(), 1_000),
            ]),
            liquidity_confidence_bps: BTreeMap::from([
                ("high".to_string(), 8_000),
                ("medium".to_string(), 5_000),
                ("low".to_string(), 2_500),
            ]),
            one_sided_quote_weight_bps: 2_500,
            max_quote_deviation_bps: 1_500,
            max_tick_move_bps: 300,
            vault_weight_bps: 2_000,
            attribute_premium_cap_bps: 1_500,
        }
    }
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
