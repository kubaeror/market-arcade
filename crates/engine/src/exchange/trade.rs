//! Rich CS.MONEY-style Trade inventory query: deterministic filters, facets,
//! sorting (including below-Steam discount ordering) and pagination over a
//! partner's available (and optionally locked) book.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::partners::{PartnerItemSide, partner_line_value_cents};
use super::state::PartnerRef;
use crate::items::stickers::{StickerPreview, sticker_previews_for_instance};
use crate::valuation::mul_div_sat;

/// Sort keys accepted by `GET /api/exchange/trade/items`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TradeSort {
    /// Premium / highest partner price first (CS.MONEY default).
    #[default]
    Default,
    /// Biggest discount versus the simulated Steam reference first.
    BelowSteam,
    /// Lowest percentage of the Steam reference first.
    PriceToSteamAsc,
    /// Partner price ascending.
    PriceAsc,
    /// Partner price descending.
    PriceDesc,
    /// Float ascending (stacks last).
    FloatAsc,
    /// Float descending (stacks last).
    FloatDesc,
    /// Most applied stickers first.
    StickersDesc,
}

impl TradeSort {
    /// Parses a canonical query sort key.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "default" => Some(Self::Default),
            "below_steam" => Some(Self::BelowSteam),
            "price_to_steam_asc" => Some(Self::PriceToSteamAsc),
            "price_asc" => Some(Self::PriceAsc),
            "price_desc" => Some(Self::PriceDesc),
            "float_asc" => Some(Self::FloatAsc),
            "float_desc" => Some(Self::FloatDesc),
            "stickers_desc" => Some(Self::StickersDesc),
            _ => None,
        }
    }

    /// Canonical query key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::BelowSteam => "below_steam",
            Self::PriceToSteamAsc => "price_to_steam_asc",
            Self::PriceAsc => "price_asc",
            Self::PriceDesc => "price_desc",
            Self::FloatAsc => "float_asc",
            Self::FloatDesc => "float_desc",
            Self::StickersDesc => "stickers_desc",
        }
    }
}

/// Normalized trade inventory query parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeQuery {
    /// Free-text search over name/base/SKU/collection.
    pub search: Option<String>,
    /// Category ids (OR semantics; a single `category` becomes a one-item list).
    pub categories: Vec<String>,
    /// Wear codes (`fn`, `mw`, `ft`, `ww`, `bs`) OR semantics.
    pub wears: Vec<String>,
    /// Edition codes (`normal`, `stattrak`, `souvenir`) OR semantics.
    pub editions: Vec<String>,
    /// Rarity id.
    pub rarity: Option<String>,
    /// Collection id.
    pub collection: Option<String>,
    /// Pattern tier key.
    pub pattern_tier: Option<String>,
    /// Minimum unit partner price in cents.
    pub min_price_cents: Option<i64>,
    /// Maximum unit partner price in cents.
    pub max_price_cents: Option<i64>,
    /// Minimum discount versus reference in bps.
    pub min_discount_bps: Option<i64>,
    /// Only items priced below the simulated Steam reference.
    pub only_below_steam: bool,
    /// Minimum float in micro-units.
    pub float_min_micro: Option<i64>,
    /// Maximum float in micro-units.
    pub float_max_micro: Option<i64>,
    /// Require at least one applied sticker.
    pub has_stickers: bool,
    /// Minimum applied sticker count (inclusive).
    pub min_stickers: Option<usize>,
    /// Exclude locked items (`lock=instant`).
    pub lock_instant_only: bool,
    /// Sort key.
    pub sort: TradeSort,
    /// 1-based page number.
    pub page: usize,
    /// Page size.
    pub per_page: usize,
}

impl Default for TradeQuery {
    fn default() -> Self {
        Self {
            search: None,
            categories: Vec::new(),
            wears: Vec::new(),
            editions: Vec::new(),
            rarity: None,
            collection: None,
            pattern_tier: None,
            min_price_cents: None,
            max_price_cents: None,
            min_discount_bps: None,
            only_below_steam: false,
            float_min_micro: None,
            float_max_micro: None,
            has_stickers: false,
            min_stickers: None,
            lock_instant_only: false,
            sort: TradeSort::Default,
            page: 1,
            per_page: 24,
        }
    }
}

/// One applied sticker preview in a trade card.
pub type TradeStickerPreview = StickerPreview;

/// Rich trade card row returned by the trade inventory query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeInventoryItem {
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Base item id.
    pub base_id: String,
    /// SKU id.
    pub sku: String,
    /// Units represented (1 for an instance, stack quantity for stacks).
    pub qty: u64,
    /// Display name.
    pub name: String,
    /// Base item name.
    pub base_name: String,
    /// Catalog image filename.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Category display name.
    pub category_name: String,
    /// Rarity id.
    pub rarity: String,
    /// Rarity display name.
    pub rarity_name: String,
    /// Rarity display color.
    pub rarity_color: String,
    /// Collection id when applicable.
    #[serde(default)]
    pub collection: Option<String>,
    /// Collection display name when applicable.
    #[serde(default)]
    pub collection_name: Option<String>,
    /// Wear code for unique instances.
    #[serde(default)]
    pub wear: Option<String>,
    /// Wear display name for unique instances.
    #[serde(default)]
    pub wear_name: Option<String>,
    /// Edition code (`normal`, `stattrak`, `souvenir`) for unique instances.
    #[serde(default)]
    pub edition: Option<String>,
    /// Pattern tier/label for unique instances.
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Float in micro-units for unique instances.
    #[serde(default)]
    pub float_micro: Option<i64>,
    /// Applied stickers (instances only, ordered by slot).
    #[serde(default)]
    pub stickers: Vec<TradeStickerPreview>,
    /// Number of applied stickers.
    pub sticker_count: usize,
    /// Fair value per unit in cents.
    pub fvm_cents: i64,
    /// Simulated Steam reference price per unit in cents.
    pub reference_price_cents: i64,
    /// What the profile pays per unit (`PartnerGives` valuation) in cents.
    pub partner_value_cents: i64,
    /// Discount versus reference in bps (positive = below reference).
    pub discount_vs_reference_bps: i64,
    /// Whether `partner_value_cents < reference_price_cents`.
    pub below_steam: bool,
    /// Game-time unlock timestamp for locked items.
    #[serde(default)]
    pub unlock_at_ms: Option<i64>,
    /// Whether the item is currently trade-locked (disabled for selection).
    pub locked: bool,
}

/// One facet bucket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeFacetCount {
    /// Facet id/key.
    pub id: String,
    /// Display label.
    pub name: String,
    /// Matching positions in the partner book.
    pub count: usize,
}

/// Facet summary for the trade filter rail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TradeFacets {
    /// Category facets.
    pub categories: Vec<TradeFacetCount>,
    /// Wear facets.
    pub wears: Vec<TradeFacetCount>,
    /// Edition facets.
    pub editions: Vec<TradeFacetCount>,
    /// Rarity facets.
    pub rarities: Vec<TradeFacetCount>,
    /// Collection facets.
    pub collections: Vec<TradeFacetCount>,
    /// Pattern tier facets.
    pub pattern_tiers: Vec<TradeFacetCount>,
    /// Number of positions priced below the simulated Steam reference.
    pub below_steam_count: usize,
}

/// Paginated result of a trade inventory query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeInventoryPage {
    /// Page items after filtering and sorting.
    pub items: Vec<TradeInventoryItem>,
    /// Total matching positions before pagination.
    pub total: usize,
    /// 1-based page number.
    pub page: usize,
    /// Effective page size.
    pub per_page: usize,
    /// Total pages (`>= 1`).
    pub total_pages: usize,
    /// Facets over the whole partner book.
    pub facets: TradeFacets,
}

fn wear_name(wear: &str) -> &str {
    match wear {
        "fn" => "Factory New",
        "mw" => "Minimal Wear",
        "ft" => "Field-Tested",
        "ww" => "Well-Worn",
        "bs" => "Battle-Scarred",
        other => other,
    }
}

fn edition_name(edition: &str) -> &str {
    match edition {
        "normal" => "Normal",
        "stattrak" => "StatTrak™",
        "souvenir" => "Souvenir",
        other => other,
    }
}

fn humanize_key(value: &str) -> String {
    let mut chars = value.replace('_', " ").trim().to_string();
    if let Some(first) = chars.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    chars
}

pub(super) fn trade_item_base(
    world: &crate::world::World,
    partner: &PartnerRef,
    viewer: Option<&str>,
    sku: &str,
    instance_id: Option<&str>,
) -> Option<TradeInventoryItem> {
    let meta = world.catalog.sku(sku)?;
    let base = world.catalog.base(&meta.base_id);
    let name = if meta.display_name.is_empty() {
        base.map_or_else(|| meta.base_id.clone(), |b| b.name.clone())
    } else {
        meta.display_name.clone()
    };
    let base_name = base.map_or_else(|| meta.base_id.clone(), |b| b.name.clone());
    let collection = meta
        .collection
        .clone()
        .or_else(|| base.and_then(|b| b.collection.clone()));
    let collection_name = collection
        .as_deref()
        .and_then(|id| world.catalog.collection_name(id))
        .map(str::to_string);
    let category_name = world
        .catalog
        .category_name(&meta.category)
        .unwrap_or(&meta.category)
        .to_string();
    let rarity_name = world
        .catalog
        .rarity_name(&meta.rarity)
        .unwrap_or(&meta.rarity)
        .to_string();
    let rarity_color = world
        .catalog
        .rarity_color(&meta.rarity)
        .unwrap_or("#8b8b8b")
        .to_string();
    let reference = world
        .quote(sku, viewer)
        .ok()
        .map(|quote| quote.reference_price_cents)
        .filter(|value| *value > 0)
        .unwrap_or_else(|| meta.seed_price_cents.max(1))
        .max(1);
    let partner_value_cents = partner_line_value_cents(
        world,
        partner.model,
        sku,
        instance_id,
        1,
        PartnerItemSide::PartnerGives,
    )
    .max(1);
    let discount_vs_reference_bps = mul_div_sat(
        reference.saturating_sub(partner_value_cents),
        10_000,
        reference,
    );
    Some(TradeInventoryItem {
        kind: String::new(),
        instance_id: instance_id.map(str::to_string),
        base_id: meta.base_id.clone(),
        sku: sku.to_string(),
        qty: 1,
        name,
        base_name,
        image: meta.image.clone(),
        category: meta.category.clone(),
        category_name,
        rarity: meta.rarity.clone(),
        rarity_name,
        rarity_color,
        collection,
        collection_name,
        wear: meta.wear.clone(),
        wear_name: meta.wear.as_deref().map(wear_name).map(str::to_string),
        edition: meta.edition.clone(),
        pattern_tier: None,
        float_micro: None,
        stickers: Vec::new(),
        sticker_count: 0,
        fvm_cents: world.venue_unit_fvm_cents(sku, instance_id).max(1),
        reference_price_cents: reference,
        partner_value_cents,
        discount_vs_reference_bps,
        below_steam: partner_value_cents < reference,
        unlock_at_ms: None,
        locked: false,
    })
}

fn collect_trade_items(
    world: &crate::world::World,
    partner: &PartnerRef,
    viewer: Option<&str>,
    include_locked: bool,
) -> Vec<TradeInventoryItem> {
    let now = world.world_time_ms;
    let mut items = Vec::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id != partner.actor_id || instance.is_escrowed() {
            continue;
        }
        let locked = instance.is_locked(now);
        if locked && !include_locked {
            continue;
        }
        let Some(mut item) =
            trade_item_base(world, partner, viewer, &instance.sku, Some(&instance.id))
        else {
            continue;
        };
        item.kind = "instance".to_string();
        item.pattern_tier = instance.pattern_tier.clone();
        item.float_micro = Some(instance.float_micro);
        item.wear = instance.wear.clone().or(item.wear);
        item.wear_name = item.wear.as_deref().map(wear_name).map(str::to_string);
        item.edition = instance.edition.clone().or(item.edition);
        item.stickers = sticker_previews_for_instance(world, &instance.stickers);
        item.sticker_count = instance.stickers.len();
        item.locked = locked;
        item.unlock_at_ms = if locked { instance.unlock_at_ms } else { None };
        if locked {
            item.qty = 1;
        }
        items.push(item);
    }
    let mut stacks = std::collections::BTreeMap::<String, u64>::new();
    for stack in world.inventory.stacks.values() {
        if stack.owner_id == partner.actor_id
            && stack.qty > 0
            && !stack.is_locked(now)
            && !stack.is_collateral()
        {
            *stacks.entry(stack.sku.clone()).or_insert(0) += stack.qty;
        }
    }
    for (sku, qty) in stacks {
        let Some(mut item) = trade_item_base(world, partner, viewer, &sku, None) else {
            continue;
        };
        item.kind = "stack".to_string();
        item.qty = qty;
        item.stickers.clear();
        item.sticker_count = 0;
        items.push(item);
    }
    items
}

fn sorted_facet(
    map: std::collections::BTreeMap<String, (String, usize)>,
    order: &[&str],
) -> Vec<TradeFacetCount> {
    let mut entries: Vec<TradeFacetCount> = map
        .into_iter()
        .map(|(id, (name, count))| TradeFacetCount { id, name, count })
        .collect();
    entries.sort_by(|a, b| {
        let oa = order
            .iter()
            .position(|id| *id == a.id)
            .unwrap_or(usize::MAX);
        let ob = order
            .iter()
            .position(|id| *id == b.id)
            .unwrap_or(usize::MAX);
        oa.cmp(&ob)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    entries
}

fn build_facets(items: &[TradeInventoryItem]) -> TradeFacets {
    const CATEGORY_ORDER: [&str; 10] = [
        "knives",
        "gloves",
        "pistols",
        "rifles",
        "smgs",
        "stickers",
        "cases_capsules",
        "heavy",
        "keys",
        "collectibles",
    ];
    const WEAR_ORDER: [&str; 5] = ["fn", "mw", "ft", "ww", "bs"];
    const EDITION_ORDER: [&str; 3] = ["normal", "stattrak", "souvenir"];
    const RARITY_ORDER: [&str; 13] = [
        "rarity_common",
        "rarity_common_weapon",
        "rarity_uncommon_weapon",
        "rarity_rare",
        "rarity_rare_weapon",
        "rarity_mythical",
        "rarity_mythical_weapon",
        "rarity_legendary",
        "rarity_legendary_weapon",
        "rarity_ancient",
        "rarity_ancient_weapon",
        "rarity_contraband",
        "rarity_contraband_weapon",
    ];
    let mut categories = std::collections::BTreeMap::new();
    let mut wears = std::collections::BTreeMap::new();
    let mut editions = std::collections::BTreeMap::new();
    let mut rarities = std::collections::BTreeMap::new();
    let mut collections = std::collections::BTreeMap::new();
    let mut pattern_tiers = std::collections::BTreeMap::new();
    let mut below_steam_count = 0usize;
    for item in items {
        if item.below_steam {
            below_steam_count += 1;
        }
        let category = categories
            .entry(item.category.clone())
            .or_insert_with(|| (item.category_name.clone(), 0usize));
        category.1 += 1;
        if let Some(wear) = &item.wear {
            let entry = wears
                .entry(wear.clone())
                .or_insert_with(|| (wear_name(wear).to_string(), 0usize));
            entry.1 += 1;
        }
        if let Some(edition) = &item.edition {
            let entry = editions
                .entry(edition.clone())
                .or_insert_with(|| (edition_name(edition).to_string(), 0usize));
            entry.1 += 1;
        }
        let rarity = rarities
            .entry(item.rarity.clone())
            .or_insert_with(|| (item.rarity_name.clone(), 0usize));
        rarity.1 += 1;
        if let Some(collection) = &item.collection {
            let entry = collections.entry(collection.clone()).or_insert_with(|| {
                (
                    item.collection_name
                        .clone()
                        .unwrap_or_else(|| collection.clone()),
                    0usize,
                )
            });
            entry.1 += 1;
        }
        if let Some(tier) = &item.pattern_tier {
            let entry = pattern_tiers
                .entry(tier.clone())
                .or_insert_with(|| (humanize_key(tier), 0usize));
            entry.1 += 1;
        }
    }
    TradeFacets {
        categories: sorted_facet(categories, &CATEGORY_ORDER),
        wears: sorted_facet(wears, &WEAR_ORDER),
        editions: sorted_facet(editions, &EDITION_ORDER),
        rarities: sorted_facet(rarities, &RARITY_ORDER),
        collections: sorted_facet(collections, &[]),
        pattern_tiers: sorted_facet(pattern_tiers, &[]),
        below_steam_count,
    }
}

fn matches_query(item: &TradeInventoryItem, query: &TradeQuery) -> bool {
    if query.lock_instant_only && item.locked {
        return false;
    }
    if !query.categories.is_empty() && !query.categories.iter().any(|c| c == &item.category) {
        return false;
    }
    if !query.wears.is_empty()
        && !item
            .wear
            .as_deref()
            .is_some_and(|wear| query.wears.iter().any(|w| w == wear))
    {
        return false;
    }
    if !query.editions.is_empty()
        && !item
            .edition
            .as_deref()
            .is_some_and(|edition| query.editions.iter().any(|e| e == edition))
    {
        return false;
    }
    if let Some(rarity) = &query.rarity
        && &item.rarity != rarity
    {
        return false;
    }
    if let Some(collection) = &query.collection
        && item.collection.as_deref() != Some(collection.as_str())
    {
        return false;
    }
    if let Some(tier) = &query.pattern_tier
        && item.pattern_tier.as_deref() != Some(tier.as_str())
    {
        return false;
    }
    if let Some(min_price) = query.min_price_cents
        && item.partner_value_cents < min_price
    {
        return false;
    }
    if let Some(max_price) = query.max_price_cents
        && item.partner_value_cents > max_price
    {
        return false;
    }
    if let Some(min_discount) = query.min_discount_bps
        && item.discount_vs_reference_bps < min_discount
    {
        return false;
    }
    if query.only_below_steam && !item.below_steam {
        return false;
    }
    if let Some(min_float) = query.float_min_micro
        && item.float_micro.is_none_or(|value| value < min_float)
    {
        return false;
    }
    if let Some(max_float) = query.float_max_micro
        && item.float_micro.is_none_or(|value| value > max_float)
    {
        return false;
    }
    if query.has_stickers && item.sticker_count == 0 {
        return false;
    }
    if let Some(min_stickers) = query.min_stickers
        && item.sticker_count < min_stickers
    {
        return false;
    }
    if let Some(search) = &query.search {
        let haystack = format!(
            "{} {} {} {} {}",
            item.name,
            item.base_name,
            item.sku,
            item.collection.as_deref().unwrap_or(""),
            item.collection_name.as_deref().unwrap_or("")
        )
        .to_lowercase();
        if !haystack.contains(search) {
            return false;
        }
    }
    true
}

fn tie_break(a: &TradeInventoryItem, b: &TradeInventoryItem) -> Ordering {
    a.sku
        .cmp(&b.sku)
        .then_with(|| a.instance_id.cmp(&b.instance_id))
        .then_with(|| a.kind.cmp(&b.kind))
}

fn ratio_cmp(a: &TradeInventoryItem, b: &TradeInventoryItem) -> Ordering {
    let left = i128::from(a.partner_value_cents) * i128::from(b.reference_price_cents.max(1));
    let right = i128::from(b.partner_value_cents) * i128::from(a.reference_price_cents.max(1));
    left.cmp(&right)
}

fn sort_items(items: &mut [TradeInventoryItem], sort: TradeSort) {
    items.sort_by(|a, b| {
        let ord = match sort {
            TradeSort::Default => b
                .partner_value_cents
                .cmp(&a.partner_value_cents)
                .then_with(|| b.reference_price_cents.cmp(&a.reference_price_cents)),
            TradeSort::BelowSteam => b
                .discount_vs_reference_bps
                .cmp(&a.discount_vs_reference_bps)
                .then_with(|| a.partner_value_cents.cmp(&b.partner_value_cents)),
            TradeSort::PriceToSteamAsc => ratio_cmp(a, b).then_with(|| {
                b.discount_vs_reference_bps
                    .cmp(&a.discount_vs_reference_bps)
            }),
            TradeSort::PriceAsc => a.partner_value_cents.cmp(&b.partner_value_cents),
            TradeSort::PriceDesc => b.partner_value_cents.cmp(&a.partner_value_cents),
            TradeSort::FloatAsc => match (a.float_micro, b.float_micro) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            TradeSort::FloatDesc => match (a.float_micro, b.float_micro) {
                (Some(x), Some(y)) => y.cmp(&x),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            TradeSort::StickersDesc => b
                .sticker_count
                .cmp(&a.sticker_count)
                .then_with(|| b.partner_value_cents.cmp(&a.partner_value_cents)),
        };
        ord.then_with(|| tie_break(a, b))
    });
}

/// Queries a partner's trade inventory with filters, facets, deterministic
/// sorting and pagination. Locked items are included only when
/// `query.lock_instant_only` is false; callers must keep them unselectable.
#[must_use]
pub fn query_trade_inventory(
    world: &crate::world::World,
    partner: &PartnerRef,
    viewer: Option<&str>,
    query: &TradeQuery,
) -> TradeInventoryPage {
    let all_items = collect_trade_items(world, partner, viewer, true);
    let facets = build_facets(&all_items);
    let page = query.page.max(1);
    let per_page = query.per_page.clamp(1, 60);
    let mut items: Vec<TradeInventoryItem> = all_items
        .into_iter()
        .filter(|item| matches_query(item, query))
        .collect();
    sort_items(&mut items, query.sort);
    let total = items.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let start = (page - 1).saturating_mul(per_page);
    let page_items = items.into_iter().skip(start).take(per_page).collect();
    TradeInventoryPage {
        items: page_items,
        total,
        page,
        per_page,
        total_pages,
        facets,
    }
}

/// Builds rich trade cards for a partner without pagination (used by tests
/// and compatibility enrichment of partner detail responses).
#[must_use]
pub fn trade_inventory_all(
    world: &crate::world::World,
    partner: &PartnerRef,
    viewer: Option<&str>,
) -> Vec<TradeInventoryItem> {
    collect_trade_items(world, partner, viewer, false)
}
