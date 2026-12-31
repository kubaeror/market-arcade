use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use crate::model::{BaseItem, DropEntry, Sku, rarity_tier};
use crate::source::SourceCrate;

use super::shared::{make_entry, pick_stackable, pick_variant, sort_entries, stat_trak_sku_for};
use super::strategy::KeyStrategy;
use super::weights::{allocate_uniform, case_group_weight, generic_group_weight};

pub(super) fn build_case_table<'a>(
    strategy: KeyStrategy<'a>,
    krate: &SourceCrate,
    skus: &[Sku],
) -> Result<Vec<DropEntry>> {
    let normal_groups = strategy.case_groups(krate)?;
    if normal_groups.is_empty() {
        bail!("{}", strategy.case_empty_message(krate));
    }
    let mut rare_map: BTreeMap<&str, &BaseItem> = BTreeMap::new();
    for item in &krate.contains_rare {
        if let Some(base) = strategy.resolve_case_rare(krate, item)? {
            rare_map.insert(base.id.as_str(), base);
        }
    }
    let mut rare_bases: Vec<&BaseItem> = rare_map.into_values().collect();
    rare_bases.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));

    let rare_bps = strategy.rare_bps(krate, rare_bases.len())?;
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
    let group_bps = strategy.allocate_groups(&weights, &counts, normal_total)?;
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

pub(super) fn build_other_table<'a>(
    strategy: KeyStrategy<'a>,
    krate: &SourceCrate,
    kind: &str,
    skus: &[Sku],
) -> Result<Vec<DropEntry>> {
    let groups = strategy.other_groups(krate, kind)?;
    if groups.is_empty() {
        bail!("{}", strategy.other_empty_message(krate));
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
    let group_bps = strategy.allocate_groups(&weights, &counts, 10_000)?;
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
