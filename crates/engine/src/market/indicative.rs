//! Deterministic indicative Market Maker depth (display-only).
//!
//! Phase MM-0/1 exposes a synthetic, non-executable bid/ask ladder derived
//! from existing world state only: the effective market reference/FVM price,
//! catalog liquidity tier, persisted `PriceBook` supply tier, `PriceBook`
//! reference confidence/staleness, bounded recent-candle (or regime)
//! volatility and a deterministic inventory skew. Nothing is persisted, no
//! orders are created or matched, and no cash/items move. Every SKU is an
//! O(1)/bounded pure calculation so detail/book reads can build it on demand
//! across the full production catalog.

use domain::content::config::MarketMakerConfig;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::market::state::SkuMarketState;
use crate::valuation::{mul_div_sat, scale_bps};
use crate::vault::supply::SupplyTier;
use crate::world::World;

/// Stable source tag returned in every indicative depth payload.
pub const INDICATIVE_SOURCE: &str = "indicative_market_maker";
/// Maximum number of levels per side supported by config validation.
pub const MAX_INDICATIVE_LEVELS: usize = 5;
/// Age after which an applied `PriceBook` artifact is treated as stale for
/// indicative confidence penalties (7 game days at x1).
pub const PRICEBOOK_STALE_AFTER_MS: i64 = 7 * 24 * 60 * 60 * 1_000;
/// Bounded candle window used for the per-SKU volatility component.
const VOLATILITY_CANDLE_WINDOW: usize = 48;

/// Side of one synthetic indicative level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IndicativeSide {
    /// Synthetic bid level below mid.
    Bid,
    /// Synthetic ask level above mid.
    Ask,
}

/// Confidence bucket for the effective reference source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IndicativeConfidence {
    /// SKU reference comes from a live `PriceBook` median.
    Live,
    /// SKU falls back to the catalog heuristic (no live `PriceBook` median).
    Heuristic,
    /// Live `PriceBook` reference whose applied artifact is stale.
    Stale,
}

impl IndicativeConfidence {
    /// Stable lowercase label (`live`, `heuristic`, `stale`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Heuristic => "heuristic",
            Self::Stale => "stale",
        }
    }
}

/// One synthetic bid/ask level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndicativeLevel {
    /// Bid or ask side.
    pub side: IndicativeSide,
    /// Depth level (1-based, best-first).
    pub level: u8,
    /// Synthetic level price in integer cents.
    pub price_cents: i64,
    /// Synthetic level quantity in units (never zero).
    pub qty: u64,
}

/// Display-only indicative depth for one SKU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndicativeBook {
    /// SKU id.
    pub sku: String,
    /// Always `false`: indicative quotes are never executable.
    pub executable: bool,
    /// Stable source tag (`indicative_market_maker`).
    pub source: String,
    /// Synthetic quote center in integer cents (reference with inventory
    /// skew applied).
    pub mid_cents: i64,
    /// Final indicative spread in bps after penalties and clamps.
    pub spread_bps: i64,
    /// Confidence bucket of the effective reference.
    pub confidence: IndicativeConfidence,
    /// Catalog liquidity tier (`high`, `medium`, `low`).
    pub liquidity_tier: String,
    /// Persisted `PriceBook` supply tier label when mapped, else `null`.
    pub supply_tier: Option<String>,
    /// Bid levels best-first followed by ask levels best-first (equal depth
    /// per side).
    pub levels: Vec<IndicativeLevel>,
}

impl World {
    /// Builds deterministic display-only indicative depth for `sku`.
    ///
    /// Returns `Ok(None)` when `market_maker.enabled` is false; returns
    /// [`WorldError::InvalidSku`] for unknown SKUs. The calculation never
    /// mutates world state and never scans the resting order book.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn indicative_book(&self, sku: &str) -> Result<Option<IndicativeBook>, WorldError> {
        build_indicative_book(self, sku)
    }
}

fn fallback_tier_index(liquidity_tier: &str) -> usize {
    match liquidity_tier {
        "high" => 4,
        "medium" => 3,
        _ => 2,
    }
}

fn pricebook_is_stale(world: &World) -> bool {
    let Some(applied) = &world.applied_pricebook else {
        return false;
    };
    let Some(fetched_secs) =
        domain::pricebook::parse_utc_rfc3339_seconds(applied.fetched_at.as_str())
    else {
        return true;
    };
    let fetched_ms = fetched_secs.saturating_mul(1_000);
    world.world_time_ms.saturating_sub(fetched_ms) > PRICEBOOK_STALE_AFTER_MS
}

fn confidence_for(
    world: &World,
    sku: &str,
    config: &MarketMakerConfig,
) -> (IndicativeConfidence, i64) {
    if world.market.pricebook_references.contains_key(sku) {
        if pricebook_is_stale(world) {
            (
                IndicativeConfidence::Stale,
                i64::try_from(config.confidence_penalty_bps.stale).unwrap_or(i64::MAX),
            )
        } else {
            (
                IndicativeConfidence::Live,
                i64::try_from(config.confidence_penalty_bps.live).unwrap_or(i64::MAX),
            )
        }
    } else {
        (
            IndicativeConfidence::Heuristic,
            i64::try_from(config.confidence_penalty_bps.heuristic).unwrap_or(i64::MAX),
        )
    }
}

fn candle_volatility_bps(state: &SkuMarketState, reference_mid: i64) -> Option<i64> {
    let recent: Vec<_> = state
        .candles
        .iter()
        .rev()
        .take(VOLATILITY_CANDLE_WINDOW)
        .collect();
    if recent.is_empty() {
        return None;
    }
    let mut high = i64::MIN;
    let mut low = i64::MAX;
    for candle in recent {
        high = high.max(candle.high_cents);
        low = low.min(candle.low_cents);
    }
    if high <= low || reference_mid <= 0 {
        return Some(0);
    }
    Some(mul_div_sat(high.saturating_sub(low), 10_000, reference_mid.max(1)).max(0))
}

fn volatility_component_bps(
    world: &World,
    state: Option<&SkuMarketState>,
    reference_mid: i64,
    cap: u64,
) -> i64 {
    let cap = i64::try_from(cap).unwrap_or(i64::MAX).max(0);
    if cap == 0 {
        return 0;
    }
    let raw = state
        .and_then(|state| candle_volatility_bps(state, reference_mid))
        .unwrap_or_else(|| world.bots.regime.metrics.volatility_bps.max(0));
    raw.clamp(0, cap)
}

fn inventory_skew_bps(persisted_tier: Option<SupplyTier>, config: &MarketMakerConfig) -> i64 {
    let Some(tier) = persisted_tier else {
        return 0;
    };
    let max_skew = i64::try_from(config.inventory_skew_max_bps).unwrap_or(i64::MAX);
    // Tier 0 finite supply is shortest inventory -> positive skew; tier 5
    // abundant supply is longest -> negative skew, bounded by config max.
    let span = 5_i64.saturating_sub(i64::from(tier.number()).saturating_mul(2));
    mul_div_sat(max_skew, span, 5)
}

#[allow(clippy::too_many_lines)]
fn build_indicative_book(world: &World, sku: &str) -> Result<Option<IndicativeBook>, WorldError> {
    let seed = world.market.require_seed(sku)?;
    let config = &world.rules.market_maker;
    if !config.enabled {
        return Ok(None);
    }
    let state = world.market.skus.get(sku);
    let reference_mid = state
        .map_or(seed.seed_price_cents, |state| state.reference_price_cents)
        .max(1);
    let persisted_tier = world.market.supply_tiers.get(sku).copied();
    let tier_index = persisted_tier.map_or_else(
        || fallback_tier_index(&seed.liquidity_tier),
        |tier| usize::from(tier.number()),
    );
    let base_spread = i64::try_from(
        config
            .base_spread_bps
            .get(seed.liquidity_tier.as_str())
            .copied()
            .unwrap_or(150),
    )
    .unwrap_or(150);
    let supply_penalty = config
        .supply_tier_spread_bps
        .get(tier_index)
        .copied()
        .map_or(0, |value| i64::try_from(value).unwrap_or(i64::MAX));
    let (confidence, confidence_penalty) = confidence_for(world, sku, config);
    let volatility_penalty =
        volatility_component_bps(world, state, reference_mid, config.volatility_spread_bps);
    let raw_spread = base_spread
        .saturating_add(supply_penalty)
        .saturating_add(confidence_penalty)
        .saturating_add(volatility_penalty);
    let min_spread = i64::try_from(config.min_spread_bps.max(1)).unwrap_or(i64::MAX);
    let max_spread = i64::try_from(config.max_spread_bps.max(config.min_spread_bps).max(1))
        .unwrap_or(i64::MAX)
        .max(min_spread);
    let spread_bps = raw_spread.clamp(min_spread, max_spread);

    let skew_bps = inventory_skew_bps(persisted_tier, config);
    let mid_cents = scale_bps(reference_mid, 10_000_i64.saturating_add(skew_bps)).max(1);

    let levels_count = usize::from(
        config
            .indicative_levels
            .clamp(1, u8::try_from(MAX_INDICATIVE_LEVELS).unwrap_or(5)),
    );
    let weights = &config.level_qty_weights_bps;
    let fallback_units = world
        .rules
        .vault
        .intake
        .base_target_units
        .get(seed.liquidity_tier.as_str())
        .copied()
        .unwrap_or(6)
        .max(1);
    let base_units = persisted_tier.map_or(fallback_units, |tier| {
        tier.base_units(seed.stackable).max(1)
    });
    let step_bps = i64::try_from(config.level_step_bps)
        .unwrap_or(i64::MAX)
        .max(0);
    let half = spread_bps / 2;
    let other_half = spread_bps.saturating_sub(half);

    let mut bids = Vec::with_capacity(levels_count);
    let mut asks = Vec::with_capacity(levels_count);
    let mut previous_bid: Option<i64> = None;
    let mut previous_ask: Option<i64> = None;
    for index in 0..levels_count {
        let offset = i64::try_from(index)
            .unwrap_or(i64::MAX)
            .saturating_mul(step_bps);
        let bid_raw = mul_div_sat(
            mid_cents,
            10_000_i64.saturating_sub(half.saturating_add(offset)),
            10_000,
        )
        .max(1);
        let bid = previous_bid.map_or(bid_raw, |previous| {
            bid_raw.min(previous.saturating_sub(1)).max(1)
        });
        let ask_raw = mul_div_sat(
            mid_cents,
            10_000_i64.saturating_add(other_half.saturating_add(offset)),
            10_000,
        )
        .max(1);
        let ask = previous_ask.map_or(ask_raw.max(bid.saturating_add(1)), |previous| {
            ask_raw
                .max(previous.saturating_add(1))
                .max(bid.saturating_add(1))
        });
        let weight = weights
            .get(index)
            .or_else(|| weights.last())
            .copied()
            .unwrap_or(10_000);
        let qty_i = mul_div_sat(
            i64::try_from(base_units).unwrap_or(i64::MAX),
            i64::try_from(weight).unwrap_or(10_000),
            10_000,
        );
        let qty = u64::try_from(qty_i.max(1)).unwrap_or(1);
        let level = u8::try_from(index + 1).unwrap_or(u8::MAX);
        bids.push(IndicativeLevel {
            side: IndicativeSide::Bid,
            level,
            price_cents: bid,
            qty,
        });
        asks.push(IndicativeLevel {
            side: IndicativeSide::Ask,
            level,
            price_cents: ask,
            qty,
        });
        previous_bid = Some(bid);
        previous_ask = Some(ask);
    }
    let mut levels = bids;
    levels.extend(asks);

    Ok(Some(IndicativeBook {
        sku: sku.to_string(),
        executable: false,
        source: INDICATIVE_SOURCE.to_string(),
        mid_cents,
        spread_bps,
        confidence,
        liquidity_tier: seed.liquidity_tier.clone(),
        supply_tier: persisted_tier.map(|tier| tier.label().to_string()),
        levels,
    }))
}
