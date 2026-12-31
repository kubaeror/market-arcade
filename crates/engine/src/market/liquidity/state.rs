use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::market::state::OrderSide;
use crate::world::World;

use super::math::{fnv1a, hash_u64, mandate_key};
use super::routing::baseline_lazy_units;

/// Stable source tag for executable account-backed liquidity desk quotes.
pub const LIQUIDITY_DESK_SOURCE: &str = "liquidity_desk";
/// First tick/quote revision generation.
pub(super) const QUOTE_ID_PREFIX: &str = "dq_";

/// Copyable snapshot of the persisted mandate fields consumed by quote
/// planning, letting callers avoid repeated `mandate_key` allocations and
/// `mandates` map lookups per desk/SKU.
#[derive(Clone, Copy)]
pub(super) struct MandateQuoteState {
    pub(super) generation: u64,
    pub(super) revision: u64,
    pub(super) issued_tick: u64,
    pub(super) expires_tick: u64,
    pub(super) inventory_delta_units: i64,
    pub(super) lazy_baseline_units: u64,
    pub(super) lazy_issued_units: u64,
}

impl MandateQuoteState {
    pub(super) fn capture(mandate: &QuoteMandate, lazy_issued_units: u64) -> Self {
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

    /// Ensures a persisted mandate record exists for a desk/SKU pair and
    /// returns its key. Used by fill settlement.
    pub(super) fn mandate_mut(&mut self, actor_id: &str, sku: &str) -> &mut QuoteMandate {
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
}
