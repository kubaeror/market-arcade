//! Deterministic Armory offer catalog generated from the catalog for each
//! 4-week rotation: themed categories, credit costs, per-profile redemption
//! limits and a fixed offer count.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use domain::rng::StreamRng;

use crate::world::World;

/// Number of offers in one rotation catalog.
pub const ARMORY_OFFERS_PER_ROTATION: usize = 12;

/// One deterministic Armory offer valid for a single rotation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmoryOffer {
    /// Stable offer id (`armory_<rotation>_<idx>`).
    pub id: String,
    /// Rotation index.
    pub rotation_index: u32,
    /// Theme label.
    pub theme: String,
    /// SKU id.
    pub sku: String,
    /// Base item id.
    pub base_id: String,
    /// Base display name.
    pub name: String,
    /// Catalog category.
    pub category: String,
    /// Catalog rarity.
    pub rarity: String,
    /// Collection id, when applicable.
    pub collection: Option<String>,
    /// Base item type (`skin`, `sticker`, `container`, `key`, `collectible`).
    pub item_type: String,
    /// Whether the SKU is stackable.
    pub stackable: bool,
    /// Units minted per redemption.
    pub qty: u64,
    /// Cost in Armory credits.
    pub cost_credits: u64,
    /// Per-profile redemption limit in units.
    pub profile_limit: u64,
}

struct Theme {
    name: &'static str,
    categories: &'static [&'static str],
}

const THEMES: [Theme; 4] = [
    Theme {
        name: "Armory Picks",
        categories: &["rifles", "pistols", "smgs", "heavy"],
    },
    Theme {
        name: "Edge & Grip",
        categories: &["knives", "gloves", "rifles"],
    },
    Theme {
        name: "Paper & Cases",
        categories: &["stickers", "cases_capsules", "keys"],
    },
    Theme {
        name: "Vault Curios",
        categories: &["collectibles", "rifles", "stickers", "smgs"],
    },
];

fn theme_for(rotation_index: u32) -> &'static Theme {
    let theme_count = u32::try_from(THEMES.len()).unwrap_or(1).max(1);
    let index = usize::try_from(rotation_index % theme_count).unwrap_or(0);
    &THEMES[index.min(THEMES.len() - 1)]
}

/// Stable display theme for a rotation without generating the full offer set.
pub(crate) fn rotation_theme_name(rotation_index: u32) -> &'static str {
    theme_for(rotation_index).name
}

/// Whether `armory_offers` would generate at least one offer for the rotation.
pub(crate) fn rotation_has_offers(world: &World, rotation_index: u32) -> bool {
    let theme = theme_for(rotation_index);
    let theme_has = theme.categories.iter().any(|category| {
        world.catalog.skus_in_category(category).iter().any(|sku| {
            world
                .catalog
                .sku(sku)
                .is_some_and(|meta| world.catalog.sku_meta_is_retail_sellable(meta))
                && offer_pricing(world, sku).is_some()
        })
    });
    theme_has
        || world.catalog.skus.iter().any(|(sku, meta)| {
            !meta.stackable
                && world.is_sku_retail_sellable(sku)
                && offer_pricing(world, sku).is_some()
        })
}

/// Sparse current-rotation offer membership cache used by fundamental
/// valuation/agent paths to avoid rebuilding the offer catalog per SKU.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ArmoryOfferMembership {
    /// Rotation index this membership map was built for.
    pub rotation_index: u32,
    /// World seed this membership map was built for.
    pub seed: u64,
    /// Offered SKU → credit cost for the cached rotation.
    pub cost_credits_by_sku: BTreeMap<String, u64>,
    /// Cached deterministic offer list for the rotation.
    pub offers: Vec<ArmoryOffer>,
}

impl ArmoryOfferMembership {
    /// Whether the membership cache carries no offers and can be omitted from
    /// snapshots.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.offers.is_empty() && self.cost_credits_by_sku.is_empty()
    }

    /// Cheap identity check for hot paths: the cache belongs to this world's
    /// seed/current rotation and carries a non-empty internally consistent
    /// offer/cost pair. Full catalog/metadata validation is performed by
    /// [`Self::matches`] at hydration (`hydrate_armory_offer_cache`), while
    /// read/build paths use this cheap identity gate.
    #[must_use]
    pub fn matches_identity(&self, world: &World) -> bool {
        self.seed == world.seed
            && self.rotation_index == super::current_rotation_index(world)
            && !self.offers.is_empty()
            && !self.cost_credits_by_sku.is_empty()
            && self.offers.len() == self.cost_credits_by_sku.len()
    }

    /// Whether this cache matches the world's current seed/rotation and still
    /// describes valid retail-sellable offers with a consistent cost map.
    #[must_use]
    pub fn matches(&self, world: &World) -> bool {
        if !self.matches_identity(world) {
            return false;
        }
        let (min_credit, max_credit) = offer_credit_bounds(world);
        let (min_limit, max_limit) = offer_profile_limit_bounds(world);
        self.offers.iter().all(|offer| {
            offer.rotation_index == self.rotation_index
                && offer.qty >= 1
                && offer.cost_credits >= min_credit
                && offer.cost_credits <= max_credit
                && offer.profile_limit >= min_limit
                && offer.profile_limit <= max_limit
                && self.cost_credits_by_sku.get(&offer.sku) == Some(&offer.cost_credits)
                && offer_matches_catalog(world, offer)
        })
    }

    /// Offered credit cost for `sku` when this cache matches the world.
    #[must_use]
    pub fn cost_for(&self, world: &World, sku: &str) -> Option<u64> {
        if !self.matches_identity(world) {
            return None;
        }
        self.cost_credits_by_sku.get(sku).copied()
    }

    /// Cached offers for the matching rotation.
    #[must_use]
    pub fn offers_for(&self, world: &World, rotation_index: u32) -> Option<&[ArmoryOffer]> {
        (self.matches_identity(world) && self.rotation_index == rotation_index)
            .then_some(self.offers.as_slice())
    }
}

pub(super) fn build_current_armory_membership(world: &World) -> ArmoryOfferMembership {
    let rotation_index = super::current_rotation_index(world);
    let offers = generate_armory_offers(world, rotation_index);
    let cost_credits_by_sku = offers
        .iter()
        .map(|offer| (offer.sku.clone(), offer.cost_credits))
        .collect();
    ArmoryOfferMembership {
        rotation_index,
        seed: world.seed,
        cost_credits_by_sku,
        offers,
    }
}

/// Deterministic Armory credit cost for `sku` when it is actually offered in
/// the current rotation. `None` for non-offered/unknown/non-sellable SKUs or
/// when the rotation cache has not been populated for the current seed/time.
#[must_use]
pub fn armory_credit_cost_for_sku(world: &World, sku: &str) -> Option<u64> {
    world.armory_offer_cache.cost_for(world, sku)
}

fn offer_credit_bounds(world: &World) -> (u64, u64) {
    let range = &world.rules.armory.offer_cost_credits_range;
    let first = u64::from(range.first().copied().unwrap_or(5).max(1));
    let second = u64::from(
        range
            .get(1)
            .copied()
            .unwrap_or(40)
            .max(range.first().copied().unwrap_or(5)),
    );
    (first.min(second), second.max(first))
}

fn offer_profile_limit_bounds(world: &World) -> (u64, u64) {
    let limits = &world.rules.armory.offer_profile_limit_range;
    let first = u64::from(limits.first().copied().unwrap_or(5).max(1));
    let second = u64::from(
        limits
            .get(1)
            .copied()
            .unwrap_or(20)
            .max(limits.first().copied().unwrap_or(5)),
    );
    (first.min(second), second.max(first))
}

/// Deterministic Armory credit cost for live/reference FVM. Returns `None`
/// outside the configured value band or when the required credits exceed the
/// configured offer cost ceiling (so high-value outliers are never offered at
/// a suppressed cost).
pub(crate) fn credit_cost_for_fvm(world: &World, fvm_cents: i64) -> Option<u64> {
    let rules = &world.rules.armory;
    let fvm = fvm_cents.max(1);
    if fvm < rules.offer_min_fvm_cents || fvm > rules.offer_max_fvm_cents {
        return None;
    }
    let target = i128::from(rules.offer_target_value_per_credit_cents.max(1));
    let raw = (i128::from(fvm) + target - 1) / target;
    let raw = u64::try_from(raw).unwrap_or(u64::MAX);
    let (min, max) = offer_credit_bounds(world);
    if raw > max {
        return None;
    }
    Some(raw.max(min).min(max))
}

fn offer_pricing(world: &World, sku: &str) -> Option<(i64, u64)> {
    let fvm = world.sku_fvm_cents(sku).max(1);
    let cost = credit_cost_for_fvm(world, fvm)?;
    Some((fvm, cost))
}

/// Current effective redemption value cap for `offer` in cents, accounting for
/// the per-offer FVM cap, per-credit target, per-pass EV multiple and
/// per-profile redeemable FVM cap against current live/reference FVM.
pub(crate) fn offer_current_value_cap_cents(world: &World, offer: &ArmoryOffer) -> i64 {
    let rules = &world.rules.armory;
    let cost = i128::from(offer.cost_credits.max(1));
    let target = i128::from(rules.offer_target_value_per_credit_cents.max(1));
    let profile_limit = i128::from(offer.profile_limit.max(1));
    let credits_per_pass = i128::from(rules.credits_per_pass.max(1));
    let pass_price = i128::from(rules.pass_price_cents.max(1));
    let max_ev_bps = i128::from(rules.offer_max_ev_bps_per_pass.max(1));
    let per_offer = i128::from(rules.offer_max_fvm_cents.max(1));
    let per_credit = cost * target;
    let per_profile =
        i128::from(rules.offer_max_profile_redeemable_fvm_cents.max(1)) / profile_limit;
    let per_pass = (pass_price * max_ev_bps * cost) / (credits_per_pass * 10_000);
    let cap = per_offer.min(per_credit).min(per_profile).min(per_pass);
    i64::try_from(cap.max(0)).unwrap_or(i64::MAX)
}

/// Current total FVM value of one redemption of `offer` (unit FVM × qty).
pub(crate) fn offer_current_total_fvm_cents(world: &World, offer: &ArmoryOffer) -> i64 {
    let unit_fvm = i128::from(world.sku_fvm_cents(&offer.sku).max(1));
    let qty = i128::from(offer.qty.max(1));
    i64::try_from(unit_fvm * qty).unwrap_or(i64::MAX)
}

/// Validates that redeeming `offer` now still respects the configured EV and
/// per-profile value caps under current live/reference FVM.
pub(crate) fn check_offer_current_value(
    world: &World,
    offer: &ArmoryOffer,
) -> Result<(), (i64, i64)> {
    let fvm = offer_current_total_fvm_cents(world, offer);
    let cap = offer_current_value_cap_cents(world, offer);
    if fvm > cap { Err((fvm, cap)) } else { Ok(()) }
}

fn offer_matches_catalog(world: &World, offer: &ArmoryOffer) -> bool {
    let Some(meta) = world.catalog.sku(&offer.sku) else {
        return false;
    };
    if !world.catalog.sku_meta_is_retail_sellable(meta) || !world.is_sku_retail_sellable(&offer.sku)
    {
        return false;
    }
    let Some(base) = world.catalog.base(&meta.base_id) else {
        return false;
    };
    offer.base_id == meta.base_id
        && offer.name == base.name
        && offer.category == meta.category
        && offer.rarity == meta.rarity
        && offer.collection == meta.collection
        && offer.item_type == base.item_type
        && offer.stackable == meta.stackable
}

fn merge_sorted_sku_lists<'a>(lists: &[Vec<&'a String>]) -> Vec<&'a String> {
    let total: usize = lists.iter().map(Vec::len).sum();
    let mut merged = Vec::with_capacity(total);
    let mut heads = vec![0usize; lists.len()];
    loop {
        let mut best: Option<usize> = None;
        for (index, list) in lists.iter().enumerate() {
            let Some(sku) = list.get(heads[index]) else {
                continue;
            };
            if best.is_none_or(|best_index| {
                sku.as_str() < lists[best_index][heads[best_index]].as_str()
            }) {
                best = Some(index);
            }
        }
        let Some(index) = best else {
            break;
        };
        merged.push(lists[index][heads[index]]);
        heads[index] += 1;
    }
    merged
}

fn take_random(rng: &mut StreamRng, pool: &mut Vec<&String>) -> Option<String> {
    if pool.is_empty() {
        return None;
    }
    let index = usize::try_from(rng.below(pool.len() as u64)).unwrap_or(0);
    let index = index.min(pool.len() - 1);
    Some(pool.remove(index).clone())
}

/// Deterministic offer catalog for `rotation_index`: the current rotation uses
/// its persisted rotation-start membership cache (stable across ticks and
/// snapshot restarts), while other rotations are regenerated from the current
/// live/reference FVM state.
#[must_use]
pub fn armory_offers(world: &World, rotation_index: u32) -> Vec<ArmoryOffer> {
    let cache = &world.armory_offer_cache;
    if cache.rotation_index == rotation_index && cache.matches(world) {
        return cache.offers.clone();
    }
    generate_armory_offers(world, rotation_index)
}

/// Generates the deterministic offer catalog for `rotation_index`.
///
/// Candidate pools are filtered to retail-sellable SKUs whose live/reference
/// FVM lies inside the configured value band and can be priced within the
/// credit ceiling. Lists stay sorted and RNG draws keep the same deterministic
/// unique-then-stackable-then-profile-limit order.
#[must_use]
#[allow(clippy::too_many_lines)]
fn generate_armory_offers(world: &World, rotation_index: u32) -> Vec<ArmoryOffer> {
    let theme = theme_for(rotation_index);
    let mut rng = StreamRng::derive(world.seed, "armory_offers", u64::from(rotation_index));
    let mut unique_lists: Vec<Vec<&String>> = Vec::new();
    let mut stackable_lists: Vec<Vec<&String>> = Vec::new();
    for category in theme.categories {
        let mut unique_list = Vec::new();
        let mut stackable_list = Vec::new();
        for sku in world.catalog.skus_in_category(category) {
            let Some(meta) = world.catalog.sku(sku) else {
                continue;
            };
            if !world.catalog.sku_meta_is_retail_sellable(meta) {
                continue;
            }
            if offer_pricing(world, sku).is_none() {
                continue;
            }
            if meta.stackable {
                stackable_list.push(sku);
            } else {
                unique_list.push(sku);
            }
        }
        if !unique_list.is_empty() {
            unique_lists.push(unique_list);
        }
        if !stackable_list.is_empty() {
            stackable_lists.push(stackable_list);
        }
    }
    let mut unique = merge_sorted_sku_lists(&unique_lists);
    let mut stackables = merge_sorted_sku_lists(&stackable_lists);
    let mut chosen_unique = Vec::new();
    for _ in 0..10 {
        if let Some(sku) = take_random(&mut rng, &mut unique) {
            chosen_unique.push(sku);
        }
    }
    let mut chosen_stack = Vec::new();
    for _ in 0..(ARMORY_OFFERS_PER_ROTATION.saturating_sub(chosen_unique.len())) {
        if let Some(sku) = take_random(&mut rng, &mut stackables) {
            chosen_stack.push(sku);
        }
    }
    if chosen_unique.len() + chosen_stack.len() < ARMORY_OFFERS_PER_ROTATION {
        // Fill from the remaining eligible unique pool across the whole catalog
        // if the themed categories were too small.
        let mut filler: Vec<&String> = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                !meta.stackable
                    && world.is_sku_retail_sellable(sku)
                    && offer_pricing(world, sku).is_some()
                    && !chosen_unique.iter().any(|chosen| chosen == *sku)
            })
            .map(|(sku, _)| sku)
            .collect();
        filler.sort();
        while chosen_unique.len() + chosen_stack.len() < ARMORY_OFFERS_PER_ROTATION {
            let Some(sku) = take_random(&mut rng, &mut filler) else {
                break;
            };
            chosen_unique.push(sku);
        }
    }
    let (min_limit, max_limit) = offer_profile_limit_bounds(world);
    let profile_fvm_cap = world
        .rules
        .armory
        .offer_max_profile_redeemable_fvm_cents
        .max(1);
    let mut offers = Vec::new();
    for sku in chosen_unique.into_iter().chain(chosen_stack) {
        let Some(meta) = world.catalog.sku(&sku) else {
            continue;
        };
        let Some(base) = world.catalog.base(&meta.base_id) else {
            continue;
        };
        let Some((fvm, cost_credits)) = offer_pricing(world, &sku) else {
            continue;
        };
        let max_by_profile =
            u64::try_from((i128::from(profile_fvm_cap) / i128::from(fvm.max(1))).max(1))
                .unwrap_or(1);
        let allowed_max = max_limit.min(max_by_profile.max(1)).max(1);
        let allowed_min = min_limit.min(allowed_max).max(1);
        let limit = rng.range_i64(
            i64::try_from(allowed_min).unwrap_or(1),
            i64::try_from(allowed_max).unwrap_or(20).saturating_add(1),
        );
        let index = offers.len();
        offers.push(ArmoryOffer {
            id: format!("armory_{rotation_index:06}_{index:02}"),
            rotation_index,
            theme: theme.name.to_string(),
            sku: sku.clone(),
            base_id: meta.base_id.clone(),
            name: base.name.clone(),
            category: meta.category.clone(),
            rarity: meta.rarity.clone(),
            collection: meta.collection.clone(),
            item_type: base.item_type.clone(),
            stackable: meta.stackable,
            qty: 1,
            cost_credits,
            profile_limit: u64::try_from(limit)
                .unwrap_or(allowed_min)
                .clamp(allowed_min, allowed_max),
        });
        if offers.len() >= ARMORY_OFFERS_PER_ROTATION {
            break;
        }
    }
    offers
}

/// Finds one offer in a rotation's catalog.
#[must_use]
pub fn armory_offer_by_id(
    world: &World,
    rotation_index: u32,
    offer_id: &str,
) -> Option<ArmoryOffer> {
    armory_offers(world, rotation_index)
        .into_iter()
        .find(|offer| offer.id == offer_id)
}

/// Parses the rotation index encoded in an offer id.
#[must_use]
pub fn rotation_from_offer_id(offer_id: &str) -> Option<u32> {
    let rest = offer_id.strip_prefix("armory_")?;
    let (rotation, _) = rest.split_once('_')?;
    rotation.parse::<u32>().ok()
}
