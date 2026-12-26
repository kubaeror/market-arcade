//! SKU, container, key and drop-table validation.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};

use crate::model::{
    BPS_DENOMINATOR, BaseItem, Catalog, EDITION_CODES, FLOAT_MICRO_MAX, Sku, WEAR_CODES,
};
use crate::selection::wear_display_name;

use super::drop_tables::validate_drop_table;
use super::{CONTAINER_KINDS, is_safe_filename, is_safe_id, validate_nonempty};

pub(super) fn validate_skus<'a>(
    catalog: &'a Catalog,
    bases: &BTreeMap<&'a str, &'a BaseItem>,
) -> Result<()> {
    let mut skus = BTreeMap::new();
    let mut variant_keys: BTreeSet<(&str, Option<&str>, &str)> = BTreeSet::new();
    let mut unique_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut stack_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut wear_sets: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut edition_sets: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for sku in &catalog.skus {
        if !is_safe_id(&sku.id) {
            bail!("SKU id `{}` is not safe", sku.id);
        }
        if skus.insert(sku.id.as_str(), sku).is_some() {
            bail!("duplicate SKU id `{}`", sku.id);
        }
        let base = bases.get(sku.base_id.as_str()).with_context(|| {
            format!("SKU `{}` references missing base `{}`", sku.id, sku.base_id)
        })?;
        if sku.category != base.category || sku.rarity != base.rarity {
            bail!("SKU `{}` category/rarity disagrees with base", sku.id);
        }
        if sku.image != base.image || !is_safe_filename(&sku.image) {
            bail!("SKU `{}` image disagrees with base or is unsafe", sku.id);
        }
        validate_nonempty(&sku.display_name, "SKU display_name")?;
        if sku.seed_price_cents <= 0 {
            bail!(
                "SKU `{}` has non-positive seed price {}",
                sku.id,
                sku.seed_price_cents
            );
        }
        if !matches!(sku.liquidity_tier.as_str(), "high" | "medium" | "low") {
            bail!("SKU `{}` has invalid liquidity tier", sku.id);
        }
        if sku.tags.is_empty() || sku.tags.iter().any(|tag| tag.trim().is_empty()) {
            bail!("SKU `{}` must have non-empty tags", sku.id);
        }
        let has_souvenir_only_tag = sku.tags.iter().any(|tag| tag == "souvenir_only");
        if base.souvenir_only != has_souvenir_only_tag {
            bail!(
                "SKU `{}` souvenir_only tag disagrees with base `{}`",
                sku.id,
                base.id
            );
        }
        if sku.provenance_class != base.provenance_class
            || sku.provenance_eligible != base.provenance_eligible
        {
            bail!("SKU `{}` provenance flags disagree with base", sku.id);
        }
        if sku.stackable != base.stackable {
            bail!("SKU `{}` stackable flag disagrees with base", sku.id);
        }
        if sku.phase != base.phase {
            bail!("SKU `{}` phase disagrees with base", sku.id);
        }
        match base.item_type.as_str() {
            "skin" => validate_unique_sku(
                sku,
                base,
                &mut variant_keys,
                &mut unique_counts,
                &mut wear_sets,
                &mut edition_sets,
            )?,
            _ => validate_stackable_sku(sku, &mut stack_counts)?,
        }
    }
    for (id, base) in bases {
        if base.item_type == "skin" {
            if unique_counts.get(id).copied().unwrap_or(0) == 0 {
                bail!("skin base `{id}` has no variant SKUs");
            }
            let wears: Vec<String> = WEAR_CODES
                .iter()
                .filter(|code| wear_sets.get(id).is_some_and(|set| set.contains(**code)))
                .map(|code| (*code).to_owned())
                .collect();
            let editions: Vec<String> = EDITION_CODES
                .iter()
                .filter(|code| edition_sets.get(id).is_some_and(|set| set.contains(**code)))
                .map(|code| (*code).to_owned())
                .collect();
            if wears != base.wear_available {
                bail!("skin `{id}` wear_available disagrees with SKUs");
            }
            if editions != base.editions_available {
                bail!("skin `{id}` editions_available disagrees with SKUs");
            }
        } else if stack_counts.get(id).copied().unwrap_or(0) != 1 {
            bail!("stackable base `{id}` must have exactly one stackable SKU");
        }
    }
    Ok(())
}

fn validate_unique_sku<'a>(
    sku: &'a Sku,
    base: &BaseItem,
    variant_keys: &mut BTreeSet<(&'a str, Option<&'a str>, &'a str)>,
    unique_counts: &mut BTreeMap<&'a str, usize>,
    wear_sets: &mut BTreeMap<&'a str, BTreeSet<String>>,
    edition_sets: &mut BTreeMap<&'a str, BTreeSet<String>>,
) -> Result<()> {
    if sku.kind != "unique_skin_variant" || sku.stackable {
        bail!("skin SKU `{}` must be a unique_skin_variant", sku.id);
    }
    let edition = sku
        .edition
        .as_deref()
        .context(format!("SKU `{}` missing edition", sku.id))?;
    if !EDITION_CODES.contains(&edition) {
        bail!("SKU `{}` has invalid edition `{edition}`", sku.id);
    }
    if let Some(wear) = sku.wear.as_deref() {
        if !WEAR_CODES.contains(&wear) || sku.wear_name.as_deref() != wear_display_name(wear) {
            bail!("SKU `{}` has invalid wear/wear_name", sku.id);
        }
        let (Some(min), Some(max)) = (sku.min_float_micro, sku.max_float_micro) else {
            bail!("SKU `{}` must have float range", sku.id);
        };
        let (Some(base_min), Some(base_max)) = (base.min_float_micro, base.max_float_micro) else {
            bail!("skin `{}` has no base float range", base.id);
        };
        if min > max
            || min < base_min
            || max > base_max
            || !(0..=FLOAT_MICRO_MAX).contains(&min)
            || !(0..=FLOAT_MICRO_MAX).contains(&max)
        {
            bail!("SKU `{}` float range invalid or outside base range", sku.id);
        }
    } else {
        if sku.wear_name.is_some() {
            bail!("SKU `{}` has wear_name without wear", sku.id);
        }
        if sku.min_float_micro.is_some() || sku.max_float_micro.is_some() {
            bail!("no-wear SKU `{}` must not have a float range", sku.id);
        }
        if !base.wear_available.is_empty()
            || base.min_float_micro.is_some()
            || base.max_float_micro.is_some()
        {
            bail!(
                "no-wear SKU `{}` targets a skin base with wears/floats",
                sku.id
            );
        }
    }
    if !variant_keys.insert((sku.base_id.as_str(), sku.wear.as_deref(), edition)) {
        bail!(
            "duplicate variant {}/{edition} for base `{}`",
            sku.wear.as_deref().unwrap_or("no-wear"),
            sku.base_id
        );
    }
    *unique_counts.entry(sku.base_id.as_str()).or_insert(0) += 1;
    if let Some(wear) = sku.wear.as_deref() {
        wear_sets
            .entry(sku.base_id.as_str())
            .or_default()
            .insert(wear.to_owned());
    }
    edition_sets
        .entry(sku.base_id.as_str())
        .or_default()
        .insert(edition.to_owned());
    Ok(())
}

fn validate_stackable_sku<'a>(
    sku: &'a Sku,
    stack_counts: &mut BTreeMap<&'a str, usize>,
) -> Result<()> {
    if sku.kind != "stackable" || !sku.stackable {
        bail!("non-skin SKU `{}` must be stackable", sku.id);
    }
    if sku.wear.is_some()
        || sku.wear_name.is_some()
        || sku.edition.is_some()
        || sku.min_float_micro.is_some()
        || sku.max_float_micro.is_some()
    {
        bail!("stackable SKU `{}` carries variant-only fields", sku.id);
    }
    *stack_counts.entry(sku.base_id.as_str()).or_insert(0) += 1;
    Ok(())
}

pub(super) struct ContainerStats {
    pub(super) keyless: usize,
    pub(super) key_required_cases: usize,
}

fn validate_container_metadata(
    container: &crate::model::Container,
    base: &BaseItem,
    sku: &Sku,
) -> Result<()> {
    if base.item_type != "container" || base.kind.as_deref() != Some(container.kind.as_str()) {
        bail!("container `{}` disagrees with base type/kind", container.id);
    }
    if container.name != base.name
        || container.rarity != base.rarity
        || container.image != base.image
    {
        bail!("container `{}` metadata disagrees with base", container.id);
    }
    if sku.base_id != container.base_id || sku.kind != "stackable" {
        bail!("container `{}` SKU mismatch", container.id);
    }
    if !CONTAINER_KINDS.contains(&container.kind.as_str()) {
        bail!(
            "container `{}` has invalid kind `{}`",
            container.id,
            container.kind
        );
    }
    if !(0..=BPS_DENOMINATOR).contains(&container.stat_trak_chance_bps) {
        bail!(
            "container `{}` has invalid stat_trak_chance_bps",
            container.id
        );
    }
    let expected = if container.kind == "case" { 1_000 } else { 0 };
    if container.stat_trak_chance_bps != expected {
        bail!(
            "container `{}` stat_trak_chance_bps {} != {expected}",
            container.id,
            container.stat_trak_chance_bps
        );
    }
    Ok(())
}

fn validate_container_key(
    container: &crate::model::Container,
    bases: &BTreeMap<&str, &BaseItem>,
    skus: &BTreeMap<&str, &Sku>,
    stats: &mut ContainerStats,
) -> Result<()> {
    if !container.requires_key {
        if container.key_sku.is_some()
            || container.key_base_id.is_some()
            || container.key_name.is_some()
        {
            bail!(
                "keyless container `{}` must not reference a key",
                container.id
            );
        }
        stats.keyless += 1;
        return Ok(());
    }
    let key_sku_id = container.key_sku.as_deref().with_context(|| {
        format!(
            "container `{}` requires_key but has no key_sku",
            container.id
        )
    })?;
    let key_base_id = container.key_base_id.as_deref().with_context(|| {
        format!(
            "container `{}` requires_key but has no key_base_id",
            container.id
        )
    })?;
    let key_sku = skus.get(key_sku_id).with_context(|| {
        format!(
            "container `{}` key SKU `{key_sku_id}` missing",
            container.id
        )
    })?;
    let key_base = bases.get(key_base_id).with_context(|| {
        format!(
            "container `{}` key base `{key_base_id}` missing",
            container.id
        )
    })?;
    if key_base.item_type != "key" || key_sku.base_id != key_base.id || key_sku.kind != "stackable"
    {
        bail!("container `{}` key references are invalid", container.id);
    }
    if container.key_name.as_deref() != Some(key_base.name.as_str()) {
        bail!(
            "container `{}` key_name disagrees with key base",
            container.id
        );
    }
    if container.kind == "case" {
        stats.key_required_cases += 1;
    }
    Ok(())
}

fn validate_one_container<'a>(
    container: &'a crate::model::Container,
    bases: &BTreeMap<&'a str, &'a BaseItem>,
    skus: &BTreeMap<&str, &Sku>,
    stats: &mut ContainerStats,
) -> Result<()> {
    if container.id != container.base_id {
        bail!("container `{}` id/base_id mismatch", container.id);
    }
    let base = bases
        .get(container.base_id.as_str())
        .with_context(|| format!("container `{}` references missing base", container.id))?;
    let sku = skus.get(container.sku.as_str()).with_context(|| {
        format!(
            "container `{}` references missing SKU `{}`",
            container.id, container.sku
        )
    })?;
    validate_container_metadata(container, base, sku)?;
    validate_container_key(container, bases, skus, stats)?;
    if container.kind == "case" && !container.requires_key {
        bail!("case `{}` must require a key", container.id);
    }
    validate_drop_table(container, bases, skus)
}

pub(super) fn validate_containers<'a>(
    catalog: &'a Catalog,
    bases: &BTreeMap<&'a str, &'a BaseItem>,
) -> Result<ContainerStats> {
    let mut skus: BTreeMap<&str, &Sku> = BTreeMap::new();
    for sku in &catalog.skus {
        skus.insert(sku.id.as_str(), sku);
    }
    let mut container_ids = BTreeSet::new();
    let mut stats = ContainerStats {
        keyless: 0,
        key_required_cases: 0,
    };
    for container in &catalog.containers {
        if !container_ids.insert(container.id.as_str()) {
            bail!("duplicate container id `{}`", container.id);
        }
        validate_one_container(container, bases, &skus, &mut stats)?;
    }
    let container_bases: BTreeSet<&str> = catalog
        .base_items
        .iter()
        .filter(|base| base.item_type == "container")
        .map(|base| base.id.as_str())
        .collect();
    if !container_ids.is_subset(&container_bases) {
        bail!("container entries must reference container base items");
    }
    if stats.keyless == 0 {
        bail!("catalog must contain at least one keyless container");
    }
    if stats.key_required_cases == 0 {
        bail!("catalog must contain at least one key-required case");
    }
    Ok(stats)
}
