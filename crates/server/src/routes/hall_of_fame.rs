//! Public Hall of Fame / Float Museum read route (`GET /api/hall-of-fame`).
//!
//! The read model is derived from concrete world inventory only (never from
//! virtual stock offers) and is strictly bounded by `limit`. Public owners are
//! an explicit allowlist: non-retired profiles, named bot firms, public
//! contacts/legacy partner bots and the VAULT730 Trade Desk showcase shelf.
//! Retired profiles, private/system house books (`vault_retail`,
//! `vault_treasury`) and unknown actor ids are skipped so future private
//! actors never leak by default.

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use domain::money::mul_div_half_up;
use engine::inventory::AppliedSticker;
use engine::items::stickers::{
    StickerPreview, legal_stickers, sticker_previews_for_legal_instance, sticker_slots_for_sku,
    sticker_uplift_cents,
};
use engine::vault::HOUSE_TRADE_DESK_ACTOR;
use engine::vault::unique::{apply_premium, core_attribute_premium_bps, sku_is_floatless_unique};
use engine::venues::contact_actor;
use engine::world::World;

use crate::catalog_index::CatalogIndex;
use crate::dto::AvatarDto;
use crate::dto::hall_of_fame::{
    HallCollectorEntry, HallCraftEntry, HallFloatEntry, HallOfFameResponse, HallOwner, HallStats,
    HallTitle, HallViewer,
};
use crate::error::ApiError;
use crate::http_cache::{CacheMeta, EtagBuilder, not_modified, with_cache_headers};
use crate::routes::market::optional_viewer;
use crate::state::AppState;

/// Default number of entries returned per board.
pub const DEFAULT_LIMIT: usize = 10;
/// Maximum number of entries returned per board.
pub const MAX_LIMIT: usize = 25;

/// Hall of Fame sub-router (paths relative to `/api`).
pub fn router() -> Router<AppState> {
    Router::new().route("/hall-of-fame", get(get_hall_of_fame))
}

#[derive(Debug, Clone)]
struct PublicActor {
    kind: &'static str,
    handle: String,
    profile_id: Option<String>,
    avatar_initials: Option<String>,
    avatar_color: Option<String>,
    archetype: Option<String>,
}

impl PublicActor {
    fn to_owner(&self) -> HallOwner {
        HallOwner {
            kind: self.kind.to_string(),
            handle: self.handle.clone(),
            profile_id: self.profile_id.clone(),
            avatar_initials: self.avatar_initials.clone(),
            avatar_color: self.avatar_color.clone(),
            archetype: self.archetype.clone(),
        }
    }
}

#[derive(Debug, Default)]
struct CollectorAccum {
    owned_instances: usize,
    stack_units: u64,
    distinct_skus: BTreeSet<String>,
    owned_bases: BTreeSet<String>,
}

const LEGACY_VENUE_BOTS: [(&str, &str); 4] = [
    ("bot_collector", "Collector Fund Bot"),
    ("bot_flipper", "Flipper Bot"),
    ("bot_whale", "Whale Bot"),
    ("bot_sniper", "Sniper Bot"),
];

/// Collects the public owner allowlist: non-retired profiles, named bot firms,
/// public contacts, legacy partner bots and the Trade Desk showcase actor.
fn public_actors(world: &World) -> BTreeMap<String, PublicActor> {
    let mut actors: BTreeMap<String, PublicActor> = BTreeMap::new();
    for profile in &world.profiles {
        if profile.retired {
            continue;
        }
        actors.insert(
            profile.id.clone(),
            PublicActor {
                kind: "profile",
                handle: profile.name.clone(),
                profile_id: Some(profile.id.clone()),
                avatar_initials: Some(profile.avatar.initials.clone()),
                avatar_color: Some(profile.avatar.color.clone()),
                archetype: None,
            },
        );
    }
    for firm in world.bots.bots.values() {
        let handle = firm.name.trim();
        if firm.actor_id.trim().is_empty() || handle.is_empty() {
            continue;
        }
        actors
            .entry(firm.actor_id.clone())
            .or_insert_with(|| PublicActor {
                kind: "bot",
                handle: handle.to_string(),
                profile_id: None,
                avatar_initials: (!firm.initials.trim().is_empty()).then(|| firm.initials.clone()),
                avatar_color: (!firm.avatar_color.trim().is_empty())
                    .then(|| firm.avatar_color.clone()),
                archetype: Some(firm.archetype.clone()),
            });
    }
    for former in world.bots.former_agents.values() {
        let handle = former.name.trim();
        if former.actor_id.trim().is_empty() || handle.is_empty() {
            continue;
        }
        actors
            .entry(former.actor_id.clone())
            .or_insert_with(|| PublicActor {
                kind: "bot",
                handle: handle.to_string(),
                profile_id: None,
                avatar_initials: (!former.initials.trim().is_empty())
                    .then(|| former.initials.clone()),
                avatar_color: (!former.avatar_color.trim().is_empty())
                    .then(|| former.avatar_color.clone()),
                archetype: Some(former.archetype.clone()),
            });
    }
    actors
        .entry(HOUSE_TRADE_DESK_ACTOR.to_string())
        .or_insert_with(|| PublicActor {
            kind: "venue",
            handle: "VAULT730 Trade Desk".to_string(),
            profile_id: None,
            avatar_initials: None,
            avatar_color: None,
            archetype: Some("trade_desk".to_string()),
        });
    if world.market_maker.seeded {
        let actor_id = world.market_maker.actor_id.clone();
        actors.entry(actor_id).or_insert_with(|| PublicActor {
            kind: "venue",
            handle: "Backed Market Maker".to_string(),
            profile_id: None,
            avatar_initials: None,
            avatar_color: None,
            archetype: Some("market_maker".to_string()),
        });
    }
    for contact in world.contacts.values() {
        actors.insert(
            contact_actor(contact.id),
            PublicActor {
                kind: "venue",
                handle: contact.name.clone(),
                profile_id: None,
                avatar_initials: (!contact.initials.trim().is_empty())
                    .then(|| contact.initials.clone()),
                avatar_color: (!contact.color.trim().is_empty()).then(|| contact.color.clone()),
                archetype: Some("contact".to_string()),
            },
        );
    }
    for (actor_id, handle) in LEGACY_VENUE_BOTS {
        actors
            .entry(actor_id.to_string())
            .or_insert_with(|| PublicActor {
                kind: "bot",
                handle: handle.to_string(),
                profile_id: None,
                avatar_initials: None,
                avatar_color: None,
                archetype: Some("venue_bot".to_string()),
            });
    }
    actors
}

fn full_set_layout(stickers: &[&AppliedSticker], slots: usize) -> (bool, bool) {
    let four_sticker_combo = stickers.len() >= 4;
    let all_same = stickers.first().is_some_and(|first| {
        stickers
            .iter()
            .all(|sticker| sticker.sticker_sku == first.sticker_sku)
    });
    (
        four_sticker_combo,
        slots > 0 && stickers.len() >= slots && all_same,
    )
}

fn collector_score(distinct_skus: usize, owned_instances: usize, completed: usize) -> i64 {
    let distinct = i64::try_from(distinct_skus).unwrap_or(i64::MAX);
    let instances = i64::try_from(owned_instances).unwrap_or(i64::MAX);
    let completed = i64::try_from(completed).unwrap_or(i64::MAX);
    distinct
        .saturating_add(instances)
        .saturating_add(completed.saturating_mul(10))
}

fn parse_limit(query: &BTreeMap<String, String>) -> Result<usize, ApiError> {
    let Some(raw) = query.get("limit") else {
        return Ok(DEFAULT_LIMIT);
    };
    let trimmed = raw.trim();
    let value = trimmed.parse::<usize>().map_err(|_| {
        ApiError::bad_request(
            "invalid_request",
            format!("limit must be an integer between 1 and {MAX_LIMIT}"),
        )
    })?;
    if value == 0 || value > MAX_LIMIT {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("limit must be an integer between 1 and {MAX_LIMIT}"),
        ));
    }
    Ok(value)
}

fn profile_division(world: &World, profile_id: &str) -> (Option<String>, Option<String>) {
    let Some(division_id) = world
        .leagues
        .league
        .memberships
        .get(profile_id)
        .map(|membership| membership.division_id.clone())
    else {
        return (None, None);
    };
    let name = world
        .leagues
        .content
        .division_meta(&division_id)
        .map(|division| division.name.clone())
        .filter(|name| !name.is_empty())
        .or_else(|| Some(division_id.clone()));
    (Some(division_id), name)
}

fn profile_titles(world: &World, title_ids: &[String]) -> Vec<HallTitle> {
    title_ids
        .iter()
        .map(|title_id| {
            world
                .progression
                .content
                .titles
                .iter()
                .find(|title| title.id == *title_id)
                .map_or_else(
                    || HallTitle {
                        id: title_id.clone(),
                        name: title_id.clone(),
                        kind: String::new(),
                    },
                    |title| HallTitle {
                        id: title.id.clone(),
                        name: title.name.clone(),
                        kind: title.kind.clone(),
                    },
                )
        })
        .collect()
}

#[derive(Debug, Clone)]
struct FloatSnapshot {
    instance_id: String,
    sku: String,
    float_micro: i64,
    wear: Option<String>,
    edition: Option<String>,
    pattern_label: Option<String>,
    pattern_tier: Option<String>,
    sticker_count: usize,
    stickers: Vec<StickerPreview>,
    value_cents: i64,
    percentile_bps: i64,
    float_tier: Option<String>,
    min_float: i64,
    max_float: i64,
    badges: Vec<String>,
    owner: HallOwner,
}

#[derive(Debug, Clone)]
struct CraftSnapshot {
    instance_id: String,
    sku: String,
    floatless: bool,
    float_micro: i64,
    wear: Option<String>,
    edition: Option<String>,
    pattern_label: Option<String>,
    pattern_tier: Option<String>,
    sticker_count: usize,
    sticker_slots_total: u8,
    full_set_bonus: bool,
    four_sticker_combo: bool,
    sticker_total_value_cents: i64,
    sticker_uplift_cents: i64,
    sticker_premium_bps: i64,
    stickers: Vec<StickerPreview>,
    value_cents: i64,
    owner: HallOwner,
}

struct FloatRank<'a> {
    instance: &'a engine::ItemInstance,
    owner: &'a PublicActor,
    percentile_bps: i64,
    float_tier: Option<String>,
    min_float: i64,
    max_float: i64,
    rarity_tier: i64,
    value_cents: i64,
}

struct CraftRank<'a> {
    instance: &'a engine::ItemInstance,
    owner: &'a PublicActor,
    sticker_count: usize,
    sticker_total_value_cents: i64,
    uplift_cents: i64,
    display_value_cents: i64,
}

#[derive(Debug, Clone)]
struct BestFloat {
    float_micro: i64,
    percentile_bps: i64,
    rarity_tier: i64,
    value_cents: i64,
    instance_id: String,
}

fn compare_best_float(a: &BestFloat, b: &BestFloat) -> std::cmp::Ordering {
    a.float_micro
        .cmp(&b.float_micro)
        .then_with(|| b.rarity_tier.cmp(&a.rarity_tier))
        .then_with(|| b.value_cents.cmp(&a.value_cents))
        .then_with(|| a.instance_id.cmp(&b.instance_id))
}

struct HallSnapshot {
    float_museum: Vec<FloatSnapshot>,
    top_crafts: Vec<CraftSnapshot>,
    top_collectors: Vec<HallCollectorEntry>,
    stats: HallStats,
    viewer: Option<HallViewer>,
    revision: u64,
    world_time_ms: i64,
}

/// Exact display value using the already-computed sticker uplift and the
/// engine's public premium helpers, avoiding repeated sticker valuation while
/// preserving `instance_value_cents` semantics (provenance is not part of the
/// display premium).
fn display_value_cents(
    world: &World,
    instance: &engine::ItemInstance,
    base_reference_cents: i64,
    sticker_uplift_cents: i64,
) -> i64 {
    let core_bps = core_attribute_premium_bps(world, instance);
    let sticker_bps =
        engine::valuation::mul_div_sat(sticker_uplift_cents.max(0), 10_000, base_reference_cents);
    apply_premium(base_reference_cents, core_bps.saturating_add(sticker_bps))
}

fn select_top<T>(
    items: &mut Vec<T>,
    limit: usize,
    mut compare: impl FnMut(&T, &T) -> std::cmp::Ordering,
) {
    let keep = limit.max(1);
    if items.len() > keep {
        items.select_nth_unstable_by(keep - 1, &mut compare);
        items.truncate(keep);
    }
    items.sort_by(compare);
}

fn compare_float_rank(a: &FloatRank<'_>, b: &FloatRank<'_>) -> std::cmp::Ordering {
    // Global ranking: lowest raw float first, then rarity tier and display
    // value descending, with a deterministic instance-id tie-break. The
    // variant-range percentile is secondary display context only.
    a.instance
        .float_micro
        .cmp(&b.instance.float_micro)
        .then_with(|| b.rarity_tier.cmp(&a.rarity_tier))
        .then_with(|| b.value_cents.cmp(&a.value_cents))
        .then_with(|| a.instance.id.cmp(&b.instance.id))
}

fn compare_craft_rank(a: &CraftRank<'_>, b: &CraftRank<'_>) -> std::cmp::Ordering {
    b.uplift_cents
        .cmp(&a.uplift_cents)
        .then_with(|| {
            b.sticker_total_value_cents
                .cmp(&a.sticker_total_value_cents)
        })
        .then_with(|| b.sticker_count.cmp(&a.sticker_count))
        .then_with(|| b.display_value_cents.cmp(&a.display_value_cents))
        .then_with(|| a.instance.id.cmp(&b.instance.id))
}

fn float_entry(
    index: &CatalogIndex,
    rank: usize,
    snapshot: FloatSnapshot,
) -> Option<HallFloatEntry> {
    let meta = index.sku(&snapshot.sku)?;
    let base = index.base(meta.base_id.as_str());
    let category = index.category(meta.category.as_str());
    let rarity = index.rarity(meta.rarity.as_str());
    let collection = base.and_then(|item| item.collection.clone());
    let collection_name = collection
        .as_deref()
        .and_then(|id| index.collection_name(id))
        .map(str::to_string);
    Some(HallFloatEntry {
        rank,
        instance_id: snapshot.instance_id,
        sku: snapshot.sku,
        name: meta.display_name.clone(),
        base_name: base.map_or_else(|| meta.base_id.clone(), |item| item.name.clone()),
        image: meta.image.clone(),
        category: meta.category.clone(),
        category_name: category.map_or_else(|| meta.category.clone(), |c| c.name.clone()),
        rarity: meta.rarity.clone(),
        rarity_name: rarity.map_or_else(|| meta.rarity.clone(), |r| r.name.clone()),
        rarity_color: rarity.map_or_else(|| "#8b8b8b".to_string(), |r| r.color.clone()),
        rarity_tier: rarity.map_or(0, |r| r.tier),
        collection,
        collection_name,
        wear: snapshot.wear.or_else(|| meta.wear.clone()),
        wear_name: meta.wear_name.clone(),
        edition: snapshot.edition.or_else(|| meta.edition.clone()),
        float_micro: snapshot.float_micro,
        min_float_micro: snapshot.min_float,
        max_float_micro: snapshot.max_float,
        float_percentile_bps: snapshot.percentile_bps,
        float_tier: snapshot.float_tier,
        pattern_label: snapshot.pattern_label,
        pattern_tier: snapshot.pattern_tier,
        sticker_count: snapshot.sticker_count,
        stickers: snapshot.stickers,
        display_value_cents: snapshot.value_cents,
        badges: snapshot.badges,
        owner: snapshot.owner,
    })
}

fn craft_entry(
    index: &CatalogIndex,
    rank: usize,
    snapshot: CraftSnapshot,
) -> Option<HallCraftEntry> {
    let meta = index.sku(&snapshot.sku)?;
    let base = index.base(meta.base_id.as_str());
    let category = index.category(meta.category.as_str());
    let rarity = index.rarity(meta.rarity.as_str());
    let (pattern_label, pattern_tier) = if snapshot.floatless {
        (None, None)
    } else {
        (snapshot.pattern_label, snapshot.pattern_tier)
    };
    Some(HallCraftEntry {
        rank,
        instance_id: snapshot.instance_id,
        sku: snapshot.sku,
        name: meta.display_name.clone(),
        base_name: base.map_or_else(|| meta.base_id.clone(), |item| item.name.clone()),
        image: meta.image.clone(),
        category: meta.category.clone(),
        category_name: category.map_or_else(|| meta.category.clone(), |c| c.name.clone()),
        rarity: meta.rarity.clone(),
        rarity_name: rarity.map_or_else(|| meta.rarity.clone(), |r| r.name.clone()),
        rarity_color: rarity.map_or_else(|| "#8b8b8b".to_string(), |r| r.color.clone()),
        wear: snapshot.wear.or_else(|| meta.wear.clone()),
        wear_name: meta.wear_name.clone(),
        edition: snapshot.edition.or_else(|| meta.edition.clone()),
        floatless: snapshot.floatless,
        float_micro: (!snapshot.floatless).then_some(snapshot.float_micro),
        pattern_label,
        pattern_tier,
        sticker_count: snapshot.sticker_count,
        sticker_slots_total: snapshot.sticker_slots_total,
        full_set_bonus: snapshot.full_set_bonus,
        four_sticker_combo: snapshot.four_sticker_combo,
        sticker_total_value_cents: snapshot.sticker_total_value_cents,
        sticker_uplift_cents: snapshot.sticker_uplift_cents,
        sticker_premium_bps: snapshot.sticker_premium_bps,
        stickers: snapshot.stickers,
        display_value_cents: snapshot.value_cents,
        owner: snapshot.owner,
    })
}

#[allow(clippy::too_many_lines)]
fn collect_snapshot(
    index: &CatalogIndex,
    world: &World,
    limit: usize,
    viewer_id: Option<&str>,
) -> HallSnapshot {
    let actors = public_actors(world);
    let mut collectors: BTreeMap<String, CollectorAccum> = BTreeMap::new();
    for profile in &world.profiles {
        if !profile.retired {
            collectors.insert(profile.id.clone(), CollectorAccum::default());
        }
    }

    let mut float_ranks: Vec<FloatRank<'_>> = Vec::new();
    let mut craft_ranks: Vec<CraftRank<'_>> = Vec::new();
    let mut public_instances = 0usize;
    let mut sticker_instances = 0usize;
    let mut public_stacks = 0usize;
    let mut public_owners: BTreeSet<String> = BTreeSet::new();
    let mut top_value_cents: Option<i64> = None;
    let mut best_float: Option<BestFloat> = None;

    for instance in world.inventory.instances.values() {
        if let Some(accum) = collectors.get_mut(&instance.owner_id) {
            accum.owned_instances = accum.owned_instances.saturating_add(1);
            accum.distinct_skus.insert(instance.sku.clone());
            if let Some(meta) = index.sku(&instance.sku) {
                accum.owned_bases.insert(meta.base_id.clone());
            }
        }
        let Some(actor) = actors.get(&instance.owner_id) else {
            continue;
        };
        public_instances = public_instances.saturating_add(1);
        public_owners.insert(instance.owner_id.clone());
        let legal = legal_stickers(world, instance);
        if !legal.is_empty() {
            sticker_instances = sticker_instances.saturating_add(1);
        }
        let Some(meta) = index.sku(&instance.sku) else {
            continue;
        };
        let base_fvm = world.sku_fvm_cents(&instance.sku).max(1);
        let sticker_uplift = if legal.is_empty() {
            0
        } else {
            sticker_uplift_cents(world, instance, base_fvm).max(0)
        };
        let value_cents = display_value_cents(world, instance, base_fvm, sticker_uplift);
        top_value_cents = Some(top_value_cents.map_or(value_cents, |top| top.max(value_cents)));
        let floatless = world
            .catalog
            .sku(&instance.sku)
            .is_some_and(sku_is_floatless_unique);
        // Only unique variants with explicit float bounds enter float ranking.
        // Floatless uniques and absent-bound SKUs are excluded instead of
        // defaulting missing bounds to 0..1M and inventing rarity metadata.
        let float_bounds = (meta.kind == "unique_skin_variant" && !floatless)
            .then(|| meta.min_float_micro.zip(meta.max_float_micro))
            .flatten();
        if let Some((raw_min, raw_max)) = float_bounds {
            let min_float = raw_min.clamp(0, 1_000_000);
            let max_float = raw_max.clamp(min_float, 1_000_000);
            let rarity = engine::vault::float_rarity(instance.float_micro, min_float, max_float);
            let percentile_bps = rarity.percentile_bps;
            let rarity_tier = index
                .rarity(meta.rarity.as_str())
                .map_or(0, |rarity| rarity.tier);
            // Raw float is primary; exact raw-float ties follow the same
            // rarity/value/instance-id order as the board comparator. The
            // selected instance's own percentile is retained unchanged.
            let candidate_best = BestFloat {
                float_micro: instance.float_micro,
                percentile_bps,
                rarity_tier,
                value_cents,
                instance_id: instance.id.clone(),
            };
            if best_float.as_ref().is_none_or(|current| {
                compare_best_float(&candidate_best, current) == std::cmp::Ordering::Less
            }) {
                best_float = Some(candidate_best);
            }
            float_ranks.push(FloatRank {
                instance,
                owner: actor,
                percentile_bps,
                float_tier: rarity.tier,
                min_float,
                max_float,
                rarity_tier,
                value_cents,
            });
        }
        if !legal.is_empty() {
            let sticker_total_value_cents = legal
                .iter()
                .map(|sticker| world.sku_fvm_cents(&sticker.sticker_sku).max(1))
                .fold(0i64, i64::saturating_add);
            craft_ranks.push(CraftRank {
                instance,
                owner: actor,
                sticker_count: legal.len(),
                sticker_total_value_cents,
                uplift_cents: sticker_uplift,
                display_value_cents: value_cents,
            });
        }
    }

    for stack in world.inventory.stacks.values() {
        if stack.qty == 0 {
            continue;
        }
        if let Some(accum) = collectors.get_mut(&stack.owner_id) {
            accum.stack_units = accum.stack_units.saturating_add(stack.qty);
            accum.distinct_skus.insert(stack.sku.clone());
            if let Some(meta) = index.sku(&stack.sku) {
                accum.owned_bases.insert(meta.base_id.clone());
            }
        }
        if actors.contains_key(&stack.owner_id) {
            public_stacks = public_stacks.saturating_add(1);
            public_owners.insert(stack.owner_id.clone());
        }
    }

    select_top(&mut float_ranks, limit, compare_float_rank);
    let float_museum: Vec<FloatSnapshot> = float_ranks
        .into_iter()
        .map(|rank| {
            let previews = sticker_previews_for_legal_instance(world, rank.instance);
            let sticker_count = legal_stickers(world, rank.instance).len();
            FloatSnapshot {
                instance_id: rank.instance.id.clone(),
                sku: rank.instance.sku.clone(),
                float_micro: rank.instance.float_micro,
                wear: rank.instance.wear.clone(),
                edition: rank.instance.edition.clone(),
                pattern_label: rank.instance.pattern_label.clone(),
                pattern_tier: rank.instance.pattern_tier.clone(),
                sticker_count,
                stickers: previews,
                value_cents: rank.value_cents,
                percentile_bps: rank.percentile_bps,
                float_tier: rank.float_tier,
                min_float: rank.min_float,
                max_float: rank.max_float,
                badges: engine::vault::float_rarity(
                    rank.instance.float_micro,
                    rank.min_float,
                    rank.max_float,
                )
                .badges,
                owner: rank.owner.to_owner(),
            }
        })
        .collect();

    select_top(&mut craft_ranks, limit, compare_craft_rank);
    let top_crafts: Vec<CraftSnapshot> = craft_ranks
        .into_iter()
        .map(|rank| {
            let legal = legal_stickers(world, rank.instance);
            let slots = usize::from(sticker_slots_for_sku(&world.catalog, &rank.instance.sku));
            let (four_sticker_combo, full_set_bonus) = full_set_layout(&legal, slots);
            let base_fvm = world.sku_fvm_cents(&rank.instance.sku).max(1);
            let sticker_premium_bps = mul_div_half_up(rank.uplift_cents, 10_000, base_fvm)
                .unwrap_or(0)
                .max(0);
            let floatless = world
                .catalog
                .sku(&rank.instance.sku)
                .is_some_and(sku_is_floatless_unique);
            CraftSnapshot {
                instance_id: rank.instance.id.clone(),
                sku: rank.instance.sku.clone(),
                floatless,
                float_micro: rank.instance.float_micro,
                wear: rank.instance.wear.clone(),
                edition: rank.instance.edition.clone(),
                pattern_label: (!floatless)
                    .then(|| rank.instance.pattern_label.clone())
                    .flatten(),
                pattern_tier: (!floatless)
                    .then(|| rank.instance.pattern_tier.clone())
                    .flatten(),
                sticker_count: rank.sticker_count,
                sticker_slots_total: u8::try_from(slots).unwrap_or(0),
                full_set_bonus,
                four_sticker_combo,
                sticker_total_value_cents: rank.sticker_total_value_cents,
                sticker_uplift_cents: rank.uplift_cents,
                sticker_premium_bps,
                stickers: sticker_previews_for_legal_instance(world, rank.instance),
                value_cents: rank.display_value_cents,
                owner: rank.owner.to_owner(),
            }
        })
        .collect();

    let mut collector_entries: Vec<HallCollectorEntry> = Vec::new();
    let public_profiles = world
        .profiles
        .iter()
        .filter(|profile| !profile.retired)
        .count();
    for profile in &world.profiles {
        if profile.retired {
            continue;
        }
        let Some(accum) = collectors.get(&profile.id) else {
            continue;
        };
        if accum.distinct_skus.is_empty() {
            continue;
        }
        let (started_collections, completed_collections) =
            index.collection_progress_for_bases(&accum.owned_bases);
        let score = collector_score(
            accum.distinct_skus.len(),
            accum.owned_instances,
            completed_collections,
        );
        let (division_id, division_name) = profile_division(world, &profile.id);
        collector_entries.push(HallCollectorEntry {
            rank: 0,
            profile_id: profile.id.clone(),
            name: profile.name.clone(),
            avatar: AvatarDto {
                initials: profile.avatar.initials.clone(),
                color: profile.avatar.color.clone(),
            },
            difficulty: profile.difficulty.as_str().to_string(),
            collector_score: score,
            owned_instances: accum.owned_instances,
            distinct_skus: accum.distinct_skus.len(),
            stack_units: accum.stack_units,
            started_collections,
            completed_collections,
            titles: profile_titles(world, &profile.titles),
            division_id,
            division_name,
        });
    }
    collector_entries.sort_by(|a, b| {
        b.collector_score
            .cmp(&a.collector_score)
            .then_with(|| b.owned_instances.cmp(&a.owned_instances))
            .then_with(|| b.distinct_skus.cmp(&a.distinct_skus))
            .then_with(|| b.stack_units.cmp(&a.stack_units))
            .then_with(|| a.profile_id.cmp(&b.profile_id))
    });
    let public_collectors = collector_entries.len();
    for (index, entry) in collector_entries.iter_mut().enumerate() {
        entry.rank = index + 1;
    }
    let viewer = viewer_id.and_then(|viewer_id| {
        let profile = world.profile(viewer_id)?;
        if profile.retired {
            return None;
        }
        let rank = collector_entries
            .iter()
            .position(|entry| entry.profile_id == viewer_id)
            .map(|pos| pos + 1);
        let row = rank.and_then(|rank| collector_entries.get(rank.saturating_sub(1)));
        let listed = rank.is_some_and(|rank| rank <= limit);
        Some(HallViewer {
            profile_id: profile.id.clone(),
            name: profile.name.clone(),
            avatar: AvatarDto {
                initials: profile.avatar.initials.clone(),
                color: profile.avatar.color.clone(),
            },
            collector_score: row.map_or(0, |entry| entry.collector_score),
            owned_instances: row.map_or(0, |entry| entry.owned_instances),
            distinct_skus: row.map_or(0, |entry| entry.distinct_skus),
            stack_units: row.map_or(0, |entry| entry.stack_units),
            completed_collections: row.map_or(0, |entry| entry.completed_collections),
            rank,
            listed,
        })
    });
    collector_entries.truncate(limit);

    let (best_float_percentile_bps, best_float_micro) = best_float.map_or((None, None), |best| {
        (Some(best.percentile_bps), Some(best.float_micro))
    });
    HallSnapshot {
        float_museum,
        top_crafts,
        top_collectors: collector_entries,
        stats: HallStats {
            public_instances,
            public_stacks,
            public_owners: public_owners.len(),
            public_profiles,
            public_collectors,
            sticker_instances,
            best_float_percentile_bps,
            best_float_micro,
            top_value_cents,
        },
        viewer,
        revision: world.revision,
        world_time_ms: world.world_time_ms,
    }
}

fn assemble_response(index: &CatalogIndex, snapshot: HallSnapshot) -> HallOfFameResponse {
    let float_museum = snapshot
        .float_museum
        .into_iter()
        .enumerate()
        .filter_map(|(position, entry)| float_entry(index, position + 1, entry))
        .collect();
    let top_crafts = snapshot
        .top_crafts
        .into_iter()
        .enumerate()
        .filter_map(|(position, entry)| craft_entry(index, position + 1, entry))
        .collect();
    HallOfFameResponse {
        float_museum,
        top_crafts,
        top_collectors: snapshot.top_collectors,
        stats: snapshot.stats,
        viewer: snapshot.viewer,
        revision: snapshot.revision,
        world_time_ms: snapshot.world_time_ms,
    }
}

/// `GET /api/hall-of-fame` — public Hall of Fame / Float Museum read model
/// with optional active-session viewer standing.
///
/// Query `limit` is an integer from `1` to `25` (default `10`). Responses are
/// cacheable with a strong conditional `ETag`; optional-session responses use
/// `private, no-cache` and `Vary: Cookie`, anonymous responses are public.
///
/// # Errors
///
/// Returns `400 invalid_request` for a malformed or out-of-range `limit`.
pub async fn get_hall_of_fame(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Response, ApiError> {
    let limit = parse_limit(&query)?;
    let index = state.catalog_lookup();
    let (cache, snapshot) = {
        let world = state.world.lock().await;
        let viewer = optional_viewer(&state, &headers, &world);
        let etag = EtagBuilder::new("hall_of_fame")
            .field("catalog_version", state.catalog.catalog_version.as_str())
            .field("content_version", state.content.content_version.as_str())
            .field("world_revision", world.revision.to_string())
            .field("world_time_ms", world.world_time_ms.to_string())
            .field("limit", limit.to_string())
            .opt_field("viewer", viewer.clone())
            .finish();
        let cache = CacheMeta::optional_viewer(etag, viewer.is_some());
        if let Some(response) = not_modified(&headers, &cache) {
            return Ok(response);
        }
        state.record_read_model_build();
        let snapshot = collect_snapshot(index, &world, limit, viewer.as_deref());
        (cache, snapshot)
    };
    let model = assemble_response(index, snapshot);
    Ok(with_cache_headers(Json(model).into_response(), &cache))
}
