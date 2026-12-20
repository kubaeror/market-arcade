//! `data/content/config.json` — global rules and economy anchors.
//!
//! All values are integers (cents, basis points, micro-units, game
//! milliseconds). Named sections and an optional top-level `comments` map
//! document each block; the engine reads only the typed fields.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

/// Config payload (everything except the shared envelope fields).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub game: String,
    pub currency: String,
    pub units: Units,
    pub clock: Clock,
    pub session: Session,
    pub locks: Locks,
    pub market: MarketRules,
    pub difficulty: BTreeMap<String, DifficultyProfile>,
    pub vault: VaultRules,
    pub promos: PromoDefaults,
    pub quiet_desk: QuietDeskRules,
    pub lot_house: LotHouseRules,
    pub armory: ArmoryRules,
    pub credit: CreditRules,
    pub predictions: PredictionRules,
    pub leagues: LeagueRules,
    pub provenance: ProvenanceRules,
    pub lockers: LockerRules,
    pub bots: BotRules,
    pub fees: FeeRules,
    pub risk_caps: RiskCaps,
    pub valuation: ValuationRules,
    pub crafting: CraftingRules,
    pub comments: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Units {
    pub money: String,
    pub rates: String,
    pub floats: String,
    pub duration: String,
    pub weights: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clock {
    pub tick_ms: u64,
    pub speed_presets: Vec<u64>,
    pub default_speed: u64,
    pub offline_catchup_speed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub heartbeat_seconds: u64,
    pub inactive_end_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locks {
    pub purchase_lock_ms: u64,
    pub reward_lock_ms: u64,
    pub offer_expiry_ms: u64,
    pub trade_lock_multiplier_default_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketRules {
    pub big_print_threshold_cents: i64,
    pub tick_candle_history_ticks: u64,
    pub ladder_min_steps: u8,
    pub ladder_max_steps: u8,
    pub recent_trades_limit: u64,
    pub tape_history_entries: u64,
    pub iceberg_default_tip_bps: u64,
    pub iceberg_min_tip_qty: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValuationRules {
    pub reference: ReferenceValuationRules,
    pub tape_impact: TapeImpactRules,
    pub fvm: FvmRules,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceValuationRules {
    pub min_price_cents: i64,
    pub daily_drift_max_bps: i64,
    pub daily_mean_reversion_bps: i64,
    pub tick_mean_reversion_bps: i64,
    pub shock_max_bps: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TapeImpactRules {
    pub base_impact_bps: i64,
    pub min_impact_cents: i64,
    pub max_print_impact_bps: i64,
    pub max_size_ratio_bps: i64,
    pub size_reference_units: BTreeMap<String, i64>,
    pub venue_weights_bps: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FvmRules {
    pub min_cents: i64,
    pub liquidity_weights_bps: BTreeMap<String, i64>,
    pub liquidity_confidence_bps: BTreeMap<String, i64>,
    pub one_sided_quote_weight_bps: i64,
    pub max_quote_deviation_bps: i64,
    pub max_tick_move_bps: i64,
    pub vault_weight_bps: i64,
    pub attribute_premium_cap_bps: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeeTier {
    /// Upper gross bound (cents, exclusive) of this tier; null = no upper bound.
    pub below_gross_cents: Option<i64>,
    pub rate_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DifficultyProfile {
    pub name: String,
    pub description: String,
    pub starting_market_cents: i64,
    pub starting_vault_cents: i64,
    pub seller_fee_tiers: Vec<FeeTier>,
    pub vault_base_markup_bps: u64,
    pub vault_base_buyback_margin_bps: u64,
    pub bot_activity_multiplier_micro: u64,
    pub volatility_multiplier_micro: u64,
    pub event_frequency_multiplier_micro: u64,
    pub promo_discount_range_bps: Vec<u64>,
    pub promo_stock_multiplier_micro: u64,
    pub quest_cash_reward_multiplier_micro: u64,
    pub trust_threshold_multiplier_micro: u64,
    pub intake_capacity_multiplier_micro: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultRules {
    pub min_buyback_margin_bps: u64,
    pub pricing: VaultPricing,
    pub intake: VaultIntake,
    pub house: HouseTreasury,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultPricing {
    pub supply_pressure_max_bps: u64,
    pub demand_pressure_max_bps: u64,
    pub volatility_premium_max_bps: u64,
    pub min_sale_cents: i64,
    pub min_buyback_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultIntake {
    pub k_soft_bps: u64,
    pub k_hard_bps: u64,
    pub base_target_units: BTreeMap<String, u64>,
    pub category_caps: BTreeMap<String, CategoryCap>,
    pub quota: IntakeQuota,
    pub states: IntakeStates,
    pub step_down: BuybackStepDown,
    pub initial: InitialStock,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryCap {
    pub max_units: u64,
    pub max_fvm_cents: i64,
    pub max_share_house_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeQuota {
    pub window_ms: u64,
    pub base_units_per_window: u64,
    pub base_value_cents_per_window: i64,
    pub per_sku_units_per_window: u64,
    /// Mina Park perk multipliers: index 0 = Trust 2 (+25%), index 1 = Trust 4 (+50%).
    pub mina_priority_bps: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeStates {
    /// Buyback quote multipliers for `LIMITED` state, stepped by stock ratio.
    pub limited_tier_multipliers_bps: Vec<u64>,
    /// `REOPENING` resumes when stock falls to this share of `soft_cap` (hysteresis).
    pub resume_threshold_bps: u64,
    pub state_min_duration_ms: u64,
    /// Share of the normal quota available during `REOPENING`.
    pub reopen_quota_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuybackStepDown {
    /// Quote multipliers applied stepwise as the house reserve depletes.
    pub reserve_low_multipliers_bps: Vec<u64>,
    /// Reserve share of target below which step-down begins.
    pub warning_threshold_bps: u64,
    /// Reserve share of target below which buyback is halted.
    pub halt_threshold_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialStock {
    pub wholesale_stamps: u64,
    pub wholesale_interval_ms: u64,
    pub unique_skin_stock_range: Vec<u64>,
    pub stackable_stock_range: Vec<u64>,
    pub flood_days_of_supply_threshold: u64,
    pub clearance_candidate_days_of_supply: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HouseTreasury {
    pub reserve_target_cents: i64,
    pub reserve_min_operating_cents: i64,
    pub recap_interval_ms: BTreeMap<String, u64>,
    pub recap_target_share_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromoDefaults {
    pub max_concurrent: u8,
    pub duration_range_ms: Vec<u64>,
    pub stock_limit_range: Vec<u64>,
    pub min_discount_bps: u64,
    pub clearance_discount_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuietDeskRules {
    /// Cipher cut by trust level 1–5, in bps of combined FVM value.
    pub cut_tiers_bps: Vec<u64>,
    pub buy_premium_range_bps: Vec<u64>,
    pub sell_discount_range_bps: Vec<u64>,
    pub depth: QuietDepth,
    pub exposure: ExposureRules,
    pub leak: LeakRules,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuietDepth {
    /// Max units per SKU per game day, by trust level 1–5.
    pub max_units_per_sku_per_day: Vec<u64>,
    /// Max single ticket size as share of estimated float, by trust 1–5.
    pub max_ticket_float_share_bps: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExposureRules {
    pub max: u8,
    pub cooling_off_threshold: u8,
    pub resume_threshold: u8,
    pub decay_per_game_day: u8,
    pub base_increment_per_trade: u8,
    pub counterparty_risk_increment: u8,
    /// Reduction of the increment by trust level 1–5.
    pub trust_increment_reduction_bps: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeakRules {
    /// Baseline leak chance per quiet trade (bps).
    pub base_chance_bps: u64,
    /// Added chance per exposure point above 50 (bps per point).
    pub chance_per_exposure_point_bps: u64,
    /// Multiplier reduction of leak chance by trust level 1–5.
    pub trust_chance_reduction_bps: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LotHouseRules {
    pub bundle_commission_bps: u64,
    pub auction_listing_fee_cents: i64,
    pub auction_seller_commission_bps: u64,
    pub anti_snipe_window_ms: u64,
    pub anti_snipe_max_extensions: u8,
    pub max_active_lots_per_profile: u8,
    pub bundle_duration_days: Vec<u64>,
    pub bundle_suggested_discount_range_bps: Vec<u64>,
    pub auction_durations_ms: Vec<u64>,
    pub min_bid_increment_base_cents: i64,
    pub min_bid_increment_percent_bps: u64,
    pub auction_max_items: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmoryRules {
    pub pass_price_cents: i64,
    pub max_active_passes: u8,
    pub credits_per_pass: u8,
    pub xp_per_credit: u64,
    pub rotation_weeks: u8,
    pub offer_cost_credits_range: Vec<u8>,
    pub offer_profile_limit_range: Vec<u8>,
    pub redeem_lock_ms: u64,
    /// Daily XP caps per event type (Task 8 extension: XP earned after pass
    /// activation is credited in parallel with bounded daily caps).
    pub xp_event_caps_per_day: BTreeMap<String, u64>,
    /// Per-offer redemption limit for non-profile actors/bots per rotation.
    pub bot_redemption_limit_per_offer: u8,
    /// Total redemption units per non-profile actor/bot per rotation.
    pub bot_redemption_limit_per_rotation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreditRules {
    pub max_ltv_bps: u64,
    pub margin_call_ltv_bps: u64,
    pub liquidation_ltv_bps: u64,
    pub grace_period_ms: u64,
    pub origination_fee_bps: u64,
    pub daily_interest_bps: BTreeMap<String, u64>,
    pub interest_accrual_interval_ms: u64,
    pub haircut_bps: BTreeMap<String, u64>,
    pub liquidation_discount_bps: u64,
    pub house_credit_budget_cents: i64,
    pub utilization_tighten_threshold_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PredictionRules {
    pub fee_bps: u64,
    pub active_markets_range: Vec<u8>,
    pub duration_days_range: Vec<u8>,
    pub price_min_cents: u8,
    pub price_max_cents: u8,
    pub void_payout_cents: u8,
    pub max_market_payout_cents: i64,
    pub max_profile_position_cents: i64,
    pub profile_self_market_cap_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeagueRules {
    pub season_weeks: u8,
    pub cohort_size_range: Vec<u8>,
    pub promote_ratio_bps: u64,
    pub demote_ratio_bps: u64,
    pub inactivity_action_threshold: u8,
    pub tiebreak_order: Vec<String>,
    pub divisions: Vec<LeagueDivisionConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeagueDivisionConfig {
    pub id: String,
    pub order: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvenanceRules {
    pub eligible_rarities: Vec<String>,
    pub eligible_classes: Vec<String>,
    pub min_fvm_cents: i64,
    pub premium_caps_bps: BTreeMap<String, u64>,
    pub certification_fee_flat_cents: i64,
    pub certification_fee_percent_bps: u64,
    pub certification_fee_min_cents: i64,
    pub certifications_per_day: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockerRules {
    pub default_lockers: Vec<LockerDef>,
    pub max_lockers: u8,
    pub max_auto_file_rules: u8,
    pub default_auto_file_rules: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockerDef {
    pub name: String,
    pub icon: String,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotRules {
    /// Active bot counts per archetype and difficulty; firms.json provides
    /// the named pools the engine draws from.
    pub counts: BTreeMap<String, BTreeMap<String, u8>>,
    /// Initial capital ranges per tier (cents).
    pub capital_tiers: Vec<CapitalTier>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapitalTier {
    pub tier: u8,
    pub min_cents: i64,
    pub max_cents: i64,
    pub difficulty_multiplier_micro: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeeRules {
    pub exchange_commission_bps: u64,
    pub wanted_commission_bps: u64,
    pub otc_commission_range_bps: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiskCaps {
    pub max_position_share_of_float_bps: u64,
    pub max_order_units: u64,
    pub max_basket_legs: u8,
    pub max_pending_orders: u64,
    pub liquidation_net_worth_hysteresis_bps: u64,
}

/// Crafting and unique pricing anchors (Task 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CraftingRules {
    pub containers: ContainerCraftRules,
    pub trade_up: TradeUpRules,
    pub stickers: StickerCraftRules,
    pub unique_pricing: UniquePricingRules,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContainerCraftRules {
    pub max_bulk_open: u64,
    pub big_pull_threshold_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeUpRules {
    pub standard_inputs: u64,
    pub covert_inputs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickerCraftRules {
    pub max_slots: u8,
    pub apply_rate_bps: u64,
    pub combo_bonus_bps: u64,
    pub uplift_cap_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UniquePricingRules {
    pub float_premium_max_bps: u64,
    pub pattern_premium_max_bps: u64,
    pub total_premium_cap_bps: u64,
}

/// Builds the committed config content envelope.
#[must_use]
// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub fn build() -> ContentEnvelope<Config> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Config {
            game: "Counter-Strike 2".to_owned(),
            currency: "USD".to_owned(),
            units: Units {
                money: "usd_cents".to_owned(),
                rates: "bps".to_owned(),
                floats: "micro".to_owned(),
                duration: "game_ms".to_owned(),
                weights: "bps".to_owned(),
            },
            clock: Clock {
                tick_ms: 300_000,
                speed_presets: vec![1, 5, 10, 25, 100, 250, 1000],
                default_speed: 1,
                offline_catchup_speed: 1,
            },
            session: Session {
                heartbeat_seconds: 10,
                inactive_end_seconds: 30,
            },
            locks: Locks {
                purchase_lock_ms: 1_800_000,
                reward_lock_ms: 21_600_000,
                offer_expiry_ms: 43_200_000,
                trade_lock_multiplier_default_bps: 10_000,
            },
            market: MarketRules {
                big_print_threshold_cents: 50_000,
                tick_candle_history_ticks: 500,
                ladder_min_steps: 2,
                ladder_max_steps: 10,
                recent_trades_limit: 100,
                tape_history_entries: 5_000,
                iceberg_default_tip_bps: 2_000,
                iceberg_min_tip_qty: 1,
            },
            valuation: ValuationRules {
                reference: ReferenceValuationRules {
                    min_price_cents: 1,
                    daily_drift_max_bps: 150,
                    daily_mean_reversion_bps: 100,
                    tick_mean_reversion_bps: 5,
                    shock_max_bps: 5_000,
                },
                tape_impact: TapeImpactRules {
                    base_impact_bps: 2_500,
                    min_impact_cents: 1,
                    max_print_impact_bps: 250,
                    max_size_ratio_bps: 50_000,
                    size_reference_units: BTreeMap::from([
                        ("high".to_owned(), 200),
                        ("medium".to_owned(), 80),
                        ("low".to_owned(), 25),
                    ]),
                    venue_weights_bps: BTreeMap::from([
                        ("market".to_owned(), 10_000),
                        ("vault_retail".to_owned(), 8_000),
                        ("vault_buyback".to_owned(), 6_000),
                        ("exchange".to_owned(), 5_000),
                        ("wanted".to_owned(), 5_000),
                        ("otc".to_owned(), 4_000),
                        ("quiet".to_owned(), 0),
                        ("bundle".to_owned(), 4_000),
                        ("auction".to_owned(), 5_000),
                        ("liquidation".to_owned(), 6_000),
                    ]),
                },
                fvm: FvmRules {
                    min_cents: 1,
                    liquidity_weights_bps: BTreeMap::from([
                        ("high".to_owned(), 4_000),
                        ("medium".to_owned(), 2_500),
                        ("low".to_owned(), 1_000),
                    ]),
                    liquidity_confidence_bps: BTreeMap::from([
                        ("high".to_owned(), 8_000),
                        ("medium".to_owned(), 5_000),
                        ("low".to_owned(), 2_500),
                    ]),
                    one_sided_quote_weight_bps: 2_500,
                    max_quote_deviation_bps: 1_500,
                    max_tick_move_bps: 300,
                    vault_weight_bps: 2_000,
                    attribute_premium_cap_bps: 1_500,
                },
            },
            difficulty: BTreeMap::from([
                (difficulty("casual", "Casual", "Gentler bots, bigger intake, deeper promos; 1.25x quest cash.")),
                (difficulty("standard", "Standard", "The balanced baseline; 1.0x on every multiplier.")),
                (difficulty("hardcore", "Hardcore", "Aggressive bots, tighter intake and volatility; 0.8x quest cash.")),
            ]),
            vault: VaultRules {
                min_buyback_margin_bps: 300,
                pricing: VaultPricing {
                    supply_pressure_max_bps: 3_000,
                    demand_pressure_max_bps: 4_000,
                    volatility_premium_max_bps: 2_500,
                    min_sale_cents: 1,
                    min_buyback_cents: 1,
                },
                intake: VaultIntake {
                    k_soft_bps: 13_000,
                    k_hard_bps: 20_000,
                    base_target_units: BTreeMap::from([
                        ("high".to_owned(), 24),
                        ("medium".to_owned(), 14),
                        ("low".to_owned(), 6),
                    ]),
                    category_caps: BTreeMap::from([
                        ("knives".to_owned(), CategoryCap { max_units: 320, max_fvm_cents: 20_000_000, max_share_house_bps: 4_000 }),
                        ("gloves".to_owned(), CategoryCap { max_units: 190, max_fvm_cents: 15_000_000, max_share_house_bps: 3_000 }),
                        ("rifles".to_owned(), CategoryCap { max_units: 2_200, max_fvm_cents: 12_000_000, max_share_house_bps: 2_500 }),
                        ("pistols".to_owned(), CategoryCap { max_units: 1_000, max_fvm_cents: 8_000_000, max_share_house_bps: 1_500 }),
                        ("smgs".to_owned(), CategoryCap { max_units: 1_100, max_fvm_cents: 8_000_000, max_share_house_bps: 1_500 }),
                        ("heavy".to_owned(), CategoryCap { max_units: 650, max_fvm_cents: 8_000_000, max_share_house_bps: 1_500 }),
                        ("stickers".to_owned(), CategoryCap { max_units: 1_100, max_fvm_cents: 3_000_000, max_share_house_bps: 600 }),
                        ("cases_capsules".to_owned(), CategoryCap { max_units: 750, max_fvm_cents: 4_000_000, max_share_house_bps: 800 }),
                        ("keys".to_owned(), CategoryCap { max_units: 450, max_fvm_cents: 5_000_000, max_share_house_bps: 1_000 }),
                        ("collectibles".to_owned(), CategoryCap { max_units: 400, max_fvm_cents: 6_000_000, max_share_house_bps: 1_200 }),
                    ]),
                    quota: IntakeQuota {
                        window_ms: 86_400_000,
                        base_units_per_window: 100,
                        base_value_cents_per_window: 500_000,
                        per_sku_units_per_window: 40,
                        mina_priority_bps: vec![2_500, 5_000],
                    },
                    states: IntakeStates {
                        limited_tier_multipliers_bps: vec![9_500, 8_800, 8_000],
                        resume_threshold_bps: 8_000,
                        state_min_duration_ms: 3_600_000,
                        reopen_quota_bps: 3_500,
                    },
                    step_down: BuybackStepDown {
                        reserve_low_multipliers_bps: vec![10_000, 9_700, 9_400, 9_000],
                        warning_threshold_bps: 5_000,
                        halt_threshold_bps: 2_000,
                    },
                    initial: InitialStock {
                        wholesale_stamps: 3,
                        wholesale_interval_ms: 86_400_000,
                        unique_skin_stock_range: vec![1, 6],
                        stackable_stock_range: vec![10, 60],
                        flood_days_of_supply_threshold: 30,
                        clearance_candidate_days_of_supply: 14,
                    },
                },
                house: HouseTreasury {
                    reserve_target_cents: 20_000_000,
                    reserve_min_operating_cents: 4_000_000,
                    recap_interval_ms: BTreeMap::from([
                        ("casual".to_owned(), 21_600_000),
                        ("standard".to_owned(), 43_200_000),
                        ("hardcore".to_owned(), 86_400_000),
                    ]),
                    recap_target_share_bps: 10_000,
                },
            },
            promos: PromoDefaults {
                max_concurrent: 6,
                duration_range_ms: vec![3_600_000, 259_200_000],
                stock_limit_range: vec![5, 200],
                min_discount_bps: 1_000,
                clearance_discount_bps: 2_500,
            },
            quiet_desk: QuietDeskRules {
                cut_tiers_bps: vec![400, 350, 300, 250, 200],
                buy_premium_range_bps: vec![10_200, 12_500],
                sell_discount_range_bps: vec![8_000, 9_800],
                depth: QuietDepth {
                    max_units_per_sku_per_day: vec![20, 40, 60, 100, 150],
                    max_ticket_float_share_bps: vec![2_000, 3_000, 4_000, 6_000, 10_000],
                },
                exposure: ExposureRules {
                    max: 100,
                    cooling_off_threshold: 85,
                    resume_threshold: 70,
                    decay_per_game_day: 4,
                    base_increment_per_trade: 6,
                    counterparty_risk_increment: 2,
                    trust_increment_reduction_bps: vec![0, 0, 1_000, 2_000, 3_000],
                },
                leak: LeakRules {
                    base_chance_bps: 500,
                    chance_per_exposure_point_bps: 100,
                    trust_chance_reduction_bps: vec![0, 1_000, 2_000, 3_000, 4_000],
                },
            },
            lot_house: LotHouseRules {
                bundle_commission_bps: 300,
                auction_listing_fee_cents: 200,
                auction_seller_commission_bps: 500,
                anti_snipe_window_ms: 300_000,
                anti_snipe_max_extensions: 6,
                max_active_lots_per_profile: 20,
                bundle_duration_days: vec![1, 14],
                bundle_suggested_discount_range_bps: vec![8_500, 9_500],
                auction_durations_ms: vec![21_600_000, 86_400_000, 259_200_000, 604_800_000],
                min_bid_increment_base_cents: 50,
                min_bid_increment_percent_bps: 200,
                auction_max_items: 10,
            },
            armory: ArmoryRules {
                pass_price_cents: 999,
                max_active_passes: 5,
                credits_per_pass: 40,
                xp_per_credit: 100,
                rotation_weeks: 4,
                offer_cost_credits_range: vec![5, 40],
                offer_profile_limit_range: vec![5, 20],
                redeem_lock_ms: 21_600_000,
                xp_event_caps_per_day: BTreeMap::from([
                    ("trade".to_owned(), 1_000),
                    ("quest".to_owned(), 5_000),
                    ("contract".to_owned(), 3_000),
                    ("opening".to_owned(), 1_000),
                    ("trade_up".to_owned(), 1_000),
                    ("craft".to_owned(), 1_000),
                ]),
                bot_redemption_limit_per_offer: 10,
                bot_redemption_limit_per_rotation: 40,
            },
            credit: CreditRules {
                max_ltv_bps: 5_000,
                margin_call_ltv_bps: 6_500,
                liquidation_ltv_bps: 8_000,
                grace_period_ms: 21_600_000,
                origination_fee_bps: 100,
                daily_interest_bps: BTreeMap::from([
                    ("casual".to_owned(), 50),
                    ("standard".to_owned(), 80),
                    ("hardcore".to_owned(), 120),
                ]),
                interest_accrual_interval_ms: 86_400_000,
                haircut_bps: BTreeMap::from([
                    ("knives".to_owned(), 3_000),
                    ("gloves".to_owned(), 3_000),
                    ("rifles".to_owned(), 1_500),
                    ("pistols".to_owned(), 1_500),
                    ("smgs".to_owned(), 1_500),
                    ("heavy".to_owned(), 1_500),
                    ("stickers".to_owned(), 2_500),
                    ("cases_capsules".to_owned(), 1_500),
                    ("keys".to_owned(), 800),
                    ("collectibles".to_owned(), 2_500),
                ]),
                liquidation_discount_bps: 1_500,
                house_credit_budget_cents: 100_000_000,
                utilization_tighten_threshold_bps: 7_000,
            },
            predictions: PredictionRules {
                fee_bps: 100,
                active_markets_range: vec![3, 6],
                duration_days_range: vec![1, 7],
                price_min_cents: 1,
                price_max_cents: 99,
                void_payout_cents: 50,
                max_market_payout_cents: 5_000_000,
                max_profile_position_cents: 500_000,
                profile_self_market_cap_bps: 5_000,
            },
            leagues: LeagueRules {
                season_weeks: 8,
                cohort_size_range: vec![20, 30],
                promote_ratio_bps: 2_500,
                demote_ratio_bps: 2_000,
                inactivity_action_threshold: 1,
                tiebreak_order: vec![
                    "liquidation_value".to_owned(),
                    "lower_drawdown".to_owned(),
                    "achieved_earlier".to_owned(),
                ],
                divisions: vec![
                    division("bronze", 1),
                    division("silver", 2),
                    division("gold", 3),
                    division("platinum", 4),
                    division("diamond", 5),
                    division("vault_elite", 6),
                ],
            },
            provenance: ProvenanceRules {
                eligible_rarities: vec![
                    "rarity_legendary_weapon".to_owned(),
                    "rarity_ancient_weapon".to_owned(),
                    "rarity_contraband_weapon".to_owned(),
                ],
                eligible_classes: vec!["rare".to_owned(), "premium".to_owned()],
                min_fvm_cents: 5_000,
                premium_caps_bps: BTreeMap::from([
                    ("curator_choice".to_owned(), 800),
                    ("masterwork".to_owned(), 1_200),
                    ("featured".to_owned(), 500),
                    ("craft_seal".to_owned(), 800),
                    ("total_cap".to_owned(), 1_500),
                ]),
                certification_fee_flat_cents: 500,
                certification_fee_percent_bps: 150,
                certification_fee_min_cents: 200,
                certifications_per_day: 3,
            },
            lockers: LockerRules {
                default_lockers: vec![
                    LockerDef {
                        name: "Main Shelf".to_owned(),
                        icon: "shelf".to_owned(),
                        color: "#8b5a2b".to_owned(),
                    },
                    LockerDef {
                        name: "Flipping Stock".to_owned(),
                        icon: "lightning".to_owned(),
                        color: "#3aa17e".to_owned(),
                    },
                    LockerDef {
                        name: "Long Term".to_owned(),
                        icon: "mountain".to_owned(),
                        color: "#4a6fa5".to_owned(),
                    },
                    LockerDef {
                        name: "Armory Picks".to_owned(),
                        icon: "star".to_owned(),
                        color: "#c9a227".to_owned(),
                    },
                ],
                max_lockers: 12,
                max_auto_file_rules: 20,
                default_auto_file_rules: Vec::new(),
            },
            bots: BotRules {
                counts: BTreeMap::from([
                    (
                        "casual".to_owned(),
                        counts(3, 4, 2, 4, 2, 4, 3),
                    ),
                    (
                        "standard".to_owned(),
                        counts(4, 5, 3, 4, 3, 5, 4),
                    ),
                    (
                        "hardcore".to_owned(),
                        counts(4, 6, 4, 4, 4, 6, 5),
                    ),
                ]),
                capital_tiers: vec![
                    capital_tier(1, 200_000, 500_000),
                    capital_tier(2, 500_000, 1_500_000),
                    capital_tier(3, 1_500_000, 5_000_000),
                    capital_tier(4, 5_000_000, 20_000_000),
                ],
            },
            fees: FeeRules {
                exchange_commission_bps: 300,
                wanted_commission_bps: 0,
                otc_commission_range_bps: vec![100, 500],
            },
            risk_caps: RiskCaps {
                max_position_share_of_float_bps: 9_000,
                max_order_units: 1_000,
                max_basket_legs: 10,
                max_pending_orders: 200,
                liquidation_net_worth_hysteresis_bps: 8_000,
            },
            crafting: CraftingRules {
                containers: ContainerCraftRules {
                    max_bulk_open: 50,
                    big_pull_threshold_cents: 50_000,
                },
                trade_up: TradeUpRules {
                    standard_inputs: 10,
                    covert_inputs: 5,
                },
                stickers: StickerCraftRules {
                    max_slots: 4,
                    apply_rate_bps: 3_000,
                    combo_bonus_bps: 1_000,
                    uplift_cap_bps: 5_000,
                },
                unique_pricing: UniquePricingRules {
                    float_premium_max_bps: 1_000,
                    pattern_premium_max_bps: 2_000,
                    total_premium_cap_bps: 8_000,
                },
            },
            comments: BTreeMap::from([

                ("units".to_owned(), "money in integer USD cents, rates in basis points (1% = 100 bps), floats in micro-units (1.0 = 1 000 000), durations in game milliseconds, weights in bps.".to_owned()),
                ("clock".to_owned(), "One tick equals 5 game minutes; speed presets multiply real elapsed time; offline catch-up always runs at x1.".to_owned()),
                ("session".to_owned(), "A profile session ends 30 s after the last heartbeat; the server keeps the world alive and catches up offline time at x1.".to_owned()),
                ("locks".to_owned(), "Trade locks use game time; macro events (Trade Hold Reform) multiply them via a temporary bps multiplier.".to_owned()),
                ("difficulty".to_owned(), "Seller fee tiers apply to the gross sale value and are ordered: the first tier whose below_gross_cents exceeds the gross wins.".to_owned()),
                ("vault".to_owned(), "Intake caps, quotas and state hysteresis per design §7.7; base_target_units keys are liquidity tiers (high/medium/low).".to_owned()),
                ("quiet_desk".to_owned(), "Quiet Desk cut, depth limits and Exposure/Leak anchors per design §8.4; all values are anchors the Task 8/9 engine consumes.".to_owned()),
                ("lot_house".to_owned(), "Bundle commission, collector auction fees and anti-snipe per design §8.5.".to_owned()),
                ("armory".to_owned(), "Armory Pass price, credit math (1 credit / 100 XP, cap 40) and rotation cadence per design §12.5.".to_owned()),
                ("credit".to_owned(), "Credit/Lombard LTV ladder, grace period, daily interest and per-category haircuts per design §22.2.".to_owned()),
                ("predictions".to_owned(), "CPMM fee, market size windows, void payout and per-profile exposure caps per design §22.1.".to_owned()),
                ("leagues".to_owned(), "Season length, cohort sizes, promotion/demotion ratios and tiebreak order per design §12.6.".to_owned()),
                ("provenance".to_owned(), "Provenance is limited to rare/expensive items: eligible rarities plus an FVM threshold; premium caps bound pedigree valuation.".to_owned()),
                ("crafting".to_owned(), "Container bulk-open limits and BIG PULL threshold, trade-up input counts, sticker craft slots/uplift rates and unique instance attribute premium caps.".to_owned()),
                ("lockers".to_owned(), "Default lockers are created with each profile; auto-file rules are player-defined and capped.".to_owned()),
                ("bots".to_owned(), "Active bot counts per archetype and difficulty; capital tiers bound initial funding (scaled by difficulty multipliers).".to_owned()),
                ("market".to_owned(), "Order-book anchors: big-print threshold, bounded candle/trade/tape history, ladder step bounds and iceberg tip defaults.".to_owned()),
                ("valuation".to_owned(), "Simulated Steam reference drift/mean reversion, per-print tape impact weights/caps by venue and liquidity proxy, and FVM blend weights/bounds.".to_owned()),
            ]),
        },
    }
}

fn difficulty(id: &str, name: &str, description: &str) -> (String, DifficultyProfile) {
    let profile = match id {
        "casual" => DifficultyProfile {
            name: name.to_owned(),
            description: description.to_owned(),
            starting_market_cents: 100_000,
            starting_vault_cents: 100_000,
            seller_fee_tiers: vec![FeeTier {
                below_gross_cents: None,
                rate_bps: 300,
            }],
            vault_base_markup_bps: 1_000,
            vault_base_buyback_margin_bps: 1_200,
            bot_activity_multiplier_micro: 750_000,
            volatility_multiplier_micro: 750_000,
            event_frequency_multiplier_micro: 750_000,
            promo_discount_range_bps: vec![3_000, 5_000],
            promo_stock_multiplier_micro: 1_500_000,
            quest_cash_reward_multiplier_micro: 1_250_000,
            trust_threshold_multiplier_micro: 800_000,
            intake_capacity_multiplier_micro: 1_250_000,
        },
        "hardcore" => DifficultyProfile {
            name: name.to_owned(),
            description: description.to_owned(),
            starting_market_cents: 10_000,
            starting_vault_cents: 10_000,
            seller_fee_tiers: vec![
                FeeTier {
                    below_gross_cents: Some(100_000),
                    rate_bps: 700,
                },
                FeeTier {
                    below_gross_cents: None,
                    rate_bps: 400,
                },
            ],
            vault_base_markup_bps: 2_200,
            vault_base_buyback_margin_bps: 2_500,
            bot_activity_multiplier_micro: 1_250_000,
            volatility_multiplier_micro: 1_350_000,
            event_frequency_multiplier_micro: 1_350_000,
            promo_discount_range_bps: vec![1_000, 3_500],
            promo_stock_multiplier_micro: 800_000,
            quest_cash_reward_multiplier_micro: 800_000,
            trust_threshold_multiplier_micro: 1_200_000,
            intake_capacity_multiplier_micro: 800_000,
        },
        _ => DifficultyProfile {
            name: name.to_owned(),
            description: description.to_owned(),
            starting_market_cents: 35_000,
            starting_vault_cents: 35_000,
            seller_fee_tiers: vec![
                FeeTier {
                    below_gross_cents: Some(100_000),
                    rate_bps: 500,
                },
                FeeTier {
                    below_gross_cents: None,
                    rate_bps: 300,
                },
            ],
            vault_base_markup_bps: 1_600,
            vault_base_buyback_margin_bps: 1_800,
            bot_activity_multiplier_micro: 1_000_000,
            volatility_multiplier_micro: 1_000_000,
            event_frequency_multiplier_micro: 1_000_000,
            promo_discount_range_bps: vec![1_500, 4_500],
            promo_stock_multiplier_micro: 1_000_000,
            quest_cash_reward_multiplier_micro: 1_000_000,
            trust_threshold_multiplier_micro: 1_000_000,
            intake_capacity_multiplier_micro: 1_000_000,
        },
    };
    (id.to_owned(), profile)
}

fn division(id: &str, order: u8) -> LeagueDivisionConfig {
    LeagueDivisionConfig {
        id: id.to_owned(),
        order,
    }
}

fn counts(
    market_maker: u8,
    flipper: u8,
    sniper: u8,
    collector: u8,
    whale: u8,
    unboxer: u8,
    casual: u8,
) -> BTreeMap<String, u8> {
    BTreeMap::from([
        ("market_maker".to_owned(), market_maker),
        ("flipper".to_owned(), flipper),
        ("sniper".to_owned(), sniper),
        ("collector_fund".to_owned(), collector),
        ("whale".to_owned(), whale),
        ("unboxer_alchemist".to_owned(), unboxer),
        ("casual_cohort".to_owned(), casual),
    ])
}

fn capital_tier(tier: u8, min_cents: i64, max_cents: i64) -> CapitalTier {
    CapitalTier {
        tier,
        min_cents,
        max_cents,
        difficulty_multiplier_micro: BTreeMap::from([
            ("casual".to_owned(), 750_000),
            ("standard".to_owned(), 1_000_000),
            ("hardcore".to_owned(), 1_350_000),
        ]),
    }
}

/// Serializes the config envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("config serializes")
}
