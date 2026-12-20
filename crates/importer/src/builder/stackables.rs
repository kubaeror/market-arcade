//! Stackable base-item builders: stickers, containers, keys and collectibles.

use std::collections::BTreeMap;

use anyhow::Result;

use crate::model::{BaseItem, Sku};
use crate::pricing::{liquidity_tier, stackable_seed_price_cents};
use crate::source::{SourceCollectible, SourceCrate, SourceKey, SourceSticker};
use crate::text::plain_description;

use super::items::record_rarity;

fn collectible_kind(item: &SourceCollectible) -> Option<String> {
    if let Some(kind) = &item.collectible_type {
        let mut cleaned = String::with_capacity(kind.len());
        for ch in kind.chars() {
            cleaned.push(if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            });
        }
        let trimmed = cleaned.trim_matches('_').to_owned();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    item.name
        .to_ascii_lowercase()
        .contains("coin")
        .then(|| "coin".to_owned())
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
    }
}

/// Builds a stackable sticker base item and SKU.
pub(super) fn build_sticker(
    sticker: &SourceSticker,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    record_rarity(rarities, &sticker.rarity)?;
    let base = BaseItem {
        id: sticker.id.clone(),
        name: sticker.name.clone(),
        item_type: "sticker".to_owned(),
        weapon: None,
        kind: None,
        category: "stickers".to_owned(),
        rarity: sticker.rarity.id.clone(),
        collection: None,
        image: "placeholder-item.svg".to_owned(),
        description: plain_description(sticker.description.as_deref()),
        min_float_micro: None,
        max_float_micro: None,
        wear_available: Vec::new(),
        editions_available: Vec::new(),
        stackable: true,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
    };
    let sku_id = format!("{}_stack", base.id);
    let price = stackable_seed_price_cents("stickers", None, &base.rarity, &sku_id);
    let sku = stackable_sku(
        &base,
        sku_id,
        price,
        liquidity_tier("stickers", &sticker.rarity.id, None),
        sticker.market_hash_name.clone(),
    );
    Ok((base, sku))
}

/// Builds a stackable container base item and SKU (drop table is added later).
pub(super) fn build_container_base(
    krate: &SourceCrate,
    kind: &str,
    collection: Option<String>,
    rarities: &mut BTreeMap<String, (String, String)>,
) -> Result<(BaseItem, Sku)> {
    record_rarity(rarities, &krate.rarity)?;
    let base = BaseItem {
        id: krate.id.clone(),
        name: krate.name.clone(),
        item_type: "container".to_owned(),
        weapon: None,
        kind: Some(kind.to_owned()),
        category: "cases_capsules".to_owned(),
        rarity: krate.rarity.id.clone(),
        collection,
        image: "placeholder-item.svg".to_owned(),
        description: plain_description(krate.description.as_deref()),
        min_float_micro: None,
        max_float_micro: None,
        wear_available: Vec::new(),
        editions_available: Vec::new(),
        stackable: true,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
    };
    let sku_id = format!("{}_stack", base.id);
    let price = stackable_seed_price_cents("cases_capsules", Some(kind), &base.rarity, &sku_id);
    let sku = stackable_sku(
        &base,
        sku_id,
        price,
        liquidity_tier("cases_capsules", &krate.rarity.id, Some(kind)),
        None,
    );
    Ok((base, sku))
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
        image: "placeholder-item.svg".to_owned(),
        description: plain_description(key.description.as_deref()),
        min_float_micro: None,
        max_float_micro: None,
        wear_available: Vec::new(),
        editions_available: Vec::new(),
        stackable: true,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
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
    record_rarity(rarities, &item.rarity)?;
    let kind = collectible_kind(item);
    let base = BaseItem {
        id: item.id.clone(),
        name: item.name.clone(),
        item_type: "collectible".to_owned(),
        weapon: None,
        kind: kind.clone(),
        category: "collectibles".to_owned(),
        rarity: item.rarity.id.clone(),
        collection: None,
        image: "placeholder-item.svg".to_owned(),
        description: plain_description(item.description.as_deref()),
        min_float_micro: None,
        max_float_micro: None,
        wear_available: Vec::new(),
        editions_available: Vec::new(),
        stackable: true,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
    };
    let sku_id = format!("{}_stack", base.id);
    let price = stackable_seed_price_cents("collectibles", kind.as_deref(), &base.rarity, &sku_id);
    let sku = stackable_sku(
        &base,
        sku_id,
        price,
        liquidity_tier("collectibles", &item.rarity.id, None),
        item.market_hash_name.clone(),
    );
    Ok((base, sku))
}
