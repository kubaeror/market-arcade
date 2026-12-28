//! Deterministic bounded Smart Order Routing (SOR) preview helper (T39).
//!
//! Walks the executable book (real resting orders plus optional derived
//! liquidity-desk quotes) level by level in price priority, honoring explicit
//! fees, a price limit and optional ownership exclusion. Work is bounded by
//! [`MAX_SOR_LEVELS`] and returns the fee-net cost/proceeds and average prices.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::market::OrderSide;
use crate::market::state::OrderKind;

/// Hard cap on routed levels returned/visited (bounded payload and CPU).
pub const MAX_SOR_LEVELS: usize = 20;

/// Request for a deterministic SOR preview.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SorRequest {
    /// Target SKU.
    #[serde(default)]
    pub sku: String,
    /// `buy` or `sell`.
    #[serde(default)]
    pub side: String,
    /// Requested quantity in units.
    #[serde(default)]
    pub qty: i64,
    /// Optional price limit (max buy price / min sell price) in cents.
    #[serde(default)]
    pub limit_price_cents: Option<i64>,
    /// Explicit taker fee in bps applied per level (defaults to the active
    /// advanced profile taker fee when enabled, else 0).
    #[serde(default)]
    pub fee_bps: Option<i64>,
    /// Exclude liquidity owned by this actor id (self-trade guard). Route
    /// handlers pass the session profile; engine callers pass agent ids.
    #[serde(default)]
    pub exclude_owner_id: Option<String>,
    /// Whether derived account-backed desk quotes are included (default true).
    #[serde(default = "default_true")]
    pub include_derived: bool,
}

const fn default_true() -> bool {
    true
}

/// One routed book level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SorLevel {
    /// Execution price in cents.
    pub price_cents: i64,
    /// Routed quantity at this level.
    pub qty: u64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Fee in cents for this level.
    pub fee_cents: i64,
    /// Net cost (buy) or net proceeds (sell) in cents.
    pub net_cents: i64,
    /// Source tags contributing to this level (`order_book`, `liquidity_desk`).
    pub sources: Vec<String>,
    /// Public owner labels contributing at this level.
    pub owner_labels: Vec<String>,
    /// Derived quote ids matched at this level.
    pub quote_ids: Vec<String>,
}

/// Deterministic SOR preview result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SorPreview {
    /// SKU.
    pub sku: String,
    /// Requested side.
    pub side: OrderSide,
    /// Requested quantity.
    pub qty_requested: u64,
    /// Routed quantity.
    pub qty_filled: u64,
    /// Unfilled remainder.
    pub qty_unfilled: u64,
    /// Fee rate used in bps.
    pub fee_bps: i64,
    /// Total gross notional in cents.
    pub gross_cents: i64,
    /// Total explicit fee in cents.
    pub fee_cents: i64,
    /// Total net cost (buy) or net proceeds (sell) in cents.
    pub net_cents: i64,
    /// Average execution price in cents (gross / qty), if any fill.
    pub average_price_cents: Option<i64>,
    /// Average net price in cents including fee, if any fill.
    pub average_net_price_cents: Option<i64>,
    /// Price limit echoed from the request.
    pub limit_price_cents: Option<i64>,
    /// Routed levels best-first (bounded by [`MAX_SOR_LEVELS`]).
    pub levels: Vec<SorLevel>,
    /// Unique source tags used by the route.
    pub sources: Vec<String>,
    /// Whether the route is fully executable under the requested qty/limits.
    pub fully_routed: bool,
    /// Whether ownership exclusion skipped some crossed liquidity.
    pub ownership_excluded: bool,
    /// Whether derived liquidity was included.
    pub derived_included: bool,
}

#[derive(Default)]
struct LevelAccum {
    real_qty: u64,
    derived_qty: u64,
    owner_labels: BTreeSet<String>,
    quote_ids: BTreeSet<String>,
    sources: BTreeSet<String>,
}

impl crate::world::World {
    /// Computes a deterministic fee-net SOR preview across book levels without
    /// mutating state. Bounded by [`MAX_SOR_LEVELS`].
    ///
    /// # Errors
    ///
    /// Returns validation errors for unknown SKUs/sides/quantities or missing
    /// fee fields.
    #[allow(clippy::too_many_lines)]
    pub fn sor_preview(
        &self,
        acting_owner: Option<&str>,
        request: &SorRequest,
    ) -> Result<SorPreview, WorldError> {
        let sku = request.sku.trim().to_string();
        if sku.is_empty() {
            return Err(WorldError::InvalidSku(sku));
        }
        self.market.require_seed(&sku)?;
        self.ensure_sku_tradable(&sku)?;
        let side = OrderSide::parse(&request.side)?;
        if request.qty <= 0 {
            return Err(WorldError::InvalidQty(
                "sor quantity must be positive".to_string(),
            ));
        }
        let qty_requested = u64::try_from(request.qty)
            .map_err(|_| WorldError::InvalidQty("sor quantity out of range".to_string()))?;
        if request.limit_price_cents.is_some_and(|price| price <= 0) {
            return Err(WorldError::InvalidPrice(
                "sor limit_price_cents must be positive".to_string(),
            ));
        }
        if request
            .fee_bps
            .is_some_and(|bps| !(0..=10_000).contains(&bps))
        {
            return Err(WorldError::InvalidPrice(
                "sor fee_bps must be within 0..=10000".to_string(),
            ));
        }
        let profile = &self.rules.simulation.order_profile;
        let fee_bps = request.fee_bps.unwrap_or_else(|| {
            if profile.advanced_fees_active() {
                i64::try_from(profile.taker_fee_bps).unwrap_or(0)
            } else {
                0
            }
        });
        let excluded_owners: Vec<&str> = [acting_owner, request.exclude_owner_id.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        let is_excluded = |owner: &str| excluded_owners.contains(&owner);
        let mut ownership_excluded = false;
        let book_side = side.opposite();
        let filter_limit = |price: i64| match (side, request.limit_price_cents) {
            (_, None) => true,
            (OrderSide::Buy, Some(limit)) => price <= limit,
            (OrderSide::Sell, Some(limit)) => price >= limit,
        };

        // Real resting levels (bounded iteration via indexed side levels).
        let mut candidates: BTreeMap<i64, LevelAccum> = BTreeMap::new();
        if let Some(levels) = self.market.book_index.side_levels(&sku, book_side) {
            let iter: Box<dyn Iterator<Item = (&i64, &crate::market::book_index::SideLevel)>> =
                match book_side {
                    OrderSide::Buy => Box::new(levels.iter().rev()),
                    OrderSide::Sell => Box::new(levels.iter()),
                };
            for (&price, level) in iter.take(MAX_SOR_LEVELS.saturating_mul(4).max(1)) {
                if !filter_limit(price) {
                    continue;
                }
                // Count real resting limit orders at this level (excluding self).
                let mut level_qty = 0u64;
                let mut labels: Vec<String> = Vec::new();
                for queued in &level.orders {
                    let Some(order) = self.market.orders.get(&queued.order_id) else {
                        continue;
                    };
                    if !order.status.is_open()
                        || order.remaining_qty == 0
                        || order.kind != OrderKind::Limit
                        || order.price_cents != Some(price)
                    {
                        continue;
                    }
                    if is_excluded(&order.owner_id) {
                        ownership_excluded = true;
                        continue;
                    }
                    level_qty = level_qty.saturating_add(order.remaining_qty);
                    let label = crate::economy::public_actor_label(self, &order.owner_id);
                    if !labels.contains(&label) {
                        labels.push(label);
                    }
                }
                if level_qty == 0 {
                    continue;
                }
                let acc = candidates.entry(price).or_default();
                acc.real_qty = acc.real_qty.saturating_add(level_qty);
                acc.sources.insert("order_book".to_string());
                for label in labels {
                    acc.owner_labels.insert(label);
                }
            }
        }

        // Optional derived account-backed desk quotes.
        let derived_included = request.include_derived && self.liquidity_executable_enabled();
        if derived_included && let Ok(book) = self.liquidity_book(&sku) {
            let levels = match book_side {
                OrderSide::Buy => &book.bids,
                OrderSide::Sell => &book.asks,
            };
            for level in levels
                .iter()
                .filter(|level| level.executable && level.remaining_qty > 0)
                .take(MAX_SOR_LEVELS.saturating_mul(4).max(1))
            {
                if !filter_limit(level.price_cents) {
                    continue;
                }
                if is_excluded(&level.owner_id) {
                    ownership_excluded = true;
                    continue;
                }
                let acc = candidates.entry(level.price_cents).or_default();
                acc.derived_qty = acc.derived_qty.saturating_add(level.remaining_qty);
                acc.quote_ids.insert(level.quote_id.clone());
                acc.owner_labels.insert(level.owner_label.clone());
                acc.sources
                    .insert(crate::market::LIQUIDITY_DESK_SOURCE.to_string());
            }
        }

        let ordered_prices: Vec<i64> = match book_side {
            OrderSide::Buy => candidates.keys().rev().copied().collect(),
            OrderSide::Sell => candidates.keys().copied().collect(),
        };
        let mut remaining = qty_requested;
        let mut levels = Vec::new();
        let mut gross_cents = 0i64;
        let mut fee_cents = 0i64;
        let mut net_cents = 0i64;
        let mut sources: BTreeSet<String> = BTreeSet::new();
        for price in ordered_prices.into_iter().take(MAX_SOR_LEVELS) {
            if remaining == 0 {
                break;
            }
            let Some(acc) = candidates.get(&price) else {
                continue;
            };
            let available = acc.real_qty.saturating_add(acc.derived_qty);
            if available == 0 {
                continue;
            }
            let routed = remaining.min(available);
            let level_gross = price.saturating_mul(i64::try_from(routed).unwrap_or(i64::MAX));
            let level_fee = domain::money::mul_div_half_up(level_gross, fee_bps, 10_000)
                .unwrap_or(0)
                .max(0);
            let level_net = match side {
                OrderSide::Buy => level_gross.saturating_add(level_fee),
                OrderSide::Sell => level_gross.saturating_sub(level_fee),
            };
            gross_cents = gross_cents.saturating_add(level_gross);
            fee_cents = fee_cents.saturating_add(level_fee);
            net_cents = net_cents.saturating_add(level_net);
            for source in &acc.sources {
                sources.insert(source.clone());
            }
            levels.push(SorLevel {
                price_cents: price,
                qty: routed,
                gross_cents: level_gross,
                fee_cents: level_fee,
                net_cents: level_net,
                sources: acc.sources.iter().cloned().collect(),
                owner_labels: acc.owner_labels.iter().cloned().collect(),
                quote_ids: acc.quote_ids.iter().cloned().collect(),
            });
            remaining = remaining.saturating_sub(routed);
        }
        let filled = qty_requested.saturating_sub(remaining);
        let average_price_cents = if filled > 0 {
            Some(crate::valuation::mul_div_sat(
                gross_cents,
                1,
                i64::try_from(filled).unwrap_or(i64::MAX),
            ))
        } else {
            None
        };
        let average_net_price_cents = if filled > 0 {
            Some(crate::valuation::mul_div_sat(
                net_cents,
                1,
                i64::try_from(filled).unwrap_or(i64::MAX),
            ))
        } else {
            None
        };
        Ok(SorPreview {
            sku,
            side,
            qty_requested,
            qty_filled: filled,
            qty_unfilled: remaining,
            fee_bps,
            gross_cents,
            fee_cents,
            net_cents,
            average_price_cents,
            average_net_price_cents,
            limit_price_cents: request.limit_price_cents,
            levels,
            sources: sources.into_iter().collect(),
            fully_routed: remaining == 0,
            ownership_excluded,
            derived_included,
        })
    }
}
