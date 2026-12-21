//! Task 6 configuration sections: VAULT730 pricing/intake/house, promos,
//! provenance and item crafting (containers, trade-up, sticker craft and
//! unique attribute pricing). Every field has a serde default matching the
//! committed `data/content/config.json` so legacy snapshots and fixtures keep
//! working.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use super::crafting_config::{
    ContainerCraftConfig, CraftingConfig, StickerCraftConfig, TradeUpConfig, UniquePricingConfig,
};
pub use super::provenance_config::ProvenanceConfig;

/// `vault` section (design §7.1–7.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct VaultConfig {
    /// Hard guard: buyback ≤ sale × (1 − margin), in bps.
    #[serde(default = "default_min_buyback_margin")]
    pub min_buyback_margin_bps: u64,
    /// Pricing pressure caps and floors.
    #[serde(default)]
    pub pricing: VaultPricingConfig,
    /// Dynamic intake caps, quota, state hysteresis and initial stock.
    #[serde(default)]
    pub intake: VaultIntakeConfig,
    /// House treasury reserve and recapitalization anchors.
    #[serde(default)]
    pub house: HouseTreasuryConfig,
}

const fn default_min_buyback_margin() -> u64 {
    300
}

/// `vault.pricing` anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultPricingConfig {
    /// Maximum upward price pressure when stock is scarce (bps).
    #[serde(default = "default_3000")]
    pub supply_pressure_max_bps: u64,
    /// Maximum downward pressure from excess demand (bps).
    #[serde(default = "default_4000")]
    pub demand_pressure_max_bps: u64,
    /// Purely deterministic volatility premium cap (bps).
    #[serde(default = "default_2500")]
    pub volatility_premium_max_bps: u64,
    /// Minimum storefront price in cents.
    #[serde(default = "default_one_i64")]
    pub min_sale_cents: i64,
    /// Minimum buyback quote in cents.
    #[serde(default = "default_one_i64")]
    pub min_buyback_cents: i64,
}

const fn default_3000() -> u64 {
    3_000
}
const fn default_4000() -> u64 {
    4_000
}
const fn default_2500() -> u64 {
    2_500
}
const fn default_one_i64() -> i64 {
    1
}

impl Default for VaultPricingConfig {
    fn default() -> Self {
        Self {
            supply_pressure_max_bps: default_3000(),
            demand_pressure_max_bps: default_4000(),
            volatility_premium_max_bps: default_2500(),
            min_sale_cents: 1,
            min_buyback_cents: 1,
        }
    }
}

/// `vault.intake` anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct VaultIntakeConfig {
    /// `soft_cap = S* × k_soft`, in bps.
    #[serde(default = "default_13000")]
    pub k_soft_bps: u64,
    /// `hard_cap = S* × k_hard`, in bps.
    #[serde(default = "default_20000")]
    pub k_hard_bps: u64,
    /// Base target stock units by liquidity tier.
    #[serde(default = "default_target_units")]
    pub base_target_units: BTreeMap<String, u64>,
    /// Category stock caps keyed by catalog category id.
    #[serde(default = "default_category_caps")]
    pub category_caps: BTreeMap<String, CategoryCapConfig>,
    /// Rolling per-profile quota parameters.
    #[serde(default)]
    pub quota: IntakeQuotaConfig,
    /// Intake state hysteresis / cooldown parameters.
    #[serde(default)]
    pub states: IntakeStatesConfig,
    /// Buyback quote step-down when the house reserve depletes.
    #[serde(default)]
    pub step_down: BuybackStepDownConfig,
    /// Deterministic initial stock and flood/clearance anchors.
    #[serde(default)]
    pub initial: InitialStockConfig,
}

const fn default_13000() -> u64 {
    13_000
}
const fn default_20000() -> u64 {
    20_000
}

fn default_target_units() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("high".to_string(), 24),
        ("medium".to_string(), 14),
        ("low".to_string(), 6),
    ])
}

fn default_category_caps() -> BTreeMap<String, CategoryCapConfig> {
    let mut caps = BTreeMap::new();
    for (id, max_units, max_fvm, share) in [
        ("knives", 800, 50_000_000, 4_000),
        ("gloves", 400, 15_000_000, 3_000),
        ("rifles", 6_200, 30_000_000, 2_500),
        ("pistols", 5_100, 10_000_000, 1_500),
        ("smgs", 3_700, 8_000_000, 1_500),
        ("heavy", 2_600, 8_000_000, 1_500),
        ("stickers", 4_000, 3_000_000, 600),
        ("cases_capsules", 1_400, 4_000_000, 800),
        ("keys", 950, 5_000_000, 1_000),
        ("collectibles", 400, 6_000_000, 1_200),
        ("charms", 1_000, 4_000_000, 1_000),
        ("agents", 800, 4_000_000, 1_500),
        ("music_kits", 1_000, 3_000_000, 800),
        ("pins", 1_100, 4_000_000, 800),
        ("patches", 900, 2_500_000, 600),
        ("graffiti", 850, 1_500_000, 400),
    ] {
        caps.insert(
            id.to_string(),
            CategoryCapConfig {
                max_units,
                max_fvm_cents: max_fvm,
                max_share_house_bps: share,
            },
        );
    }
    caps
}

/// Per-category stock cap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryCapConfig {
    /// Maximum total units held in the category.
    #[serde(default = "default_120")]
    pub max_units: u64,
    /// Maximum FVM value held in the category (cents).
    #[serde(default = "default_8000000")]
    pub max_fvm_cents: i64,
    /// Maximum share of house capital in bps.
    #[serde(default = "default_1500")]
    pub max_share_house_bps: u64,
}

impl Default for CategoryCapConfig {
    fn default() -> Self {
        Self {
            max_units: default_120(),
            max_fvm_cents: default_8000000(),
            max_share_house_bps: default_1500(),
        }
    }
}

const fn default_120() -> u64 {
    120
}
const fn default_8000000() -> i64 {
    8_000_000
}
const fn default_1500() -> u64 {
    1_500
}

/// Per-profile rolling intake quota.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntakeQuotaConfig {
    /// Rolling window length in game milliseconds (24 game hours).
    #[serde(default = "default_day_ms_u64")]
    pub window_ms: u64,
    /// Base total units per window.
    #[serde(default = "default_100")]
    pub base_units_per_window: u64,
    /// Base total FVM value per window (cents).
    #[serde(default = "default_500000")]
    pub base_value_cents_per_window: i64,
    /// Per-SKU units per window.
    #[serde(default = "default_40")]
    pub per_sku_units_per_window: u64,
    /// Mina Park `Intake Priority` bonus bps: [trust 2, trust 4].
    #[serde(default = "default_mina_priority")]
    pub mina_priority_bps: Vec<u64>,
}

const fn default_day_ms_u64() -> u64 {
    86_400_000
}
const fn default_100() -> u64 {
    100
}
const fn default_500000() -> i64 {
    500_000
}
const fn default_40() -> u64 {
    40
}
fn default_mina_priority() -> Vec<u64> {
    vec![2_500, 5_000]
}

impl Default for IntakeQuotaConfig {
    fn default() -> Self {
        Self {
            window_ms: default_day_ms_u64(),
            base_units_per_window: default_100(),
            base_value_cents_per_window: default_500000(),
            per_sku_units_per_window: default_40(),
            mina_priority_bps: default_mina_priority(),
        }
    }
}

/// Intake state thresholds and durations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntakeStatesConfig {
    /// Buyback multipliers tiered while `LIMITED`, in bps.
    #[serde(default = "default_limited_multipliers")]
    pub limited_tier_multipliers_bps: Vec<u64>,
    /// `REOPENING` resumes when stock ≤ this share of soft cap (bps).
    #[serde(default = "default_8000")]
    pub resume_threshold_bps: u64,
    /// Minimum state duration before relaxing back to `OPEN` (game ms).
    #[serde(default = "default_hour_ms")]
    pub state_min_duration_ms: u64,
    /// Quota share available while `REOPENING` (bps).
    #[serde(default = "default_3500")]
    pub reopen_quota_bps: u64,
}

fn default_limited_multipliers() -> Vec<u64> {
    vec![9_500, 8_800, 8_000]
}
const fn default_8000() -> u64 {
    8_000
}
const fn default_hour_ms() -> u64 {
    3_600_000
}
const fn default_3500() -> u64 {
    3_500
}

impl Default for IntakeStatesConfig {
    fn default() -> Self {
        Self {
            limited_tier_multipliers_bps: default_limited_multipliers(),
            resume_threshold_bps: default_8000(),
            state_min_duration_ms: default_hour_ms(),
            reopen_quota_bps: default_3500(),
        }
    }
}

/// Reserve-dependent buyback step-down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuybackStepDownConfig {
    /// Quote multipliers applied as the reserve depletes, in bps.
    #[serde(default = "default_reserve_multipliers")]
    pub reserve_low_multipliers_bps: Vec<u64>,
    /// Reserve share of target below which step-down begins (bps).
    #[serde(default = "default_5000")]
    pub warning_threshold_bps: u64,
    /// Reserve share of target below which buyback halts (bps).
    #[serde(default = "default_2000")]
    pub halt_threshold_bps: u64,
}

fn default_reserve_multipliers() -> Vec<u64> {
    vec![10_000, 9_700, 9_400, 9_000]
}
const fn default_5000() -> u64 {
    5_000
}
const fn default_2000() -> u64 {
    2_000
}

impl Default for BuybackStepDownConfig {
    fn default() -> Self {
        Self {
            reserve_low_multipliers_bps: default_reserve_multipliers(),
            warning_threshold_bps: default_5000(),
            halt_threshold_bps: default_2000(),
        }
    }
}

/// Deterministic stock seeding and flood thresholds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialStockConfig {
    /// Initial wholesale supply stamps.
    #[serde(default = "default_3")]
    pub wholesale_stamps: u64,
    /// Cadence of wholesale supply (game ms).
    #[serde(default = "default_day_ms_u64")]
    pub wholesale_interval_ms: u64,
    /// Inclusive unique stock range per skin variant.
    #[serde(default = "default_unique_range")]
    pub unique_skin_stock_range: Vec<u64>,
    /// Inclusive stack stock range per stackable SKU.
    #[serde(default = "default_stack_range")]
    pub stackable_stock_range: Vec<u64>,
    /// Days of supply considered a flood.
    #[serde(default = "default_30")]
    pub flood_days_of_supply_threshold: u64,
    /// Days of supply that make a SKU a clearance candidate.
    #[serde(default = "default_14")]
    pub clearance_candidate_days_of_supply: u64,
}

const fn default_3() -> u64 {
    3
}
fn default_unique_range() -> Vec<u64> {
    vec![1, 6]
}
fn default_stack_range() -> Vec<u64> {
    vec![10, 60]
}
const fn default_30() -> u64 {
    30
}
const fn default_14() -> u64 {
    14
}

impl Default for InitialStockConfig {
    fn default() -> Self {
        Self {
            wholesale_stamps: default_3(),
            wholesale_interval_ms: default_day_ms_u64(),
            unique_skin_stock_range: default_unique_range(),
            stackable_stock_range: default_stack_range(),
            flood_days_of_supply_threshold: default_30(),
            clearance_candidate_days_of_supply: default_14(),
        }
    }
}

/// `vault.house` anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HouseTreasuryConfig {
    /// Target house liquidity reserve in cents.
    #[serde(default = "default_reserve_target")]
    pub reserve_target_cents: i64,
    /// Minimum operating reserve in cents.
    #[serde(default = "default_reserve_min")]
    pub reserve_min_operating_cents: i64,
    /// Recapitalization cadence per difficulty key (game ms).
    #[serde(default = "default_recap_interval")]
    pub recap_interval_ms: BTreeMap<String, u64>,
    /// Share of the target restored by one recap (bps).
    #[serde(default = "default_10000")]
    pub recap_target_share_bps: u64,
}

const fn default_reserve_target() -> i64 {
    20_000_000
}
const fn default_reserve_min() -> i64 {
    4_000_000
}
fn default_recap_interval() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("casual".to_string(), 21_600_000),
        ("standard".to_string(), 43_200_000),
        ("hardcore".to_string(), 86_400_000),
    ])
}
const fn default_10000() -> u64 {
    10_000
}

impl Default for HouseTreasuryConfig {
    fn default() -> Self {
        Self {
            reserve_target_cents: default_reserve_target(),
            reserve_min_operating_cents: default_reserve_min(),
            recap_interval_ms: default_recap_interval(),
            recap_target_share_bps: default_10000(),
        }
    }
}

/// `promos` section (Batch P: CS.MONEY-style campaigns plus clearance).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromoConfig {
    /// Maximum concurrent live SKU promo records across active and scheduled
    /// hero campaigns, clearance and scheduled promos.
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: u8,
    /// Maximum concurrent clearance promos (filled after hero campaigns).
    #[serde(default = "default_max_clearance")]
    pub max_clearance_concurrent: u8,
    /// Clearance promo duration range in game ms `[min, max]`.
    #[serde(default = "default_duration_range")]
    pub duration_range_ms: Vec<u64>,
    /// Promo stock limit range `[min, max]`.
    #[serde(default = "default_stock_limit_range")]
    pub stock_limit_range: Vec<u64>,
    /// Minimum promo discount in bps.
    #[serde(default = "default_min_discount")]
    pub min_discount_bps: u64,
    /// Maximum headline promo discount in bps.
    #[serde(default = "default_6500")]
    pub max_discount_bps: u64,
    /// Default clearance promo discount in bps.
    #[serde(default = "default_clearance_discount")]
    pub clearance_discount_bps: u64,
    /// Minimum active hero campaigns maintained at all times.
    #[serde(default = "default_hero_min")]
    pub hero_min_active: u8,
    /// Target active hero campaigns maintained by the tick refresher.
    #[serde(default = "default_hero_target")]
    pub hero_target_active: u8,
    /// Maximum active hero campaigns (including boom tie-ins).
    #[serde(default = "default_max_hero")]
    pub max_hero_campaigns: u8,
    /// Campaign featured SKU count range `[min, max]`.
    #[serde(default = "default_featured_range")]
    pub featured_skus_range: Vec<u64>,
    /// Campaign duration range in game ms `[min, max]`.
    #[serde(default = "default_campaign_duration_range")]
    pub campaign_duration_range_ms: Vec<u64>,
    /// Minimum stock target topped up for featured unique skin variants.
    #[serde(default = "default_restock_unique")]
    pub campaign_restock_unique_target: u64,
    /// Minimum stock target topped up for featured stackable SKUs.
    #[serde(default = "default_restock_stackable")]
    pub campaign_restock_stackable_target: u64,
    /// Number of scheduled upcoming hero campaigns kept visible.
    #[serde(default = "default_upcoming_campaigns")]
    pub upcoming_campaigns: u8,
    /// Post-promo bot buy-price cooling window in game ms. After a promo
    /// ends/exhausts, bot buy caps ramp linearly from the promo sale price
    /// back to normal over this window.
    #[serde(default = "default_promo_overhang_ms")]
    pub promo_overhang_ms: u64,
}

const fn default_max_concurrent() -> u8 {
    32
}
const fn default_max_clearance() -> u8 {
    8
}
fn default_duration_range() -> Vec<u64> {
    vec![3_600_000, 172_800_000]
}
fn default_stock_limit_range() -> Vec<u64> {
    vec![5, 250]
}
const fn default_min_discount() -> u64 {
    1_500
}
const fn default_6500() -> u64 {
    6_500
}
const fn default_clearance_discount() -> u64 {
    5_000
}
const fn default_hero_min() -> u8 {
    4
}
const fn default_hero_target() -> u8 {
    5
}
const fn default_max_hero() -> u8 {
    6
}
fn default_featured_range() -> Vec<u64> {
    vec![4, 5]
}
fn default_campaign_duration_range() -> Vec<u64> {
    vec![21_600_000, 129_600_000]
}
const fn default_restock_unique() -> u64 {
    3
}
const fn default_restock_stackable() -> u64 {
    14
}
const fn default_upcoming_campaigns() -> u8 {
    1
}
const fn default_promo_overhang_ms() -> u64 {
    172_800_000
}

impl Default for PromoConfig {
    fn default() -> Self {
        Self {
            max_concurrent: default_max_concurrent(),
            max_clearance_concurrent: default_max_clearance(),
            duration_range_ms: default_duration_range(),
            stock_limit_range: default_stock_limit_range(),
            min_discount_bps: default_min_discount(),
            max_discount_bps: default_6500(),
            clearance_discount_bps: default_clearance_discount(),
            hero_min_active: default_hero_min(),
            hero_target_active: default_hero_target(),
            max_hero_campaigns: default_max_hero(),
            featured_skus_range: default_featured_range(),
            campaign_duration_range_ms: default_campaign_duration_range(),
            campaign_restock_unique_target: default_restock_unique(),
            campaign_restock_stackable_target: default_restock_stackable(),
            upcoming_campaigns: default_upcoming_campaigns(),
            promo_overhang_ms: default_promo_overhang_ms(),
        }
    }
}

/// `booms` section (Batch P deterministic category/collection boom scheduler).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoomsConfig {
    /// Enable the deterministic boom scheduler.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Cadence between scheduled booms in game ms.
    #[serde(default = "default_boom_cadence")]
    pub cadence_ms: u64,
    /// Boom duration range `[min, max]` in game ms (template bounds also apply).
    #[serde(default = "default_boom_duration_range")]
    pub duration_range_ms: Vec<u64>,
    /// Maximum simultaneous active booms.
    #[serde(default = "default_boom_max_active")]
    pub max_active: u8,
    /// Per-template cooldown in game ms.
    #[serde(default = "default_boom_cooldown")]
    pub cooldown_ms: u64,
    /// Chance in bps that a boom is followed by a correction/bust event.
    #[serde(default = "default_bust_chance")]
    pub bust_chance_bps: u64,
    /// Delay after world load before the first boom (0 = immediately).
    #[serde(default)]
    pub first_boom_delay_ms: u64,
}

const fn default_true() -> bool {
    true
}
const fn default_boom_cadence() -> u64 {
    21_600_000
}
fn default_boom_duration_range() -> Vec<u64> {
    vec![43_200_000, 129_600_000]
}
const fn default_boom_max_active() -> u8 {
    2
}
const fn default_boom_cooldown() -> u64 {
    172_800_000
}
const fn default_bust_chance() -> u64 {
    5_000
}

impl Default for BoomsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cadence_ms: default_boom_cadence(),
            duration_range_ms: default_boom_duration_range(),
            max_active: default_boom_max_active(),
            cooldown_ms: default_boom_cooldown(),
            bust_chance_bps: default_bust_chance(),
            first_boom_delay_ms: 0,
        }
    }
}
