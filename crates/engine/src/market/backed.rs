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

use domain::enums::{LockKind, LockScope, TradePlatform};
use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::MarketMakerConfig;
use domain::rng::StreamRng;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::market::indicative::{compute_quote_anchor, ladder_prices};
use crate::market::requests::OrderRequest;
use crate::market::state::OrderSide;
use crate::vault::floats::draw_unique_float_attributes;
use crate::venues::{ActorVenueAccount, allocate_proportional};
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

impl World {
    /// Whether the backed venue is eligible to operate in this world
    /// (large virtual-stock catalog only, same threshold as virtual stock).
    #[must_use]
    pub fn market_maker_backed_enabled(&self) -> bool {
        // T35: the legacy single-actor backed venue (`market_maker_core`) is
        // retired from executable paths. Retained only for summary/migration
        // compatibility; executable liquidity comes from T28 desks.
        false
    }

    /// Deterministic bounded active SKU selection from the full catalog.
    ///
    /// Ranks stackables and normal-edition unique variants separately by live
    /// `PriceBook` reference presence, liquidity tier, seed price and SKU id,
    /// then interleaves both groups up to `max_active_skus` (hard cap 128).
    #[must_use]
    pub fn select_market_maker_active_skus(&self) -> Vec<String> {
        let cap = usize::from(self.rules.market_maker.max_active_skus)
            .clamp(1, MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS);
        let mut stackables: Vec<(u8, u8, i64, String)> = Vec::new();
        let mut uniques: Vec<(u8, u8, i64, String)> = Vec::new();
        for (sku, meta) in &self.catalog.skus {
            if !self.is_sku_tradable(sku) {
                continue;
            }
            let Some(seed) = self.market.seeds.get(sku) else {
                continue;
            };
            let live_rank = u8::from(!self.market.pricebook_references.contains_key(sku));
            let tier_rank = liquidity_rank(&seed.liquidity_tier);
            let price = seed.seed_price_cents.max(1);
            let entry = (live_rank, tier_rank, price, sku.clone());
            if meta.stackable {
                stackables.push(entry);
            } else if matches!(meta.edition.as_deref(), None | Some("normal")) {
                uniques.push(entry);
            }
        }
        stackables.sort();
        uniques.sort();
        let mut selected = Vec::with_capacity(cap);
        let mut stack_iter = stackables.into_iter();
        let mut unique_iter = uniques.into_iter();
        while selected.len() < cap {
            let mut progressed = false;
            if let Some((_, _, _, sku)) = stack_iter.next() {
                selected.push(sku);
                progressed = true;
                if selected.len() >= cap {
                    break;
                }
            }
            if let Some((_, _, _, sku)) = unique_iter.next() {
                selected.push(sku);
                progressed = true;
            }
            if !progressed {
                break;
            }
        }
        selected
    }

    /// Seeds the backed venue once in full-catalog mode:
    /// - funds the dedicated venue account with configured capital exactly once;
    /// - picks bounded active SKUs deterministically;
    /// - mints real stackable stacks / unique instances within inventory and
    ///   category exposure caps;
    /// - posts real limit bids/asks through the standard escrow pipeline.
    ///
    /// No-op in curated worlds, when disabled, or when already seeded.
    ///
    /// # Errors
    ///
    /// Returns engine errors only for impossible inventory/order failures.
    pub fn hydrate_market_maker(&mut self) -> Result<(), WorldError> {
        self.inventory.ensure_owner_index();
        // T35 migration/cleanup: legacy single-actor venue seeding is retired.
        // Any persisted legacy venue state is switched to Disabled and all of
        // its open executable order escrow is cancelled/returned once.
        if self.market_maker.seeded {
            let actor = if self.market_maker.actor_id.trim().is_empty() {
                MARKET_MAKER_ACTOR_ID.to_string()
            } else {
                self.market_maker.actor_id.clone()
            };
            let mut ids: Vec<String> = self
                .market
                .book_index
                .open_ids_for_owner(&actor)
                .cloned()
                .collect();
            ids.sort();
            for id in ids {
                let open = self
                    .market
                    .orders
                    .get(&id)
                    .is_some_and(|order| order.owner_id == actor && order.status.is_open());
                if open {
                    let _ =
                        self.cancel_order_internal(&actor, &id, self.world_time_ms, false, true);
                }
            }
            self.market_maker.quote_order_ids.clear();
            self.market_maker.active_skus.clear();
            self.market_maker.requote_pending = false;
            self.market_maker.status = MarketMakerVenueStatus::Disabled;
            // Fully clear the retired legacy marker so summaries/reloads do
            // not report a seeded executable venue.
            self.market_maker.replace(MarketMakerVenueState::default());
        }
        Ok(())
    }

    #[allow(dead_code)]
    #[allow(clippy::too_many_lines)]
    fn seed_market_maker(&mut self) -> Result<(), WorldError> {
        let config = self.rules.market_maker.clone();
        let actor = MARKET_MAKER_ACTOR_ID.to_string();
        let active = self.select_market_maker_active_skus();
        // The venue wallet is funded explicitly through the tracked external
        // macro ledger exactly once with configured capital.
        crate::economy::open_venue_account(self, &actor)?;
        crate::economy::fund_external_contribution(
            self,
            &actor,
            domain::enums::Wallet::Market,
            config.capital_cents.max(0),
            crate::economy::ExternalFundingKind::VenueSeed,
            Some("backed_market_maker_capital".to_string()),
            "Backed Market Maker initial capital",
            self.world_time_ms,
        )?;
        self.market_maker.replace(MarketMakerVenueState {
            seeded: true,
            actor_id: actor.clone(),
            active_skus: active.clone(),
            quote_order_ids: Vec::new(),
            last_requote_tick: current_tick(self),
            quote_generation: 0,
            high_water_equity_cents: config.capital_cents.max(0),
            initial_capital_cents: config.capital_cents.max(0),
            seeded_inventory_basis_cents: 0,
            drawdown_bps: 0,
            status: MarketMakerVenueStatus::Active,
            requote_pending: false,
            last_quote_at_ms: self.world_time_ms,
        });
        for sku in &active {
            self.market
                .ensure_state_with_boom_protection(sku, &self.world_events.active_booms)?;
        }
        let basis = self.seed_market_maker_inventory(&actor, &active, &config)?;
        self.market_maker.seeded_inventory_basis_cents = basis;
        // Establish initial high-water equity after inventory seeding.
        self.refresh_market_maker_health(self.world_time_ms, false);
        if self.market_maker.status == MarketMakerVenueStatus::Active {
            self.requote_market_maker(self.world_time_ms, false)?;
        }
        Ok(())
    }

    #[allow(dead_code)]
    #[allow(clippy::too_many_lines)]
    fn seed_market_maker_inventory(
        &mut self,
        actor: &str,
        active: &[String],
        config: &MarketMakerConfig,
    ) -> Result<i64, WorldError> {
        let mut total_basis = 0i64;
        let mut category_basis: BTreeMap<String, i64> = BTreeMap::new();
        for sku in active {
            if !self.is_sku_tradable(sku) {
                continue;
            }
            let Some(meta) = self.catalog.sku(sku).cloned() else {
                continue;
            };
            let unit_price = effective_seed_price(self, sku);
            let units = if meta.stackable {
                config.stack_units.clamp(1, 1_000)
            } else {
                config.unique_units_per_side.clamp(1, 100)
            };
            let estimated = unit_price.saturating_mul(i64::try_from(units).unwrap_or(i64::MAX));
            let category = meta.category.clone();
            let category_used = category_basis.get(&category).copied().unwrap_or(0);
            if total_basis.saturating_add(estimated) > config.max_inventory_value_cents
                || category_used.saturating_add(estimated) > config.category_exposure_cents
            {
                continue;
            }
            if meta.stackable {
                let qty = units;
                if qty == 0 {
                    continue;
                }
                self.mint_stack(
                    actor,
                    sku,
                    qty,
                    estimated,
                    MARKET_MAKER_SEED_SOURCE,
                    None,
                    None,
                )?;
            } else {
                let mut rng = StreamRng::derive(
                    self.seed,
                    "market_maker_seed",
                    crate::util::fnv1a(format!("{actor}:{sku}").as_bytes()),
                );
                let mut seen_attrs: BTreeSet<(i64, u32)> = BTreeSet::new();
                for _ in 0..units {
                    let (float_micro, pattern_seed) = draw_unique_float_attributes(
                        &mut rng,
                        meta.min_float_micro,
                        meta.max_float_micro,
                        meta.wear.as_deref(),
                        |float, seed| seen_attrs.contains(&(float, seed)),
                    );
                    let (float_micro, pattern_seed) =
                        crate::vault::unique::normalize_unique_attributes(
                            &meta,
                            float_micro,
                            pattern_seed,
                        );
                    seen_attrs.insert((float_micro, pattern_seed));
                    let id = self.mint_instance(
                        actor,
                        sku,
                        float_micro,
                        meta.wear.clone(),
                        meta.edition.clone(),
                        unit_price,
                        MARKET_MAKER_SEED_SOURCE,
                        None,
                        None,
                    )?;
                    let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                        &self.catalog,
                        &meta,
                        sku,
                        pattern_seed,
                    );
                    self.apply_instance_attributes(&id, pattern_seed, tier, label);
                }
            }
            total_basis = total_basis.saturating_add(estimated);
            category_basis.insert(category, category_used.saturating_add(estimated));
        }
        Ok(total_basis)
    }

    #[allow(dead_code)]
    #[allow(clippy::too_many_lines)]
    fn reconcile_market_maker_hydration(&mut self) {
        let actor = if self.market_maker.actor_id.trim().is_empty() {
            MARKET_MAKER_ACTOR_ID.to_string()
        } else {
            self.market_maker.actor_id.clone()
        };
        if self.market_maker.actor_id != actor {
            self.market_maker.actor_id.clone_from(&actor);
        }
        if !self.venue_accounts.accounts.contains_key(&actor) {
            let market = self
                .market
                .actor_cash
                .get(&actor)
                .copied()
                .unwrap_or(0)
                .max(0);
            self.venue_accounts.accounts.insert(
                actor.clone(),
                ActorVenueAccount {
                    market_cents: market,
                    vault_cents: 0,
                },
            );
            self.market.actor_cash.insert(actor.clone(), market);
        }
        // Keep active SKUs bounded/deduplicated; preserve persisted order.
        let max_active = usize::from(self.rules.market_maker.max_active_skus)
            .clamp(1, MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS);
        let mut seen = BTreeSet::new();
        let tradable_active: BTreeSet<String> = self
            .market_maker
            .active_skus
            .iter()
            .filter(|sku| self.is_sku_tradable(sku))
            .cloned()
            .collect();
        self.market_maker
            .active_skus
            .retain(|sku| seen.insert(sku.clone()) && tradable_active.contains(sku));
        self.market_maker.active_skus.truncate(max_active);
        let active = self.market_maker.active_skus.clone();
        for sku in &active {
            let _ = self
                .market
                .ensure_state_with_boom_protection(sku, &self.world_events.active_booms);
        }
        // Drop terminal/missing quote ids. Stray open MM orders are never
        // adopted: when inactive all open MM orders are cancelled, and when
        // active only orders tracked in quote_order_ids are retained (any
        // untracked stray is cancelled deterministically).
        let mut dedup = BTreeSet::new();
        let active_set: BTreeSet<&str> = self
            .market_maker
            .active_skus
            .iter()
            .map(String::as_str)
            .collect();
        let mut ids: Vec<String> = self
            .market_maker
            .quote_order_ids
            .iter()
            .filter(|id| {
                dedup.insert((*id).clone())
                    && self.market.orders.get(*id).is_some_and(|order| {
                        order.owner_id == actor
                            && order.status.is_open()
                            && self.is_sku_tradable(&order.sku)
                            && active_set.contains(order.sku.as_str())
                    })
            })
            .cloned()
            .collect();
        let status_active = self.market_maker.status == MarketMakerVenueStatus::Active;
        let tracked: BTreeSet<String> = ids.iter().cloned().collect();
        let mut stray: Vec<String> = self
            .market
            .book_index
            .open_ids_for_owner(&actor)
            .filter(|id| !status_active || !tracked.contains(*id))
            .cloned()
            .collect();
        stray.sort();
        if !status_active {
            ids.clear();
        }
        for id in stray {
            if let Some(order) = self.market.orders.get(&id).cloned()
                && order.status.is_open()
                && self
                    .cancel_order_internal(&actor, &id, self.world_time_ms, false, true)
                    .is_ok()
            {
                // Stray open order cancelled during reconciliation.
            }
        }
        if !status_active {
            ids.clear();
        }
        // Bound retained quote ids deterministically.
        let max_orders = max_active
            .saturating_mul(usize::from(self.rules.market_maker.levels_per_side).max(1))
            .saturating_mul(2);
        if ids.len() > max_orders {
            let excess: Vec<String> = ids.split_off(max_orders);
            for id in excess {
                if let Some(order) = self.market.orders.get(&id).cloned()
                    && order.status.is_open()
                {
                    let _ =
                        self.cancel_order_internal(&actor, &id, self.world_time_ms, false, true);
                }
            }
        }
        self.market_maker.quote_order_ids = ids;
    }

    /// Reconciliation after a `PriceBook` apply/rotation. Cancels stale MM
    /// quotes and requotes existing inventory/cash without minting or
    /// double-escaping anything.
    pub fn on_market_maker_pricebook_applied(&mut self) {
        if !self.market_maker.seeded
            || !self.market_maker_backed_enabled()
            || self.market_maker.status != MarketMakerVenueStatus::Active
        {
            return;
        }
        // Reconcile against the new refs/tiers; no revision bump here because
        // apply_pricebook bumps once at the end of the mutation.
        let _ = self.requote_market_maker(self.world_time_ms, false);
    }

    /// Per-tick health/expiry/requote hook called from `on_market_tick`.
    pub fn on_market_maker_tick(&mut self, tick_end_ms: i64) {
        if !self.market_maker.seeded || !self.market_maker_backed_enabled() {
            if self.market_maker.seeded
                && self.market_maker.status == MarketMakerVenueStatus::Active
                && !self.market_maker_backed_enabled()
            {
                self.cancel_market_maker_quotes(tick_end_ms);
                self.market_maker.status = MarketMakerVenueStatus::Disabled;
                self.revision = self.revision.saturating_add(1);
            }
            return;
        }
        let config = self.rules.market_maker.clone();
        let tick_index = quote_tick(self, tick_end_ms);
        // Expire stale quotes past quote_ttl_ticks even before the requote
        // interval, and refresh when health circuit breakers trip.
        let changed = self.refresh_market_maker_health(tick_end_ms, false);
        if self.market_maker.status != MarketMakerVenueStatus::Active {
            let cancelled = self.cancel_market_maker_quotes(tick_end_ms);
            if changed || cancelled > 0 {
                self.revision = self.revision.saturating_add(1);
            }
            return;
        }
        let last = self.market_maker.last_requote_tick;
        let interval_due = tick_index.saturating_sub(last) >= config.requote_interval_ticks.max(1);
        let ttl_due = tick_index.saturating_sub(last) >= config.quote_ttl_ticks.max(1);
        let same_tick = tick_index == last;
        let any_expired = self.market_maker_any_quote_expired(&config, tick_end_ms);
        let active_set: BTreeSet<&str> = self
            .market_maker
            .active_skus
            .iter()
            .map(String::as_str)
            .collect();
        let quote_for_removed_sku = self.market_maker.quote_order_ids.iter().any(|id| {
            self.market.orders.get(id).is_some_and(|order| {
                order.status.is_open()
                    && order.owner_id == self.market_maker.actor_id
                    && !active_set.contains(order.sku.as_str())
            })
        });
        let tracked_ids: BTreeSet<&str> = self
            .market_maker
            .quote_order_ids
            .iter()
            .map(String::as_str)
            .collect();
        let untracked_open = self
            .market
            .book_index
            .open_ids_for_owner(&self.market_maker.actor_id)
            .any(|id| !tracked_ids.contains(id.as_str()));
        let force = self.market_maker.requote_pending
            || any_expired
            || quote_for_removed_sku
            || untracked_open;
        if same_tick && !force {
            if changed {
                self.revision = self.revision.saturating_add(1);
            }
            return;
        }
        if !force && !ttl_due && !interval_due {
            if changed {
                self.revision = self.revision.saturating_add(1);
            }
            return;
        }
        if self.requote_market_maker(tick_end_ms, true).is_err() && changed {
            self.revision = self.revision.saturating_add(1);
        }
    }

    fn market_maker_any_quote_expired(
        &self,
        config: &MarketMakerConfig,
        _tick_end_ms: i64,
    ) -> bool {
        let actor = &self.market_maker.actor_id;
        let ttl = config.quote_ttl_ticks.max(1);
        let now_tick = current_tick(self);
        self.market_maker.quote_order_ids.iter().any(|id| {
            self.market.orders.get(id).is_some_and(|order| {
                order.owner_id == *actor
                    && order.status.is_open()
                    && now_tick.saturating_sub(quote_tick(self, order.created_at_ms)) >= ttl
            })
        })
    }

    /// Cancels all open MM-owned orders (tracked quotes plus any stray MM
    /// order) quietly and clears the tracked quote list.
    fn cancel_market_maker_quotes(&mut self, now_ms: i64) -> usize {
        let actor = if self.market_maker.actor_id.is_empty() {
            MARKET_MAKER_ACTOR_ID.to_string()
        } else {
            self.market_maker.actor_id.clone()
        };
        self.market_maker.quote_order_ids.clear();
        let mut ids: Vec<String> = self
            .market
            .book_index
            .open_ids_for_owner(&actor)
            .cloned()
            .collect();
        ids.sort();
        let mut cancelled = 0usize;
        for id in ids {
            let open = self
                .market
                .orders
                .get(&id)
                .is_some_and(|order| order.owner_id == actor && order.status.is_open());
            if open
                && self
                    .cancel_order_internal(&actor, &id, now_ms, false, true)
                    .is_ok()
            {
                cancelled += 1;
            }
        }
        cancelled
    }

    /// Total owned units/records for one SKU including escrowed ask lots
    /// (stackables) or escrowed instances (uniques still in inventory).
    fn market_maker_owned_units(&self, actor: &str, sku: &str, stackable: bool) -> u64 {
        if stackable {
            let free: u64 = self
                .owned_stacks(actor)
                .into_iter()
                .filter(|stack| stack.sku == sku)
                .map(|stack| stack.qty)
                .fold(0u64, u64::saturating_add);
            let escrowed: u64 = self
                .market
                .book_index
                .open_ids_for_owner(actor)
                .filter_map(|id| self.market.orders.get(id))
                .filter(|order| {
                    order.owner_id == actor
                        && order.status.is_open()
                        && order.side == OrderSide::Sell
                        && order.sku == sku
                })
                .flat_map(|order| order.escrow.stack_lots.iter())
                .map(|lot| lot.qty)
                .fold(0u64, u64::saturating_add);
            free.saturating_add(escrowed)
        } else {
            u64::try_from(
                self.owned_instances(actor)
                    .into_iter()
                    .filter(|instance| instance.sku == sku)
                    .count(),
            )
            .unwrap_or(u64::MAX)
        }
    }

    /// Consolidates free, unlocked, non-collateral MM stacks with identical
    /// SKU/origin/promo provenance and identical lock metadata by summing
    /// quantity and cost basis. Keeps deterministic lowest id and drops
    /// duplicate stack records so repeated cancel/return cycles cannot
    /// fragment snapshot inventory without dropping lock scope/expiry.
    fn merge_market_maker_stacks(&mut self, actor: &str) -> usize {
        let now = self.world_time_ms;
        let mut groups: BTreeMap<MarketMakerStackMergeKey, Vec<String>> = BTreeMap::new();
        let stack_ids: Vec<String> = if let Some(ids) = self.indexed_owned_stack_ids(actor) {
            let mut ids: Vec<String> = ids.cloned().collect();
            ids.sort();
            ids
        } else {
            let mut ids: Vec<String> = self
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == actor)
                .map(|stack| stack.id.clone())
                .collect();
            ids.sort();
            ids
        };
        for id in stack_ids {
            let Some(stack) = self.inventory.stacks.get(&id) else {
                continue;
            };
            if stack.qty == 0
                || stack.is_collateral()
                || stack.is_locked_for(now, TradePlatform::Market)
                || stack.locker_id.is_some()
            {
                continue;
            }
            let key = (
                stack.sku.clone(),
                stack.effective_origin_source().to_string(),
                stack.promo_purchase,
                stack.unlock_at_ms,
                stack.lock_kind,
                stack.lock_scope,
            );
            groups.entry(key).or_default().push(stack.id.clone());
        }
        let mut merged = 0usize;
        for ids in groups.values_mut() {
            if ids.len() < 2 {
                continue;
            }
            ids.sort();
            let keep = ids[0].clone();
            let mut add_qty = 0u64;
            let mut add_basis = 0i64;
            let mut min_acquired = i64::MAX;
            let mut remove_ids: Vec<(String, String)> = Vec::new();
            for id in ids.iter() {
                let Some(stack) = self.inventory.stacks.get(id) else {
                    continue;
                };
                if id == &keep {
                    min_acquired = min_acquired.min(stack.acquired_at_ms);
                } else {
                    add_qty = add_qty.saturating_add(stack.qty);
                    add_basis = add_basis.saturating_add(stack.cost_basis_total_cents.max(0));
                    min_acquired = min_acquired.min(stack.acquired_at_ms);
                    remove_ids.push((id.clone(), stack.sku.clone()));
                }
            }
            if remove_ids.is_empty() {
                continue;
            }
            if let Some(stack) = self.inventory.stacks.get_mut(&keep) {
                stack.qty = stack.qty.saturating_add(add_qty);
                stack.cost_basis_total_cents =
                    stack.cost_basis_total_cents.saturating_add(add_basis);
                if min_acquired != i64::MAX {
                    stack.acquired_at_ms = min_acquired;
                }
            }
            for (id, sku) in remove_ids {
                if let Some(stack) = self.inventory.stacks.remove(&id) {
                    self.inventory
                        .on_stack_removed(&stack.id, &stack.owner_id, &sku);
                    merged = merged.saturating_add(1);
                }
            }
        }
        merged
    }

    /// Reconciles the backed venue after a promo/clearance change on `sku`:
    /// active MM buy quotes above the promo-aware cap are re-priced (or marked
    /// pending inside a tick). Unrelated or non-binding promos do not churn
    /// quotes.
    pub(crate) fn market_maker_on_promo_change(&mut self, sku: &str, _now_ms: i64) {
        if !self.market_maker.seeded
            || !self.market_maker_backed_enabled()
            || self.market_maker.status != MarketMakerVenueStatus::Active
        {
            return;
        }
        // Hydration campaign/promo generation runs with `seed_only`: never
        // mutate quotes/orders/stack records during revision-free hydration;
        // defer the re-price to the first real tick instead.
        if self.seed_only {
            self.market_maker.requote_pending = true;
            return;
        }
        let actor = self.market_maker.actor_id.clone();
        let affected = self
            .market
            .book_index
            .open_ids_for_owner(&actor)
            .filter_map(|id| self.market.orders.get(id))
            .any(|order| {
                order.owner_id == actor
                    && order.sku == sku
                    && order.side == OrderSide::Buy
                    && order.status.is_open()
                    && order
                        .price_cents
                        .is_some_and(|price| price > self.automated_max_buy_price(sku, price))
            });
        if !affected {
            return;
        }
        if self.tick_in_progress || self.market_maker_requoting {
            self.market_maker.requote_pending = true;
            return;
        }
        let _ = self.requote_market_maker(self.world_time_ms, false);
    }

    /// Recomputes equity high-water and drawdown, latching circuit breaker
    /// statuses. Returns whether published health fields changed.
    fn refresh_market_maker_health(&mut self, _now_ms: i64, _bump: bool) -> bool {
        if !self.market_maker.seeded {
            return false;
        }
        let actor = self.market_maker.actor_id.clone();
        let available = self.owner_available_cash(&actor).max(0);
        let (escrow_cash, _open) = self.market_maker_cash_and_open_orders(&actor);
        let (inventory_value, _basis, _category_max) =
            self.market_maker_inventory_valuation(&actor);
        let equity = available
            .saturating_add(escrow_cash)
            .saturating_add(inventory_value);
        let previous_status = self.market_maker.status;
        let previous_drawdown = self.market_maker.drawdown_bps;
        let previous_hw = self.market_maker.high_water_equity_cents;
        if self.market_maker.status == MarketMakerVenueStatus::Disabled
            && self.market_maker_backed_enabled()
        {
            self.market_maker.status = MarketMakerVenueStatus::Active;
            self.market_maker.requote_pending = true;
        }
        if self.market_maker.high_water_equity_cents <= 0 {
            self.market_maker.high_water_equity_cents = equity.max(0);
        } else if equity > self.market_maker.high_water_equity_cents {
            self.market_maker.high_water_equity_cents = equity;
        }
        let high_water = self.market_maker.high_water_equity_cents.max(0);
        let drawdown_bps = if high_water > 0 {
            let dd = high_water.saturating_sub(equity).max(0);
            crate::valuation::mul_div_sat(dd, 10_000, high_water).max(0)
        } else {
            0
        };
        self.market_maker.drawdown_bps = drawdown_bps;
        if self.market_maker.status == MarketMakerVenueStatus::Active {
            let config = &self.rules.market_maker;
            let max_dd = i64::try_from(config.max_drawdown_bps).unwrap_or(i64::MAX);
            if equity <= 0 {
                self.market_maker.status = MarketMakerVenueStatus::Insolvent;
            } else if available < config.min_reserve_cents {
                self.market_maker.status = MarketMakerVenueStatus::ReserveBreach;
            } else if drawdown_bps >= max_dd {
                self.market_maker.status = MarketMakerVenueStatus::HaltedDrawdown;
            }
        }
        self.market_maker.status != previous_status
            || self.market_maker.drawdown_bps != previous_drawdown
            || self.market_maker.high_water_equity_cents != previous_hw
    }

    fn market_maker_cash_and_open_orders(&self, actor: &str) -> (i64, usize) {
        let mut escrow_cash = 0i64;
        let mut open = 0usize;
        for order in self
            .market
            .book_index
            .open_ids_for_owner(actor)
            .filter_map(|id| self.market.orders.get(id))
        {
            if order.owner_id == actor && order.status.is_open() && order.remaining_qty > 0 {
                open = open.saturating_add(1);
                escrow_cash = escrow_cash.saturating_add(order.escrow.cash_cents.max(0));
            }
        }
        (escrow_cash, open)
    }

    fn market_maker_inventory_valuation(&self, actor: &str) -> (i64, i64, i64) {
        let mut value = 0i64;
        let mut basis = 0i64;
        let mut by_category: BTreeMap<String, i64> = BTreeMap::new();
        for instance in self.owned_instances(actor) {
            let item_value = crate::vault::instance_value_cents(self, instance).max(0);
            value = value.saturating_add(item_value);
            basis = basis.saturating_add(instance.cost_basis_cents.max(0));
            let category = self
                .catalog
                .sku(&instance.sku)
                .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
            let entry = by_category.entry(category).or_insert(0);
            *entry = entry.saturating_add(item_value);
        }
        for stack in self.owned_stacks(actor) {
            let unit = crate::vault::stack_unit_value_cents(self, &stack.sku).max(0);
            let qty = i64::try_from(stack.qty).unwrap_or(i64::MAX);
            let item_value = unit.saturating_mul(qty);
            value = value.saturating_add(item_value);
            basis = basis.saturating_add(stack.cost_basis_total_cents.max(0));
            let category = self
                .catalog
                .sku(&stack.sku)
                .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
            let entry = by_category.entry(category).or_insert(0);
            *entry = entry.saturating_add(item_value);
        }
        for order in self
            .market
            .book_index
            .open_ids_for_owner(actor)
            .filter_map(|id| self.market.orders.get(id))
        {
            if order.owner_id != actor || !order.status.is_open() {
                continue;
            }
            if order.side == OrderSide::Sell {
                for lot in &order.escrow.stack_lots {
                    if lot.qty == 0 {
                        continue;
                    }
                    let unit = crate::vault::stack_unit_value_cents(self, &lot.sku).max(0);
                    let qty = i64::try_from(lot.qty).unwrap_or(i64::MAX);
                    let item_value = unit.saturating_mul(qty);
                    value = value.saturating_add(item_value);
                    basis = basis.saturating_add(lot.cost_basis_cents.max(0));
                    let category = self
                        .catalog
                        .sku(&lot.sku)
                        .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
                    let entry = by_category.entry(category).or_insert(0);
                    *entry = entry.saturating_add(item_value);
                }
            } else if order.side == OrderSide::Buy {
                let category = self
                    .catalog
                    .sku(&order.sku)
                    .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
                let entry = by_category.entry(category).or_insert(0);
                *entry = entry.saturating_add(order.escrow.cash_cents.max(0));
            }
        }
        let category_max = by_category.values().copied().max().unwrap_or(0);
        (value, basis, category_max)
    }

    fn market_maker_category_inventory_values(&self, actor: &str) -> BTreeMap<String, i64> {
        let mut by_category: BTreeMap<String, i64> = BTreeMap::new();
        for instance in self.owned_instances(actor) {
            let item_value = crate::vault::instance_value_cents(self, instance).max(0);
            let category = self
                .catalog
                .sku(&instance.sku)
                .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
            let entry = by_category.entry(category).or_insert(0);
            *entry = entry.saturating_add(item_value);
        }
        for stack in self.owned_stacks(actor) {
            let unit = crate::vault::stack_unit_value_cents(self, &stack.sku).max(0);
            let qty = i64::try_from(stack.qty).unwrap_or(i64::MAX);
            let category = self
                .catalog
                .sku(&stack.sku)
                .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
            let entry = by_category.entry(category).or_insert(0);
            *entry = entry.saturating_add(unit.saturating_mul(qty));
        }
        for order in self
            .market
            .book_index
            .open_ids_for_owner(actor)
            .filter_map(|id| self.market.orders.get(id))
        {
            if order.owner_id != actor || !order.status.is_open() || order.side != OrderSide::Sell {
                continue;
            }
            for lot in &order.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let unit = crate::vault::stack_unit_value_cents(self, &lot.sku).max(0);
                let qty = i64::try_from(lot.qty).unwrap_or(i64::MAX);
                let category = self
                    .catalog
                    .sku(&lot.sku)
                    .map_or_else(|| "unknown".to_string(), |meta| meta.category.clone());
                let entry = by_category.entry(category).or_insert(0);
                *entry = entry.saturating_add(unit.saturating_mul(qty));
            }
        }
        by_category
    }

    fn external_top_of_book_for_market_maker(
        &self,
        actor: &str,
    ) -> BTreeMap<String, (Option<i64>, Option<i64>)> {
        crate::valuation::top_of_book_by_sku_excluding(&self.market, actor)
            .into_iter()
            .map(|(sku, (bid, ask))| {
                (
                    sku,
                    (bid.map(|(price, _)| price), ask.map(|(price, _)| price)),
                )
            })
            .collect()
    }

    /// Cancels existing MM quotes and posts fresh real limit orders around
    /// the current effective FVM/reference using the shared indicative
    /// spread/tier/confidence/volatility math and bounded inventory/cash caps.
    ///
    /// # Errors
    ///
    /// Returns engine errors only for unexpected state failures; individual
    /// unaffordable/unavailable levels are skipped safely.
    #[allow(clippy::too_many_lines)]
    pub fn requote_market_maker(
        &mut self,
        now_ms: i64,
        bump_revision: bool,
    ) -> Result<(), WorldError> {
        if !self.market_maker.seeded || !self.market_maker_backed_enabled() {
            return Ok(());
        }
        if self.market_maker.status != MarketMakerVenueStatus::Active {
            let cancelled = self.cancel_market_maker_quotes(now_ms);
            if bump_revision && cancelled > 0 {
                self.revision = self.revision.saturating_add(1);
            }
            return Ok(());
        }
        self.market_maker_requoting = true;
        let result = self.requote_market_maker_inner(now_ms, bump_revision);
        self.market_maker_requoting = false;
        result
    }

    #[allow(clippy::too_many_lines)]
    fn requote_market_maker_inner(
        &mut self,
        now_ms: i64,
        bump_revision: bool,
    ) -> Result<(), WorldError> {
        let config = self.rules.market_maker.clone();
        let actor = self.market_maker.actor_id.clone();
        let active = self.market_maker.active_skus.clone();
        let cancelled = self.cancel_market_maker_quotes(now_ms);
        let _ = self.merge_market_maker_stacks(&actor);
        let mut placed = 0usize;
        let external_books = self.external_top_of_book_for_market_maker(&actor);
        let available_cash = self.owner_available_cash(&actor).max(0);
        let reserve = config.min_reserve_cents.max(0);
        let mut cash_budget = available_cash.saturating_sub(reserve).max(0);
        let max_pending = self.rules.max_pending_orders.max(1);
        let mut open_orders = self.open_order_count(&actor);
        let (inventory_value, _basis, _category_max) =
            self.market_maker_inventory_valuation(&actor);
        let mut committed_total = 0i64;
        let category_inventory_values = self.market_maker_category_inventory_values(&actor);
        let mut category_committed: BTreeMap<String, i64> = BTreeMap::new();
        let weights = config.level_qty_weights_bps.clone();
        let level_count = usize::from(config.levels_per_side.clamp(1, 5));
        let step_bps = i64::try_from(config.level_step_bps)
            .unwrap_or(i64::MAX)
            .max(0);

        for sku in &active {
            if open_orders >= max_pending {
                break;
            }
            if !self.is_sku_tradable(sku) {
                continue;
            }
            let Some(meta) = self.catalog.sku(sku).cloned() else {
                continue;
            };
            let Some(anchor) = compute_quote_anchor(self, sku)? else {
                continue;
            };
            let (bid_prices, ask_prices) =
                ladder_prices(anchor.mid_cents, anchor.spread_bps, level_count, step_bps);
            let (mut bid_prices, mut ask_prices) = (bid_prices, ask_prices);
            let external = external_books.get(sku).copied().unwrap_or((None, None));
            if let Some(ext_ask) = external.1 {
                let cap = ext_ask.saturating_sub(1).max(0);
                if let Some(first) = bid_prices.first_mut() {
                    *first = (*first).min(cap);
                }
                for index in 1..bid_prices.len() {
                    let previous = bid_prices[index - 1];
                    bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1));
                }
                bid_prices.retain(|price| *price > 0);
            }
            if let Some(ext_bid) = external.0 {
                let floor = ext_bid.saturating_add(1).max(1);
                if let Some(first) = ask_prices.first_mut() {
                    *first = (*first).max(floor);
                }
                for index in 1..ask_prices.len() {
                    let previous = ask_prices[index - 1];
                    ask_prices[index] = ask_prices[index].max(previous.saturating_add(1));
                }
            }
            // Promo/clearance guard: never rest an MM bid above the shared
            // promo-aware max buy price (active promo sale floor or overhang
            // ramp), so buying a promo/clearance unit cannot yield a riskless
            // profit by selling straight into a stale MM bid.
            bid_prices = bid_prices
                .into_iter()
                .filter_map(|price| {
                    let capped = self.automated_max_buy_price(sku, price);
                    (capped > 0).then_some(price.min(capped))
                })
                .collect();
            for index in 1..bid_prices.len() {
                let previous = bid_prices[index - 1];
                bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1));
            }
            bid_prices.retain(|price| *price > 0);
            if let (Some(best_bid), Some(best_ask)) =
                (bid_prices.first().copied(), ask_prices.first().copied())
                && best_bid >= best_ask
            {
                // Keep the venue strictly non-crossing; drop bids at/above
                // the best ask (or shift below the ask when possible).
                if best_ask > 1 {
                    bid_prices[0] = best_ask - 1;
                    for index in 1..bid_prices.len() {
                        let previous = bid_prices[index - 1];
                        bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1));
                    }
                    bid_prices.retain(|price| *price > 0);
                } else {
                    bid_prices.clear();
                }
            }
            let stackable = meta.stackable;
            let category = meta.category.clone();

            // Ask side: only real owned unlocked inventory, bounded by config.
            let available_units =
                self.available_units_for(TradePlatform::Market, &actor, sku, stackable);
            let ask_cap = if stackable {
                config.stack_units.clamp(1, 1_000)
            } else {
                config.unique_units_per_side.clamp(1, 100)
            };
            let ask_total = available_units.min(ask_cap);
            let ask_quantities = allocate_level_quantities(ask_total, ask_prices.len(), &weights);

            // Bid side: bounded units, cash above reserve, inventory/category caps.
            let bid_cap = if stackable {
                config.stack_units.clamp(1, 1_000)
            } else {
                config.unique_units_per_side.clamp(1, 100)
            };
            let owned_units = self.market_maker_owned_units(&actor, sku, stackable);
            let owned_cap = max_owned_units_per_sku(&config, stackable);
            let owned_headroom = owned_cap.saturating_sub(owned_units);
            let bid_total = bid_cap.min(owned_headroom).min(max_pending);
            let bid_quantities = allocate_level_quantities(bid_total, bid_prices.len(), &weights);
            let category_inventory = category_inventory_values
                .get(&category)
                .copied()
                .unwrap_or(0);
            for (price, qty) in bid_prices.iter().copied().zip(bid_quantities) {
                if qty == 0 || open_orders >= max_pending {
                    continue;
                }
                let category_bid_committed =
                    category_committed.get(&category).copied().unwrap_or(0);
                let mut qty = qty;
                // Cash constraint above reserve.
                let cash_affordable = if price > 0 {
                    u64::try_from((cash_budget / price).max(0)).unwrap_or(0)
                } else {
                    0
                };
                qty = qty.min(cash_affordable);
                // Inventory total/category exposure headroom.
                let remaining_total = config
                    .max_inventory_value_cents
                    .saturating_sub(inventory_value)
                    .saturating_sub(committed_total)
                    .max(0);
                let remaining_category = config
                    .category_exposure_cents
                    .saturating_sub(category_inventory)
                    .saturating_sub(category_bid_committed)
                    .max(0);
                let headroom = remaining_total.min(remaining_category);
                let exposure_affordable = if price > 0 {
                    u64::try_from((headroom / price).max(0)).unwrap_or(0)
                } else {
                    0
                };
                qty = qty.min(exposure_affordable);
                if qty == 0 {
                    continue;
                }
                let qty_i64 = i64::try_from(qty).unwrap_or(i64::MAX);
                let notional = price.saturating_mul(qty_i64);
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "buy".to_string(),
                    sku: sku.clone(),
                    price_cents: Some(price),
                    qty: qty_i64,
                    ..OrderRequest::default()
                };
                if let Ok(outcome) = self.place_order_internal(
                    &actor,
                    &request,
                    &crate::market::MarketOrderSelection::default(),
                    now_ms,
                    false,
                ) && outcome.order.status.is_open()
                    && outcome.order.remaining_qty > 0
                {
                    self.market_maker
                        .quote_order_ids
                        .push(outcome.order.id.clone());
                    open_orders = open_orders.saturating_add(1);
                    placed = placed.saturating_add(1);
                    cash_budget = cash_budget.saturating_sub(notional).max(0);
                    committed_total = committed_total.saturating_add(notional);
                    let entry = category_committed.entry(category.clone()).or_insert(0);
                    *entry = entry.saturating_add(notional);
                }
            }

            for (price, qty) in ask_prices.iter().copied().zip(ask_quantities) {
                if qty == 0 || open_orders >= max_pending {
                    continue;
                }
                let qty_i64 = i64::try_from(qty).unwrap_or(i64::MAX);
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "sell".to_string(),
                    sku: sku.clone(),
                    price_cents: Some(price),
                    qty: qty_i64,
                    ..OrderRequest::default()
                };
                if let Ok(outcome) = self.place_order_internal(
                    &actor,
                    &request,
                    &crate::market::MarketOrderSelection::default(),
                    now_ms,
                    false,
                ) && outcome.order.status.is_open()
                    && outcome.order.remaining_qty > 0
                {
                    self.market_maker
                        .quote_order_ids
                        .push(outcome.order.id.clone());
                    open_orders = open_orders.saturating_add(1);
                    placed = placed.saturating_add(1);
                }
            }
        }
        // Quote lifecycle/tick bookkeeping always uses deterministic world
        // game time, never the wall-clock `now_ms` passed for ledger notes.
        let quote_now_ms = self.world_time_ms;
        let tick_index = quote_tick(self, quote_now_ms);
        let changed = cancelled > 0
            || placed > 0
            || self.market_maker.last_requote_tick != tick_index
            || self.market_maker.requote_pending;
        self.market_maker.last_requote_tick = tick_index;
        self.market_maker.quote_generation = self.market_maker.quote_generation.saturating_add(1);
        self.market_maker.last_quote_at_ms = quote_now_ms;
        self.market_maker.requote_pending = false;
        if bump_revision && changed {
            self.revision = self.revision.saturating_add(1);
        }
        Ok(())
    }

    /// Immediate requote hook after a non-tick trade touched MM cash/inventory.
    pub(crate) fn market_maker_after_trade(&mut self, now_ms: i64) {
        if !self.market_maker.seeded || !self.market_maker_backed_enabled() {
            return;
        }
        self.market_maker.requote_pending = true;
        if self.tick_in_progress || self.market_maker_requoting {
            return;
        }
        if self.market_maker.status != MarketMakerVenueStatus::Active {
            return;
        }
        // Quiet requote; the enclosing order placement bumps revision once.
        if self.requote_market_maker(now_ms, false).is_ok() {
            self.market_maker.requote_pending = false;
        }
    }

    /// Public health/summary used by API status and accounting views.
    #[must_use]
    pub fn market_maker_summary(&self) -> MarketMakerVenueSummary {
        let enabled = self.market_maker_backed_enabled();
        let seeded = self.market_maker.seeded;
        let actor = if seeded {
            Some(self.market_maker.actor_id.clone())
        } else {
            None
        };
        let status = if !enabled {
            MarketMakerVenueStatus::Disabled
        } else if !seeded {
            MarketMakerVenueStatus::Unseeded
        } else {
            self.market_maker.status
        };
        if !seeded {
            return MarketMakerVenueSummary {
                enabled,
                seeded: false,
                actor_id: None,
                status,
                active_skus: 0,
                open_orders: 0,
                cash_cents: 0,
                escrow_cash_cents: 0,
                reserve_cents: self.rules.market_maker.min_reserve_cents,
                inventory_value_cents: 0,
                inventory_basis_cents: 0,
                exposure_cents: 0,
                category_max_exposure_cents: 0,
                drawdown_bps: 0,
                high_water_equity_cents: 0,
                equity_cents: 0,
                requote_interval_ticks: self.rules.market_maker.requote_interval_ticks,
                quote_ttl_ticks: self.rules.market_maker.quote_ttl_ticks,
                last_requote_tick: 0,
                initial_capital_cents: 0,
            };
        }
        let actor_id = self.market_maker.actor_id.as_str();
        let available = self.owner_available_cash(actor_id).max(0);
        let (escrow_cash, open_orders) = self.market_maker_cash_and_open_orders(actor_id);
        let (inventory_value, inventory_basis, category_max) =
            self.market_maker_inventory_valuation(actor_id);
        let equity = available
            .saturating_add(escrow_cash)
            .saturating_add(inventory_value);
        MarketMakerVenueSummary {
            enabled,
            seeded,
            actor_id: actor,
            status,
            active_skus: self.market_maker.active_skus.len(),
            open_orders,
            cash_cents: available,
            escrow_cash_cents: escrow_cash,
            reserve_cents: self.rules.market_maker.min_reserve_cents,
            inventory_value_cents: inventory_value,
            inventory_basis_cents: inventory_basis,
            exposure_cents: inventory_value.saturating_add(escrow_cash),
            category_max_exposure_cents: category_max,
            drawdown_bps: self.market_maker.drawdown_bps,
            high_water_equity_cents: self.market_maker.high_water_equity_cents,
            equity_cents: equity,
            requote_interval_ticks: self.rules.market_maker.requote_interval_ticks,
            quote_ttl_ticks: self.rules.market_maker.quote_ttl_ticks,
            last_requote_tick: self.market_maker.last_requote_tick,
            initial_capital_cents: self.market_maker.initial_capital_cents,
        }
    }

    /// Validates internal backed MM invariants (cash/account sync, bounded
    /// active list, escrow backing for open MM orders).
    ///
    /// # Errors
    ///
    /// Returns snapshot corruption errors when backed state is inconsistent.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn validate_market_maker_invariants(&self) -> Result<(), WorldError> {
        if !self.market_maker.seeded {
            return Ok(());
        }
        let actor = self.market_maker.actor_id.as_str();
        if actor != MARKET_MAKER_ACTOR_ID {
            return Err(WorldError::Snapshot(format!(
                "backed market maker actor id `{actor}` must equal `{MARKET_MAKER_ACTOR_ID}`"
            )));
        }
        if self.market_maker.active_skus.len() > MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS {
            return Err(WorldError::Snapshot(
                "backed market maker active SKU list exceeds the hard cap".to_string(),
            ));
        }
        let mut seen = BTreeSet::new();
        for sku in &self.market_maker.active_skus {
            if !seen.insert(sku.as_str()) {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker active SKU list contains duplicate `{sku}`"
                )));
            }
            if !self.market.seeds.is_empty() && !self.market.seeds.contains_key(sku) {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker active SKU `{sku}` is unknown"
                )));
            }
        }
        let max_quote_ids = MAX_BACKED_MARKET_MAKER_ACTIVE_SKUS
            .saturating_mul(5)
            .saturating_mul(2);
        if self.market_maker.quote_order_ids.len() > max_quote_ids {
            return Err(WorldError::Snapshot(
                "backed market maker quote order list exceeds the hard bound".to_string(),
            ));
        }
        let mut seen_quotes = BTreeSet::new();
        for id in &self.market_maker.quote_order_ids {
            if !seen_quotes.insert(id.as_str()) {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker quote order list contains duplicate `{id}`"
                )));
            }
            if let Some(order) = self.market.orders.get(id)
                && order.owner_id != actor
            {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker quote order `{id}` is owned by another actor"
                )));
            }
        }
        let status_active = self.market_maker.status == MarketMakerVenueStatus::Active;
        if !status_active
            && self
                .market
                .orders
                .values()
                .any(|order| order.owner_id == actor && order.status.is_open())
        {
            return Err(WorldError::Snapshot(
                "backed market maker has open orders while inactive".to_string(),
            ));
        }
        for order in self.market.orders.values() {
            if order.owner_id == actor && order.status.is_open() {
                if !status_active {
                    return Err(WorldError::Snapshot(
                        "backed market maker has open orders while inactive".to_string(),
                    ));
                }
                if !seen_quotes.contains(order.id.as_str()) {
                    return Err(WorldError::Snapshot(format!(
                        "backed market maker open order `{}` is not tracked in quote_order_ids",
                        order.id
                    )));
                }
            }
        }
        // Per-SKU owned quantity/record caps (when catalog metadata is
        // available; snapshots decode before catalog hydration).
        for sku in &self.market_maker.active_skus {
            let Some(meta) = self.catalog.sku(sku) else {
                continue;
            };
            let cap = max_owned_units_per_sku(&self.rules.market_maker, meta.stackable);
            let owned = self.market_maker_owned_units(actor, sku, meta.stackable);
            if owned > cap {
                return Err(WorldError::Snapshot(format!(
                    "backed market maker owns {owned} units of `{sku}` above cap {cap}"
                )));
            }
        }
        let account = self.venue_accounts.accounts.get(actor).ok_or_else(|| {
            WorldError::Snapshot(
                "backed market maker actor is missing its venue account".to_string(),
            )
        })?;
        if account.market_cents < 0 {
            return Err(WorldError::Snapshot(
                "backed market maker Market balance is negative".to_string(),
            ));
        }
        if account.vault_cents < 0 {
            return Err(WorldError::Snapshot(
                "backed market maker Vault balance is negative".to_string(),
            ));
        }
        let mirror = self.market.actor_cash.get(actor).copied().unwrap_or(0);
        if mirror != account.market_cents {
            return Err(WorldError::Snapshot(
                "backed market maker actor cash mirror is not synchronized".to_string(),
            ));
        }
        for order in self.market.orders.values() {
            if order.owner_id != actor || !order.status.is_open() || order.remaining_qty == 0 {
                continue;
            }
            let remaining = i64::try_from(order.remaining_qty).unwrap_or(i64::MAX);
            match order.side {
                OrderSide::Buy => {
                    let price = order.price_cents.unwrap_or(0);
                    let expected = price.saturating_mul(remaining);
                    if order.escrow.cash_cents != expected {
                        return Err(WorldError::Snapshot(format!(
                            "backed market maker buy order `{}` cash escrow is not fully backed",
                            order.id
                        )));
                    }
                }
                OrderSide::Sell => {
                    if order.escrow.units() != order.remaining_qty {
                        return Err(WorldError::Snapshot(format!(
                            "backed market maker sell order `{}` item escrow is not fully backed",
                            order.id
                        )));
                    }
                    for id in &order.escrow.instance_ids {
                        let Some(instance) = self.inventory.instances.get(id) else {
                            return Err(WorldError::Snapshot(format!(
                                "backed market maker sell order `{}` escrows a missing instance",
                                order.id
                            )));
                        };
                        if instance.owner_id != actor
                            || instance.escrow_order_id.as_deref() != Some(order.id.as_str())
                        {
                            return Err(WorldError::Snapshot(format!(
                                "backed market maker sell order `{}` escrows an unowned/unmarked instance",
                                order.id
                            )));
                        }
                    }
                    for lot in &order.escrow.stack_lots {
                        if lot.qty == 0 {
                            return Err(WorldError::Snapshot(format!(
                                "backed market maker sell order `{}` has an empty stack escrow lot",
                                order.id
                            )));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
