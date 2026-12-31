use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use crate::model::{BaseItem, DropEntry, Sku, rarity_tier};
use crate::source::{SourceCrate, SourceCrateItem};

use super::RARE_SPECIAL_BPS;
use super::shared::{
    expected_base_types, make_entry, pick_stackable, pick_variant, sort_entries, stat_trak_sku_for,
};
use super::weights::{
    allocate_uniform, case_group_weight, generic_group_weight, normalize_weights,
};

fn resolve_base<'a>(
    kind: &str,
    item_name: &str,
    bases_by_name: &'a BTreeMap<&str, &'a BaseItem>,
) -> Option<&'a BaseItem> {
    let expected = expected_base_types(kind)?;
    if let Some(base) = bases_by_name.get(item_name)
        && expected.contains(&base.item_type.as_str())
    {
        return Some(*base);
    }
    let prefix = match kind {
        "sticker_capsule" | "autograph_capsule" => Some("Sticker | "),
        "patch_capsule" => Some("Patch | "),
        "music_kit_box" => Some("Music Kit | "),
        "graffiti_box" => Some("Sealed Graffiti | "),
        _ => None,
    };
    if let Some(prefix) = prefix {
        let prefixed = format!("{prefix}{item_name}");
        if let Some(base) = bases_by_name.get(prefixed.as_str())
            && expected.contains(&base.item_type.as_str())
        {
            return Some(*base);
        }
    }
    None
}

fn collect_groups<'a>(
    kind: &str,
    items: &[SourceCrateItem],
    bases_by_name: &'a BTreeMap<&str, &'a BaseItem>,
) -> BTreeMap<String, Vec<&'a BaseItem>> {
    let mut grouped: BTreeMap<String, BTreeMap<&str, &BaseItem>> = BTreeMap::new();
    for item in items {
        let Some(base) = resolve_base(kind, &item.name, bases_by_name) else {
            continue;
        };
        grouped
            .entry(base.rarity.clone())
            .or_default()
            .insert(base.id.as_str(), base);
    }
    grouped
        .into_iter()
        .map(|(rarity, map)| {
            let mut bases: Vec<&BaseItem> = map.into_values().collect();
            bases.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
            (rarity, bases)
        })
        .collect()
}

pub(super) fn build_case_table(
    krate: &SourceCrate,
    bases_by_name: &BTreeMap<&str, &BaseItem>,
    skus: &[Sku],
) -> Result<Vec<DropEntry>> {
    let normal_groups = collect_groups("case", &krate.contains, bases_by_name);
    if normal_groups.is_empty() {
        bail!(
            "case `{}` has no curated regular drop outcomes; add its skins to SELECTED_SKINS",
            krate.name
        );
    }
    let mut rare_map: BTreeMap<&str, &BaseItem> = BTreeMap::new();
    for item in &krate.contains_rare {
        if let Some(base) = resolve_base("case", &item.name, bases_by_name)
            && matches!(base.category.as_str(), "knives" | "gloves")
        {
            rare_map.insert(base.id.as_str(), base);
        }
    }
    let mut rare_bases: Vec<&BaseItem> = rare_map.into_values().collect();
    rare_bases.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));

    let normal_total = if rare_bases.is_empty() {
        10_000
    } else {
        10_000 - RARE_SPECIAL_BPS
    };
    let mut group_keys: Vec<String> = normal_groups.keys().cloned().collect();
    group_keys.sort_by(|a, b| {
        rarity_tier(a)
            .unwrap_or(99)
            .cmp(&rarity_tier(b).unwrap_or(99))
            .then_with(|| a.cmp(b))
    });
    let weights: Vec<i64> = group_keys
        .iter()
        .map(|rarity| case_group_weight(rarity))
        .collect();
    let group_bps = normalize_weights(&weights, normal_total)?;
    let mut entries = Vec::new();
    for (group, &bps) in group_keys.iter().zip(&group_bps) {
        let bases = normal_groups
            .get(group)
            .with_context(|| format!("missing group `{group}`"))?;
        let splits = allocate_uniform(bps, bases.len())?;
        for (base, probability) in bases.iter().zip(splits) {
            let target = pick_variant(skus, &base.id, "normal").with_context(|| {
                format!(
                    "case `{}` target `{}` has no normal variant SKU",
                    krate.name, base.name
                )
            })?;
            let st = stat_trak_sku_for(skus, base, target);
            entries.push(make_entry(base, target, group, probability, false, st));
        }
    }
    if !rare_bases.is_empty() {
        let splits = allocate_uniform(RARE_SPECIAL_BPS, rare_bases.len())?;
        for (base, probability) in rare_bases.iter().zip(splits) {
            let target = pick_variant(skus, &base.id, "normal").with_context(|| {
                format!(
                    "case `{}` rare target `{}` has no normal variant SKU",
                    krate.name, base.name
                )
            })?;
            let st = stat_trak_sku_for(skus, base, target);
            entries.push(make_entry(
                base,
                target,
                "rare_special",
                probability,
                true,
                st,
            ));
        }
    }
    sort_entries(&mut entries);
    Ok(entries)
}

pub(super) fn build_other_table(
    krate: &SourceCrate,
    kind: &str,
    bases_by_name: &BTreeMap<&str, &BaseItem>,
    skus: &[Sku],
) -> Result<Vec<DropEntry>> {
    let groups = collect_groups(kind, &krate.contains, bases_by_name);
    if groups.is_empty() {
        bail!(
            "container `{}` has no curated drop outcomes; add its items to the selection",
            krate.name
        );
    }
    let mut group_keys: Vec<String> = groups.keys().cloned().collect();
    group_keys.sort_by(|a, b| {
        rarity_tier(a)
            .unwrap_or(99)
            .cmp(&rarity_tier(b).unwrap_or(99))
            .then_with(|| a.cmp(b))
    });
    let weights: Vec<i64> = group_keys
        .iter()
        .map(|rarity| generic_group_weight(rarity))
        .collect();
    let group_bps = normalize_weights(&weights, 10_000)?;
    let expected_edition = if matches!(kind, "souvenir_package" | "souvenir_highlight") {
        "souvenir"
    } else {
        "normal"
    };
    let mut entries = Vec::new();
    for (group, &bps) in group_keys.iter().zip(&group_bps) {
        let bases = groups
            .get(group)
            .with_context(|| format!("missing group `{group}`"))?;
        let splits = allocate_uniform(bps, bases.len())?;
        for (base, probability) in bases.iter().zip(splits) {
            let target = if base.stackable {
                pick_stackable(skus, &base.id)
            } else {
                pick_variant(skus, &base.id, expected_edition)
            }
            .with_context(|| {
                format!(
                    "container `{}` outcome `{}` has no eligible {expected_edition} SKU",
                    krate.name, base.name
                )
            })?;
            entries.push(make_entry(base, target, group, probability, false, None));
        }
    }
    sort_entries(&mut entries);
    Ok(entries)
}
