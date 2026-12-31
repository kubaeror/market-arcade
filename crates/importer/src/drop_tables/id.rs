use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use crate::model::{BaseItem, DropEntry, Sku, rarity_tier};
use crate::source::{SourceCrate, SourceCrateItem};

use super::RARE_SPECIAL_BPS;
use super::shared::{
    expected_base_types, make_entry, pick_stackable, pick_variant, sort_entries, stat_trak_sku_for,
};
use super::weights::{
    allocate_group_bps, allocate_uniform, case_group_weight, generic_group_weight,
};

fn collect_groups_by_id<'a, 'b, I>(
    container_id: &str,
    kind: &str,
    items: I,
    bases_by_id: &'a BTreeMap<&'a str, &'a BaseItem>,
) -> Result<BTreeMap<String, Vec<&'a BaseItem>>>
where
    I: IntoIterator<Item = &'b SourceCrateItem>,
{
    let Some(expected) = expected_base_types(kind) else {
        bail!("unsupported container kind `{kind}`");
    };
    let mut grouped: BTreeMap<String, BTreeMap<&'a str, &'a BaseItem>> = BTreeMap::new();
    for item in items {
        let base = bases_by_id.get(item.id.as_str()).with_context(|| {
            format!(
                "container `{container_id}` outcome references unknown source item `{}`",
                item.id
            )
        })?;
        if !expected.contains(&base.item_type.as_str()) {
            bail!(
                "container `{container_id}` outcome `{}` has type `{}`, expected {}",
                item.id,
                base.item_type,
                expected.join("/")
            );
        }
        grouped
            .entry(base.rarity.clone())
            .or_default()
            .insert(base.id.as_str(), base);
    }
    Ok(grouped
        .into_iter()
        .map(|(rarity, map)| {
            let mut bases: Vec<&BaseItem> = map.into_values().collect();
            bases.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
            (rarity, bases)
        })
        .collect())
}

pub(super) fn build_case_table_by_id<'a>(
    krate: &SourceCrate,
    bases_by_id: &'a BTreeMap<&'a str, &'a BaseItem>,
    skus: &[Sku],
) -> Result<Vec<DropEntry>> {
    let normal_groups = collect_groups_by_id(&krate.id, "case", &krate.contains, bases_by_id)?;
    if normal_groups.is_empty() {
        bail!("case `{}` has no regular drop outcomes", krate.name);
    }
    let mut rare_map: BTreeMap<&'a str, &'a BaseItem> = BTreeMap::new();
    for item in &krate.contains_rare {
        let base = bases_by_id.get(item.id.as_str()).with_context(|| {
            format!(
                "case `{}` rare outcome references unknown source item `{}`",
                krate.name, item.id
            )
        })?;
        if base.item_type != "skin" || !matches!(base.category.as_str(), "knives" | "gloves") {
            bail!(
                "case `{}` rare outcome `{}` is not a knife/glove skin",
                krate.name,
                item.id
            );
        }
        rare_map.insert(base.id.as_str(), base);
    }
    let mut rare_bases: Vec<&BaseItem> = rare_map.into_values().collect();
    rare_bases.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    let rare_count = i64::try_from(rare_bases.len()).context("rare outcome count overflow")?;
    if rare_count >= 10_000 {
        bail!("case `{}` has too many rare outcomes", krate.name);
    }
    let rare_bps = if rare_bases.is_empty() {
        0
    } else {
        RARE_SPECIAL_BPS.max(rare_count)
    };
    let normal_total = 10_000 - rare_bps;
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
    let counts: Vec<usize> = group_keys
        .iter()
        .map(|group| normal_groups.get(group).map_or(0, Vec::len))
        .collect();
    let group_bps = allocate_group_bps(&weights, &counts, normal_total)?;
    let mut entries = Vec::new();
    for ((group, &bps), count) in group_keys.iter().zip(&group_bps).zip(&counts) {
        let bases = normal_groups
            .get(group)
            .with_context(|| format!("missing group `{group}`"))?;
        let splits = allocate_uniform(bps, *count)?;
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
        let splits = allocate_uniform(rare_bps, rare_bases.len())?;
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

pub(super) fn build_other_table_by_id<'a>(
    krate: &SourceCrate,
    kind: &str,
    bases_by_id: &'a BTreeMap<&'a str, &'a BaseItem>,
    skus: &[Sku],
) -> Result<Vec<DropEntry>> {
    let groups = collect_groups_by_id(
        &krate.id,
        kind,
        krate.contains.iter().chain(krate.contains_rare.iter()),
        bases_by_id,
    )?;
    if groups.is_empty() {
        bail!("container `{}` has no drop outcomes", krate.name);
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
    let counts: Vec<usize> = group_keys
        .iter()
        .map(|group| groups.get(group).map_or(0, Vec::len))
        .collect();
    let group_bps = allocate_group_bps(&weights, &counts, 10_000)?;
    let expected_edition = if matches!(kind, "souvenir_package" | "souvenir_highlight") {
        "souvenir"
    } else {
        "normal"
    };
    let mut entries = Vec::new();
    for ((group, &bps), count) in group_keys.iter().zip(&group_bps).zip(&counts) {
        let bases = groups
            .get(group)
            .with_context(|| format!("missing group `{group}`"))?;
        let splits = allocate_uniform(bps, *count)?;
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
