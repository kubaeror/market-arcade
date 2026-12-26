//! Exact-SKU game prize minting and unique attribute collision avoidance.
//!
//! Prizes are ordinary unlocked inventory items (`promo_purchase == false`, no
//! stickers): stackables mint qty 1 and uniques mint one instance whose float
//! is clamped to the SKU's authored bounds ∩ wear band and whose pattern comes
//! from `pattern_for_catalog`. Delivery never resolves a different wear variant
//! and never uses `LockKind` trade locks.

use std::collections::{BTreeMap, BTreeSet};

use domain::rng::StreamRng;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::value::{
    intrinsic_instance_value_cents_for_meta, unique_authored_bounds,
    world_usable_reference_price_cents,
};
use crate::mib::MibSignal;
use crate::vault::floats::{draw_unique_float_attributes, resolve_float_bounds};
use crate::vault::unique::pattern_for_catalog;
use crate::world::World;

/// Kind of one delivered game prize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeKind {
    /// A unique inventory instance.
    Instance,
    /// A stackable inventory stack (qty 1).
    Stack,
}

/// One delivered game prize outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamePrizeOutcome {
    /// Instance or stack delivery kind.
    pub kind: OutcomeKind,
    /// Minted instance or stack id.
    pub item_id: String,
    /// Exact delivered SKU (never re-resolved to another variant).
    pub sku: String,
    /// Intrinsic estimated value in cents (stickers/provenance excluded).
    pub estimated_value_cents: i64,
    /// Rolled float micro value for unique instances.
    pub float_micro: Option<i64>,
    /// Pattern tier key for unique instances.
    pub pattern_tier: Option<String>,
    /// Pattern seed for unique instances.
    pub pattern_seed: Option<u32>,
    /// Whether the intrinsic value reached the explicit big-pull threshold.
    pub big_pull: bool,
}

/// Pre-rolled unique prize attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolledPrizeAttrs {
    /// Rolled float in micro-units.
    pub float_micro: i64,
    /// Rolled deterministic pattern seed.
    pub pattern_seed: u32,
}

/// Per-SKU set of `(float_micro, pattern_seed)` keys already present in the
/// world inventory or minted during the current operation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UniqueCollisionSet {
    /// Collision keys grouped by SKU id.
    pub by_sku: BTreeMap<String, BTreeSet<(i64, u32)>>,
}

impl UniqueCollisionSet {
    /// Builds a collision set for the requested SKUs with one scan of
    /// `world.inventory.instances`.
    #[must_use]
    pub fn from_inventory_for_skus(world: &World, skus: impl IntoIterator<Item = String>) -> Self {
        let wanted: BTreeSet<String> = skus.into_iter().collect();
        let mut by_sku: BTreeMap<String, BTreeSet<(i64, u32)>> = wanted
            .into_iter()
            .map(|sku| (sku, BTreeSet::new()))
            .collect();
        for instance in world.inventory.instances.values() {
            if let Some(pattern_seed) = instance.pattern_seed
                && let Some(keys) = by_sku.get_mut(&instance.sku)
            {
                keys.insert((instance.float_micro, pattern_seed));
            }
        }
        Self { by_sku }
    }

    /// Whether `(float_micro, pattern_seed)` is already taken for `sku`.
    #[must_use]
    pub fn is_taken(&self, sku: &str, float_micro: i64, pattern_seed: u32) -> bool {
        self.by_sku
            .get(sku)
            .is_some_and(|keys| keys.contains(&(float_micro, pattern_seed)))
    }

    /// Records `(float_micro, pattern_seed)` as taken for `sku`.
    pub fn record(&mut self, sku: &str, float_micro: i64, pattern_seed: u32) {
        self.by_sku
            .entry(sku.to_string())
            .or_default()
            .insert((float_micro, pattern_seed));
    }
}

/// Rolls non-colliding unique attributes for an exact-SKU prize.
///
/// Returns `Ok(None)` for stackable SKUs without consuming RNG. For uniques,
/// draws within the SKU bounds ∩ wear band using
/// `draw_unique_float_attributes`, records the accepted attributes in
/// `collisions`, and rejects vanilla/no-float uniques.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs and
/// [`WorldError::InvalidGameRequest`] for vanilla/no-float uniques.
pub fn roll_exact_sku_prize_attrs(
    world: &World,
    rng: &mut StreamRng,
    sku: &str,
    collisions: &mut UniqueCollisionSet,
) -> Result<Option<RolledPrizeAttrs>, WorldError> {
    let meta = world
        .catalog
        .sku(sku)
        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
    if meta.stackable {
        return Ok(None);
    }
    let (min, max) = unique_authored_bounds(meta)?;
    let (float_micro, pattern_seed) = draw_unique_float_attributes(
        rng,
        Some(min),
        Some(max),
        meta.wear.as_deref(),
        |float, seed| collisions.is_taken(sku, float, seed),
    );
    collisions.record(sku, float_micro, pattern_seed);
    Ok(Some(RolledPrizeAttrs {
        float_micro,
        pattern_seed,
    }))
}

/// Mints an exact-SKU prize from pre-rolled unique attributes (no RNG).
///
/// Stackables take the stack branch when `attrs` is `None`; uniques require
/// `Some(attrs)` which is normalized by clamping `float_micro` to the SKU's
/// authored bounds ∩ wear band. Delivery is unlocked, has no stickers and
/// `promo_purchase == false`, records creation provenance, emits supply MIB
/// (`delta_qty: 1`) and big-pull attention when the threshold is met, and
/// auto-files only when `!bot_safe` and the owner is a profile.
///
/// # Errors
///
/// Returns [`WorldError::InvalidSku`] for unknown SKUs,
/// [`WorldError::InvalidGameRequest`] for vanilla/no-float uniques or missing
/// unique attributes, [`WorldError::GamesUnavailable`] when no usable
/// reference price exists, and inventory mint errors.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn mint_exact_sku_prize_prepared(
    world: &mut World,
    owner_id: &str,
    sku: &str,
    cost_basis_cents: i64,
    source: &str,
    provenance_kind: &str,
    provenance_note: &str,
    big_pull_threshold_cents: Option<i64>,
    bot_safe: bool,
    attrs: Option<RolledPrizeAttrs>,
) -> Result<GamePrizeOutcome, WorldError> {
    let meta = world
        .catalog
        .sku(sku)
        .cloned()
        .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
    if world.catalog.base(&meta.base_id).is_none() {
        return Err(WorldError::InvalidSku(sku.to_string()));
    }
    if world.catalog.sku_is_souvenir_only(sku) {
        return Err(WorldError::InvalidGameRequest(format!(
            "sku `{sku}` is a souvenir-only sticker and cannot be minted as a game prize"
        )));
    }
    if meta.stackable {
        if attrs.is_some() {
            return Err(WorldError::InvalidGameRequest(
                "stackable SKU does not accept unique attributes".to_string(),
            ));
        }
        let reference =
            world_usable_reference_price_cents(world, sku).ok_or(WorldError::GamesUnavailable)?;
        let locker_id = if !bot_safe && world.profile(owner_id).is_some() {
            world.resolve_auto_file_stack_locker(owner_id, sku, source)
        } else {
            None
        };
        let stack_id = world.mint_stack_with_metadata(crate::inventory::StackMintSpec {
            owner_id: owner_id.to_string(),
            sku: sku.to_string(),
            qty: 1,
            cost_basis_total_cents: cost_basis_cents,
            source: source.to_string(),
            origin_source: source.to_string(),
            locker_id,
            ..crate::inventory::StackMintSpec::default()
        })?;
        let big_pull = big_pull_threshold_cents.is_some_and(|threshold| reference >= threshold);
        world.record_fundamental_flow(sku, 1, 0, reference.max(0));
        world.emit_mib(MibSignal::SupplyChange {
            sku: sku.to_string(),
            delta_qty: 1,
            source: source.to_string(),
            related_id: Some(stack_id.clone()),
        });
        if big_pull {
            world.emit_mib(MibSignal::AttentionSignal {
                sku: Some(sku.to_string()),
                score_bps: 9_000,
                reason: "big_pull".to_string(),
                related_id: Some(stack_id.clone()),
            });
        }
        return Ok(GamePrizeOutcome {
            kind: OutcomeKind::Stack,
            item_id: stack_id,
            sku: sku.to_string(),
            estimated_value_cents: reference,
            float_micro: None,
            pattern_tier: None,
            pattern_seed: None,
            big_pull,
        });
    }

    let (min, max) = unique_authored_bounds(&meta)?;
    let reference =
        world_usable_reference_price_cents(world, sku).ok_or(WorldError::GamesUnavailable)?;
    let attrs = attrs.ok_or_else(|| {
        WorldError::InvalidGameRequest("unique prize requires rolled attributes".to_string())
    })?;
    let (lo, hi) = resolve_float_bounds(Some(min), Some(max), meta.wear.as_deref());
    let float_micro = attrs.float_micro.clamp(lo, hi);
    let pattern_seed = attrs.pattern_seed;
    let (pattern_tier, pattern_label) = pattern_for_catalog(&world.catalog, sku, pattern_seed);
    let value = intrinsic_instance_value_cents_for_meta(
        &world.rules.crafting,
        reference,
        &meta,
        float_micro,
        pattern_tier.as_deref(),
    );
    let big_pull = big_pull_threshold_cents.is_some_and(|threshold| value >= threshold);
    let item_id = world.mint_instance(
        owner_id,
        sku,
        float_micro,
        meta.wear.clone(),
        meta.edition.clone(),
        cost_basis_cents,
        source,
        None,
        None,
    )?;
    world.apply_instance_attributes(&item_id, pattern_seed, pattern_tier.clone(), pattern_label);
    if let Some(instance) = world.inventory.instances.get_mut(&item_id) {
        instance.promo_purchase = false;
    } else {
        return Err(WorldError::InstanceNotFound {
            instance_id: item_id,
        });
    }
    let _ = world.record_creation_provenance(
        &item_id,
        provenance_kind,
        None,
        big_pull,
        provenance_note,
        owner_id,
    )?;
    if !bot_safe && world.profile(owner_id).is_some() {
        let _ = world.auto_file_instance(owner_id, &item_id);
    }
    world.record_fundamental_flow(sku, 1, 0, value.max(0));
    world.emit_mib(MibSignal::SupplyChange {
        sku: sku.to_string(),
        delta_qty: 1,
        source: source.to_string(),
        related_id: Some(item_id.clone()),
    });
    if big_pull {
        world.emit_mib(MibSignal::AttentionSignal {
            sku: Some(sku.to_string()),
            score_bps: 9_000,
            reason: "big_pull".to_string(),
            related_id: Some(item_id.clone()),
        });
    }
    Ok(GamePrizeOutcome {
        kind: OutcomeKind::Instance,
        item_id,
        sku: sku.to_string(),
        estimated_value_cents: value,
        float_micro: Some(float_micro),
        pattern_tier,
        pattern_seed: Some(pattern_seed),
        big_pull,
    })
}

/// Rolls attributes where required and mints one exact-SKU prize.
///
/// Calls [`roll_exact_sku_prize_attrs`] then
/// [`mint_exact_sku_prize_prepared`]. Stackables consume no RNG (roll returns
/// `None`) and mint a qty-1 stack; uniques roll non-colliding attributes inside
/// the SKU bounds ∩ wear band and record them in `collisions`.
///
/// # Errors
///
/// Propagates SKU, vanilla/no-float, missing price, attribute and mint errors
/// without minting on failure.
#[allow(clippy::too_many_arguments)]
pub fn mint_exact_sku_prize(
    world: &mut World,
    rng: &mut StreamRng,
    owner_id: &str,
    sku: &str,
    cost_basis_cents: i64,
    source: &str,
    provenance_kind: &str,
    provenance_note: &str,
    big_pull_threshold_cents: Option<i64>,
    bot_safe: bool,
    collisions: &mut UniqueCollisionSet,
) -> Result<GamePrizeOutcome, WorldError> {
    let attrs = roll_exact_sku_prize_attrs(world, rng, sku, collisions)?;
    mint_exact_sku_prize_prepared(
        world,
        owner_id,
        sku,
        cost_basis_cents,
        source,
        provenance_kind,
        provenance_note,
        big_pull_threshold_cents,
        bot_safe,
        attrs,
    )
}
