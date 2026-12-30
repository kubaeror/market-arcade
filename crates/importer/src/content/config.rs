//! `data/content/config.json` — global rules and economy anchors.
//!
//! All values are integers (cents, basis points, micro-units, game
//! milliseconds). Named sections and an optional top-level `comments` map
//! document each block; the engine reads only the typed fields.

use std::collections::BTreeMap;

use domain::content::config::{InsuranceConfig, InterbankConfig, SimulationConfig};
use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

mod config_build;
pub use config_build::{build, to_json};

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
    pub booms: BoomsRules,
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
    pub market_maker: MarketMakerRules,
    pub crafting: CraftingRules,
    /// Staged full-simulation configuration contract (reuses the domain
    /// schema so importer and runtime validation cannot drift).
    pub simulation: SimulationConfig,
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
    pub vault_buyback_size_reference_units: BTreeMap<String, i64>,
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
    pub buyback_pressure_per_unit_bps: u64,
    pub buyback_pressure_max_bps: u64,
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
    /// Maximum concurrent live SKU promo records across active and scheduled
    /// hero campaigns, clearance and scheduled promos.
    pub max_concurrent: u8,
    /// Maximum concurrent clearance promos charged after hero campaigns.
    pub max_clearance_concurrent: u8,
    /// Clearance promo duration range `[min, max]` in game ms.
    pub duration_range_ms: Vec<u64>,
    /// Promo stock limit range `[min, max]`.
    pub stock_limit_range: Vec<u64>,
    /// Minimum promo discount in bps.
    pub min_discount_bps: u64,
    /// Maximum headline promo discount in bps.
    pub max_discount_bps: u64,
    /// Default clearance promo discount in bps.
    pub clearance_discount_bps: u64,
    /// Minimum active hero campaigns maintained at all times.
    pub hero_min_active: u8,
    /// Target active hero campaigns maintained by the tick refresher.
    pub hero_target_active: u8,
    /// Maximum active hero campaigns (including boom tie-ins).
    pub max_hero_campaigns: u8,
    /// Featured SKU count range `[min, max]` per campaign.
    pub featured_skus_range: Vec<u64>,
    /// Campaign duration range `[min, max]` in game ms.
    pub campaign_duration_range_ms: Vec<u64>,
    /// Stock target topped up for featured unique skin variants.
    pub campaign_restock_unique_target: u64,
    /// Stock target topped up for featured stackable SKUs.
    pub campaign_restock_stackable_target: u64,
    /// Number of scheduled upcoming hero campaigns kept visible.
    pub upcoming_campaigns: u8,
    /// Post-promo bot buy-price cooling window in game ms.
    pub promo_overhang_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoomsRules {
    pub enabled: bool,
    pub cadence_ms: u64,
    pub duration_range_ms: Vec<u64>,
    pub max_active: u8,
    pub cooldown_ms: u64,
    pub bust_chance_bps: u64,
    pub first_boom_delay_ms: u64,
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
    pub offer_min_fvm_cents: i64,
    pub offer_max_fvm_cents: i64,
    pub offer_target_value_per_credit_cents: i64,
    pub offer_max_ev_bps_per_pass: u64,
    pub offer_max_profile_redeemable_fvm_cents: i64,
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
    pub interbank: InterbankConfig,
    pub insurance: InsuranceConfig,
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

/// Deterministic indicative and backed Market Maker anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketMakerRules {
    pub enabled: bool,
    pub backed_enabled: bool,
    pub capital_cents: i64,
    pub max_active_skus: u8,
    pub levels_per_side: u8,
    pub unique_units_per_side: u64,
    pub stack_units: u64,
    pub requote_interval_ticks: u64,
    pub quote_ttl_ticks: u64,
    pub max_inventory_value_cents: i64,
    pub category_exposure_cents: i64,
    pub max_drawdown_bps: u64,
    pub min_reserve_cents: i64,
    pub indicative_levels: u8,
    pub base_spread_bps: BTreeMap<String, u64>,
    pub supply_tier_spread_bps: Vec<u64>,
    pub confidence_penalty_bps: MarketMakerConfidencePenaltyRules,
    pub volatility_spread_bps: u64,
    pub inventory_skew_max_bps: u64,
    pub level_step_bps: u64,
    pub level_qty_weights_bps: Vec<u64>,
    pub min_spread_bps: u64,
    pub max_spread_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketMakerConfidencePenaltyRules {
    pub live: u64,
    pub heuristic: u64,
    pub stale: u64,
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
    pub ev_house_edge_bps: u64,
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
