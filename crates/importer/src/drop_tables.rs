//! Container drop-table construction from source crate contents.
//!
//! Weapon cases use the familiar CS2 rarity ladder (Mil-Spec 79.92%, Restricted
//! 15.98%, Classified 3.20%, Covert 0.64%, rare special 0.26%) with uniform
//! distribution inside each rarity group. Sticker/pin capsules and souvenir
//! packages use normalized rarity weights and are uniform within rarity.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};

use crate::model::{BaseItem, DropEntry, Sku, rarity_tier};
use crate::source::{SourceCrate, SourceCrateItem};

/// Probability reserved for rare knife/glove outcomes in weapon cases.
pub const RARE_SPECIAL_BPS: i64 = 26;
/// Per-outcome `StatTrak` upgrade chance for weapon cases (10%).
pub const STAT_TRAK_CHANCE_BPS: i64 = 1_000;

/// Standard case rarity weights (sum to 9 974 bps before the rare-special 26).
#[must_use]
pub fn case_group_weight(rarity: &str) -> i64 {
    match rarity {
        "rarity_rare_weapon" => 7_992,
        "rarity_mythical_weapon" => 1_598,
        "rarity_legendary_weapon" => 320,
        "rarity_ancient_weapon" => 64,
        _ => 1,
    }
}

/// Normalized non-case rarity weights (normalized over present groups).
#[must_use]
pub fn generic_group_weight(rarity: &str) -> i64 {
    match rarity {
        "rarity_common_weapon" | "rarity_rare" => 8_000,
        "rarity_uncommon_weapon" | "rarity_mythical" => 1_600,
        "rarity_rare_weapon" | "rarity_legendary" => 320,
        "rarity_mythical_weapon" | "rarity_ancient" => 64,
        "rarity_legendary_weapon" | "rarity_contraband" => 16,
        _ => 1,
    }
}

/// Distributes integer `total` proportionally to `weights` using largest remainders.
///
/// Deterministic: ties on remainder go to the lower index. Output sums to
/// exactly `total`.
///
/// # Errors
///
/// Fails for empty weights, non-positive weights/total, or if any output is zero.
pub fn normalize_weights(weights: &[i64], total: i64) -> Result<Vec<i64>> {
    if weights.is_empty() {
        bail!("cannot normalize an empty weight list");
    }
    if total <= 0 || weights.iter().any(|&w| w <= 0) {
        bail!("weights and target bps must be positive");
    }
    let sum: i64 = weights.iter().sum();
    let mut out = Vec::with_capacity(weights.len());
    let mut remainders: Vec<(i64, usize)> = Vec::with_capacity(weights.len());
    let mut allocated = 0_i64;
    for (idx, &weight) in weights.iter().enumerate() {
        let numerator = weight * total;
        let base = numerator / sum;
        let rem = numerator % sum;
        out.push(base);
        allocated += base;
        remainders.push((rem, idx));
    }
    remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut leftover = total - allocated;
    for (_, idx) in remainders {
        if leftover == 0 {
            break;
        }
        out[idx] += 1;
        leftover -= 1;
    }
    if leftover != 0 {
        bail!("weight normalization did not converge");
    }
    if out.iter().any(|&v| v <= 0) {
        bail!("normalized allocation left a zero-bps outcome");
    }
    Ok(out)
}

/// Splits `total_bps` as evenly as possible across `count` outcomes.
///
/// # Errors
///
/// Fails when `count` is zero or `total_bps < count` (would create a zero row).
pub fn allocate_uniform(total_bps: i64, count: usize) -> Result<Vec<i64>> {
    if count == 0 {
        bail!("cannot allocate probabilities to zero outcomes");
    }
    if total_bps < i64::try_from(count).unwrap_or(i64::MAX) {
        bail!("not enough bps ({total_bps}) for {count} outcomes");
    }
    let weights = vec![1_i64; count];
    normalize_weights(&weights, total_bps)
}

fn expected_base_types(kind: &str) -> Option<&'static [&'static str]> {
    match kind {
        "case" | "souvenir_package" | "souvenir_highlight" => Some(&["skin"]),
        "sticker_capsule" | "autograph_capsule" => Some(&["sticker"]),
        "pins_capsule" => Some(&["collectible", "pin"]),
        "patch_capsule" => Some(&["patch"]),
        "music_kit_box" => Some(&["music_kit"]),
        "graffiti_box" => Some(&["graffiti"]),
        "source_pack" => Some(&[
            "skin",
            "sticker",
            "graffiti",
            "collectible",
            "music_kit",
            "patch",
            "charm",
            "agent",
        ]),
        _ => None,
    }
}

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

fn pick_variant<'a>(skus: &'a [Sku], base_id: &str, edition: &str) -> Option<&'a Sku> {
    const WEAR_ORDER: [&str; 5] = ["ft", "mw", "fn", "ww", "bs"];
    WEAR_ORDER
        .iter()
        .find_map(|wear| {
            skus.iter().find(|sku| {
                sku.base_id == base_id
                    && sku.edition.as_deref() == Some(edition)
                    && sku.wear.as_deref() == Some(*wear)
            })
        })
        .or_else(|| {
            skus.iter()
                .find(|sku| sku.base_id == base_id && sku.edition.as_deref() == Some(edition))
        })
}

fn pick_stackable<'a>(skus: &'a [Sku], base_id: &str) -> Option<&'a Sku> {
    skus.iter()
        .find(|sku| sku.base_id == base_id && sku.kind == "stackable")
}

fn stat_trak_sku_for<'a>(skus: &'a [Sku], base: &BaseItem, target: &Sku) -> Option<&'a Sku> {
    if base.item_type != "skin" || target.edition.as_deref() != Some("normal") {
        return None;
    }
    let wear = target.wear.as_deref()?;
    skus.iter().find(|sku| {
        sku.base_id == base.id
            && sku.edition.as_deref() == Some("stattrak")
            && sku.wear.as_deref() == Some(wear)
    })
}

fn make_entry(
    base: &BaseItem,
    target: &Sku,
    group: &str,
    probability_bps: i64,
    is_rare_special: bool,
    st_sku: Option<&Sku>,
) -> DropEntry {
    let stat_trak_chance_bps = if st_sku.is_some() {
        STAT_TRAK_CHANCE_BPS
    } else {
        0
    };
    DropEntry {
        target_base_id: base.id.clone(),
        target_sku: target.id.clone(),
        target_kind: target.kind.clone(),
        target_type: base.item_type.clone(),
        rarity: base.rarity.clone(),
        group: group.to_owned(),
        probability_bps,
        is_rare_special,
        stat_trak_chance_bps,
        stat_trak_sku: st_sku.map(|sku| sku.id.clone()),
    }
}

fn sort_entries(entries: &mut [DropEntry]) {
    entries.sort_by(|a, b| {
        let tier_a = rarity_tier(&a.rarity).unwrap_or(99);
        let tier_b = rarity_tier(&b.rarity).unwrap_or(99);
        (
            a.is_rare_special,
            tier_a,
            &a.group,
            &a.target_base_id,
            &a.target_sku,
        )
            .cmp(&(
                b.is_rare_special,
                tier_b,
                &b.group,
                &b.target_base_id,
                &b.target_sku,
            ))
    });
}

fn build_case_table(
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

fn build_other_table(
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

/// Builds explicit drop rows for one curated container.
///
/// `kind` is one of `case`, `sticker_capsule`, `souvenir_package`, or
/// `pins_capsule`. Only curated base items present in the source crate contents
/// are eligible outcomes; probabilities sum to exactly 10 000 bps.
///
/// # Errors
///
/// Fails when the container has no curated outcomes, a target SKU is missing,
/// or probabilities cannot be allocated without zero rows.
pub fn build_drop_table(
    krate: &SourceCrate,
    kind: &str,
    bases_by_name: &BTreeMap<&str, &BaseItem>,
    skus: &[Sku],
) -> Result<Vec<DropEntry>> {
    match expected_base_types(kind) {
        Some(_) => {}
        None => bail!("unsupported container kind `{kind}`"),
    }
    if kind == "case" {
        build_case_table(krate, bases_by_name, skus)
    } else {
        build_other_table(krate, kind, bases_by_name, skus)
    }
}

fn apportion_proportional(weights: &[i64], total: i64) -> Result<Vec<i64>> {
    if weights.is_empty() || total < 0 || weights.iter().any(|&weight| weight <= 0) {
        bail!("proportional apportionment requires positive weights and a non-negative total");
    }
    if total == 0 {
        return Ok(vec![0; weights.len()]);
    }
    let sum: i64 = weights.iter().sum();
    let mut out = Vec::with_capacity(weights.len());
    let mut remainders: Vec<(i64, usize)> = Vec::with_capacity(weights.len());
    let mut allocated = 0_i64;
    for (idx, &weight) in weights.iter().enumerate() {
        let numerator = weight * total;
        out.push(numerator / sum);
        allocated += numerator / sum;
        remainders.push((numerator % sum, idx));
    }
    remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut leftover = total - allocated;
    for (_, idx) in remainders {
        if leftover == 0 {
            break;
        }
        out[idx] += 1;
        leftover -= 1;
    }
    if leftover != 0 {
        bail!("proportional apportionment did not converge");
    }
    Ok(out)
}

/// Splits `total` bps across groups proportionally to `weights`, but never
/// below one bps per outcome (`counts`). Guarantees each group can be split
/// uniformly into positive integer probabilities for large full-catalog pools.
fn allocate_group_bps(weights: &[i64], counts: &[usize], total: i64) -> Result<Vec<i64>> {
    if weights.is_empty()
        || weights.len() != counts.len()
        || total <= 0
        || weights.iter().any(|&weight| weight <= 0)
        || counts.contains(&0)
    {
        bail!("group allocation requires positive weights/counts and a positive total");
    }
    let proportional = apportion_proportional(weights, total)?;
    if proportional
        .iter()
        .zip(counts)
        .all(|(&bps, &count)| bps >= i64::try_from(count).unwrap_or(i64::MAX))
    {
        return Ok(proportional);
    }
    let minimum: i64 = counts
        .iter()
        .try_fold(0_i64, |sum, &count| {
            sum.checked_add(i64::try_from(count).ok()?)
        })
        .context("group outcome count overflow")?;
    if minimum > total {
        bail!("not enough bps ({total}) for {minimum} outcomes");
    }
    let extras = apportion_proportional(weights, total - minimum)?;
    let out: Vec<i64> = counts
        .iter()
        .zip(extras)
        .map(|(&count, extra)| i64::try_from(count).unwrap_or(i64::MAX) + extra)
        .collect();
    if out.iter().sum::<i64>() != total
        || out
            .iter()
            .zip(counts)
            .any(|(&bps, &count)| bps < i64::try_from(count).unwrap_or(i64::MAX))
    {
        bail!("group allocation invariant failed");
    }
    Ok(out)
}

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

fn build_case_table_by_id<'a>(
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

fn build_other_table_by_id<'a>(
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

/// Builds a drop table resolving source crate outcome ids directly by source
/// base-item id (used by the full-catalog builder, where display names collide).
///
/// # Errors
///
/// Fails when a crate outcome id is missing or has an unexpected item type,
/// the crate is empty, targets cannot be found, or probabilities cannot be
/// allocated as positive integers summing to 10 000 bps.
pub fn build_drop_table_by_id(
    krate: &SourceCrate,
    kind: &str,
    bases_by_id: &BTreeMap<&str, &BaseItem>,
    skus: &[Sku],
) -> Result<Vec<DropEntry>> {
    if expected_base_types(kind).is_none() {
        bail!("unsupported container kind `{kind}`");
    }
    if kind == "case" {
        build_case_table_by_id(krate, bases_by_id, skus)
    } else {
        build_other_table_by_id(krate, kind, bases_by_id, skus)
    }
}

/// Validates that a drop table targets unique SKUs and sums to 10 000 bps.
///
/// # Errors
///
/// Returns an error when the table is empty, has duplicate targets, non-positive
/// probabilities, or does not sum to exactly 10 000 bps.
pub fn check_drop_table_sum(entries: &[DropEntry]) -> Result<()> {
    if entries.is_empty() {
        bail!("drop table must not be empty");
    }
    let mut seen = BTreeSet::new();
    let mut sum = 0_i64;
    for entry in entries {
        if !seen.insert(entry.target_sku.as_str()) {
            bail!("duplicate drop target SKU `{}`", entry.target_sku);
        }
        if entry.probability_bps <= 0 {
            bail!(
                "drop target `{}` has non-positive probability {}",
                entry.target_sku,
                entry.probability_bps
            );
        }
        sum += entry.probability_bps;
    }
    if sum != 10_000 {
        bail!("drop table probabilities sum to {sum} bps, expected 10000");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::allocate_group_bps;

    #[test]
    fn allocate_group_bps_sums_exactly_and_respects_outcome_minimums() {
        let exact = allocate_group_bps(&[8_000, 1_600, 320], &[2, 1, 1], 10_000).unwrap();
        assert_eq!(exact.iter().sum::<i64>(), 10_000);
        assert!(exact.iter().all(|&bps| bps > 0));
        let fallback = allocate_group_bps(&[8_000, 64], &[10, 80], 10_000).unwrap();
        assert_eq!(fallback.iter().sum::<i64>(), 10_000);
        assert!(fallback[1] >= 80);
        assert!(fallback[0] >= 10);
        assert!(allocate_group_bps(&[1, 1], &[6_000, 5_000], 10_000).is_err());
    }
}
