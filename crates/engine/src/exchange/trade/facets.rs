//! Trade inventory facet aggregation and display label helpers.

use super::types::{TradeFacetCount, TradeFacets, TradeInventoryItem};

pub(super) fn wear_name(wear: &str) -> &str {
    match wear {
        "fn" => "Factory New",
        "mw" => "Minimal Wear",
        "ft" => "Field-Tested",
        "ww" => "Well-Worn",
        "bs" => "Battle-Scarred",
        other => other,
    }
}

pub(super) fn edition_name(edition: &str) -> &str {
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

pub(super) fn build_facets(items: &[TradeInventoryItem]) -> TradeFacets {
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
