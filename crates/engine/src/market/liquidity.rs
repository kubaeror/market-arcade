//! Account-backed standing liquidity desks (Task T35).
//!
//! Every tradable Market SKU is covered by a deterministic shard of existing
//! T28 `market_maker` firm accounts. Quotes are derived lazily on demand from
//! a per-desk/SKU [`QuoteMandate`] and never materialize resting [`crate::market::Order`]
//! objects for the whole catalog: `market.orders` therefore does not scale
//! with catalog size. Capacity is finite and backed by real desk wallet cash
//! and T41 lazy issuance capacity; fills materialize concrete units and settle
//! atomically through the standard Market settlement pipeline.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{LockScope, TradePlatform};
use domain::rng::StreamRng;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::inventory::StackMintSpec;
use crate::market::indicative::{QuoteAnchor, compute_quote_anchor, ladder_prices};
use crate::market::state::OrderSide;
use crate::valuation::{mul_div_sat, scale_bps};
use crate::vault::floats::draw_unique_float_attributes;
use crate::world::World;

/// Stable source tag for executable account-backed liquidity desk quotes.
pub const LIQUIDITY_DESK_SOURCE: &str = "liquidity_desk";
/// First tick/quote revision generation.
const QUOTE_ID_PREFIX: &str = "dq_";

/// Optional precomputed effective Vault retail ask cap for desk pricing.
#[derive(Clone, Copy)]
enum RetailAskOverride {
    Auto,
    Precomputed(Option<i64>),
}

#[derive(Clone, Copy)]
struct DeskQuoteLevelPlan {
    level: u8,
    price_cents: i64,
    qty: u64,
}

struct DeskQuotePlan {
    mid_cents: i64,
    spread_bps: i64,
    generation: u64,
    revision: u64,
    issued_tick: u64,
    expires_tick: u64,
    ttl_ticks: u64,
    bids: Vec<DeskQuoteLevelPlan>,
    asks: Vec<DeskQuoteLevelPlan>,
}

/// Copyable snapshot of the persisted mandate fields consumed by quote
/// planning, letting callers avoid repeated `mandate_key` allocations and
/// `mandates` map lookups per desk/SKU.
#[derive(Clone, Copy)]
struct MandateQuoteState {
    generation: u64,
    revision: u64,
    issued_tick: u64,
    expires_tick: u64,
    inventory_delta_units: i64,
    lazy_baseline_units: u64,
    lazy_issued_units: u64,
}

impl MandateQuoteState {
    fn capture(mandate: &QuoteMandate, lazy_issued_units: u64) -> Self {
        Self {
            generation: mandate.generation,
            revision: mandate.revision,
            issued_tick: mandate.issued_tick,
            expires_tick: mandate.expires_tick,
            inventory_delta_units: mandate.inventory_delta_units,
            lazy_baseline_units: mandate.lazy_baseline_units,
            lazy_issued_units,
        }
    }
}

/// Fully resolved per-desk/SKU inputs for one quote-plan calculation.
#[derive(Clone, Copy)]
struct DeskPlanInputs<'a> {
    desk: &'a LiquidityDesk,
    sku: &'a str,
    rank: usize,
    anchor_mid_cents: i64,
    anchor_spread_bps: i64,
    retail_ask: Option<i64>,
    promo_cap: crate::vault::promos::PromoBuyCap,
    current_tick: u64,
    ttl_ticks: u64,
    stackable: bool,
    base_units: u64,
    fundamental_pressure: i64,
    rivalry_tightening: i64,
    available_cash: i64,
    mandate: Option<MandateQuoteState>,
}

/// Precomputed per-SKU requote context reused across the mandates that share
/// one SKU.
struct RequoteSkuPlan {
    desks: Vec<usize>,
    anchor: Option<(i64, i64)>,
    retail_ask: Option<i64>,
    promo_cap: crate::vault::promos::PromoBuyCap,
    tradable: bool,
    stackable: Option<bool>,
    base_units: u64,
    fundamental_pressure: i64,
}

/// One deterministic liquidity desk bound to a real T28 `market_maker`
/// firm account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiquidityDesk {
    /// Canonical bot actor id owning this desk's wallet/inventory.
    pub actor_id: String,
    /// Public display label (never a raw internal id).
    pub public_label: String,
    /// Deterministic ordinal in the sorted active market-maker roster.
    pub desk_index: u32,
    /// Desk capital tier snapshotted for capacity bounds.
    pub capital_tier: u8,
    /// Number of tradable SKUs assigned to this desk (for finite cash
    /// partitioning; rebuilt deterministically on init/hydration).
    #[serde(default)]
    pub assigned_sku_count: u64,
}

/// Sparse persisted standing quote mandate for one desk/SKU pair.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuoteMandate {
    /// Desk actor id.
    pub desk_actor: String,
    /// SKU id.
    pub sku: String,
    /// Monotonic quote generation for this mandate (invalidates old quote ids).
    #[serde(default)]
    pub generation: u64,
    /// Monotonic revision changed on fills/risky requotes.
    #[serde(default)]
    pub revision: u64,
    /// Tick when the current quote generation was issued.
    #[serde(default)]
    pub issued_tick: u64,
    /// Tick when the current quote generation expires.
    #[serde(default)]
    pub expires_tick: u64,
    /// Signed net filled inventory delta (positive = desk bought units).
    #[serde(default)]
    pub inventory_delta_units: i64,
    /// Recorded finite lazy ask baseline capacity for this desk/SKU.
    #[serde(default)]
    pub lazy_baseline_units: u64,
    /// Units already materialized/issued from the lazy ask baseline.
    #[serde(default)]
    pub lazy_issued_units: u64,
    /// Current bid cash reservation across derived levels (cents).
    #[serde(default)]
    pub bid_reserved_cash_cents: i64,
    /// Current ask unit reservation across derived levels.
    #[serde(default)]
    pub ask_reserved_units: u64,
    /// Deterministic signature of the current price/qty ladder.
    #[serde(default)]
    pub quote_signature: u64,
    /// Last tick this mandate was reconciled by requote.
    #[serde(default)]
    pub last_requote_tick: u64,
    /// Number of executed fills against this mandate.
    #[serde(default)]
    pub fill_count: u64,
}

impl QuoteMandate {
    /// Whether the mandate holds any non-default state worth persisting.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.desk_actor.is_empty()
            && self.sku.is_empty()
            && self.generation == 0
            && self.revision == 0
            && self.issued_tick == 0
            && self.expires_tick == 0
            && self.inventory_delta_units == 0
            && self.lazy_baseline_units == 0
            && self.lazy_issued_units == 0
            && self.bid_reserved_cash_cents == 0
            && self.ask_reserved_units == 0
            && self.quote_signature == 0
            && self.last_requote_tick == 0
            && self.fill_count == 0
    }
}

/// Persisted sparse account-backed liquidity state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LiquidityState {
    /// Whether executable account-backed desk liquidity is enabled in this world.
    #[serde(default)]
    pub enabled: bool,
    /// Deterministic active desk roster derived from T28 `market_maker` accounts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub desks: Vec<LiquidityDesk>,
    /// Sparse mandates keyed by `"{actor_id}|{sku}"`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mandates: BTreeMap<String, QuoteMandate>,
    /// Global liquidity revision bumped on capacity/fill changes.
    #[serde(default)]
    pub revision: u64,
    /// Global liquidity quote generation.
    #[serde(default)]
    pub generation: u64,
    /// Last tick requote pass ran.
    #[serde(default)]
    pub last_requote_tick: u64,
}

impl LiquidityState {
    /// Whether the state is the default empty value (omitted from snapshots).
    #[must_use]
    pub fn is_default(&self) -> bool {
        !self.enabled
            && self.desks.is_empty()
            && self.mandates.is_empty()
            && self.revision == 0
            && self.generation == 0
            && self.last_requote_tick == 0
    }
}

/// One executable derived quote level owned by a concrete desk account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiquidityQuoteLevel {
    /// Deterministic quote/level identifier.
    pub quote_id: String,
    /// SKU id.
    pub sku: String,
    /// Desk actor id that owns the quote.
    pub owner_id: String,
    /// Public display label for the owner.
    pub owner_label: String,
    /// Stable liquidity source tag (`liquidity_desk`).
    pub source: String,
    /// Bid or ask.
    pub side: OrderSide,
    /// 1-based level index best-first.
    pub level: u8,
    /// Integer price in cents.
    pub price_cents: i64,
    /// Quoted quantity in units.
    pub qty: u64,
    /// Remaining executable quantity (equals qty until a fill invalidates it).
    pub remaining_qty: u64,
    /// Whether this quote is executable (false only for disabled fallback).
    pub executable: bool,
    /// Mandate generation.
    pub generation: u64,
    /// Mandate revision.
    pub revision: u64,
    /// Tick the quote generation was issued.
    pub issued_tick: u64,
    /// Tick the quote expires.
    pub expires_tick: u64,
    /// Quote lifetime in ticks.
    pub ttl_ticks: u64,
    /// Reserved desk cash in cents (bids; 0 for asks).
    pub reserved_cash_cents: i64,
    /// Reserved desk lazy units (asks; 0 for bids).
    pub reserved_units: u64,
}

/// Derived liquidity book for one SKU (all executable desk levels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiquidityBook {
    /// SKU id.
    pub sku: String,
    /// Whether the book contains executable account-backed liquidity.
    pub executable: bool,
    /// Stable source tag (`liquidity_desk`).
    pub source: String,
    /// Quote center in cents.
    pub mid_cents: i64,
    /// Final spread in bps.
    pub spread_bps: i64,
    /// Bid levels best-first.
    pub bids: Vec<LiquidityQuoteLevel>,
    /// Ask levels best-first.
    pub asks: Vec<LiquidityQuoteLevel>,
    /// Book generation.
    pub generation: u64,
    /// Book revision.
    pub revision: u64,
}

impl LiquidityBook {
    /// Empty non-executable book for a disabled/non-tradable SKU.
    #[must_use]
    pub fn empty(sku: &str) -> Self {
        Self {
            sku: sku.to_string(),
            executable: false,
            source: LIQUIDITY_DESK_SOURCE.to_string(),
            mid_cents: 0,
            spread_bps: 0,
            bids: Vec::new(),
            asks: Vec::new(),
            generation: 0,
            revision: 0,
        }
    }

    /// All levels (bids then asks).
    pub fn levels(&self) -> impl Iterator<Item = &LiquidityQuoteLevel> {
        self.bids.iter().chain(self.asks.iter())
    }

    /// Finds a quote level by deterministic id.
    #[must_use]
    pub fn find_quote(&self, quote_id: &str) -> Option<&LiquidityQuoteLevel> {
        self.levels().find(|level| level.quote_id == quote_id)
    }
}

/// Result counters for one sparse liquidity requote pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LiquidityRequoteReport {
    /// Sparse mandates examined (never a full-catalog scan).
    pub examined: usize,
    /// Mandates whose levels changed, expired or became risky.
    pub updated: usize,
    /// Mandates preserved unchanged (quote ids stable).
    pub unchanged: usize,
}

/// Deferred derived-fill record applied to sparse mandates only after the full
/// taker walk (real + derived fills) succeeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingLiquidityFill {
    /// Desk actor owning the filled quote.
    pub desk_actor: String,
    /// SKU id.
    pub sku: String,
    /// Maker side (desk buy or sell).
    pub side: OrderSide,
    /// Units filled.
    pub qty: u64,
}

/// Public house/Vault account backing summary for T35/T36 coordination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiquidityBackingSummary {
    /// Whether executable desk liquidity is active.
    pub market_liquidity_enabled: bool,
    /// Number of active desk accounts.
    pub desk_count: usize,
    /// Number of sparse persisted mandates.
    pub mandate_count: usize,
    /// House retail actor id backing Vault sell-side offers.
    pub vault_house_actor: String,
    /// Whether the Vault house retail account/ledger has observable backing
    /// state (not an execution guarantee; T36 should check T41b ledger/stock).
    pub vault_house_backed: bool,
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn hash_u64(seed: u64, label: &str, value: u64) -> u64 {
    let mut hash = seed ^ fnv1a(label.as_bytes());
    hash ^= domain::rng::splitmix64(value.wrapping_add(0x9E37_79B9_7F4A_7C15));
    domain::rng::splitmix64(hash)
}

fn quote_tick(world: &World, at_ms: i64) -> u64 {
    let tick_ms = world.rules.tick_ms.max(1);
    u64::try_from(at_ms.div_euclid(tick_ms)).unwrap_or(0)
}

fn mandate_key(actor_id: &str, sku: &str) -> String {
    format!("{actor_id}|{sku}")
}

fn shard_for_sku(world: &World, sku: &str) -> usize {
    let shard_count = usize::try_from(world.rules.simulation.liquidity.desk_shards)
        .unwrap_or(1)
        .max(1);
    let hash = hash_u64(world.seed, "liquidity_shard", fnv1a(sku.as_bytes()));
    usize::try_from(hash % u64::try_from(shard_count).unwrap_or(1)).unwrap_or(0)
}

fn eligible_desks(world: &World, sku: &str) -> Vec<usize> {
    let desks_len = world.liquidity.desks.len();
    if desks_len == 0 {
        return Vec::new();
    }
    let config = &world.rules.simulation.liquidity;
    let shard_count = usize::try_from(config.desk_shards).unwrap_or(1).max(1);
    let min_desks = usize::from(config.min_desks_per_sku).max(1).min(desks_len);
    let shard = shard_for_sku(world, sku);
    let start = (shard.saturating_mul(desks_len) / shard_count) % desks_len;
    let group = if desks_len >= shard_count {
        (desks_len / shard_count).max(min_desks)
    } else {
        min_desks
    };
    let count = group.min(desks_len);
    let mut out = Vec::with_capacity(count);
    for offset in 0..count {
        let index = (start + offset) % desks_len;
        if !out.contains(&index) {
            out.push(index);
        }
    }
    let mut fallback = 0usize;
    while out.len() < min_desks && fallback < desks_len {
        let index = (start + fallback) % desks_len;
        if !out.contains(&index) {
            out.push(index);
        }
        fallback += 1;
    }
    out
}

/// Default finite lazy ask capacity for one desk/SKU mandate.
fn baseline_lazy_units(world: &World, sku: &str) -> u64 {
    let config = &world.rules.simulation.liquidity;
    let levels = u64::from(config.levels_per_side.max(1));
    let stackable = world.catalog.sku(sku).is_some_and(|meta| meta.stackable);
    if stackable {
        config.max_quote_units.clamp(levels, 100_000)
    } else {
        // Unique SKUs materialize one concrete instance per level; the lazy
        // capacity is the finite number of levels quoted by this desk.
        levels
    }
}

impl World {
    /// Whether executable account-backed desk liquidity is active.
    #[must_use]
    pub fn liquidity_executable_enabled(&self) -> bool {
        self.liquidity.enabled
            && self.rules.simulation.population.enabled
            && !self.liquidity.desks.is_empty()
    }

    /// Rebuilds the deterministic desk roster/shard assignment from the active
    /// T28 `market_maker` accounts. Runs once at init/hydration (and after
    /// roster lifecycle changes), never per tick.
    #[allow(clippy::too_many_lines)]
    pub fn rebuild_liquidity_index(&mut self) {
        let enabled = self.rules.simulation.population.enabled;
        if !enabled {
            if !self.liquidity.is_default() {
                self.liquidity.replace(LiquidityState::default());
            }
            return;
        }
        let mut bots: Vec<(String, String, u8)> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
            .map(|bot| {
                (
                    bot.actor_id.clone(),
                    bot.name.clone(),
                    bot.capital_tier.max(1),
                )
            })
            .collect();
        bots.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let desks: Vec<LiquidityDesk> = bots
            .into_iter()
            .enumerate()
            .map(|(index, (actor_id, name, capital_tier))| LiquidityDesk {
                public_label: if name.trim().is_empty() {
                    crate::economy::public_actor_label(self, &actor_id)
                } else {
                    name
                },
                actor_id,
                desk_index: u32::try_from(index).unwrap_or(u32::MAX),
                capital_tier,
                assigned_sku_count: 0,
            })
            .collect();
        let roster_same = self.liquidity.enabled
            && self.liquidity.desks.len() == desks.len()
            && self.liquidity.desks.iter().zip(&desks).all(|(old, new)| {
                old.actor_id == new.actor_id
                    && old.public_label == new.public_label
                    && old.capital_tier == new.capital_tier
            });
        if roster_same {
            let desk_ids: BTreeSet<String> = self
                .liquidity
                .desks
                .iter()
                .map(|desk| desk.actor_id.clone())
                .collect();
            self.liquidity
                .mandates
                .retain(|_, mandate| desk_ids.contains(&mandate.desk_actor));
            return;
        }
        self.liquidity.desks = desks;
        if self.liquidity.desks.is_empty() {
            self.liquidity.enabled = false;
            self.liquidity.mandates.clear();
            return;
        }
        let mut counts: Vec<u64> = vec![0; self.liquidity.desks.len()];
        let tradable: Vec<String> = self
            .catalog
            .skus
            .iter()
            .filter(|(sku, _)| self.catalog.sku_is_tradable(sku))
            .map(|(sku, _)| sku.clone())
            .collect();
        for sku in &tradable {
            let hash = hash_u64(self.seed, "liquidity_shard", fnv1a(sku.as_bytes()));
            let shard_count = usize::try_from(self.rules.simulation.liquidity.desk_shards)
                .unwrap_or(1)
                .max(1);
            let shard =
                usize::try_from(hash % u64::try_from(shard_count).unwrap_or(1)).unwrap_or(0);
            let desks_len = self.liquidity.desks.len();
            let min_desks = usize::from(self.rules.simulation.liquidity.min_desks_per_sku)
                .max(1)
                .min(desks_len);
            let start = (shard.saturating_mul(desks_len) / shard_count) % desks_len;
            let group = if desks_len >= shard_count {
                (desks_len / shard_count).max(min_desks)
            } else {
                min_desks
            };
            let mut seen = BTreeSet::new();
            for offset in 0..group.min(desks_len) {
                let index = (start + offset) % desks_len;
                if seen.insert(index) {
                    *counts.get_mut(index).unwrap_or(&mut 0) += 1;
                }
            }
            let mut fallback = 0usize;
            while seen.len() < min_desks && fallback < desks_len {
                let index = (start + fallback) % desks_len;
                if seen.insert(index) {
                    *counts.get_mut(index).unwrap_or(&mut 0) += 1;
                }
                fallback += 1;
            }
        }
        for (index, count) in counts.into_iter().enumerate() {
            if let Some(desk) = self.liquidity.desks.get_mut(index) {
                desk.assigned_sku_count = count.max(1);
            }
        }
        let desk_ids: BTreeSet<String> = self
            .liquidity
            .desks
            .iter()
            .map(|desk| desk.actor_id.clone())
            .collect();
        self.liquidity
            .mandates
            .retain(|_, mandate| desk_ids.contains(&mandate.desk_actor));
        self.liquidity.enabled = true;
    }

    fn effective_mandate_schedule(
        &self,
        mandate: Option<MandateQuoteState>,
        current_tick: u64,
    ) -> (u64, u64, u64, u64) {
        let ttl = self.rules.simulation.liquidity.quote_ttl_ticks.max(1);
        let window = (current_tick / ttl).saturating_mul(ttl);
        if let Some(mandate) = mandate
            && mandate.generation > 0
            && current_tick < mandate.expires_tick
            && mandate.issued_tick < mandate.expires_tick
        {
            return (
                mandate.generation,
                mandate.revision,
                mandate.issued_tick,
                mandate.expires_tick,
            );
        }
        let generation = window / ttl + 1;
        if let Some(mandate) = mandate {
            (
                mandate.generation.saturating_add(1).max(generation),
                mandate.revision.saturating_add(1),
                window,
                window.saturating_add(ttl),
            )
        } else {
            (generation, 0, window, window.saturating_add(ttl))
        }
    }

    fn base_quote_units(&self, sku: &str, stackable: bool) -> u64 {
        if stackable {
            let tier = self
                .market
                .seed(sku)
                .map_or("medium", |seed| seed.liquidity_tier.as_str());
            match tier {
                "high" => 16_u64,
                "medium" => 8_u64,
                _ => 4_u64,
            }
        } else {
            1_u64
        }
    }

    /// Plans deterministic derived quote prices/quantities for one desk/SKU
    /// pair without allocating quote ids, labels or materialized levels.
    fn build_desk_quote_plan(
        &self,
        desk: &LiquidityDesk,
        sku: &str,
        rank: usize,
        anchor: &QuoteAnchor,
        precomputed_retail_ask: RetailAskOverride,
        promo_cap: crate::vault::promos::PromoBuyCap,
    ) -> Option<DeskQuotePlan> {
        if !self.is_sku_tradable(sku) {
            return None;
        }
        if !self
            .firm_id_for_actor_alias_ref(&desk.actor_id)
            .and_then(|firm_id| self.bots.bots.get(firm_id))
            .is_some_and(crate::sim::bots::BotFirm::is_active)
        {
            return None;
        }
        let meta = self.catalog.sku(sku)?;
        let key = mandate_key(&desk.actor_id, sku);
        let mandate = self
            .liquidity
            .mandates
            .get(&key)
            .map(|mandate| MandateQuoteState::capture(mandate, mandate.lazy_issued_units));
        let current_tick = quote_tick(self, self.world_time_ms);
        let ttl_ticks = self.rules.simulation.liquidity.quote_ttl_ticks.max(1);
        let fundamental_pressure = self.fundamental_pressure_bps(sku).clamp(-1_000, 1_000);
        let rivalry_tightening = self.npc_rivalry_spread_tightening_for_actor(&desk.actor_id, sku);
        let available_cash = self.owner_available_cash(&desk.actor_id).max(0);
        let base_units = self.base_quote_units(sku, meta.stackable);
        let retail_ask = match precomputed_retail_ask {
            RetailAskOverride::Precomputed(ask) => ask,
            RetailAskOverride::Auto => crate::vault::pricing::effective_retail_ask_cents(self, sku),
        };
        Some(self.build_desk_quote_plan_core(DeskPlanInputs {
            desk,
            sku,
            rank,
            anchor_mid_cents: anchor.mid_cents,
            anchor_spread_bps: anchor.spread_bps,
            retail_ask,
            promo_cap,
            current_tick,
            ttl_ticks,
            stackable: meta.stackable,
            base_units,
            fundamental_pressure,
            rivalry_tightening,
            available_cash,
            mandate,
        }))
    }

    #[allow(clippy::too_many_lines)]
    fn build_desk_quote_plan_core(&self, inputs: DeskPlanInputs<'_>) -> DeskQuotePlan {
        let DeskPlanInputs {
            desk,
            sku,
            rank,
            anchor_mid_cents,
            anchor_spread_bps,
            retail_ask,
            promo_cap,
            current_tick,
            ttl_ticks,
            stackable,
            base_units,
            fundamental_pressure,
            rivalry_tightening,
            available_cash,
            mandate,
        } = inputs;
        let config = &self.rules.simulation.liquidity;
        let (generation, revision, issued_tick, expires_tick) =
            self.effective_mandate_schedule(mandate, current_tick);
        let levels_count = usize::from(config.levels_per_side.clamp(1, 5));
        let inventory_delta = mandate.map_or(0, |m| m.inventory_delta_units);
        let regime = self.bots.regime.current.as_str();
        let regime_premium = match regime {
            "crash" | "fear" => 150_i64,
            "euphoria" => 100_i64,
            _ => 0_i64,
        };
        let spread_cap = i64::try_from(self.rules.market_maker.max_spread_bps)
            .unwrap_or(1_200)
            .max(1);
        let spread_floor = i64::try_from(self.rules.market_maker.min_spread_bps)
            .unwrap_or(60)
            .max(1);
        let base_spread = anchor_spread_bps
            .saturating_add(fundamental_pressure.abs() / 4)
            .saturating_add(regime_premium)
            .clamp(spread_floor, spread_cap);
        let max_skew = i64::try_from(self.rules.market_maker.inventory_skew_max_bps)
            .unwrap_or(450)
            .max(0);
        let inventory_skew = (inventory_delta
            .saturating_mul(-25)
            .saturating_add(fundamental_pressure / 2))
        .clamp(-max_skew, max_skew);
        let mid_cents = scale_bps(
            anchor_mid_cents.max(1),
            10_000_i64.saturating_add(inventory_skew),
        )
        .max(1);
        let step_bps = i64::try_from(self.rules.market_maker.level_step_bps)
            .unwrap_or(80)
            .max(0);
        let (mut bid_prices, mut ask_prices) =
            ladder_prices(mid_cents, base_spread, levels_count, step_bps);
        if rivalry_tightening > 0 {
            let bid_step = scale_bps(mid_cents, rivalry_tightening).max(1);
            for price in &mut bid_prices {
                *price = price.saturating_add(bid_step).max(1);
            }
        }
        // Rank widens each additional desk outward so multiple owners provide
        // distinct levels without crossing the anchor ladder.
        let rank_i64 = i64::try_from(rank).unwrap_or(i64::MAX).min(4);
        for price in &mut bid_prices {
            *price = price.saturating_sub(rank_i64).max(1);
        }
        for price in &mut ask_prices {
            *price = price.saturating_add(rank_i64).max(1);
        }
        // Promo/clearance guard: never rest a desk bid above the promo-aware
        // maximum buy price. The retail ask cap is independent of the desk,
        // level and desired bid, so callers that build multiple desks for one
        // SKU precompute it once instead of recomputing Vault state per level.
        bid_prices = bid_prices
            .into_iter()
            .filter_map(|price| {
                let promo_capped = promo_cap.apply(price);
                let capped = if promo_capped <= 0 {
                    0
                } else {
                    match retail_ask {
                        Some(sale) if sale > 0 => promo_capped.min(sale),
                        _ => promo_capped,
                    }
                };
                (capped > 0).then_some(price.min(capped))
            })
            .collect();
        for index in 1..bid_prices.len() {
            let previous = bid_prices[index - 1];
            bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1)).max(1);
        }
        bid_prices.dedup();
        // Never let a desk bid cross its own ask (or the global best ask from
        // the anchor ladder). Ask side stays strictly ascending.
        for index in 1..ask_prices.len() {
            let previous = ask_prices[index - 1];
            ask_prices[index] = ask_prices[index]
                .max(previous.saturating_add(1))
                .max(bid_prices.first().copied().unwrap_or(1).saturating_add(1));
        }
        if let (Some(best_bid), Some(best_ask)) =
            (bid_prices.first().copied(), ask_prices.first().copied())
            && best_bid >= best_ask
        {
            if best_ask > 1 {
                bid_prices[0] = best_ask - 1;
                for index in 1..bid_prices.len() {
                    let previous = bid_prices[index - 1];
                    bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1)).max(1);
                }
                bid_prices.retain(|price| *price > 0);
                bid_prices.sort_unstable_by(|a, b| b.cmp(a));
                bid_prices.dedup();
            } else {
                bid_prices.clear();
            }
        }
        let weights = &self.rules.market_maker.level_qty_weights_bps;
        let max_quote_units = config.max_quote_units.max(1);
        let max_quote_notional = config.max_quote_notional_cents.max(1);

        // Finite per-desk/SKU cash budget: desk available cash above a bounded
        // reserve partitioned across assigned SKUs.
        let reserve = self
            .rules
            .market_maker
            .min_reserve_cents
            .max(0)
            .min(available_cash / 4);
        let spendable = available_cash.saturating_sub(reserve).max(0);
        let per_sku_budget = (spendable
            / i64::try_from(desk.assigned_sku_count.max(1)).unwrap_or(1))
        .clamp(0, max_quote_notional);
        if per_sku_budget <= 0 {
            bid_prices.clear();
        } else {
            // Fit at least one unit on every level inside the per-SKU budget by
            // scaling bid prices down deterministically when needed.
            let max_levels = bid_prices.len().min(levels_count);
            bid_prices.truncate(max_levels);
            let affordable_levels = usize::try_from(per_sku_budget).unwrap_or(0).max(1);
            bid_prices.truncate(affordable_levels);
            let sum_prices: i64 = bid_prices.iter().copied().fold(0_i64, i64::saturating_add);
            if sum_prices > per_sku_budget && sum_prices > 0 {
                for price in &mut bid_prices {
                    let scaled = mul_div_sat(*price, per_sku_budget, sum_prices);
                    *price = scaled.max(1);
                }
                bid_prices.sort_unstable_by(|a, b| b.cmp(a));
                bid_prices.dedup();
                for index in 1..bid_prices.len() {
                    let previous = bid_prices[index - 1];
                    bid_prices[index] = bid_prices[index].min(previous.saturating_sub(1)).max(1);
                }
                bid_prices.dedup();
            }
        }
        let mut bids = Vec::with_capacity(bid_prices.len());
        let mut remaining_budget = per_sku_budget;
        for (index, price) in bid_prices.iter().copied().enumerate() {
            if price <= 0 || remaining_budget < price {
                continue;
            }
            let weight = weights
                .get(index)
                .or_else(|| weights.last())
                .copied()
                .unwrap_or(10_000);
            let desired = mul_div_sat(
                i64::try_from(base_units).unwrap_or(1),
                i64::try_from(weight).unwrap_or(10_000),
                10_000,
            )
            .max(1);
            let mut qty = u64::try_from(desired)
                .unwrap_or(1)
                .max(1)
                .min(max_quote_units);
            let notional_cap = u64::try_from(max_quote_notional / price)
                .unwrap_or(0)
                .max(1);
            qty = qty.min(notional_cap);
            let budget_qty = u64::try_from(remaining_budget / price).unwrap_or(0);
            if budget_qty == 0 {
                continue;
            }
            qty = qty.min(budget_qty).max(1);
            let notional = price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            if notional <= 0 || notional > remaining_budget {
                continue;
            }
            remaining_budget = remaining_budget.saturating_sub(notional);
            let level = u8::try_from(index + 1).unwrap_or(u8::MAX);
            bids.push(DeskQuoteLevelPlan {
                level,
                price_cents: price,
                qty,
            });
        }

        // Finite lazy ask capacity backed by T41 supply issuance on fill.
        let baseline = mandate
            .map_or_else(|| baseline_lazy_units(self, sku), |m| m.lazy_baseline_units)
            .max(1);
        let issued = mandate.map_or(0, |m| m.lazy_issued_units);
        let remaining_capacity = baseline.saturating_sub(issued);
        let mut asks = Vec::new();
        if remaining_capacity > 0 && !ask_prices.is_empty() {
            let per_level_cap = if stackable { max_quote_units } else { 1 };
            let total_capacity = remaining_capacity
                .min(max_quote_units.saturating_mul(u64::try_from(ask_prices.len()).unwrap_or(1)));
            let mut left = total_capacity;
            let mut remaining_ask_notional = max_quote_notional;
            for (index, price) in ask_prices.iter().copied().enumerate() {
                if left == 0 || price <= 0 {
                    break;
                }
                let reserve_levels =
                    u64::try_from(ask_prices.len().saturating_sub(index + 1)).unwrap_or(0);
                let weight = weights
                    .get(index)
                    .or_else(|| weights.last())
                    .copied()
                    .unwrap_or(10_000);
                let desired = if stackable {
                    mul_div_sat(
                        i64::try_from(total_capacity).unwrap_or(1),
                        i64::try_from(weight).unwrap_or(10_000),
                        10_000,
                    )
                    .max(1)
                } else {
                    1
                };
                let max_qty = u64::try_from(desired)
                    .unwrap_or(1)
                    .max(1)
                    .min(per_level_cap)
                    .min(left.saturating_sub(reserve_levels).max(1));
                let notional_cap =
                    u64::try_from((remaining_ask_notional / price).max(0)).unwrap_or(0);
                let notional_cap = if notional_cap == 0 && index == 0 {
                    1
                } else {
                    notional_cap
                };
                if notional_cap == 0 {
                    break;
                }
                let qty = max_qty.min(notional_cap).max(1).min(left);
                if qty == 0 {
                    continue;
                }
                left = left.saturating_sub(qty);
                let level_notional = price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
                remaining_ask_notional =
                    remaining_ask_notional.saturating_sub(level_notional).max(0);
                let level = u8::try_from(index + 1).unwrap_or(u8::MAX);
                asks.push(DeskQuoteLevelPlan {
                    level,
                    price_cents: price,
                    qty,
                });
            }
        }
        DeskQuotePlan {
            mid_cents,
            spread_bps: base_spread,
            generation,
            revision,
            issued_tick,
            expires_tick,
            ttl_ticks,
            bids,
            asks,
        }
    }

    /// Materializes deterministic derived quote levels from a desk quote plan.
    fn materialize_desk_quote_levels(
        desk: &LiquidityDesk,
        sku: &str,
        plan: &DeskQuotePlan,
    ) -> (Vec<LiquidityQuoteLevel>, Vec<LiquidityQuoteLevel>) {
        let make_level =
            |side: OrderSide, level: u8, price_cents: i64, qty: u64| LiquidityQuoteLevel {
                quote_id: make_quote_id(
                    sku,
                    &desk.actor_id,
                    side,
                    level,
                    price_cents,
                    qty,
                    plan.generation,
                    plan.revision,
                    plan.issued_tick,
                    plan.expires_tick,
                ),
                sku: sku.to_string(),
                owner_id: desk.actor_id.clone(),
                owner_label: desk.public_label.clone(),
                source: LIQUIDITY_DESK_SOURCE.to_string(),
                side,
                level,
                price_cents,
                qty,
                remaining_qty: qty,
                executable: true,
                generation: plan.generation,
                revision: plan.revision,
                issued_tick: plan.issued_tick,
                expires_tick: plan.expires_tick,
                ttl_ticks: plan.ttl_ticks,
                reserved_cash_cents: if side == OrderSide::Buy {
                    price_cents.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX))
                } else {
                    0
                },
                reserved_units: if side == OrderSide::Sell { qty } else { 0 },
            };
        let bids = plan
            .bids
            .iter()
            .map(|level| make_level(OrderSide::Buy, level.level, level.price_cents, level.qty))
            .collect();
        let asks = plan
            .asks
            .iter()
            .map(|level| make_level(OrderSide::Sell, level.level, level.price_cents, level.qty))
            .collect();
        (bids, asks)
    }

    /// Builds deterministic derived quote levels for one desk/SKU pair.
    fn build_desk_quote_levels(
        &self,
        desk: &LiquidityDesk,
        sku: &str,
        rank: usize,
        anchor: &QuoteAnchor,
        precomputed_retail_ask: RetailAskOverride,
        promo_cap: crate::vault::promos::PromoBuyCap,
    ) -> Option<(i64, i64, Vec<LiquidityQuoteLevel>, Vec<LiquidityQuoteLevel>)> {
        let plan =
            self.build_desk_quote_plan(desk, sku, rank, anchor, precomputed_retail_ask, promo_cap)?;
        let (bids, asks) = Self::materialize_desk_quote_levels(desk, sku, &plan);
        Some((plan.mid_cents, plan.spread_bps, bids, asks))
    }

    /// Returns the owner ids that contribute at least one executable quote
    /// level to [`Self::liquidity_book`] for `sku` without materializing quote
    /// ids or level structs. Empty when the book is not executable.
    #[must_use]
    pub(crate) fn liquidity_quote_owners(&self, sku: &str) -> Vec<&str> {
        if !self.liquidity_executable_enabled()
            || !self.is_sku_tradable(sku)
            || self.market.seeds.get(sku).is_none()
            || self.catalog.sku(sku).is_none()
        {
            return Vec::new();
        }
        let Some(anchor) = compute_quote_anchor(self, sku).ok().flatten() else {
            return Vec::new();
        };
        // Edge prices where normalization may clear one side are rare; use the
        // exact full scan path for them.
        if anchor.mid_cents <= 2 {
            let (best_bid, best_ask, owners) = self.scan_derived_ladders(sku, true);
            return if best_bid.is_some() && best_ask.is_some() {
                owners
            } else {
                Vec::new()
            };
        }
        let real_best_ask = self
            .market
            .book_index
            .best_level(sku, OrderSide::Sell)
            .map(|(price, _)| price);
        if real_best_ask.is_some_and(|price| price <= 1) {
            return Vec::new();
        }
        let indices = eligible_desks(self, sku);
        let mut valid: Vec<(usize, &str, bool)> = Vec::with_capacity(indices.len());
        for index in indices {
            let Some(desk) = self.liquidity.desks.get(index) else {
                continue;
            };
            if !self
                .firm_id_for_actor_alias_ref(&desk.actor_id)
                .and_then(|firm_id| self.bots.bots.get(firm_id))
                .is_some_and(crate::sim::bots::BotFirm::is_active)
            {
                continue;
            }
            let key = mandate_key(&desk.actor_id, sku);
            let mandate = self.liquidity.mandates.get(&key);
            let baseline = mandate
                .map_or_else(|| baseline_lazy_units(self, sku), |m| m.lazy_baseline_units)
                .max(1);
            let issued = mandate.map_or(0, |m| m.lazy_issued_units);
            valid.push((
                index,
                desk.actor_id.as_str(),
                baseline.saturating_sub(issued) > 0,
            ));
        }
        if valid.is_empty() {
            return Vec::new();
        }
        let needs_exact = valid.iter().any(|(_, _, ask_capacity)| !*ask_capacity);
        if needs_exact {
            let (best_bid, best_ask, owners) = self.scan_derived_ladders(sku, true);
            return if best_bid.is_some() && best_ask.is_some() {
                owners
            } else {
                Vec::new()
            };
        }
        // Every valid desk has lazy ask capacity, so each contributes an ask
        // level. Probe plans only until one desk demonstrates a live bid.
        let retail_ask = RetailAskOverride::Precomputed(
            crate::vault::pricing::effective_retail_ask_cents(self, sku),
        );
        let promo_cap = crate::vault::promos::PromoBuyCap::for_sku(self, sku, self.world_time_ms);
        let mut any_bid = false;
        for (rank, (index, _, _)) in valid.iter().enumerate() {
            let Some(desk) = self.liquidity.desks.get(*index) else {
                continue;
            };
            if let Some(plan) =
                self.build_desk_quote_plan(desk, sku, rank, &anchor, retail_ask, promo_cap)
                && !plan.bids.is_empty()
            {
                any_bid = true;
                break;
            }
        }
        if !any_bid {
            return Vec::new();
        }
        valid.into_iter().map(|(_, actor, _)| actor).collect()
    }

    /// Builds the complete derived executable liquidity book for `sku`.
    ///
    /// Pure and lazy: reads never mutate or materialize `market.skus`/orders.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn liquidity_book(&self, sku: &str) -> Result<LiquidityBook, WorldError> {
        self.market.require_seed(sku)?;
        if !self.liquidity_executable_enabled() || !self.is_sku_tradable(sku) {
            return Ok(LiquidityBook::empty(sku));
        }
        let Some(anchor) = compute_quote_anchor(self, sku).ok().flatten() else {
            return Ok(LiquidityBook::empty(sku));
        };
        let indices = eligible_desks(self, sku);
        let retail_ask = RetailAskOverride::Precomputed(
            crate::vault::pricing::effective_retail_ask_cents(self, sku),
        );
        let promo_cap = crate::vault::promos::PromoBuyCap::for_sku(self, sku, self.world_time_ms);
        let mut bids = Vec::new();
        let mut asks = Vec::new();
        let mut mid_cents = 0_i64;
        let mut spread_bps = 0_i64;
        let mut generation = 0_u64;
        let mut revision = 0_u64;
        let mut owner_rank = 0usize;
        for index in indices {
            let Some(desk) = self.liquidity.desks.get(index) else {
                continue;
            };
            let Some((mid, spread, mut desk_bids, mut desk_asks)) =
                self.build_desk_quote_levels(desk, sku, owner_rank, &anchor, retail_ask, promo_cap)
            else {
                continue;
            };
            owner_rank = owner_rank.saturating_add(1);
            if mid_cents == 0 {
                mid_cents = mid;
                spread_bps = spread;
            }
            if let Some(level) = desk_bids.first() {
                generation = generation.max(level.generation);
                revision = revision.max(level.revision);
            }
            if let Some(level) = desk_asks.first() {
                generation = generation.max(level.generation);
                revision = revision.max(level.revision);
            }
            bids.append(&mut desk_bids);
            asks.append(&mut desk_asks);
        }
        bids.sort_by(|a, b| {
            b.price_cents
                .cmp(&a.price_cents)
                .then_with(|| a.owner_id.cmp(&b.owner_id))
                .then_with(|| a.level.cmp(&b.level))
        });
        asks.sort_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.owner_id.cmp(&b.owner_id))
                .then_with(|| a.level.cmp(&b.level))
        });
        let real_best_bid = self
            .market
            .book_index
            .best_level(sku, OrderSide::Buy)
            .map(|(price, _)| price);
        let real_best_ask = self
            .market
            .book_index
            .best_level(sku, OrderSide::Sell)
            .map(|(price, _)| price);
        normalize_derived_book(
            &mut bids,
            &mut asks,
            &mut mid_cents,
            &mut spread_bps,
            real_best_bid,
            real_best_ask,
        );
        let executable = !bids.is_empty() && !asks.is_empty();
        Ok(LiquidityBook {
            sku: sku.to_string(),
            executable,
            source: LIQUIDITY_DESK_SOURCE.to_string(),
            mid_cents,
            spread_bps,
            bids,
            asks,
            generation,
            revision,
        })
    }

    /// Single-pass derived desk scan returning aggregate best bid/ask and
    /// optionally the contributing owner ids (desk actor ids).
    fn scan_derived_ladders(
        &self,
        sku: &str,
        collect_owners: bool,
    ) -> (Option<i64>, Option<i64>, Vec<&str>) {
        if !self.liquidity_executable_enabled() || !self.is_sku_tradable(sku) {
            return (None, None, Vec::new());
        }
        let Some(anchor) = compute_quote_anchor(self, sku).ok().flatten() else {
            return (None, None, Vec::new());
        };
        let indices = eligible_desks(self, sku);
        let retail_ask = RetailAskOverride::Precomputed(
            crate::vault::pricing::effective_retail_ask_cents(self, sku),
        );
        let promo_cap = crate::vault::promos::PromoBuyCap::for_sku(self, sku, self.world_time_ms);
        let mut max_bid: Option<i64> = None;
        let mut min_ask: Option<i64> = None;
        let mut owners = Vec::new();
        let mut owner_rank = 0usize;
        for index in indices {
            let Some(desk) = self.liquidity.desks.get(index) else {
                continue;
            };
            let Some(plan) =
                self.build_desk_quote_plan(desk, sku, owner_rank, &anchor, retail_ask, promo_cap)
            else {
                continue;
            };
            owner_rank = owner_rank.saturating_add(1);
            let bid = plan.bids.first().map(|level| level.price_cents);
            let ask = plan.asks.first().map(|level| level.price_cents);
            if let Some(bid) = bid {
                max_bid = Some(max_bid.map_or(bid, |current| current.max(bid)));
            }
            if let Some(ask) = ask {
                min_ask = Some(min_ask.map_or(ask, |current| current.min(ask)));
            }
            if collect_owners && (bid.is_some() || ask.is_some()) {
                owners.push(desk.actor_id.as_str());
            }
        }
        let real_best_bid = self
            .market
            .book_index
            .best_level(sku, OrderSide::Buy)
            .map(|(price, _)| price);
        let real_best_ask = self
            .market
            .book_index
            .best_level(sku, OrderSide::Sell)
            .map(|(price, _)| price);
        let mut bid_cap: Option<i64> = None;
        if let Some(best_ask) = min_ask {
            bid_cap = Some(best_ask.saturating_sub(1));
        }
        if let Some(real_ask) = real_best_ask {
            bid_cap = Some(bid_cap.map_or(real_ask.saturating_sub(1), |cap| {
                cap.min(real_ask.saturating_sub(1))
            }));
        }
        if let Some(cap) = bid_cap {
            if cap < 1 {
                max_bid = None;
            } else if let Some(bid) = max_bid {
                max_bid = Some(bid.min(cap));
            }
        }
        let mut ask_floor: Option<i64> = None;
        if let Some(best_bid) = max_bid {
            ask_floor = Some(best_bid.saturating_add(1));
        }
        if let Some(real_bid) = real_best_bid {
            ask_floor = Some(ask_floor.map_or(real_bid.saturating_add(1), |floor| {
                floor.max(real_bid.saturating_add(1))
            }));
        }
        if let Some(floor) = ask_floor
            && let Some(ask) = min_ask
        {
            min_ask = Some(ask.max(floor));
        }
        if let (Some(bid), Some(ask)) = (max_bid, min_ask)
            && bid >= ask
        {
            let pivot = ((bid.saturating_add(ask)) / 2).max(1);
            max_bid = Some(bid.min(pivot).max(1));
            min_ask = Some(ask.max(pivot.saturating_add(1)).max(1));
        }
        (max_bid, min_ask, owners)
    }

    /// Best derived bid/ask prices excluding one owner (self-trade aware).
    #[must_use]
    pub(crate) fn derived_best_bid_ask(
        &self,
        sku: &str,
        excluded_owner: Option<&str>,
    ) -> (Option<i64>, Option<i64>) {
        if !self.liquidity_executable_enabled() || !self.is_sku_tradable(sku) {
            return (None, None);
        }
        // Desk owners are bot actors; profile viewers never collide, so the
        // fast best-price path is exact for the common public/profile reads.
        // Fall back to the full level book when an excluded owner is a desk.
        if excluded_owner.is_some_and(|owner| {
            self.liquidity
                .desks
                .iter()
                .any(|desk| desk.actor_id == owner)
        }) {
            let Ok(book) = self.liquidity_book(sku) else {
                return (None, None);
            };
            let bid = book
                .bids
                .iter()
                .find(|level| excluded_owner.is_none_or(|owner| level.owner_id != owner))
                .map(|level| level.price_cents);
            let ask = book
                .asks
                .iter()
                .find(|level| excluded_owner.is_none_or(|owner| level.owner_id != owner))
                .map(|level| level.price_cents);
            return (bid, ask);
        }
        let (max_bid, min_ask, _) = self.scan_derived_ladders(sku, false);
        (max_bid, min_ask)
    }

    /// Finds the best executable derived quote from a frozen side ladder,
    /// crossing `price_limit` for a taker and respecting self-trade/promo guards.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn best_derived_maker_quote_from_levels(
        &self,
        sku: &str,
        maker_side: OrderSide,
        levels: &[LiquidityQuoteLevel],
        taker_owner: &str,
        price_limit: Option<i64>,
        taker_promo_sell: bool,
    ) -> Option<LiquidityQuoteLevel> {
        if !self.liquidity_executable_enabled() {
            return None;
        }
        for level in levels {
            if level.side != maker_side
                || level.owner_id == taker_owner
                || !level.executable
                || level.remaining_qty == 0
            {
                continue;
            }
            let allowed = match (maker_side, price_limit) {
                (_, None) => true,
                (OrderSide::Sell, Some(limit)) => level.price_cents <= limit,
                (OrderSide::Buy, Some(limit)) => level.price_cents >= limit,
            };
            if !allowed {
                continue;
            }
            if maker_side == OrderSide::Buy
                && self.is_automated_market_actor(&level.owner_id)
                && (taker_promo_sell
                    || level.price_cents > self.automated_max_buy_price(sku, level.price_cents))
            {
                continue;
            }
            if maker_side == OrderSide::Sell
                && self.is_automated_market_actor(taker_owner)
                && self.promo_aware_max_buy_price(sku, level.price_cents) <= 0
            {
                continue;
            }
            return Some(level.clone());
        }
        None
    }

    /// Validates an optional client-selected quote id against the current
    /// executable liquidity ladder. Expired, unknown or revision-mismatched ids
    /// return [`WorldError::MarketQuoteStale`] deterministically (409-ready)
    /// with reason `liquidity_disabled`, `side_mismatch`, `expired`,
    /// `revision_mismatch` or `unknown_quote`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::MarketQuoteStale`] when the quote id is not a
    /// current executable level or its TTL/revision no longer matches.
    pub fn validate_liquidity_quote_id(
        &self,
        sku: &str,
        taker_side: OrderSide,
        quote_id: &str,
    ) -> Result<LiquidityQuoteLevel, WorldError> {
        if !self.liquidity_executable_enabled() || !self.is_sku_tradable(sku) {
            return Err(WorldError::MarketQuoteStale {
                quote_id: quote_id.to_string(),
                reason: "liquidity_disabled".to_string(),
            });
        }
        let book = self.liquidity_book(sku)?;
        let current_tick = quote_tick(self, self.world_time_ms);
        let Some(level) = book.find_quote(quote_id).cloned() else {
            let reason = match parse_quote_metadata(quote_id) {
                Some((_generation, _revision, expires_tick)) => {
                    if current_tick >= expires_tick {
                        "expired"
                    } else {
                        "revision_mismatch"
                    }
                }
                None => "unknown_quote",
            };
            return Err(WorldError::MarketQuoteStale {
                quote_id: quote_id.to_string(),
                reason: reason.to_string(),
            });
        };
        if level.side == taker_side {
            return Err(WorldError::MarketQuoteStale {
                quote_id: quote_id.to_string(),
                reason: "side_mismatch".to_string(),
            });
        }
        if current_tick >= level.expires_tick || level.expires_tick <= level.issued_tick {
            return Err(WorldError::MarketQuoteStale {
                quote_id: quote_id.to_string(),
                reason: "expired".to_string(),
            });
        }
        Ok(level)
    }

    /// Sparse deterministic requote pass over existing mandates only.
    ///
    /// Unchanged mandates preserve their generation/revision/quote ids (no
    /// cancel-all flicker); changing/risky/expired mandates bump the whole
    /// mandate generation/revision once (all its level ids are invalidated).
    /// Never scans the catalog or order book.
    #[allow(clippy::too_many_lines)]
    pub fn requote_liquidity(&mut self, tick_end_ms: i64) -> LiquidityRequoteReport {
        self.requote_liquidity_filtered(tick_end_ms, None)
    }

    /// Targeted liquidity requote for the given SKUs only.
    pub(crate) fn requote_liquidity_for_skus(
        &mut self,
        tick_end_ms: i64,
        skus: &std::collections::BTreeSet<String>,
    ) -> LiquidityRequoteReport {
        if skus.is_empty() {
            return LiquidityRequoteReport::default();
        }
        self.requote_liquidity_filtered(tick_end_ms, Some(skus))
    }

    fn build_requote_sku_plan(
        &self,
        sku: &str,
        promo_index: &crate::vault::promos::ActivePromoDiscountIndex,
    ) -> RequoteSkuPlan {
        let desks = eligible_desks(self, sku);
        let anchor_full = compute_quote_anchor(self, sku).ok().flatten();
        let anchor = anchor_full
            .as_ref()
            .map(|anchor| (anchor.mid_cents, anchor.spread_bps));
        let meta = self.catalog.sku(sku);
        let tradable = meta.is_some_and(|meta| self.catalog.sku_meta_is_tradable(meta));
        let stackable = meta.map(|meta| meta.stackable);
        let discount = promo_index.discount_bps(sku);
        let retail_ask = meta.and_then(|meta| {
            crate::vault::pricing::effective_retail_ask_cents_with_meta(self, sku, meta, discount)
        });
        let promo_cap = if tradable {
            crate::vault::promos::PromoBuyCap::for_eligible_sku_with_active_discount(
                self,
                sku,
                self.world_time_ms,
                discount,
            )
        } else {
            crate::vault::promos::PromoBuyCap::for_sku_with_active_discount(
                self,
                sku,
                self.world_time_ms,
                discount,
            )
        };
        let base_units = if stackable == Some(true) {
            anchor_full
                .as_ref()
                .map_or(1, |anchor| match anchor.liquidity_tier.as_str() {
                    "high" => 16_u64,
                    "medium" => 8_u64,
                    _ => 4_u64,
                })
        } else {
            1_u64
        };
        let fundamental_pressure = self.fundamental_pressure_bps(sku).clamp(-1_000, 1_000);
        RequoteSkuPlan {
            desks,
            anchor,
            retail_ask,
            promo_cap,
            tradable,
            stackable,
            base_units,
            fundamental_pressure,
        }
    }

    #[allow(clippy::too_many_lines)]
    fn requote_liquidity_filtered(
        &mut self,
        tick_end_ms: i64,
        only_skus: Option<&std::collections::BTreeSet<String>>,
    ) -> LiquidityRequoteReport {
        let mut report = LiquidityRequoteReport::default();
        if !self.liquidity_executable_enabled() {
            return report;
        }
        let _ = tick_end_ms;
        let current_tick = quote_tick(self, self.world_time_ms);
        let ttl = self.rules.simulation.liquidity.quote_ttl_ticks.max(1);
        let keys: Vec<String> = self
            .liquidity
            .mandates
            .iter()
            .filter(|(_, mandate)| only_skus.is_none_or(|skus| skus.contains(&mandate.sku)))
            .map(|(key, _)| key.clone())
            .collect();
        let desks_by_actor: BTreeMap<String, usize> = self
            .liquidity
            .desks
            .iter()
            .enumerate()
            .map(|(index, desk)| (desk.actor_id.clone(), index))
            .collect();
        let desk_plans: Vec<Option<(String, i64)>> = self
            .liquidity
            .desks
            .iter()
            .map(|desk| {
                let firm_id = self.firm_id_for_actor_alias_ref(&desk.actor_id)?;
                if !self
                    .bots
                    .bots
                    .get(firm_id)
                    .is_some_and(crate::sim::bots::BotFirm::is_active)
                {
                    return None;
                }
                let available_cash = self.owner_available_cash(&desk.actor_id).max(0);
                Some((firm_id.to_string(), available_cash))
            })
            .collect();
        let promo_index = self.active_promo_discount_index_at(self.world_time_ms);
        let mut sku_plans: BTreeMap<String, RequoteSkuPlan> = BTreeMap::new();
        for key in keys {
            report.examined = report.examined.saturating_add(1);
            let Some((
                desk_index,
                sku_key,
                reset_lazy,
                expires_tick,
                issued_tick,
                inventory_delta,
                quote_signature,
                lazy_issued_after,
                lazy_baseline,
                mandate_state,
            )) = self.liquidity.mandates.get(&key).map(|mandate| {
                let reset_lazy = mandate.lazy_baseline_units > 0
                    && mandate.lazy_issued_units >= mandate.lazy_baseline_units;
                let lazy_issued_after = if reset_lazy {
                    0
                } else {
                    mandate.lazy_issued_units
                };
                (
                    desks_by_actor.get(mandate.desk_actor.as_str()).copied(),
                    mandate.sku.clone(),
                    reset_lazy,
                    mandate.expires_tick,
                    mandate.issued_tick,
                    mandate.inventory_delta_units,
                    mandate.quote_signature,
                    lazy_issued_after,
                    mandate.lazy_baseline_units,
                    MandateQuoteState::capture(mandate, lazy_issued_after),
                )
            })
            else {
                continue;
            };
            let Some(desk_index) = desk_index else {
                self.liquidity.mandates.remove(&key);
                continue;
            };
            if reset_lazy {
                // Replenish a fully issued lazy ask ladder at the sparse
                // requote boundary so every tradable SKU keeps executable
                // two-sided desk coverage across long simulations; concrete
                // supply-ledger materialization still happens only per fill.
                if let Some(entry) = self.liquidity.mandates.get_mut(&key) {
                    entry.lazy_issued_units = 0;
                }
            }
            if !sku_plans.contains_key(&sku_key) {
                let sku_plan = self.build_requote_sku_plan(&sku_key, &promo_index);
                sku_plans.insert(sku_key.clone(), sku_plan);
            }
            let Some(info) = sku_plans.get(&sku_key) else {
                continue;
            };
            let rank = info
                .desks
                .iter()
                .position(|index| *index == desk_index)
                .unwrap_or(0);
            let Some((anchor_mid_cents, anchor_spread_bps)) = info.anchor else {
                continue;
            };
            if !info.tradable {
                continue;
            }
            let Some(stackable) = info.stackable else {
                continue;
            };
            let Some(desk) = self.liquidity.desks.get(desk_index) else {
                continue;
            };
            let Some((firm_id, available_cash)) =
                desk_plans.get(desk_index).and_then(Option::as_ref)
            else {
                continue;
            };
            let plan = self.build_desk_quote_plan_core(DeskPlanInputs {
                desk,
                sku: &sku_key,
                rank,
                anchor_mid_cents,
                anchor_spread_bps,
                retail_ask: info.retail_ask,
                promo_cap: info.promo_cap,
                current_tick,
                ttl_ticks: ttl,
                stackable,
                base_units: info.base_units,
                fundamental_pressure: info.fundamental_pressure,
                rivalry_tightening: self.npc_rivalry_spread_tightening_bps(firm_id, &sku_key),
                available_cash: *available_cash,
                mandate: Some(mandate_state),
            });
            let signature = quote_ladder_signature_plan(&plan.bids, &plan.asks);
            let expired = current_tick >= expires_tick || expires_tick <= issued_tick;
            let risky = lazy_issued_after > lazy_baseline.max(1)
                || inventory_delta.abs()
                    > i64::try_from(self.rules.simulation.liquidity.max_desk_inventory_units)
                        .unwrap_or(i64::MAX);
            let first_signature = quote_signature == 0;
            let changed = expired || risky || (!first_signature && signature != quote_signature);
            let bid_reserved_cash_cents = plan
                .bids
                .iter()
                .map(|level| {
                    level
                        .price_cents
                        .saturating_mul(i64::try_from(level.qty).unwrap_or(i64::MAX))
                })
                .fold(0_i64, i64::saturating_add);
            let ask_reserved_units = plan
                .asks
                .iter()
                .map(|level| level.qty)
                .fold(0_u64, u64::saturating_add);
            if let Some(entry) = self.liquidity.mandates.get_mut(&key) {
                entry.last_requote_tick = current_tick;
                entry.bid_reserved_cash_cents = bid_reserved_cash_cents;
                entry.ask_reserved_units = ask_reserved_units;
                if changed {
                    entry.generation = entry.generation.saturating_add(1).max(1);
                    entry.revision = entry.revision.saturating_add(1).max(1);
                    entry.issued_tick = current_tick;
                    entry.expires_tick = current_tick.saturating_add(ttl);
                    entry.quote_signature = signature;
                    report.updated = report.updated.saturating_add(1);
                } else {
                    if first_signature {
                        entry.quote_signature = signature;
                    }
                    report.unchanged = report.unchanged.saturating_add(1);
                }
            }
        }
        self.liquidity.last_requote_tick = current_tick;
        if report.updated > 0 {
            self.liquidity.revision = self.liquidity.revision.saturating_add(1);
            self.liquidity.generation = self.liquidity.generation.saturating_add(1);
        }
        report
    }

    /// Validates sparse liquidity state invariants (desk uniqueness, mandate
    /// keys/capacity bounds and non-negative reservations).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] on corrupted persisted liquidity state.
    pub(crate) fn validate_liquidity_invariants(&self) -> Result<(), WorldError> {
        let mut actors = BTreeSet::new();
        for desk in &self.liquidity.desks {
            if desk.actor_id.trim().is_empty() || !actors.insert(desk.actor_id.as_str()) {
                return Err(WorldError::Snapshot(
                    "liquidity desk roster contains empty or duplicate actor ids".to_string(),
                ));
            }
            if desk.public_label.trim().is_empty() {
                return Err(WorldError::Snapshot(format!(
                    "liquidity desk `{}` is missing a public label",
                    desk.actor_id
                )));
            }
        }
        for (key, mandate) in &self.liquidity.mandates {
            if mandate.desk_actor.trim().is_empty() || mandate.sku.trim().is_empty() {
                return Err(WorldError::Snapshot(format!(
                    "liquidity mandate `{key}` has empty desk/SKU"
                )));
            }
            if !key.starts_with(&format!("{}|", mandate.desk_actor)) {
                return Err(WorldError::Snapshot(format!(
                    "liquidity mandate key `{key}` does not match its desk actor"
                )));
            }
            if mandate.lazy_baseline_units == 0
                && (mandate.lazy_issued_units > 0 || mandate.ask_reserved_units > 0)
            {
                return Err(WorldError::Snapshot(format!(
                    "liquidity mandate `{key}` reserves lazy ask capacity without a baseline"
                )));
            }
            if mandate.lazy_issued_units > mandate.lazy_baseline_units.max(1)
                || mandate.bid_reserved_cash_cents < 0
            {
                return Err(WorldError::Snapshot(format!(
                    "liquidity mandate `{key}` exceeds finite capacity reservations"
                )));
            }
        }
        Ok(())
    }

    /// Public backing summary for T35/T36 coordination.
    #[must_use]
    pub fn liquidity_backing_summary(&self) -> LiquidityBackingSummary {
        let vault_house_backed =
            self.vault.seeded
                && (self.vault.house.retail.cash_cents > 0
                    || self.supply_ledger.skus.values().any(|supply| {
                        supply.house_units > 0 || supply.lazy_house_issued_units > 0
                    }));
        LiquidityBackingSummary {
            market_liquidity_enabled: self.liquidity_executable_enabled(),
            desk_count: self.liquidity.desks.len(),
            mandate_count: self.liquidity.mandates.len(),
            vault_house_actor: crate::vault::HOUSE_RETAIL_ACTOR.to_string(),
            vault_house_backed,
        }
    }

    /// Ensures a persisted mandate record exists for a desk/SKU pair and
    /// returns its key. Used by fill settlement.
    fn mandate_mut(&mut self, actor_id: &str, sku: &str) -> &mut QuoteMandate {
        let key = mandate_key(actor_id, sku);
        let baseline = self
            .liquidity
            .mandates
            .get(&key)
            .map_or_else(|| baseline_lazy_units(self, sku), |m| m.lazy_baseline_units)
            .max(1);
        self.liquidity
            .mandates
            .entry(key)
            .or_insert_with(|| QuoteMandate {
                desk_actor: actor_id.to_string(),
                sku: sku.to_string(),
                lazy_baseline_units: baseline,
                ..QuoteMandate::default()
            })
    }

    /// Applies deferred derived fills to sparse mandates once per successful
    /// taker walk. Aggregates by desk/SKU so generation/revision bumps once per
    /// mandate after the full fill batch.
    pub(crate) fn apply_liquidity_fill_batch(&mut self, fills: &[PendingLiquidityFill]) {
        if fills.is_empty() {
            return;
        }
        let current_tick = quote_tick(self, self.world_time_ms);
        let ttl = self.rules.simulation.liquidity.quote_ttl_ticks.max(1);
        let mut grouped: BTreeMap<(String, String), (i64, i64, u64)> = BTreeMap::new();
        for fill in fills {
            let entry = grouped
                .entry((fill.desk_actor.clone(), fill.sku.clone()))
                .or_insert((0, 0, 0));
            let qty = i64::try_from(fill.qty).unwrap_or(i64::MAX);
            match fill.side {
                OrderSide::Sell => entry.0 = entry.0.saturating_add(qty),
                OrderSide::Buy => entry.1 = entry.1.saturating_add(qty),
            }
            entry.2 = entry.2.saturating_add(1);
        }
        let mut touched_keys: Vec<(String, String)> = Vec::new();
        for ((desk_actor, sku), (sold_qty, bought_qty, fill_count)) in grouped {
            let _ = self.mandate_mut(&desk_actor, &sku);
            let mandate_key = mandate_key(&desk_actor, &sku);
            if let Some(mandate) = self.liquidity.mandates.get_mut(&mandate_key) {
                let baseline = mandate.lazy_baseline_units.max(1);
                if mandate.lazy_baseline_units == 0 {
                    mandate.lazy_baseline_units = baseline;
                }
                if sold_qty > 0 {
                    mandate.lazy_issued_units = mandate
                        .lazy_issued_units
                        .saturating_add(u64::try_from(sold_qty).unwrap_or(u64::MAX));
                    mandate.inventory_delta_units =
                        mandate.inventory_delta_units.saturating_sub(sold_qty);
                }
                if bought_qty > 0 {
                    mandate.inventory_delta_units =
                        mandate.inventory_delta_units.saturating_add(bought_qty);
                }
                mandate.generation = mandate.generation.saturating_add(1).max(1);
                mandate.revision = mandate.revision.saturating_add(1).max(1);
                mandate.issued_tick = current_tick;
                mandate.expires_tick = current_tick.saturating_add(ttl);
                mandate.fill_count = mandate.fill_count.saturating_add(fill_count);
                mandate.last_requote_tick = current_tick;
                mandate.bid_reserved_cash_cents = 0;
                mandate.ask_reserved_units = 0;
                mandate.quote_signature = 0;
            }
            touched_keys.push((desk_actor, sku));
        }
        for (desk_actor, sku) in touched_keys {
            self.sync_mandate_reservations(&desk_actor, &sku);
        }
        self.liquidity.revision = self.liquidity.revision.saturating_add(1);
        self.liquidity.generation = self.liquidity.generation.saturating_add(1);
    }

    /// Recomputes one persisted mandate's stored reservation summary and
    /// ladder signature from this desk's raw quote ladder after a fill. These
    /// counters are capacity bookkeeping and may differ from the globally
    /// normalized executable book after cross-desk/real-order clamps; the
    /// `quote_capacity_reservations` invariant separately bounds active
    /// executable levels and stored counters against finite desk capacity.
    fn sync_mandate_reservations(&mut self, desk_actor: &str, sku: &str) {
        let Some(desk_index) = self
            .liquidity
            .desks
            .iter()
            .position(|desk| desk.actor_id == desk_actor)
        else {
            if let Some(mandate) = self
                .liquidity
                .mandates
                .get_mut(&mandate_key(desk_actor, sku))
            {
                mandate.bid_reserved_cash_cents = 0;
                mandate.ask_reserved_units = 0;
            }
            return;
        };
        let desk = self.liquidity.desks[desk_index].clone();
        let Some(anchor) = compute_quote_anchor(self, sku).ok().flatten() else {
            return;
        };
        let rank = eligible_desks(self, sku)
            .iter()
            .position(|index| *index == desk_index)
            .unwrap_or(0);
        let promo_cap = crate::vault::promos::PromoBuyCap::for_sku(self, sku, self.world_time_ms);
        let Some((_mid, _spread, bids, asks)) = self.build_desk_quote_levels(
            &desk,
            sku,
            rank,
            &anchor,
            RetailAskOverride::Auto,
            promo_cap,
        ) else {
            return;
        };
        let bid_reserved = bids
            .iter()
            .map(|level| level.reserved_cash_cents)
            .fold(0_i64, i64::saturating_add);
        let ask_reserved = asks
            .iter()
            .map(|level| level.reserved_units)
            .fold(0_u64, u64::saturating_add);
        let signature = quote_ladder_signature(&bids, &asks);
        if let Some(entry) = self
            .liquidity
            .mandates
            .get_mut(&mandate_key(desk_actor, sku))
        {
            entry.bid_reserved_cash_cents = bid_reserved;
            entry.ask_reserved_units = ask_reserved;
            entry.quote_signature = signature;
        }
    }

    /// Prevalidates desk cash (bids) and lazy ask capacity for all derived
    /// fills in the simulated taker plan before any mutation occurs.
    ///
    /// # Errors
    ///
    /// Returns structured insufficient-funds/quantity errors when a desk
    /// cannot fund/supply the planned derived fills.
    pub(crate) fn validate_derived_fill_plan(
        &self,
        taker_side: OrderSide,
        sku: &str,
        sim: &crate::market::matching::SimMatch,
    ) -> Result<(), WorldError> {
        let mut maker_buy_cash: BTreeMap<String, i64> = BTreeMap::new();
        let mut maker_sell_qty: BTreeMap<String, u64> = BTreeMap::new();
        for fill in &sim.fills {
            if !crate::market::is_liquidity_quote_id(&fill.maker_order_id) {
                continue;
            }
            if taker_side == OrderSide::Sell {
                let gross = fill
                    .price_cents
                    .saturating_mul(i64::try_from(fill.qty).unwrap_or(i64::MAX));
                let entry = maker_buy_cash
                    .entry(fill.maker_owner_id.clone())
                    .or_insert(0);
                *entry = entry.saturating_add(gross);
            } else {
                let entry = maker_sell_qty
                    .entry(fill.maker_owner_id.clone())
                    .or_insert(0);
                *entry = entry.saturating_add(fill.qty);
            }
        }
        for (owner, required) in maker_buy_cash {
            let available = self.owner_available_cash(&owner).max(0);
            if available < required {
                return Err(WorldError::InsufficientFunds {
                    required_cents: required,
                    available_cents: available,
                });
            }
        }
        for (owner, requested) in maker_sell_qty {
            let key = mandate_key(&owner, sku);
            let baseline = self
                .liquidity
                .mandates
                .get(&key)
                .map_or_else(|| baseline_lazy_units(self, sku), |m| m.lazy_baseline_units)
                .max(1);
            let issued = self
                .liquidity
                .mandates
                .get(&key)
                .map_or(0, |m| m.lazy_issued_units);
            let available = baseline.saturating_sub(issued);
            if available < requested {
                return Err(WorldError::InsufficientItems {
                    sku: sku.to_string(),
                    requested,
                    available,
                });
            }
        }
        Ok(())
    }

    /// Materializes concrete desk ask units immediately before settlement and
    /// returns the sold units for the standard Market settlement pipeline.
    ///
    /// # Errors
    ///
    /// Returns structured inventory/supply errors if issuance fails.
    pub(crate) fn materialize_liquidity_ask_units(
        &mut self,
        desk_actor: &str,
        sku: &str,
        qty: u64,
        price_cents: i64,
    ) -> Result<crate::market::matching::SoldUnits, WorldError> {
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return Err(WorldError::InvalidSku(sku.to_string()));
        };
        if meta.stackable {
            let basis = price_cents.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            self.mint_stack_with_metadata(StackMintSpec {
                owner_id: desk_actor.to_string(),
                sku: sku.to_string(),
                qty,
                cost_basis_total_cents: basis,
                source: LIQUIDITY_DESK_SOURCE.to_string(),
                origin_source: LIQUIDITY_DESK_SOURCE.to_string(),
                ..StackMintSpec::default()
            })?;
            let plan =
                self.plan_sell_for(TradePlatform::Market, desk_actor, sku, true, qty, None)?;
            match plan {
                crate::inventory::SellPlan::Stacks(takes) => {
                    let lots = self.apply_stack_plan(desk_actor, sku, &takes)?;
                    Ok(crate::market::matching::SoldUnits::Lots(lots))
                }
                crate::inventory::SellPlan::Instances(_) => Err(WorldError::InvalidQty(
                    "stackable desk materialization returned instances".to_string(),
                )),
            }
        } else {
            let (float_micro, pattern_seed) = {
                let mut rng = StreamRng::derive(
                    self.seed,
                    "liquidity_desk_unique_fill",
                    fnv1a(format!("{desk_actor}:{sku}:{qty}").as_bytes())
                        ^ domain::rng::splitmix64(self.market.next_trade_serial),
                );
                let (float, pattern) = draw_unique_float_attributes(
                    &mut rng,
                    meta.min_float_micro,
                    meta.max_float_micro,
                    meta.wear.as_deref(),
                    |_, _| false,
                );
                crate::vault::unique::normalize_unique_attributes(&meta, float, pattern)
            };
            let id = self.mint_instance_scoped(
                desk_actor,
                sku,
                float_micro,
                meta.wear.clone(),
                meta.edition.clone(),
                price_cents,
                LIQUIDITY_DESK_SOURCE,
                None,
                None,
                LockScope::Both,
            )?;
            let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                &self.catalog,
                &meta,
                sku,
                pattern_seed,
            );
            self.apply_instance_attributes(&id, pattern_seed, tier, label);
            Ok(crate::market::matching::SoldUnits::Instances(vec![id]))
        }
    }

    /// Settles one derived quote fill against the taker state and desk account
    /// without updating mandate skew/generation (the caller commits deferred
    /// mandate updates only after the complete taker walk succeeds).
    ///
    /// # Errors
    ///
    /// Returns structured settlement errors if cash/items/ledger checks fail.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn settle_derived_quote_fill(
        &mut self,
        taker: &mut crate::market::orders::taker::TakerState,
        quote: &LiquidityQuoteLevel,
        fill_qty: u64,
        now_ms: i64,
    ) -> Result<Option<crate::market::views::TradeView>, WorldError> {
        use crate::market::matching::consume_sell_escrow;
        use crate::market::settlement::FillParams;
        if fill_qty == 0 || quote.remaining_qty < fill_qty {
            return Ok(None);
        }
        let price = quote.price_cents;
        let gross_cents = price.saturating_mul(i64::try_from(fill_qty).unwrap_or(i64::MAX));
        let maker_buy = quote.side == OrderSide::Buy;
        let (buyer_id, seller_id) = if maker_buy {
            (quote.owner_id.clone(), taker.owner_id.clone())
        } else {
            (taker.owner_id.clone(), quote.owner_id.clone())
        };
        let sold_units = if maker_buy {
            consume_sell_escrow(&mut taker.escrow, fill_qty)?
        } else {
            self.materialize_liquidity_ask_units(&quote.owner_id, &quote.sku, fill_qty, price)?
        };
        let related_ids = vec![quote.quote_id.clone(), taker.order_id.clone()];
        let trade = self.settle_fill_deferred(
            &FillParams {
                buyer_id: &buyer_id,
                seller_id: &seller_id,
                sku: &quote.sku,
                qty: fill_qty,
                unit_price_cents: price,
                gross_cents,
                side: taker.side,
                order_id: Some(&taker.order_id),
                maker_order_id: Some(&quote.quote_id),
                // Derived fills do not pre-lock maker cash escrow; use the
                // standard taker transfer path for both maker sides.
                maker_buy: false,
                related_ids,
                now_ms,
                venue: domain::enums::Venue::Market,
            },
            sold_units,
        )?;
        taker.remaining_qty = taker.remaining_qty.saturating_sub(fill_qty);
        taker.filled_qty = taker.filled_qty.saturating_add(fill_qty);
        taker.filled_notional_cents = taker.filled_notional_cents.saturating_add(gross_cents);
        Ok(Some(trade))
    }
}

fn update_level_price(level: &mut LiquidityQuoteLevel, price_cents: i64) {
    level.price_cents = price_cents;
    if level.side == OrderSide::Buy {
        level.reserved_cash_cents =
            price_cents.saturating_mul(i64::try_from(level.qty).unwrap_or(i64::MAX));
    }
    level.quote_id = make_quote_id(
        &level.sku,
        &level.owner_id,
        level.side,
        level.level,
        price_cents,
        level.qty,
        level.generation,
        level.revision,
        level.issued_tick,
        level.expires_tick,
    );
}

/// Enforces a globally non-crossing merged derived book across all desks and
/// owners (and against resting real opposite orders), updating quote
/// ids/cash reservations for any repriced level.
#[allow(clippy::too_many_lines)]
fn normalize_derived_book(
    bids: &mut Vec<LiquidityQuoteLevel>,
    asks: &mut Vec<LiquidityQuoteLevel>,
    mid_cents: &mut i64,
    spread_bps: &mut i64,
    real_best_bid: Option<i64>,
    real_best_ask: Option<i64>,
) {
    let sort_bids = |levels: &mut Vec<LiquidityQuoteLevel>| {
        levels.sort_by(|a, b| {
            b.price_cents
                .cmp(&a.price_cents)
                .then_with(|| a.owner_id.cmp(&b.owner_id))
                .then_with(|| a.level.cmp(&b.level))
        });
    };
    let sort_asks = |levels: &mut Vec<LiquidityQuoteLevel>| {
        levels.sort_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.owner_id.cmp(&b.owner_id))
                .then_with(|| a.level.cmp(&b.level))
        });
    };
    // Cap derived bids below both the derived best ask and any resting real
    // ask so a fast upward move can never create a cross/riskless loop.
    let mut bid_cap: Option<i64> = None;
    if let Some(best_ask) = asks.iter().map(|level| level.price_cents).min() {
        bid_cap = Some(bid_cap.map_or(best_ask.saturating_sub(1), |cap| {
            cap.min(best_ask.saturating_sub(1))
        }));
    }
    if let Some(real_ask) = real_best_ask {
        bid_cap = Some(bid_cap.map_or(real_ask.saturating_sub(1), |cap| {
            cap.min(real_ask.saturating_sub(1))
        }));
    }
    if let Some(cap) = bid_cap {
        if cap < 1 {
            bids.clear();
        } else {
            for level in bids.iter_mut() {
                if level.price_cents > cap {
                    update_level_price(level, cap);
                }
            }
        }
    }
    // Floor derived asks above both the derived best bid and any resting real
    // bid so a fast downward move can never create a cross/riskless loop.
    let mut ask_floor: Option<i64> = None;
    if let Some(best_bid) = bids.iter().map(|level| level.price_cents).max() {
        ask_floor = Some(ask_floor.map_or(best_bid.saturating_add(1), |floor| {
            floor.max(best_bid.saturating_add(1))
        }));
    }
    if let Some(real_bid) = real_best_bid {
        ask_floor = Some(ask_floor.map_or(real_bid.saturating_add(1), |floor| {
            floor.max(real_bid.saturating_add(1))
        }));
    }
    if let Some(floor) = ask_floor {
        for level in asks.iter_mut() {
            if level.price_cents < floor {
                update_level_price(level, floor);
            }
        }
    }
    sort_bids(bids);
    sort_asks(asks);
    if let (Some(best_bid), Some(best_ask)) = (
        bids.first().map(|level| level.price_cents),
        asks.first().map(|level| level.price_cents),
    ) && best_bid >= best_ask
    {
        let pivot = ((best_bid.saturating_add(best_ask)) / 2).max(1);
        for level in bids.iter_mut() {
            let clamped = level.price_cents.min(pivot).max(1);
            if clamped != level.price_cents {
                update_level_price(level, clamped);
            }
        }
        let ask_floor = pivot.saturating_add(1).max(1);
        for level in asks.iter_mut() {
            let clamped = level.price_cents.max(ask_floor);
            if clamped != level.price_cents {
                update_level_price(level, clamped);
            }
        }
        sort_bids(bids);
        sort_asks(asks);
    }
    if let (Some(best_bid), Some(best_ask)) = (
        bids.first().map(|level| level.price_cents),
        asks.first().map(|level| level.price_cents),
    ) && best_bid > 0
        && best_ask > best_bid
    {
        *mid_cents = best_bid.saturating_add(best_ask) / 2;
        *spread_bps = mul_div_sat(
            best_ask.saturating_sub(best_bid),
            10_000,
            (*mid_cents).max(1),
        )
        .max(0);
    }
}

#[allow(clippy::too_many_arguments)]
fn make_quote_id(
    sku: &str,
    owner_id: &str,
    side: OrderSide,
    level: u8,
    price_cents: i64,
    qty: u64,
    generation: u64,
    revision: u64,
    issued_tick: u64,
    expires_tick: u64,
) -> String {
    let material = format!(
        "{sku}|{owner_id}|{}|{level}|{price_cents}|{qty}|{generation}|{revision}|{issued_tick}|{expires_tick}",
        side.as_str()
    );
    format!(
        "{QUOTE_ID_PREFIX}{generation:x}_{revision:x}_{expires_tick:x}_{:016x}",
        fnv1a(material.as_bytes())
    )
}

fn parse_quote_metadata(quote_id: &str) -> Option<(u64, u64, u64)> {
    let rest = quote_id.strip_prefix(QUOTE_ID_PREFIX)?;
    let mut parts = rest.split('_');
    let generation = u64::from_str_radix(parts.next()?, 16).ok()?;
    let revision = u64::from_str_radix(parts.next()?, 16).ok()?;
    let expires_tick = u64::from_str_radix(parts.next()?, 16).ok()?;
    let _hash = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some((generation, revision, expires_tick))
}

fn quote_ladder_signature(bids: &[LiquidityQuoteLevel], asks: &[LiquidityQuoteLevel]) -> u64 {
    use std::fmt::Write;
    let mut material = String::with_capacity(64);
    for level in bids.iter().chain(asks.iter()) {
        let _ = write!(
            material,
            "{}:{}:{};",
            level.side.as_str(),
            level.price_cents,
            level.qty
        );
    }
    fnv1a(material.as_bytes())
}

fn quote_ladder_signature_plan(bids: &[DeskQuoteLevelPlan], asks: &[DeskQuoteLevelPlan]) -> u64 {
    use std::fmt::Write;
    let mut material = String::with_capacity(64);
    for (side, level) in bids
        .iter()
        .map(|level| (OrderSide::Buy, level))
        .chain(asks.iter().map(|level| (OrderSide::Sell, level)))
    {
        let _ = write!(
            material,
            "{}:{}:{};",
            side.as_str(),
            level.price_cents,
            level.qty
        );
    }
    fnv1a(material.as_bytes())
}

/// Checks whether a quote id string looks like a derived desk quote id.
#[must_use]
pub fn is_liquidity_quote_id(quote_id: &str) -> bool {
    quote_id.starts_with(QUOTE_ID_PREFIX)
}
