//! Task 7 secondary-venue configuration sections: fees, Quiet Desk and Lot
//! House anchors. Every field has a serde default matching the committed
//! `data/content/config.json` so older snapshots and fixtures keep working.

use serde::{Deserialize, Serialize};

/// `fees` section (Exchange/Wanted/OTC commissions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VenueFeesConfig {
    /// Exchange commission in bps of received-side item gross.
    #[serde(default = "default_exchange_commission")]
    pub exchange_commission_bps: u64,
    /// Wanted Board commission in bps (0 in v1).
    #[serde(default)]
    pub wanted_commission_bps: u64,
    /// Inclusive OTC commission range in bps `[min, max]`.
    #[serde(default = "default_otc_range")]
    pub otc_commission_range_bps: Vec<u64>,
}

const fn default_exchange_commission() -> u64 {
    300
}
fn default_otc_range() -> Vec<u64> {
    vec![100, 500]
}

impl Default for VenueFeesConfig {
    fn default() -> Self {
        Self {
            exchange_commission_bps: default_exchange_commission(),
            wanted_commission_bps: 0,
            otc_commission_range_bps: default_otc_range(),
        }
    }
}

/// `quiet_desk` section (design §8.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct QuietDeskConfig {
    /// Cipher cut by trust level 1–5 in bps of combined FVM.
    #[serde(default = "default_cut_tiers")]
    pub cut_tiers_bps: Vec<i64>,
    /// Buy-side premium range `[min, max]` in bps of FVM.
    #[serde(default = "default_buy_premium")]
    pub buy_premium_range_bps: Vec<i64>,
    /// Sell-side discount range `[min, max]` in bps of FVM.
    #[serde(default = "default_sell_discount")]
    pub sell_discount_range_bps: Vec<i64>,
    /// Per-SKU/counterparty/day depth limits and ticket caps.
    #[serde(default)]
    pub depth: QuietDepthConfig,
    /// Exposure increment/decay anchors.
    #[serde(default)]
    pub exposure: QuietExposureConfig,
    /// Leak probability anchors.
    #[serde(default)]
    pub leak: QuietLeakConfig,
}

fn default_cut_tiers() -> Vec<i64> {
    vec![400, 350, 300, 250, 200]
}
fn default_buy_premium() -> Vec<i64> {
    vec![10_200, 12_500]
}
fn default_sell_discount() -> Vec<i64> {
    vec![8_000, 9_800]
}

/// Quiet Desk depth limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuietDepthConfig {
    /// Max units per SKU/counterparty/game day by trust level 1–5.
    #[serde(default = "default_depth_units")]
    pub max_units_per_sku_per_day: Vec<u64>,
    /// Max single ticket share of estimated float by trust level 1–5 (bps).
    #[serde(default = "default_ticket_share")]
    pub max_ticket_float_share_bps: Vec<u64>,
}

fn default_depth_units() -> Vec<u64> {
    vec![20, 40, 60, 100, 150]
}
fn default_ticket_share() -> Vec<u64> {
    vec![2_000, 3_000, 4_000, 6_000, 10_000]
}

impl Default for QuietDepthConfig {
    fn default() -> Self {
        Self {
            max_units_per_sku_per_day: default_depth_units(),
            max_ticket_float_share_bps: default_ticket_share(),
        }
    }
}

/// Quiet Desk exposure anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuietExposureConfig {
    /// Maximum exposure value (100).
    #[serde(default = "default_exposure_max")]
    pub max: i64,
    /// Cooling-off threshold (blocks new deals at/above).
    #[serde(default = "default_cooling_off")]
    pub cooling_off_threshold: i64,
    /// Resume threshold (unblocks below).
    #[serde(default = "default_resume")]
    pub resume_threshold: i64,
    /// Exposure decay per game day.
    #[serde(default = "default_decay")]
    pub decay_per_game_day: i64,
    /// Base exposure increment per trade.
    #[serde(default = "default_base_increment")]
    pub base_increment_per_trade: i64,
    /// Extra increment for risky/anonymous counterparties.
    #[serde(default = "default_risk_increment")]
    pub counterparty_risk_increment: i64,
    /// Increment reduction bps by Cipher trust level 1–5.
    #[serde(default = "default_trust_reduction")]
    pub trust_increment_reduction_bps: Vec<i64>,
}

fn default_exposure_max() -> i64 {
    100
}
fn default_cooling_off() -> i64 {
    85
}
fn default_resume() -> i64 {
    70
}
fn default_decay() -> i64 {
    4
}
fn default_base_increment() -> i64 {
    6
}
fn default_risk_increment() -> i64 {
    2
}
fn default_trust_reduction() -> Vec<i64> {
    vec![0, 0, 1_000, 2_000, 3_000]
}

impl Default for QuietExposureConfig {
    fn default() -> Self {
        Self {
            max: default_exposure_max(),
            cooling_off_threshold: default_cooling_off(),
            resume_threshold: default_resume(),
            decay_per_game_day: default_decay(),
            base_increment_per_trade: default_base_increment(),
            counterparty_risk_increment: default_risk_increment(),
            trust_increment_reduction_bps: default_trust_reduction(),
        }
    }
}

/// Quiet Desk leak anchors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuietLeakConfig {
    /// Base leak chance per trade in bps.
    #[serde(default = "default_leak_base")]
    pub base_chance_bps: i64,
    /// Added chance bps per exposure point above 50.
    #[serde(default = "default_leak_per_point")]
    pub chance_per_exposure_point_bps: i64,
    /// Leak chance reduction bps by trust level 1–5.
    #[serde(default = "default_leak_trust_reduction")]
    pub trust_chance_reduction_bps: Vec<i64>,
}

const fn default_leak_base() -> i64 {
    500
}
const fn default_leak_per_point() -> i64 {
    100
}
fn default_leak_trust_reduction() -> Vec<i64> {
    vec![0, 1_000, 2_000, 3_000, 4_000]
}

impl Default for QuietLeakConfig {
    fn default() -> Self {
        Self {
            base_chance_bps: default_leak_base(),
            chance_per_exposure_point_bps: default_leak_per_point(),
            trust_chance_reduction_bps: default_leak_trust_reduction(),
        }
    }
}

/// `lot_house` section (design §8.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LotHouseConfig {
    /// Bundle seller commission in bps.
    #[serde(default = "default_bundle_commission")]
    pub bundle_commission_bps: u64,
    /// Collector auction listing fee in cents (non-refundable).
    #[serde(default = "default_listing_fee")]
    pub auction_listing_fee_cents: i64,
    /// Auction/liquidation seller commission in bps.
    #[serde(default = "default_auction_commission")]
    pub auction_seller_commission_bps: u64,
    /// Anti-snipe extension window in game ms.
    #[serde(default = "default_anti_snipe_window")]
    pub anti_snipe_window_ms: u64,
    /// Maximum anti-snipe extensions per auction.
    #[serde(default = "default_anti_snipe_max")]
    pub anti_snipe_max_extensions: u8,
    /// Maximum live lots per profile.
    #[serde(default = "default_max_lots")]
    pub max_active_lots_per_profile: u8,
    /// Inclusive bundle duration bounds in game days `[min, max]`.
    #[serde(default = "default_bundle_days")]
    pub bundle_duration_days: Vec<u64>,
    /// Suggested bundle price discount range in bps `[min, max]`.
    #[serde(default = "default_bundle_discount")]
    pub bundle_suggested_discount_range_bps: Vec<u64>,
    /// Allowed auction durations in game ms.
    #[serde(default = "default_auction_durations")]
    pub auction_durations_ms: Vec<u64>,
    /// Minimum bid increment floor in cents.
    #[serde(default = "default_increment_base")]
    pub min_bid_increment_base_cents: i64,
    /// Minimum bid increment percent in bps.
    #[serde(default = "default_increment_pct")]
    pub min_bid_increment_percent_bps: u64,
    /// Maximum positions in a collector auction.
    #[serde(default = "default_auction_max_items")]
    pub auction_max_items: u8,
}

const fn default_bundle_commission() -> u64 {
    300
}
const fn default_listing_fee() -> i64 {
    200
}
const fn default_auction_commission() -> u64 {
    500
}
const fn default_anti_snipe_window() -> u64 {
    300_000
}
const fn default_anti_snipe_max() -> u8 {
    6
}
const fn default_max_lots() -> u8 {
    20
}
fn default_bundle_days() -> Vec<u64> {
    vec![1, 14]
}
fn default_bundle_discount() -> Vec<u64> {
    vec![8_500, 9_500]
}
fn default_auction_durations() -> Vec<u64> {
    vec![21_600_000, 86_400_000, 259_200_000, 604_800_000]
}
const fn default_increment_base() -> i64 {
    50
}
const fn default_increment_pct() -> u64 {
    200
}
const fn default_auction_max_items() -> u8 {
    10
}

impl Default for LotHouseConfig {
    fn default() -> Self {
        Self {
            bundle_commission_bps: default_bundle_commission(),
            auction_listing_fee_cents: default_listing_fee(),
            auction_seller_commission_bps: default_auction_commission(),
            anti_snipe_window_ms: default_anti_snipe_window(),
            anti_snipe_max_extensions: default_anti_snipe_max(),
            max_active_lots_per_profile: default_max_lots(),
            bundle_duration_days: default_bundle_days(),
            bundle_suggested_discount_range_bps: default_bundle_discount(),
            auction_durations_ms: default_auction_durations(),
            min_bid_increment_base_cents: default_increment_base(),
            min_bid_increment_percent_bps: default_increment_pct(),
            auction_max_items: default_auction_max_items(),
        }
    }
}
