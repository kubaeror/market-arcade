//! Stackable base-item builders: stickers, charms, agents, music kits, pins,
//! patches, graffiti, containers, keys and collectibles.

use std::collections::BTreeMap;

use anyhow::Result;

use crate::model::{BaseItem, Collection, Sku};
use crate::pricing::{liquidity_tier, stackable_seed_price_cents};
use crate::source::{
    SourceAgent, SourceCollectible, SourceCrate, SourceGraffiti, SourceKey, SourceKeychain,
    SourceMusicKit, SourceNamed, SourcePatch, SourceSticker,
};
use crate::text::plain_description;

use super::items::record_rarity;

fn normalize_kind(raw: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        cleaned.push(if ch.is_ascii_alphanumeric() {
            ch.to_ascii_lowercase()
        } else {
            '_'
        });
    }
    let trimmed = cleaned.trim_matches('_').to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Stickers with no crate/capsule source that belong to a tournament exist
/// only as factory-applied Souvenir package stickers.
pub(super) fn is_souvenir_only(sticker: &SourceSticker) -> bool {
    sticker.crates.is_empty() && sticker.tournament.is_some()
}

fn collectible_kind(item: &SourceCollectible) -> Option<String> {
    if let Some(kind) = &item.collectible_type
        && let Some(normalized) = normalize_kind(kind)
    {
        return Some(normalized);
    }
    item.name
        .to_ascii_lowercase()
        .contains("coin")
        .then(|| "coin".to_owned())
}

fn record_collection(
    collections: &mut BTreeMap<String, Collection>,
    source: Option<&SourceNamed>,
) -> Option<String> {
    source.map(|collection| {
        collections
            .entry(collection.id.clone())
            .or_insert_with(|| Collection {
                id: collection.id.clone(),
                name: collection.name.clone(),
                release_date: None,
                contains_base_ids: Vec::new(),
            });
        collection.id.clone()
    })
}

fn stackable_sku(
    base: &BaseItem,
    sku_id: String,
    price_cents: i64,
    liquidity: &str,
    market_hash_name: Option<String>,
) -> Sku {
    Sku {
        id: sku_id,
        base_id: base.id.clone(),
        kind: "stackable".to_owned(),
        category: base.category.clone(),
        rarity: base.rarity.clone(),
        wear: None,
        wear_name: None,
        edition: None,
        min_float_micro: None,
        max_float_micro: None,
        display_name: base.name.clone(),
        market_hash_name,
        image: "placeholder-item.svg".to_owned(),
        seed_price_cents: price_cents,
        liquidity_tier: liquidity.to_owned(),
        tags: vec![
            base.category.clone(),
            base.rarity.clone(),
            "stackable".to_owned(),
        ],
        stackable: true,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
        phase: None,
    }
}

struct StackableInput<'a> {
    id: &'a str,
    name: &'a str,
    item_type: &'a str,
    kind: Option<String>,
    category: &'a str,
    description: Option<&'a str>,
    collection: Option<String>,
    market_hash_name: Option<String>,
}

fn build_stackable_base(
    input: StackableInput<'_>,
    rarity: &crate::source::SourceRarity,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    record_rarity(rarities, rarity)?;
    let base = BaseItem {
        id: input.id.to_owned(),
        name: input.name.to_owned(),
        item_type: input.item_type.to_owned(),
        weapon: None,
        kind: input.kind,
        category: input.category.to_owned(),
        rarity: rarity.id.clone(),
        collection: input.collection,
        collections: Vec::new(),
        image: "placeholder-item.svg".to_owned(),
        description: plain_description(input.description),
        min_float_micro: None,
        max_float_micro: None,
        wear_available: Vec::new(),
        editions_available: Vec::new(),
        stackable: true,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
        pattern: None,
        phase: None,
        souvenir_only: false,
    };
    let sku_id = format!("{}_stack", base.id);
    let price =
        stackable_seed_price_cents(input.category, base.kind.as_deref(), &base.rarity, &sku_id);
    let sku = stackable_sku(
        &base,
        sku_id,
        price,
        liquidity_tier(input.category, &rarity.id, base.kind.as_deref()),
        input.market_hash_name,
    );
    Ok((base, sku))
}

/// Builds a stackable sticker base item and SKU.
pub(super) fn build_sticker(
    sticker: &SourceSticker,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    let (mut base, mut sku) = build_stackable_base(
        StackableInput {
            id: &sticker.id,
            name: &sticker.name,
            item_type: "sticker",
            kind: None,
            category: "stickers",
            description: sticker.description.as_deref(),
            collection: None,
            market_hash_name: sticker.market_hash_name.clone(),
        },
        &sticker.rarity,
        rarities,
    )?;
    mark_souvenir_only(sticker, &mut base, &mut sku);
    Ok((base, sku))
}

fn mark_souvenir_only(sticker: &SourceSticker, base: &mut BaseItem, sku: &mut Sku) {
    let souvenir_only = is_souvenir_only(sticker);
    base.souvenir_only = souvenir_only;
    if souvenir_only {
        sku.tags.push("souvenir_only".to_owned());
    }
}

/// Builds a stackable sticker base item and SKU preserving full source
/// taxonomy (type kind plus type/effect/tournament/team tags).
pub(super) fn build_sticker_full(
    sticker: &SourceSticker,
    rarities: &mut BTreeMap<String, (String, String)>,
    collections: &mut BTreeMap<String, Collection>,
) -> Result<(BaseItem, Sku)> {
    let collection = record_collection(collections, sticker.collections.first());
    let normalized_type = sticker.sticker_type.as_deref().and_then(normalize_kind);
    let normalized_effect = sticker.effect.as_deref().and_then(normalize_kind);
    let kind = normalized_type
        .clone()
        .or_else(|| normalized_effect.clone());
    let (mut base, mut sku) = build_stackable_base(
        StackableInput {
            id: &sticker.id,
            name: &sticker.name,
            item_type: "sticker",
            kind,
            category: "stickers",
            description: sticker.description.as_deref(),
            collection,
            market_hash_name: sticker.market_hash_name.clone(),
        },
        &sticker.rarity,
        rarities,
    )?;
    mark_souvenir_only(sticker, &mut base, &mut sku);
    if let Some(sticker_type) = normalized_type {
        sku.tags.push(format!("sticker_type:{sticker_type}"));
    }
    if let Some(effect) = normalized_effect {
        sku.tags.push(format!("effect:{effect}"));
    }
    if let Some(tournament) = sticker
        .tournament
        .as_ref()
        .and_then(|value| normalize_kind(&value.name))
    {
        sku.tags.push(format!("tournament:{tournament}"));
    }
    if let Some(team) = sticker
        .team
        .as_ref()
        .and_then(|value| normalize_kind(&value.name))
    {
        sku.tags.push(format!("team:{team}"));
    }
    Ok((base, sku))
}

/// Builds a stackable charm base item and SKU.
pub(super) fn build_charm(
    item: &SourceKeychain,
    rarities: &mut BTreeMap<String, (String, String)>,
    collections: &mut BTreeMap<String, Collection>,
) -> Result<(BaseItem, Sku)> {
    let collection = record_collection(collections, item.collections.first());
    build_stackable_base(
        StackableInput {
            id: &item.id,
            name: &item.name,
            item_type: "charm",
            kind: Some("charm".to_owned()),
            category: "charms",
            description: item.description.as_deref(),
            collection,
            market_hash_name: item.market_hash_name.clone(),
        },
        &item.rarity,
        rarities,
    )
}

/// Builds a stackable agent base item and SKU.
pub(super) fn build_agent(
    item: &SourceAgent,
    rarities: &mut BTreeMap<String, (String, String)>,
    collections: &mut BTreeMap<String, Collection>,
) -> Result<(BaseItem, Sku)> {
    let collection = record_collection(collections, item.collections.first());
    let kind = item
        .team
        .as_ref()
        .and_then(|team| normalize_kind(&team.name))
        .or_else(|| Some("agent".to_owned()));
    build_stackable_base(
        StackableInput {
            id: &item.id,
            name: &item.name,
            item_type: "agent",
            kind,
            category: "agents",
            description: item.description.as_deref(),
            collection,
            market_hash_name: item.market_hash_name.clone(),
        },
        &item.rarity,
        rarities,
    )
}

/// Builds a stackable music kit base item and SKU.
pub(super) fn build_music_kit(
    item: &SourceMusicKit,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    let kind = if item.name.starts_with("StatTrak") {
        "stattrak"
    } else {
        "standard"
    };
    build_stackable_base(
        StackableInput {
            id: &item.id,
            name: &item.name,
            item_type: "music_kit",
            kind: Some(kind.to_owned()),
            category: "music_kits",
            description: item.description.as_deref(),
            collection: None,
            market_hash_name: item.market_hash_name.clone(),
        },
        &item.rarity,
        rarities,
    )
}

/// Builds a stackable pin base item and SKU from a collectible source entry.
pub(super) fn build_pin(
    item: &SourceCollectible,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    build_stackable_base(
        StackableInput {
            id: &item.id,
            name: &item.name,
            item_type: "pin",
            kind: Some("pin".to_owned()),
            category: "pins",
            description: item.description.as_deref(),
            collection: None,
            market_hash_name: item.market_hash_name.clone(),
        },
        &item.rarity,
        rarities,
    )
}

/// Builds a stackable patch base item and SKU.
pub(super) fn build_patch(
    item: &SourcePatch,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    build_stackable_base(
        StackableInput {
            id: &item.id,
            name: &item.name,
            item_type: "patch",
            kind: Some("patch".to_owned()),
            category: "patches",
            description: item.description.as_deref(),
            collection: None,
            market_hash_name: item.market_hash_name.clone(),
        },
        &item.rarity,
        rarities,
    )
}

/// Builds a stackable sealed graffiti base item and SKU.
pub(super) fn build_graffiti(
    item: &SourceGraffiti,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    build_stackable_base(
        StackableInput {
            id: &item.id,
            name: &item.name,
            item_type: "graffiti",
            kind: Some("graffiti".to_owned()),
            category: "graffiti",
            description: item.description.as_deref(),
            collection: None,
            market_hash_name: item.market_hash_name.clone(),
        },
        &item.rarity,
        rarities,
    )
}

/// Builds a stackable container base item and SKU (drop table is added later).
pub(super) fn build_container_base(
    krate: &SourceCrate,
    kind: &str,
    collection: Option<String>,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    build_stackable_base(
        StackableInput {
            id: &krate.id,
            name: &krate.name,
            item_type: "container",
            kind: Some(kind.to_owned()),
            category: "cases_capsules",
            description: krate.description.as_deref(),
            collection,
            market_hash_name: krate.market_hash_name.clone(),
        },
        &krate.rarity,
        rarities,
    )
}

/// Builds a stackable key base item and SKU.
pub(super) fn build_key(
    key: &SourceKey,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> (BaseItem, Sku) {
    rarities
        .entry("rarity_common".to_owned())
        .or_insert_with(|| ("Base Grade".to_owned(), "#b0c3d9".to_owned()));
    let base = BaseItem {
        id: key.id.clone(),
        name: key.name.clone(),
        item_type: "key".to_owned(),
        weapon: None,
        kind: None,
        category: "keys".to_owned(),
        rarity: "rarity_common".to_owned(),
        collection: None,
        collections: Vec::new(),
        image: "placeholder-item.svg".to_owned(),
        description: plain_description(key.description.as_deref()),
        min_float_micro: None,
        max_float_micro: None,
        wear_available: Vec::new(),
        editions_available: Vec::new(),
        stackable: true,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
        pattern: None,
        phase: None,
        souvenir_only: false,
    };
    let sku_id = format!("{}_stack", base.id);
    let price = stackable_seed_price_cents("keys", None, "rarity_common", &sku_id);
    let sku = stackable_sku(&base, sku_id, price, "high", key.market_hash_name.clone());
    (base, sku)
}

/// Builds a stackable collectible base item and SKU.
pub(super) fn build_collectible(
    item: &SourceCollectible,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    let kind = collectible_kind(item);
    build_stackable_base(
        StackableInput {
            id: &item.id,
            name: &item.name,
            item_type: "collectible",
            kind,
            category: "collectibles",
            description: item.description.as_deref(),
            collection: None,
            market_hash_name: item.market_hash_name.clone(),
        },
        &item.rarity,
        rarities,
    )
}
