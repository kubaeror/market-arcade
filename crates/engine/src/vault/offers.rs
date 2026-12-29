//! Account-backed Vault retail ask offers, buyback bid depth and deterministic
//! offer selection metadata (Task T36).
//!
//! Two-leg house model (T36): executable ask offers are owned by the concrete
//! Retail Book account (`vault_retail`, "VAULT730 Store") and backed by real
//! inventory/ledger, while buyback bid depth is backed by the Treasury reserve
//! account (`vault_treasury`, "VAULT730 Treasury"). Checkout cash settles to
//! Treasury (`vault_house_treasury`) while the retail offer/inventory leg is
//! `vault_house_retail`; buyback cash/inventory bid depth is
//! `vault_house_buyback`. Every offer/level carries a deterministic generation,
//! tick TTL and u32 offer id (unique virtual/concrete slots and stack-level
//! tranches keep distinct reserved id ranges). Reads are pure and bounded.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::vault::pricing::{instance_quote, sku_quote};
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::vault::virtual_stock::parse_virtual_instance_id;
use crate::world::World;

/// Stable source tag for executable house retail ask offers.
pub const VAULT_OFFER_SOURCE: &str = "vault_house_retail";
/// Stable source tag for executable house buyback bid levels.
pub const VAULT_BUYBACK_SOURCE: &str = "vault_house_buyback";
/// Stable source tag for the checkout cash-settlement leg (Treasury account).
pub const VAULT_TREASURY_SOURCE: &str = "vault_house_treasury";
/// Deterministic offer/level generation TTL in ticks.
pub const VAULT_OFFER_TTL_TICKS: u64 = 5;
/// Maximum concrete unique offers returned per detail payload.
pub const MAX_VAULT_OFFERS: usize = 512;
/// Maximum ask price/level rows returned per detail payload.
pub const MAX_VAULT_ASK_LEVELS: usize = 8;
/// Maximum buyback bid depth levels returned per detail payload.
pub const MAX_VAULT_BID_LEVELS: usize = 3;
/// Reserved offer-id range for stackable ask level tranches.
pub const VAULT_ASK_LEVEL_ID_BASE: u32 = 0x8000_0000;
/// Reserved offer-id range for buyback bid level tranches.
pub const VAULT_BID_LEVEL_ID_BASE: u32 = 0xC000_0000;

/// One concrete executable Vault retail ask offer (unique instance or
/// stackable quantity tranche).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultOfferSummary {
    /// Deterministic u32 offer id used for selection/validation.
    pub offer_id: u32,
    /// Slot/level id (`u32`, supports slots above 255).
    pub slot_id: u32,
    /// 1-based ask price-level index best-first (`u32`, not saturated at 255
    /// for large >255 offer fixtures; matches `ask_levels[].level` when shown).
    pub level: u32,
    /// Unit price in integer cents.
    pub price_cents: i64,
    /// Executable quantity available at this offer (1 for unique instances).
    pub available_qty: u64,
    /// Owning account actor id (raw internal id; house Retail Book).
    pub owner_actor_id: String,
    /// Public owner display label (never raw internal id in player labels).
    pub owner_label: String,
    /// Offer source tag (`vault_house_retail`).
    pub source: String,
    /// Whether the offer is currently executable.
    pub executable: bool,
    /// Deterministic offer generation (changes on TTL window rollover).
    pub generation: u64,
    /// World revision when the offer book was read.
    pub revision: u64,
    /// Tick when the current generation was issued.
    pub issued_tick: u64,
    /// Tick when the current offer generation expires.
    pub expires_tick: u64,
    /// Offer lifetime in ticks.
    pub ttl_ticks: u64,
    /// Expiry game timestamp in milliseconds.
    pub expires_at_ms: i64,
    /// `instance` or `stack_level`.
    pub kind: String,
    /// Concrete house instance id for `instance` offers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    /// Instance float in micro-units (null for floatless).
    #[serde(default)]
    pub float_micro: Option<i64>,
    /// Whether the offer is a floatless unique variant.
    pub floatless: bool,
    /// Wear code for unique instances.
    pub wear: Option<String>,
    /// Edition code for unique instances.
    pub edition: Option<String>,
    /// Pattern seed for unique instances.
    pub pattern_seed: Option<u32>,
    /// Pattern label for unique instances.
    pub pattern_label: Option<String>,
    /// Pattern tier for unique instances.
    pub pattern_tier: Option<String>,
    /// Active promo id applied to this offer.
    pub promo_id: Option<String>,
}

/// One executable ask or buyback bid price/depth level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultOfferLevel {
    /// 1-based level index best-first (`u32`).
    pub level: u32,
    /// Level price in integer cents.
    pub price_cents: i64,
    /// Executable quantity at this level.
    pub qty: u64,
    /// Cumulative quantity from best level down to this level.
    pub cumulative_qty: u64,
    /// Deterministic level offer id (reserved id range for stack/bid levels).
    pub offer_id: u32,
    /// Owning account actor id.
    pub owner_actor_id: String,
    /// Public owner display label.
    pub owner_label: String,
    /// Source tag (`vault_house_retail` / `vault_house_buyback`).
    pub source: String,
    /// Whether the level is currently executable.
    pub executable: bool,
    /// Deterministic generation.
    pub generation: u64,
    /// World revision when read.
    pub revision: u64,
    /// Tick when the generation was issued.
    pub issued_tick: u64,
    /// Tick when the generation expires.
    pub expires_tick: u64,
    /// Lifetime in ticks.
    pub ttl_ticks: u64,
    /// Expiry game timestamp in milliseconds.
    pub expires_at_ms: i64,
    /// Active promo id applied to the level.
    pub promo_id: Option<String>,
}

/// Full bounded Vault offer book for one SKU under a viewer difficulty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultOfferBook {
    /// SKU id.
    pub sku: String,
    /// Whether executable ask offers exist.
    pub executable: bool,
    /// Primary offer source tag (`vault_house_retail`).
    pub source: String,
    /// Offer generation.
    pub generation: u64,
    /// World revision when read.
    pub revision: u64,
    /// Tick when the generation was issued.
    pub issued_tick: u64,
    /// Tick when the generation expires.
    pub expires_tick: u64,
    /// Lifetime in ticks.
    pub ttl_ticks: u64,
    /// Expiry game timestamp in milliseconds.
    pub expires_at_ms: i64,
    /// Number of distinct available ask offers (unique offers or stack levels).
    pub offer_count: u64,
    /// Lowest ask price in cents (`None` when no ask offers exist).
    pub ask_min_cents: Option<i64>,
    /// Highest ask price in cents (`None` when no ask offers exist).
    pub ask_max_cents: Option<i64>,
    /// Total executable ask depth in units.
    pub offer_depth_units: u64,
    /// Concrete unique/stack offers (bounded by [`MAX_VAULT_OFFERS`]).
    pub offers: Vec<VaultOfferSummary>,
    /// Whether `offers` was truncated by the payload cap.
    pub offers_truncated: bool,
    /// Aggregated ask-side price/depth levels best-first.
    pub ask_levels: Vec<VaultOfferLevel>,
    /// Aggregated buyback bid-side depth levels best-first/highest-first.
    pub bid_levels: Vec<VaultOfferLevel>,
    /// Total buyback bid depth in units.
    pub buyback_depth_units: u64,
}

/// Per-request-line additive selection fields for Vault checkout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultCheckoutLineSelection {
    /// Optional exact offer id for a unique instance line.
    pub offer_id: Option<u32>,
    /// Optional exact offer ids for a bulk unique line (ordered cheapest-first by
    /// the server when omitted).
    pub offer_ids: Option<Vec<u32>>,
    /// Optional expected offer generation guard.
    pub expected_generation: Option<u64>,
    /// Optional maximum unit price cap in cents.
    pub max_price_cents: Option<i64>,
}

/// Additive checkout selection wrapper (keeps legacy request shape intact).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultCheckoutSelection {
    /// Optional expected offer generation for the whole request.
    pub expected_generation: Option<u64>,
    /// Optional maximum weighted-average slippage in bps versus best ask.
    pub max_slippage_bps: Option<i64>,
    /// Per-line selection keyed by request line index.
    pub lines: Vec<VaultCheckoutLineSelection>,
}

impl VaultCheckoutSelection {
    /// Returns the selection for request line `index` if present.
    #[must_use]
    pub fn line(&self, index: usize) -> Option<&VaultCheckoutLineSelection> {
        self.lines.get(index)
    }
}

/// Per-request-line additive selection fields for Vault buyback.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultBuybackLineSelection {
    /// Optional exact bid offer/level id.
    pub offer_id: Option<u32>,
    /// Optional expected offer generation guard.
    pub expected_generation: Option<u64>,
    /// Optional minimum unit price floor in cents.
    pub min_price_cents: Option<i64>,
}

/// Additive buyback selection wrapper.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultBuybackSelection {
    /// Per-line selection keyed by request line index.
    pub lines: Vec<VaultBuybackLineSelection>,
}

impl VaultBuybackSelection {
    /// Returns the selection for request line `index` if present.
    #[must_use]
    pub fn line(&self, index: usize) -> Option<&VaultBuybackLineSelection> {
        self.lines.get(index)
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Deterministic u32 offer id for a concrete house instance.
#[must_use]
pub fn vault_offer_id_for_instance(instance_id: &str) -> u32 {
    if let Some((_, slot)) = parse_virtual_instance_id(instance_id) {
        return slot;
    }
    if let Some(digits) = instance_id.strip_prefix("inst_")
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && let Ok(value) = digits.parse::<u32>()
    {
        return value;
    }
    // Keep non-numeric ids out of the highest reserved level-id ranges.
    u32::try_from(fnv1a(instance_id.as_bytes()) & 0x7FFF_FFFF).unwrap_or(0)
}

/// Deterministic stackable ask-level offer id.
#[must_use]
pub const fn vault_ask_level_offer_id(level: u32) -> u32 {
    VAULT_ASK_LEVEL_ID_BASE | level
}

/// Deterministic buyback bid-level offer id.
#[must_use]
pub const fn vault_bid_level_offer_id(level: u32) -> u32 {
    VAULT_BID_LEVEL_ID_BASE | level
}

/// Validates an optional client-expected offer generation against the current
/// deterministic schema generation. An older expected generation is reported
/// as `expired` (the offer TTL window rolled over); a future generation is a
/// `generation_mismatch`.
///
/// # Errors
///
/// Returns [`WorldError::VaultOfferStale`] with `expired` or
/// `generation_mismatch`.
pub fn validate_offer_generation(
    book_generation: u64,
    expected_generation: Option<u64>,
    offer_id: u32,
) -> Result<(), WorldError> {
    match expected_generation {
        None => Ok(()),
        Some(expected) if expected == book_generation => Ok(()),
        Some(expected) if expected < book_generation => Err(WorldError::VaultOfferStale {
            offer_id,
            reason: "expired".to_string(),
        }),
        Some(_) => Err(WorldError::VaultOfferStale {
            offer_id,
            reason: "generation_mismatch".to_string(),
        }),
    }
}

/// Splits `total` units into up to `max_levels` deterministic non-empty
/// tranches (front-loaded best-first depth).
pub(crate) fn split_depth(total: u64, max_levels: usize) -> Vec<u64> {
    if total == 0 || max_levels == 0 {
        return Vec::new();
    }
    let count = usize::try_from(total).unwrap_or(usize::MAX).min(max_levels);
    if count <= 1 {
        return vec![total];
    }
    let weights: Vec<u64> = (0..count)
        .map(|index| match index {
            0 => 50,
            1 => 30,
            _ => 20,
        })
        .collect();
    let weight_sum: u64 = weights.iter().sum();
    let mut out = Vec::with_capacity(count);
    let mut assigned = 0u64;
    for (index, weight) in weights.iter().copied().enumerate() {
        let remaining_levels = count.saturating_sub(index + 1);
        let share = if remaining_levels == 0 {
            total.saturating_sub(assigned)
        } else {
            let raw = crate::valuation::mul_div_sat(
                i64::try_from(total).unwrap_or(i64::MAX),
                i64::try_from(weight).unwrap_or(1),
                i64::try_from(weight_sum).unwrap_or(1),
            );
            let mut qty = u64::try_from(raw.max(1)).unwrap_or(1);
            let reserved = u64::try_from(remaining_levels).unwrap_or(0);
            let max_now = total
                .saturating_sub(assigned)
                .saturating_sub(reserved)
                .max(1);
            qty = qty.min(max_now).max(1);
            qty
        };
        out.push(share);
        assigned = assigned.saturating_add(share);
    }
    // Absorb rounding remainder into the last level.
    if let Some(last) = out.last_mut() {
        let shortfall = total.saturating_sub(assigned);
        *last = last.saturating_add(shortfall);
    }
    out
}

/// Deterministic offer timing schedule for the current world tick.
#[must_use]
pub fn vault_offer_schedule(world: &World) -> (u64, u64, u64, u64, u64, i64) {
    let tick_ms = world.rules.tick_ms.max(1);
    let current_tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
    let ttl = VAULT_OFFER_TTL_TICKS;
    let issued_tick = (current_tick / ttl).saturating_mul(ttl);
    let expires_tick = issued_tick.saturating_add(ttl);
    let generation = issued_tick / ttl + 1;
    let expires_at_ms = i64::try_from(expires_tick)
        .unwrap_or(i64::MAX)
        .saturating_mul(tick_ms);
    (
        generation,
        issued_tick,
        expires_tick,
        ttl,
        current_tick,
        expires_at_ms,
    )
}

/// Executable buyback bid depth units for one SKU at `bid_price`, matching
/// the `buyback_depth_units` summary of [`World::vault_offer_book`] without
/// building ask/bid level payloads.
pub(crate) fn vault_buyback_depth_units(world: &World, sku: &str, bid_price: i64) -> u64 {
    if bid_price <= 0 || !world.is_sku_tradable(sku) {
        return 0;
    }
    let reserve = world.vault_reserve_cents();
    let min_operating = world.rules.vault.house.reserve_min_operating_cents.max(0);
    let spendable = reserve.saturating_sub(min_operating).max(0);
    let reserve_cap = u64::try_from(spendable / bid_price).unwrap_or(0);
    let hard_cap = world.vault_hard_cap_units(sku);
    let stock = world.vault_stock_units(sku);
    let room = hard_cap.saturating_sub(stock);
    reserve_cap.min(room)
}

impl World {
    /// Builds the bounded account-backed Vault offer book for `sku` under the
    /// viewer difficulty. Pure; reads never mutate or materialize inventory.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs or quoted errors.
    #[allow(clippy::too_many_lines)]
    pub fn vault_offer_book(
        &self,
        sku: &str,
        owner_id: Option<&str>,
    ) -> Result<VaultOfferBook, WorldError> {
        let meta = self
            .catalog
            .sku(sku)
            .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
        let (generation, issued_tick, expires_tick, ttl_ticks, _current_tick, expires_at_ms) =
            vault_offer_schedule(self);
        let revision = self.revision;
        let owner_actor_id = HOUSE_RETAIL_ACTOR.to_string();
        let owner_label = crate::economy::public_actor_label(self, HOUSE_RETAIL_ACTOR);
        let bid_owner_actor_id = HOUSE_TREASURY_ACTOR.to_string();
        let bid_owner_label = crate::economy::public_actor_label(self, HOUSE_TREASURY_ACTOR);
        let empty = || VaultOfferBook {
            sku: sku.to_string(),
            executable: false,
            source: VAULT_OFFER_SOURCE.to_string(),
            generation,
            revision,
            issued_tick,
            expires_tick,
            ttl_ticks,
            expires_at_ms,
            offer_count: 0,
            ask_min_cents: None,
            ask_max_cents: None,
            offer_depth_units: 0,
            offers: Vec::new(),
            offers_truncated: false,
            ask_levels: Vec::new(),
            bid_levels: Vec::new(),
            buyback_depth_units: 0,
        };
        if !self.is_sku_retail_sellable(sku) {
            return Ok(empty());
        }
        let quote = sku_quote(self, sku, owner_id)?;
        let now = self.world_time_ms;
        let ask_promo_id = quote.promo.as_ref().map(|promo| promo.id.clone());
        let mut offers = Vec::new();
        let mut offers_truncated = false;
        let mut ask_levels: Vec<VaultOfferLevel> = Vec::new();
        let mut ask_by_price: BTreeMap<i64, (u64, Vec<u32>, u32)> = BTreeMap::new();
        let mut offer_count = 0u64;
        let mut ask_min_cents: Option<i64> = None;
        let mut ask_max_cents: Option<i64> = None;
        let mut offer_depth_units = 0u64;
        if meta.stackable {
            let total = if quote.promo.is_some() {
                quote.promo_available_units.unwrap_or(0)
            } else {
                self.vault_purchasable_stock_units_at(sku, now)
            };
            if total > 0 {
                let price = quote.sale_cents.max(1);
                let chunks = split_depth(total, MAX_VAULT_ASK_LEVELS);
                let mut cumulative = 0u64;
                for (index, qty) in chunks.into_iter().enumerate() {
                    let level = u32::try_from(index + 1).unwrap_or(u32::from(u8::MAX));
                    let offer_id = vault_ask_level_offer_id(level);
                    cumulative = cumulative.saturating_add(qty);
                    ask_levels.push(VaultOfferLevel {
                        level,
                        price_cents: price,
                        qty,
                        cumulative_qty: cumulative,
                        offer_id,
                        owner_actor_id: owner_actor_id.clone(),
                        owner_label: owner_label.clone(),
                        source: VAULT_OFFER_SOURCE.to_string(),
                        executable: true,
                        generation,
                        revision,
                        issued_tick,
                        expires_tick,
                        ttl_ticks,
                        expires_at_ms,
                        promo_id: ask_promo_id.clone(),
                    });
                    if offers.len() < MAX_VAULT_OFFERS {
                        offers.push(VaultOfferSummary {
                            offer_id,
                            slot_id: offer_id,
                            level,
                            price_cents: price,
                            available_qty: qty,
                            owner_actor_id: owner_actor_id.clone(),
                            owner_label: owner_label.clone(),
                            source: VAULT_OFFER_SOURCE.to_string(),
                            executable: true,
                            generation,
                            revision,
                            issued_tick,
                            expires_tick,
                            ttl_ticks,
                            expires_at_ms,
                            kind: "stack_level".to_string(),
                            instance_id: None,
                            float_micro: None,
                            floatless: false,
                            wear: None,
                            edition: None,
                            pattern_seed: None,
                            pattern_label: None,
                            pattern_tier: None,
                            promo_id: ask_promo_id.clone(),
                        });
                    } else {
                        offers_truncated = true;
                    }
                    offer_count = offer_count.saturating_add(1);
                    offer_depth_units = offer_depth_units.saturating_add(qty);
                    let entry = ask_by_price.entry(price).or_insert((0, Vec::new(), level));
                    entry.0 = entry.0.saturating_add(qty);
                    entry.1.push(offer_id);
                    entry.2 = entry.2.min(level);
                }
                ask_min_cents = Some(price);
                ask_max_cents = Some(price);
            }
        } else {
            let instances = self.vault_available_offer_instances_at(sku, now);
            let mut used_ids = std::collections::BTreeSet::new();
            for instance in &instances {
                let iq = instance_quote(self, instance, owner_id)?;
                let price = iq.sale_cents.max(1);
                let mut offer_id = vault_offer_id_for_instance(&instance.id);
                // Reserve level-id ranges; deterministically bump on collision.
                while offer_id >= VAULT_ASK_LEVEL_ID_BASE || !used_ids.insert(offer_id) {
                    if offer_id >= VAULT_ASK_LEVEL_ID_BASE {
                        offer_id &= 0x7FFF_FFFF;
                    } else {
                        offer_id = offer_id.wrapping_add(1) & 0x7FFF_FFFF;
                    }
                }
                offer_count = offer_count.saturating_add(1);
                offer_depth_units = offer_depth_units.saturating_add(1);
                ask_min_cents = Some(ask_min_cents.map_or(price, |current| current.min(price)));
                ask_max_cents = Some(ask_max_cents.map_or(price, |current| current.max(price)));
                let entry = ask_by_price.entry(price).or_insert((0, Vec::new(), 0));
                entry.0 = entry.0.saturating_add(1);
                entry.1.push(offer_id);
                if offers.len() >= MAX_VAULT_OFFERS {
                    offers_truncated = true;
                    continue;
                }
                let raw_float = Some(instance.float_micro);
                // Floatless uniques have no authored float bounds and store 0.
                let floatless = sku_is_floatless_unique(meta);
                let float_micro = if floatless { None } else { raw_float };
                offers.push(VaultOfferSummary {
                    offer_id,
                    slot_id: offer_id,
                    level: 1,
                    price_cents: price,
                    available_qty: 1,
                    owner_actor_id: instance.owner_id.clone(),
                    owner_label: crate::economy::public_actor_label(self, &instance.owner_id),
                    source: VAULT_OFFER_SOURCE.to_string(),
                    executable: true,
                    generation,
                    revision,
                    issued_tick,
                    expires_tick,
                    ttl_ticks,
                    expires_at_ms,
                    kind: "instance".to_string(),
                    instance_id: Some(instance.id.clone()),
                    float_micro,
                    floatless,
                    wear: instance.wear.clone(),
                    edition: instance.edition.clone(),
                    pattern_seed: if floatless {
                        None
                    } else {
                        instance.pattern_seed
                    },
                    pattern_label: if floatless {
                        None
                    } else {
                        instance.pattern_label.clone()
                    },
                    pattern_tier: if floatless {
                        None
                    } else {
                        instance.pattern_tier.clone()
                    },
                    promo_id: iq.promo_id,
                });
            }
            let mut cumulative = 0u64;
            for (index, (price, (qty, ids, _level))) in ask_by_price
                .into_iter()
                .take(MAX_VAULT_ASK_LEVELS)
                .enumerate()
            {
                let level = u32::try_from(index + 1).unwrap_or(u32::MAX);
                cumulative = cumulative.saturating_add(qty);
                ask_levels.push(VaultOfferLevel {
                    level,
                    price_cents: price,
                    qty,
                    cumulative_qty: cumulative,
                    offer_id: ids.first().copied().unwrap_or(level),
                    owner_actor_id: owner_actor_id.clone(),
                    owner_label: owner_label.clone(),
                    source: VAULT_OFFER_SOURCE.to_string(),
                    executable: true,
                    generation,
                    revision,
                    issued_tick,
                    expires_tick,
                    ttl_ticks,
                    expires_at_ms,
                    promo_id: ask_promo_id.clone(),
                });
            }
        }
        // Keep offers best-first (cheapest first). For unique offers assign the
        // real 1-based ask price-level index (distinct prices, u32, no u8
        // saturation) matching `ask_levels` for the displayed levels. Stack
        // offers already carry their tranche level.
        offers.sort_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.offer_id.cmp(&b.offer_id))
        });
        if !meta.stackable {
            let mut price_levels: BTreeMap<i64, u32> = BTreeMap::new();
            for offer in &offers {
                let next = u32::try_from(price_levels.len() + 1).unwrap_or(u32::MAX);
                price_levels.entry(offer.price_cents).or_insert(next);
            }
            for offer in &mut offers {
                if let Some(level) = price_levels.get(&offer.price_cents) {
                    offer.level = *level;
                }
            }
        }
        // Buyback bid depth: highest price first, capacity bounded by the
        // operating reserve surplus and remaining hard intake cap.
        let mut bid_levels = Vec::new();
        let mut buyback_depth_units = 0u64;
        if let Some(bid_price) = quote
            .buyback_cents
            .filter(|price| *price > 0 && self.is_sku_tradable(sku))
        {
            let reserve = self.vault_reserve_cents();
            let min_operating = self.rules.vault.house.reserve_min_operating_cents.max(0);
            let spendable = reserve.saturating_sub(min_operating).max(0);
            let reserve_cap = u64::try_from(spendable / bid_price).unwrap_or(0);
            let hard_cap = self.vault_hard_cap_units(sku);
            let stock = self.vault_stock_units(sku);
            let room = hard_cap.saturating_sub(stock);
            let bid_depth = reserve_cap.min(room);
            if bid_depth > 0 {
                let chunks = split_depth(bid_depth, MAX_VAULT_BID_LEVELS);
                let mut cumulative = 0u64;
                for (index, qty) in chunks.into_iter().enumerate() {
                    let level = u32::try_from(index + 1).unwrap_or(u32::MAX);
                    cumulative = cumulative.saturating_add(qty);
                    bid_levels.push(VaultOfferLevel {
                        level,
                        price_cents: bid_price,
                        qty,
                        cumulative_qty: cumulative,
                        offer_id: vault_bid_level_offer_id(level),
                        owner_actor_id: bid_owner_actor_id.clone(),
                        owner_label: bid_owner_label.clone(),
                        source: VAULT_BUYBACK_SOURCE.to_string(),
                        executable: true,
                        generation,
                        revision,
                        issued_tick,
                        expires_tick,
                        ttl_ticks,
                        expires_at_ms,
                        promo_id: None,
                    });
                    buyback_depth_units = buyback_depth_units.saturating_add(qty);
                }
            }
        }
        bid_levels.sort_by(|a, b| {
            b.price_cents
                .cmp(&a.price_cents)
                .then_with(|| a.level.cmp(&b.level))
        });
        let executable = offer_count > 0;
        Ok(VaultOfferBook {
            sku: sku.to_string(),
            executable,
            source: VAULT_OFFER_SOURCE.to_string(),
            generation,
            revision,
            issued_tick,
            expires_tick,
            ttl_ticks,
            expires_at_ms,
            offer_count,
            ask_min_cents,
            ask_max_cents,
            offer_depth_units,
            offers,
            offers_truncated,
            ask_levels,
            bid_levels,
            buyback_depth_units,
        })
    }

    /// Validates a selected ask offer/level id against the current offer book,
    /// returning [`WorldError::VaultOfferStale`] for expired, unknown,
    /// generation-mismatched or price-capped selections.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::VaultOfferStale`] or pricing errors.
    pub fn validate_vault_ask_offer(
        &self,
        sku: &str,
        viewer: Option<&str>,
        offer_id: u32,
        expected_generation: Option<u64>,
        max_price_cents: Option<i64>,
    ) -> Result<(VaultOfferBook, VaultOfferSummary), WorldError> {
        let book = self.vault_offer_book(sku, viewer)?;
        validate_offer_generation(book.generation, expected_generation, offer_id)?;
        let offer = book
            .offers
            .iter()
            .find(|offer| offer.offer_id == offer_id)
            .cloned()
            .or_else(|| {
                book.ask_levels
                    .iter()
                    .find(|level| level.offer_id == offer_id)
                    .and_then(|level| {
                        book.offers
                            .iter()
                            .find(|offer| {
                                offer.level == level.level || offer.price_cents == level.price_cents
                            })
                            .cloned()
                    })
            });
        let Some(offer) = offer else {
            return Err(WorldError::VaultOfferStale {
                offer_id,
                reason: "unknown_offer".to_string(),
            });
        };
        if max_price_cents.is_some_and(|max| offer.price_cents > max) {
            return Err(WorldError::VaultOfferStale {
                offer_id,
                reason: "price_above_limit".to_string(),
            });
        }
        Ok((book, offer))
    }

    /// Validates a selected buyback bid level id against the current offer
    /// book.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::VaultOfferStale`] for stale/unknown/price-capped
    /// selections.
    pub fn validate_vault_bid_offer(
        &self,
        sku: &str,
        viewer: Option<&str>,
        offer_id: u32,
        expected_generation: Option<u64>,
        min_price_cents: Option<i64>,
    ) -> Result<(VaultOfferBook, VaultOfferLevel), WorldError> {
        let book = self.vault_offer_book(sku, viewer)?;
        validate_offer_generation(book.generation, expected_generation, offer_id)?;
        let Some(level) = book
            .bid_levels
            .iter()
            .find(|level| level.offer_id == offer_id)
            .cloned()
        else {
            return Err(WorldError::VaultOfferStale {
                offer_id,
                reason: "unknown_offer".to_string(),
            });
        };
        if min_price_cents.is_some_and(|min| level.price_cents < min) {
            return Err(WorldError::VaultOfferStale {
                offer_id,
                reason: "price_below_limit".to_string(),
            });
        }
        Ok((book, level))
    }
}

fn sku_is_floatless_unique(meta: &crate::catalog_index::SkuMeta) -> bool {
    crate::vault::unique::sku_is_floatless_unique(meta)
}
