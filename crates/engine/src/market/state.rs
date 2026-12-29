//! Serializable market state: catalog-derived seeds (rebuilt on hydration,
//! not persisted), per-SKU valuation/candle state, orders, ladders, iceberg
//! groups and actor cash placeholders.

use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use domain::catalog::Catalog;

use crate::error::WorldError;
use crate::market::book_index::{MarketBookIndex, OrderSource};
use crate::vault::supply::SupplyTier;

pub use crate::market::order_state::*;

/// 5-minute tick OHLCV candle (also used for aggregated daily candles).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candle {
    /// Tick index (5-minute tick for intraday; day index for daily candles).
    pub tick: u64,
    /// Start game-time timestamp in milliseconds.
    pub start_ms: i64,
    /// Open price in cents.
    pub open_cents: i64,
    /// High price in cents.
    pub high_cents: i64,
    /// Low price in cents.
    pub low_cents: i64,
    /// Close price in cents.
    pub close_cents: i64,
    /// Volume in units.
    pub volume_qty: u64,
    /// Gross volume in cents.
    pub volume_gross_cents: i64,
    /// Number of trade prints in the bucket.
    pub trades: u32,
}

/// Compact recent trade record kept per SKU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentTrade {
    /// Internal trade id.
    pub trade_id: u64,
    /// Tape entry id.
    pub tape_id: u64,
    /// Game-time timestamp.
    pub world_time_ms: i64,
    /// Unit price in cents.
    pub unit_price_cents: i64,
    /// Units traded.
    pub qty: u64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Buyer actor/profile id.
    pub buyer_id: String,
    /// Seller actor/profile id.
    pub seller_id: String,
    /// Aggressor side.
    pub side: OrderSide,
    /// Taker order id.
    #[serde(default)]
    pub order_id: Option<String>,
    /// Maker order id.
    #[serde(default)]
    pub maker_order_id: Option<String>,
}

/// Per-SKU dynamic market and valuation state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkuMarketState {
    /// Catalog seed price in cents.
    pub seed_price_cents: i64,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Long-run anchor the reference reverts to.
    pub reference_anchor_cents: i64,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Optional Vault quote hook (Task 6); absent by default.
    #[serde(default)]
    pub vault_quote_cents: Option<i64>,
    /// Optional attribute premium hook in bps (Task 6 provenance).
    #[serde(default)]
    pub attribute_premium_bps: i64,
    /// Last trade price in cents.
    #[serde(default)]
    pub last_price_cents: Option<i64>,
    /// Last trade game-time timestamp.
    #[serde(default)]
    pub last_trade_time_ms: Option<i64>,
    /// Cumulative volume in units.
    #[serde(default)]
    pub volume_qty: u64,
    /// Cumulative gross volume in cents.
    #[serde(default)]
    pub volume_gross_cents: i64,
    /// Bounded 5-minute candles (oldest first).
    #[serde(default)]
    pub candles: Vec<Candle>,
    /// Bounded daily candles (oldest first).
    #[serde(default)]
    pub daily_candles: Vec<Candle>,
    /// Bounded recent trades (oldest first).
    #[serde(default)]
    pub recent_trades: Vec<RecentTrade>,
    /// Last game day on which the daily reference repricing ran.
    #[serde(default)]
    pub last_reference_day: u64,
    /// Tick index of the last FVM update.
    #[serde(default)]
    pub fvm_update_tick: u64,
    /// FVM at the start of `fvm_update_tick` (bounds tick movement).
    #[serde(default)]
    pub fvm_tick_start_cents: i64,
    /// Last market dynamics tick that updated this touched SKU state.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub last_dynamics_tick: u64,
}

impl SkuMarketState {
    /// Creates initial state seeded from a catalog price.
    #[must_use]
    pub fn seeded(seed_price_cents: i64) -> Self {
        Self {
            seed_price_cents,
            reference_price_cents: seed_price_cents,
            reference_anchor_cents: seed_price_cents,
            fvm_cents: seed_price_cents,
            vault_quote_cents: None,
            attribute_premium_bps: 0,
            last_price_cents: None,
            last_trade_time_ms: None,
            volume_qty: 0,
            volume_gross_cents: 0,
            candles: Vec::new(),
            daily_candles: Vec::new(),
            recent_trades: Vec::new(),
            last_reference_day: 0,
            fvm_update_tick: 0,
            fvm_tick_start_cents: seed_price_cents,
            last_dynamics_tick: 0,
        }
    }
}

/// Static per-SKU metadata copied from the catalog at world initialization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedInfo {
    /// Catalog heuristic seed price in cents.
    pub seed_price_cents: i64,
    /// Liquidity tier (`high`, `medium`, `low`).
    pub liquidity_tier: String,
    /// Whether the SKU is stackable (quantity-based).
    #[serde(default)]
    pub stackable: bool,
    /// Provenance eligibility flag copied from the catalog.
    #[serde(default)]
    pub provenance_eligible: bool,
}

/// Copy-on-write catalog seed metadata map.
///
/// The seed map contains every catalog SKU (~38k rows in production) and is
/// immutable during normal simulation. Wrapping it in a cheaply cloneable
/// shared map means transaction trial-world clones and partition COW copies
/// no longer deep-copy tens of thousands of seed rows; mutations (init and
/// tests) transparently copy on write.
static NEXT_DERIVED_MAP_EPOCH: AtomicU64 = AtomicU64::new(1);

fn next_derived_map_epoch() -> u64 {
    NEXT_DERIVED_MAP_EPOCH.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub struct SeedMap {
    map: Arc<BTreeMap<String, SeedInfo>>,
    fast: Arc<OnceLock<HashMap<String, SeedInfo>>>,
    epoch: Arc<AtomicU64>,
}

impl SeedMap {
    /// Builds a shared seed map from an owned map.
    #[must_use]
    pub fn new(map: BTreeMap<String, SeedInfo>) -> Self {
        Self {
            map: Arc::new(map),
            fast: Arc::new(OnceLock::new()),
            epoch: Arc::new(AtomicU64::new(next_derived_map_epoch())),
        }
    }

    /// Monotonic content epoch shared across clones; bumps on mutable access.
    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }

    fn fast_map(&self) -> &HashMap<String, SeedInfo> {
        self.fast.get_or_init(|| {
            self.map
                .iter()
                .map(|(key, seed)| (key.clone(), seed.clone()))
                .collect()
        })
    }

    /// O(1) seed metadata lookup by SKU id.
    #[must_use]
    pub fn get(&self, sku: &str) -> Option<&SeedInfo> {
        self.fast_map().get(sku)
    }

    /// Whether the seed map contains `sku`.
    #[must_use]
    pub fn contains_key(&self, sku: &str) -> bool {
        self.fast_map().contains_key(sku)
    }
}

impl Default for SeedMap {
    fn default() -> Self {
        Self::new(BTreeMap::new())
    }
}

impl From<BTreeMap<String, SeedInfo>> for SeedMap {
    fn from(map: BTreeMap<String, SeedInfo>) -> Self {
        Self::new(map)
    }
}

impl Deref for SeedMap {
    type Target = BTreeMap<String, SeedInfo>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl DerefMut for SeedMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.epoch.fetch_add(1, Ordering::Relaxed);
        self.fast = Arc::new(OnceLock::new());
        Arc::make_mut(&mut self.map)
    }
}

impl PartialEq for SeedMap {
    fn eq(&self, other: &Self) -> bool {
        self.map == other.map
    }
}

impl Eq for SeedMap {}

impl std::fmt::Debug for SeedMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl std::ops::Index<&str> for SeedMap {
    type Output = SeedInfo;

    fn index(&self, key: &str) -> &Self::Output {
        &self.map[key]
    }
}

impl<'a> IntoIterator for &'a SeedMap {
    type Item = (&'a String, &'a SeedInfo);
    type IntoIter = std::collections::btree_map::Iter<'a, String, SeedInfo>;

    fn into_iter(self) -> Self::IntoIter {
        self.map.iter()
    }
}

impl Serialize for SeedMap {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.map.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SeedMap {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        BTreeMap::deserialize(deserializer).map(Self::new)
    }
}

/// Copy-on-write supply-tier map with a content epoch shared across clones.
///
/// Any mutable access bumps the shared epoch so derived caches keyed on the
/// virtual-stock baseline are invalidated for direct test/helper mutations too.
#[derive(Clone)]
pub struct SupplyTierMap {
    map: Arc<BTreeMap<String, SupplyTier>>,
    fast: Arc<OnceLock<HashMap<String, SupplyTier>>>,
    epoch: Arc<AtomicU64>,
}

impl SupplyTierMap {
    /// Builds a shared supply-tier map from an owned map.
    #[must_use]
    pub fn new(map: BTreeMap<String, SupplyTier>) -> Self {
        Self {
            map: Arc::new(map),
            fast: Arc::new(OnceLock::new()),
            epoch: Arc::new(AtomicU64::new(next_derived_map_epoch())),
        }
    }

    /// Monotonic content epoch shared across clones; bumps on mutable access.
    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }

    /// Whether no supply tiers are mapped.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    fn fast_map(&self) -> &HashMap<String, SupplyTier> {
        self.fast.get_or_init(|| {
            self.map
                .iter()
                .map(|(key, tier)| (key.clone(), *tier))
                .collect()
        })
    }

    /// O(1) supply-tier lookup by SKU id.
    #[must_use]
    pub fn get(&self, sku: &str) -> Option<&SupplyTier> {
        self.fast_map().get(sku)
    }

    /// Whether the supply-tier map contains `sku`.
    #[must_use]
    pub fn contains_key(&self, sku: &str) -> bool {
        self.fast_map().contains_key(sku)
    }
}

impl Default for SupplyTierMap {
    fn default() -> Self {
        Self::new(BTreeMap::new())
    }
}

impl From<BTreeMap<String, SupplyTier>> for SupplyTierMap {
    fn from(map: BTreeMap<String, SupplyTier>) -> Self {
        Self::new(map)
    }
}

impl Deref for SupplyTierMap {
    type Target = BTreeMap<String, SupplyTier>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl DerefMut for SupplyTierMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.epoch.fetch_add(1, Ordering::Relaxed);
        self.fast = Arc::new(OnceLock::new());
        Arc::make_mut(&mut self.map)
    }
}

impl PartialEq for SupplyTierMap {
    fn eq(&self, other: &Self) -> bool {
        self.map == other.map
    }
}

impl Eq for SupplyTierMap {}

impl std::fmt::Debug for SupplyTierMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl std::ops::Index<&str> for SupplyTierMap {
    type Output = SupplyTier;

    fn index(&self, key: &str) -> &Self::Output {
        &self.map[key]
    }
}

impl<'a> IntoIterator for &'a SupplyTierMap {
    type Item = (&'a String, &'a SupplyTier);
    type IntoIter = std::collections::btree_map::Iter<'a, String, SupplyTier>;

    fn into_iter(self) -> Self::IntoIter {
        self.map.iter()
    }
}

impl Serialize for SupplyTierMap {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.map.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SupplyTierMap {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        BTreeMap::deserialize(deserializer).map(Self::new)
    }
}

/// Hard cap on persisted sparse touched per-SKU market states. Trading or
/// explicit events touch at most this many SKUs; all other catalog SKUs derive
/// state purely in O(1) without materializing entries.
pub const MAX_TOUCHED_SKU_STATES: usize = 256;

/// Maximum deterministic all-SKU index universe sample size (bounded O(1)).
pub const MAX_INDEX_UNIVERSE: usize = 256;

/// Capacities for the built-in deterministic all-SKU index sample.
const INDEX_TIER_TOTAL: usize = 3;

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_i64(value: &i64) -> bool {
    *value == 0
}

/// Complete market subsystem state stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketState {
    /// Catalog seed metadata per SKU (derived from the loaded catalog and
    /// not persisted; hydration always rebuilds it).
    #[serde(skip, default)]
    pub seeds: SeedMap,
    /// Active per-SKU market state (created lazily on first touch).
    #[serde(default)]
    pub skus: BTreeMap<String, SkuMarketState>,
    /// Effective reference prices applied from a validated offline `PriceBook`
    /// keyed by SKU id (live listing medians only). Empty when no pricebook
    /// was applied; hydrated seeds overlay these values.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pricebook_references: BTreeMap<String, i64>,
    /// Compact supply tiers derived from the last applied offline `PriceBook`
    /// listing quantities (`0..=5`, akin to `pricebook_references`). Empty when
    /// no pricebook was applied or no catalog SKU resolved; only used by
    /// virtual/large-catalog stock (curated stock is unchanged).
    #[serde(default, skip_serializing_if = "SupplyTierMap::is_empty")]
    pub supply_tiers: SupplyTierMap,
    /// All orders (open plus bounded terminal history).
    #[serde(default)]
    pub orders: BTreeMap<String, Order>,
    /// Transient derived per-SKU order-book index (never serialized; rebuilt
    /// on hydration/deserialization and maintained by mutation hooks).
    #[serde(skip, default)]
    pub book_index: MarketBookIndex,
    /// Ladders keyed by id.
    #[serde(default)]
    pub ladders: BTreeMap<String, Ladder>,
    /// Iceberg groups keyed by id.
    #[serde(default)]
    pub icebergs: BTreeMap<String, Iceberg>,
    /// Persisted stop/trailing trigger metadata keyed by order id (T38;
    /// omitted from snapshots while no advanced orders have been placed).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stop_orders: BTreeMap<String, StopTriggerMeta>,
    /// Persisted pegged/relative quote metadata keyed by order id (T38).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub peg_orders: BTreeMap<String, PegMeta>,
    /// Persisted latency-queue metadata keyed by order id (T38).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pending_orders: BTreeMap<String, PendingOrderMeta>,
    /// Placeholder cash accounts for non-profile bot actors (Task 11 replaces).
    #[serde(default)]
    pub actor_cash: BTreeMap<String, i64>,
    /// Next order serial.
    #[serde(default = "one")]
    pub next_order_serial: u64,
    /// Next internal trade serial.
    #[serde(default = "one")]
    pub next_trade_serial: u64,
    /// Next ladder serial.
    #[serde(default = "one")]
    pub next_ladder_serial: u64,
    /// Next iceberg serial.
    #[serde(default = "one")]
    pub next_iceberg_serial: u64,
    /// Next priority sequence.
    #[serde(default = "one")]
    pub next_seq: u64,
    /// Persisted integrated speed-time in game milliseconds (T40); advances
    /// each crossed tick by `tick_ms × speed_multiplier_bps / 10 000`, so
    /// speed changes are continuous and catch-up chunk invariant.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub dynamics_speed_time_ms: i64,
    /// Last tick boundary integrated into `dynamics_speed_time_ms`.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub dynamics_last_tick: u64,
    /// Deterministic bounded all-SKU index sample (~256 evenly sampled SKUs
    /// across liquidity tiers). Derived from the catalog, never persisted.
    #[serde(skip, default)]
    pub index_universe: Vec<String>,
}

const fn one() -> u64 {
    1
}

impl Default for MarketState {
    fn default() -> Self {
        Self {
            seeds: SeedMap::default(),
            skus: BTreeMap::new(),
            pricebook_references: BTreeMap::new(),
            supply_tiers: SupplyTierMap::default(),
            orders: BTreeMap::new(),
            book_index: MarketBookIndex::default(),
            ladders: BTreeMap::new(),
            icebergs: BTreeMap::new(),
            stop_orders: BTreeMap::new(),
            peg_orders: BTreeMap::new(),
            pending_orders: BTreeMap::new(),
            actor_cash: BTreeMap::new(),
            next_order_serial: 1,
            next_trade_serial: 1,
            next_ladder_serial: 1,
            next_iceberg_serial: 1,
            next_seq: 1,
            dynamics_speed_time_ms: 0,
            dynamics_last_tick: 0,
            index_universe: Vec::new(),
        }
    }
}

impl MarketState {
    /// Builds empty market state seeded with every catalog SKU seed price.
    #[must_use]
    pub fn from_catalog(catalog: &Catalog) -> Self {
        let mut state = Self::default();
        let mut seeds = BTreeMap::new();
        for sku in &catalog.skus {
            seeds.insert(
                sku.id.clone(),
                SeedInfo {
                    seed_price_cents: sku.seed_price_cents,
                    liquidity_tier: sku.liquidity_tier.clone(),
                    stackable: sku.stackable,
                    provenance_eligible: sku.provenance_eligible,
                },
            );
        }
        state.seeds = SeedMap::new(seeds);
        state.index_universe = build_index_universe(catalog);
        state
    }

    /// Looks up static seed metadata for `sku`.
    #[must_use]
    pub fn seed(&self, sku: &str) -> Option<&SeedInfo> {
        self.seeds.get(sku)
    }

    /// Requires a known SKU and returns its seed metadata.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] when unknown.
    pub fn require_seed(&self, sku: &str) -> Result<&SeedInfo, WorldError> {
        self.seeds
            .get(sku)
            .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))
    }

    /// Returns the active SKU state or constructs its lazy default from seed.
    #[must_use]
    pub fn state_or_seed(&self, sku: &str) -> Option<SkuMarketState> {
        if let Some(state) = self.skus.get(sku) {
            return Some(state.clone());
        }
        self.seeds
            .get(sku)
            .map(|seed| SkuMarketState::seeded(seed.seed_price_cents))
    }

    /// Ensures the active SKU state exists (created lazily from the seed).
    ///
    /// Keeps the sparse touched map bounded at [`MAX_TOUCHED_SKU_STATES`] by
    /// pruning the oldest non-quoted entries before inserting a new one.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] when unknown.
    pub fn ensure_state(&mut self, sku: &str) -> Result<&mut SkuMarketState, WorldError> {
        self.ensure_state_inner(sku, None)
    }

    /// Same as [`Self::ensure_state`] while preserving active boom target
    /// SKUs above ordinary book-indexed entries during eviction.
    pub(crate) fn ensure_state_with_boom_protection(
        &mut self,
        sku: &str,
        active_booms: &[crate::world_events::BoomRuntime],
    ) -> Result<&mut SkuMarketState, WorldError> {
        if self.skus.contains_key(sku) || self.skus.len() < MAX_TOUCHED_SKU_STATES {
            return self.ensure_state_inner(sku, None);
        }
        let protected: std::collections::BTreeSet<&str> = active_booms
            .iter()
            .flat_map(|boom| boom.targets.iter().map(String::as_str))
            .collect();
        self.ensure_state_inner(sku, Some(&protected))
    }

    fn ensure_state_inner(
        &mut self,
        sku: &str,
        protected: Option<&std::collections::BTreeSet<&str>>,
    ) -> Result<&mut SkuMarketState, WorldError> {
        let seed_price = self.require_seed(sku)?.seed_price_cents;
        if !self.skus.contains_key(sku) && self.skus.len() >= MAX_TOUCHED_SKU_STATES {
            let keep: std::collections::BTreeSet<String> =
                self.book_index.indexed_skus().cloned().collect();
            let mut entries: Vec<(u8, u64, String)> = self
                .skus
                .iter()
                .map(|(entry_sku, state)| {
                    let boom_target =
                        protected.is_some_and(|skus| skus.contains(entry_sku.as_str()));
                    let book = keep.contains(entry_sku);
                    let preferred = if boom_target { 2 } else { u8::from(book) };
                    (preferred, state.last_dynamics_tick, entry_sku.clone())
                })
                .collect();
            entries.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });
            let remove_count = self
                .skus
                .len()
                .saturating_sub(MAX_TOUCHED_SKU_STATES)
                .saturating_add(1);
            for (_, _, victim) in entries.into_iter().take(remove_count) {
                self.skus.remove(&victim);
            }
        }
        Ok(self
            .skus
            .entry(sku.to_string())
            .or_insert_with(|| SkuMarketState::seeded(seed_price)))
    }

    /// Allocates a new monotonic priority sequence.
    pub fn allocate_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        seq
    }

    /// Rebuilds the transient order-book index from raw `orders`, preserving
    /// known owner source classifications.
    pub fn rebuild_book_index(&mut self) {
        self.book_index.rebuild_from_orders(&self.orders);
    }

    /// Rebuilds the transient order-book index with explicit owner source
    /// classifications (used by world hydration/classification).
    pub fn rebuild_book_index_with_sources(
        &mut self,
        owner_sources: BTreeMap<String, OrderSource>,
    ) {
        self.book_index
            .rebuild_from_orders_with_sources(&self.orders, owner_sources);
    }

    /// Whether the transient book index exactly matches the raw order map.
    #[must_use]
    pub fn book_index_consistent(&self) -> bool {
        self.book_index.is_consistent_with_orders(&self.orders)
    }

    /// Registers/reclassifies an owner's book source. Rebuilds price levels
    /// when the owner already has indexed resting orders.
    pub fn set_book_owner_source(&mut self, owner_id: &str, source: OrderSource) {
        self.book_index
            .set_owner_source(&self.orders, owner_id, source);
    }

    /// Inserts an order into `orders` and increments the transient book index.
    pub fn insert_stored_order(&mut self, order: Order) {
        self.book_index.on_insert(&order);
        self.orders.insert(order.id.clone(), order);
    }

    /// Removes an order from `orders`, its advanced-order metadata maps and the
    /// transient book index.
    pub fn remove_stored_order(&mut self, order_id: &str) -> Option<Order> {
        self.stop_orders.remove(order_id);
        self.peg_orders.remove(order_id);
        self.pending_orders.remove(order_id);
        let order = self.orders.remove(order_id)?;
        self.book_index.on_remove(&order);
        Some(order)
    }

    /// Registers a persisted stop/trailing trigger metadata entry for an order.
    pub fn set_stop_meta(&mut self, order_id: &str, meta: StopTriggerMeta) {
        self.stop_orders.insert(order_id.to_string(), meta);
    }

    /// Registers persisted pegged-order metadata.
    pub fn set_peg_meta(&mut self, order_id: &str, meta: PegMeta) {
        self.peg_orders.insert(order_id.to_string(), meta);
    }

    /// Registers persisted latency-queue metadata.
    pub fn set_pending_meta(&mut self, order_id: &str, meta: PendingOrderMeta) {
        self.pending_orders.insert(order_id.to_string(), meta);
    }

    /// Clears all advanced-order metadata for a terminal/pruned order id.
    pub fn clear_advanced_meta(&mut self, order_id: &str) {
        self.stop_orders.remove(order_id);
        self.peg_orders.remove(order_id);
        self.pending_orders.remove(order_id);
    }

    /// Synchronizes the index after an in-place mutation of the stored order
    /// identified by `before.id`, given its state before the mutation.
    pub(crate) fn sync_order_index(&mut self, before: &Order) {
        if let Some(after) = self.orders.get(&before.id) {
            self.book_index.on_update(before, after);
        } else {
            self.book_index.on_remove(before);
        }
    }
}

fn take_evenly(ids: &[String], take: usize) -> Vec<String> {
    if take >= ids.len() {
        return ids.to_vec();
    }
    if take == 0 {
        return Vec::new();
    }
    (0..take)
        .map(|index| ids[index.saturating_mul(ids.len()) / take].clone())
        .collect()
}

/// Builds the bounded deterministic all-SKU index universe: evenly sampled
/// SKUs across liquidity tiers, ordered high → medium → low then SKU id.
fn build_index_universe(catalog: &Catalog) -> Vec<String> {
    let mut tiers: [Vec<String>; INDEX_TIER_TOTAL] = [Vec::new(), Vec::new(), Vec::new()];
    for sku in &catalog.skus {
        let tier = match sku.liquidity_tier.as_str() {
            "high" => 0,
            "medium" => 1,
            _ => 2,
        };
        tiers[tier].push(sku.id.clone());
    }
    for tier in &mut tiers {
        tier.sort();
    }
    let counts = [tiers[0].len(), tiers[1].len(), tiers[2].len()];
    let total = counts.iter().sum::<usize>();
    if total <= MAX_INDEX_UNIVERSE {
        let mut out = Vec::with_capacity(total);
        for tier in &tiers {
            out.extend(tier.iter().cloned());
        }
        return out;
    }
    let mut quotas = [0usize; INDEX_TIER_TOTAL];
    for (index, count) in counts.iter().copied().enumerate() {
        if count > 0 {
            quotas[index] = (MAX_INDEX_UNIVERSE.saturating_mul(count) / total)
                .max(1)
                .min(count);
        }
    }
    let mut assigned = quotas.iter().sum::<usize>();
    while assigned > MAX_INDEX_UNIVERSE {
        let mut best = 0usize;
        for index in 1..INDEX_TIER_TOTAL {
            if quotas[index] > quotas[best] {
                best = index;
            }
        }
        if quotas[best] <= 1 {
            break;
        }
        quotas[best] -= 1;
        assigned -= 1;
    }
    while assigned < MAX_INDEX_UNIVERSE {
        let mut added = false;
        for index in 0..INDEX_TIER_TOTAL {
            if quotas[index] < counts[index] {
                quotas[index] += 1;
                assigned += 1;
                added = true;
                if assigned == MAX_INDEX_UNIVERSE {
                    break;
                }
            }
        }
        if !added {
            break;
        }
    }
    let mut out = Vec::with_capacity(assigned);
    for (index, tier) in tiers.iter().enumerate() {
        out.extend(take_evenly(tier, quotas[index]));
    }
    out
}
