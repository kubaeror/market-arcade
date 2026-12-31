//! Bounded ledger-backed Market Maker venue (Phase MM-2).
//!
//! Only active in full/large virtual-stock worlds (`>= 6_000` catalog SKUs,
//! the same threshold as virtual stock). A dedicated finite actor holds real
//! Market cash and real inventory (`ItemInstance`/`ItemStack`) and posts
//! ordinary resting Market limit orders through the standard escrow and
//! matching pipeline. No orders are synthetic or unbacked; curated worlds
//! (< `6_000` SKUs) never seed or trade this venue.
//!
//! T35 retirement note: executable seeding is disabled; retained state is
//! migrated to Disabled and existing open orders are cancelled during
//! hydration. Account-backed liquidity comes from `market::liquidity`.

mod quotes;
mod retire;
mod views;

use domain::content::config::MarketMakerConfig;
use domain::enums::{LockKind, LockScope};
use serde::{Deserialize, Serialize};

use crate::venues::allocate_proportional;
use crate::world::World;

/// Stable actor id of the backed Market Maker venue.
pub const MARKET_MAKER_ACTOR_ID: &str = "market_maker_core";
/// Stable source tag for backed executable quotes.
pub const BACKED_MARKET_MAKER_SOURCE: &str = "backed_market_maker";
/// Hard upper bound for active backed Market Maker SKUs.
pub const MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS: usize = 128;
/// Source label on seeded MM inventory.
pub const MARKET_MAKER_SEED_SOURCE: &str = "market_maker_seed";

type MarketMakerStackMergeKey = (
    String,
    String,
    bool,
    Option<i64>,
    Option<LockKind>,
    LockScope,
);

/// Backed Market Maker venue operational status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarketMakerVenueStatus {
    /// No venue state has been seeded yet.
    #[default]
    Unseeded,
    /// Venue is quoting within caps.
    Active,
    /// Configured disabled or outside large-catalog mode.
    Disabled,
    /// Drawdown circuit breaker tripped; quotes pulled.
    HaltedDrawdown,
    /// Minimum cash reserve breached; quotes pulled.
    ReserveBreach,
    /// Equity exhausted; quotes pulled.
    Insolvent,
}

impl MarketMakerVenueStatus {
    /// Stable lowercase status key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unseeded => "unseeded",
            Self::Active => "active",
            Self::Disabled => "disabled",
            Self::HaltedDrawdown => "halted_drawdown",
            Self::ReserveBreach => "reserve_breach",
            Self::Insolvent => "insolvent",
        }
    }
}

/// Sparse additive backed Market Maker state stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketMakerVenueState {
    /// Whether the venue has been deterministically seeded once.
    #[serde(default)]
    pub seeded: bool,
    /// Venue actor id (`market_maker_core`).
    #[serde(default)]
    pub actor_id: String,
    /// Bounded deterministic active SKU list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_skus: Vec<String>,
    /// Currently tracked quote order ids (bounded by active SKUs x levels).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quote_order_ids: Vec<String>,
    /// Tick index of the last successful requote pass.
    #[serde(default)]
    pub last_requote_tick: u64,
    /// Monotonic quote generation counter.
    #[serde(default)]
    pub quote_generation: u64,
    /// High-water equity in cents used for drawdown.
    #[serde(default)]
    pub high_water_equity_cents: i64,
    /// One-time configured initial Market cash capital seeded.
    #[serde(default)]
    pub initial_capital_cents: i64,
    /// Cost basis of seeded inventory in cents.
    #[serde(default)]
    pub seeded_inventory_basis_cents: i64,
    /// Latest persisted drawdown from high-water equity in bps.
    #[serde(default)]
    pub drawdown_bps: i64,
    /// Current quote lifecycle status.
    #[serde(default)]
    pub status: MarketMakerVenueStatus,
    /// Set when inventory/cash changed and quotes should be refreshed.
    #[serde(default)]
    pub requote_pending: bool,
    /// Last requote world timestamp in ms.
    #[serde(default)]
    pub last_quote_at_ms: i64,
}

impl Default for MarketMakerVenueState {
    fn default() -> Self {
        Self {
            seeded: false,
            actor_id: String::new(),
            active_skus: Vec::new(),
            quote_order_ids: Vec::new(),
            last_requote_tick: 0,
            quote_generation: 0,
            high_water_equity_cents: 0,
            initial_capital_cents: 0,
            seeded_inventory_basis_cents: 0,
            drawdown_bps: 0,
            status: MarketMakerVenueStatus::Unseeded,
            requote_pending: false,
            last_quote_at_ms: 0,
        }
    }
}

impl MarketMakerVenueState {
    /// Whether this state is the default empty value (omitted from
    /// snapshots so curated worlds remain byte-shape unchanged).
    #[must_use]
    pub fn is_default(&self) -> bool {
        !self.seeded
            && self.actor_id.is_empty()
            && self.active_skus.is_empty()
            && self.quote_order_ids.is_empty()
            && self.last_requote_tick == 0
            && self.quote_generation == 0
            && self.high_water_equity_cents == 0
            && self.initial_capital_cents == 0
            && self.seeded_inventory_basis_cents == 0
            && self.drawdown_bps == 0
            && self.status == MarketMakerVenueStatus::Unseeded
            && !self.requote_pending
            && self.last_quote_at_ms == 0
    }
}

/// Public status summary for `/api/market-data/status` and accounting views.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketMakerVenueSummary {
    /// Retired legacy backed MM flag; always `false` (the backed venue is
    /// disabled in both curated and virtual-stock worlds).
    pub enabled: bool,
    /// Whether the venue was seeded in this world.
    pub seeded: bool,
    /// Venue actor id, when seeded.
    pub actor_id: Option<String>,
    /// Current status key.
    pub status: MarketMakerVenueStatus,
    /// Active SKU count.
    pub active_skus: usize,
    /// Number of open MM-owned resting orders.
    pub open_orders: usize,
    /// Available Market cash in cents.
    pub cash_cents: i64,
    /// Escrowed cash on open MM buy orders in cents.
    pub escrow_cash_cents: i64,
    /// Configured minimum cash reserve in cents.
    pub reserve_cents: i64,
    /// Marked inventory value in cents.
    pub inventory_value_cents: i64,
    /// Current inventory cost basis in cents (free and escrowed lots).
    pub inventory_basis_cents: i64,
    /// Total exposure = marked inventory + open buy escrow.
    pub exposure_cents: i64,
    /// Largest per-category marked inventory exposure in cents.
    pub category_max_exposure_cents: i64,
    /// Current drawdown from high-water equity in bps.
    pub drawdown_bps: i64,
    /// High-water equity in cents.
    pub high_water_equity_cents: i64,
    /// Current equity in cents (cash + buy escrow + marked inventory).
    pub equity_cents: i64,
    /// Requote interval ticks.
    pub requote_interval_ticks: u64,
    /// Quote TTL ticks.
    pub quote_ttl_ticks: u64,
    /// Last requote tick.
    pub last_requote_tick: u64,
    /// Initial configured capital seeded once.
    pub initial_capital_cents: i64,
}

fn liquidity_rank(tier: &str) -> u8 {
    match tier {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    }
}

fn quote_tick(world: &World, at_ms: i64) -> u64 {
    let tick_ms = world.rules.tick_ms.max(1);
    u64::try_from(at_ms.div_euclid(tick_ms)).unwrap_or(0)
}

fn current_tick(world: &World) -> u64 {
    quote_tick(world, world.world_time_ms)
}

#[allow(dead_code)]
fn effective_seed_price(world: &World, sku: &str) -> i64 {
    world
        .market
        .seeds
        .get(sku)
        .map_or(1, |seed| seed.seed_price_cents.max(1))
}

/// Per-SKU total owned quantity/record cap for the backed venue. Seeded
/// inventory occupies half the cap, leaving bounded replenishment headroom for
/// resting bids; once the cap is reached bids reduce or pull and inventory
/// records cannot grow without bound.
fn max_owned_units_per_sku(config: &MarketMakerConfig, stackable: bool) -> u64 {
    if stackable {
        config.stack_units.clamp(1, 1_000).saturating_mul(2)
    } else {
        config.unique_units_per_side.clamp(1, 100).saturating_mul(2)
    }
}

/// Allocates `total` units across `levels` with each level at least 1 using
/// the configured level weights (largest-remainder rounding via the shared
/// venue allocator).
fn allocate_level_quantities(total: u64, levels: usize, weights: &[u64]) -> Vec<u64> {
    if total == 0 || levels == 0 {
        return Vec::new();
    }
    let count = usize::try_from(total).unwrap_or(usize::MAX).min(levels);
    if count == 0 {
        return Vec::new();
    }
    let reserved = u64::try_from(count).unwrap_or(0);
    let remaining = total.saturating_sub(reserved);
    let chosen: Vec<i64> = (0..count)
        .map(|index| {
            let weight = weights
                .get(index)
                .or_else(|| weights.last())
                .copied()
                .unwrap_or(10_000)
                .max(1);
            i64::try_from(weight).unwrap_or(i64::MAX)
        })
        .collect();
    let alloc = allocate_proportional(i64::try_from(remaining).unwrap_or(i64::MAX), &chosen);
    alloc
        .into_iter()
        .map(|share| 1u64.saturating_add(u64::try_from(share.max(0)).unwrap_or(0)))
        .collect()
}
