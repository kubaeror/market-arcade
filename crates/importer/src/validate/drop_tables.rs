//! Drop-table entry, group-uniformity, and per-kind outcome checks.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use crate::drop_tables::check_drop_table_sum;
use crate::model::{BaseItem, DropEntry, Sku, is_base_item_tradable};

fn validate_drop_entry_kind(
    container: &crate::model::Container,
    entry: &DropEntry,
    base: &BaseItem,
    sku: &Sku,
    skus: &BTreeMap<&str, &Sku>,
    rare_count: &mut usize,
) -> Result<()> {
    match container.kind.as_str() {
        "case" => validate_case_entry(container, entry, base, sku, skus, rare_count),
        "sticker_capsule" | "autograph_capsule" => {
            require_stackable_target(entry, base, &["sticker"], &container.id)?;
            require_no_st(container, entry)
        }
        "pins_capsule" => {
            require_stackable_target(entry, base, &["collectible", "pin"], &container.id)?;
            require_no_st(container, entry)
        }
        "patch_capsule" => {
            require_stackable_target(entry, base, &["patch"], &container.id)?;
            require_no_st(container, entry)
        }
        "music_kit_box" => {
            require_stackable_target(entry, base, &["music_kit"], &container.id)?;
            require_no_st(container, entry)
        }
        "graffiti_box" => {
            require_stackable_target(entry, base, &["graffiti"], &container.id)?;
            require_no_st(container, entry)
        }
        "source_pack" => {
            require_no_st(container, entry)?;
            if entry.is_rare_special {
                if !matches!(base.category.as_str(), "knives" | "gloves") {
                    // Type-null source packs may contain rare skin pools.
                    if !matches!(sku.kind.as_str(), "unique_skin_variant" | "stackable") {
                        bail!(
                            "source_pack `{}` entry `{}` has unsupported target kind",
                            container.id,
                            entry.target_sku
                        );
                    }
                }
            } else if sku.kind == "unique_skin_variant" {
                if base.item_type != "skin" {
                    bail!(
                        "source_pack `{}` entry `{}` is not a skin",
                        container.id,
                        entry.target_sku
                    );
                }
            } else if !matches!(
                base.item_type.as_str(),
                "sticker" | "graffiti" | "collectible" | "music_kit" | "patch" | "charm" | "agent"
            ) {
                bail!(
                    "source_pack `{}` entry `{}` has unsupported target type `{}`",
                    container.id,
                    entry.target_sku,
                    base.item_type
                );
            }
            Ok(())
        }
        "souvenir_package" | "souvenir_highlight" => {
            if entry.is_rare_special
                || sku.kind != "unique_skin_variant"
                || sku.edition.as_deref() != Some("souvenir")
                || base.item_type != "skin"
            {
                bail!(
                    "souvenir package `{}` entry `{}` must target a Souvenir skin variant",
                    container.id,
                    entry.target_sku
                );
            }
            require_no_st(container, entry)
        }
        _ => bail!(
            "container `{}` has unsupported kind `{}`",
            container.id,
            container.kind
        ),
    }
}

fn validate_drop_entry<'a>(
    container: &'a crate::model::Container,
    entry: &DropEntry,
    bases: &BTreeMap<&'a str, &'a BaseItem>,
    skus: &BTreeMap<&str, &Sku>,
    rare_count: &mut usize,
) -> Result<()> {
    let base = bases.get(entry.target_base_id.as_str()).with_context(|| {
        format!(
            "container `{}` drop entry references missing base `{}`",
            container.id, entry.target_base_id
        )
    })?;
    let sku = skus.get(entry.target_sku.as_str()).with_context(|| {
        format!(
            "container `{}` drop entry references missing SKU `{}`",
            container.id, entry.target_sku
        )
    })?;
    if !is_base_item_tradable(base) {
        bail!(
            "container `{}` drop entry `{}` targets non-tradable item",
            container.id,
            entry.target_sku
        );
    }
    if sku.base_id != base.id
        || entry.target_kind != sku.kind
        || entry.target_type != base.item_type
    {
        bail!(
            "container `{}` drop entry `{}` kind/type/base mismatch",
            container.id,
            entry.target_sku
        );
    }
    if entry.rarity != base.rarity {
        bail!(
            "container `{}` drop entry `{}` rarity mismatch",
            container.id,
            entry.target_sku
        );
    }
    if entry.probability_bps <= 0 {
        bail!(
            "container `{}` drop entry `{}` has non-positive bps",
            container.id,
            entry.target_sku
        );
    }
    if entry.is_rare_special != (entry.group == "rare_special") {
        bail!(
            "container `{}` drop entry `{}` rare_special flag/group mismatch",
            container.id,
            entry.target_sku
        );
    }
    if !entry.is_rare_special && entry.group != entry.rarity {
        bail!(
            "container `{}` drop entry `{}` group must equal its rarity",
            container.id,
            entry.target_sku
        );
    }
    validate_drop_entry_kind(container, entry, base, sku, skus, rare_count)
}

pub(super) fn validate_drop_table<'a>(
    container: &'a crate::model::Container,
    bases: &BTreeMap<&'a str, &'a BaseItem>,
    skus: &BTreeMap<&str, &Sku>,
) -> Result<()> {
    check_drop_table_sum(&container.drop_table)
        .with_context(|| format!("container `{}` drop table", container.id))?;
    let mut group_probs: BTreeMap<&str, Vec<i64>> = BTreeMap::new();
    let mut rare_count = 0_usize;
    for entry in &container.drop_table {
        validate_drop_entry(container, entry, bases, skus, &mut rare_count)?;
        group_probs
            .entry(entry.group.as_str())
            .or_default()
            .push(entry.probability_bps);
    }
    if container.kind == "case" && rare_count == 0 {
        bail!(
            "case `{}` must include rare knife/glove outcomes",
            container.id
        );
    }
    for (group, probs) in group_probs {
        let min = *probs.iter().min().unwrap_or(&0);
        let max = *probs.iter().max().unwrap_or(&0);
        if max - min > 1 {
            bail!(
                "container `{}` group `{group}` odds are not uniform within rarity",
                container.id
            );
        }
    }
    Ok(())
}

fn require_stackable_target(
    entry: &DropEntry,
    base: &BaseItem,
    expected_types: &[&str],
    container_id: &str,
) -> Result<()> {
    if entry.is_rare_special
        || !expected_types.contains(&base.item_type.as_str())
        || entry.target_kind != "stackable"
    {
        bail!(
            "container `{container_id}` entry `{}` must target a stackable {}",
            entry.target_sku,
            expected_types.join("/")
        );
    }
    Ok(())
}

fn require_no_st(container: &crate::model::Container, entry: &DropEntry) -> Result<()> {
    if entry.stat_trak_chance_bps != 0 || entry.stat_trak_sku.is_some() {
        bail!(
            "container `{}` entry `{}` must not have a StatTrak upgrade",
            container.id,
            entry.target_sku
        );
    }
    Ok(())
}

fn validate_case_entry<'a>(
    container: &'a crate::model::Container,
    entry: &'a crate::model::DropEntry,
    base: &'a BaseItem,
    sku: &'a Sku,
    skus: &BTreeMap<&str, &Sku>,
    rare_count: &mut usize,
) -> Result<()> {
    if sku.kind != "unique_skin_variant" || sku.edition.as_deref() != Some("normal") {
        bail!(
            "case `{}` entry `{}` must target a normal skin variant",
            container.id,
            entry.target_sku
        );
    }
    if entry.is_rare_special {
        *rare_count += 1;
        if !matches!(base.category.as_str(), "knives" | "gloves") {
            bail!(
                "case `{}` rare special entry `{}` is not a knife/glove",
                container.id,
                entry.target_sku
            );
        }
    } else if matches!(base.category.as_str(), "knives" | "gloves") {
        bail!(
            "case `{}` normal entry `{}` must not be a knife/glove",
            container.id,
            entry.target_sku
        );
    }
    if entry.stat_trak_chance_bps == 0 {
        if entry.stat_trak_sku.is_some() {
            bail!(
                "case `{}` entry `{}` has stat_trak_sku with zero chance",
                container.id,
                entry.target_sku
            );
        }
    } else {
        if entry.stat_trak_chance_bps != 1_000 {
            bail!(
                "case `{}` entry `{}` has unsupported stat_trak_chance_bps",
                container.id,
                entry.target_sku
            );
        }
        let st_id = entry.stat_trak_sku.as_deref().with_context(|| {
            format!(
                "case `{}` entry `{}` missing stat_trak_sku",
                container.id, entry.target_sku
            )
        })?;
        let st = skus
            .get(st_id)
            .with_context(|| format!("case `{}` stat_trak_sku `{st_id}` missing", container.id))?;
        if st.base_id != base.id
            || st.edition.as_deref() != Some("stattrak")
            || st.wear != sku.wear
            || st.kind != "unique_skin_variant"
        {
            bail!(
                "case `{}` entry `{}` stat_trak_sku does not match target base/wear",
                container.id,
                entry.target_sku
            );
        }
    }
    Ok(())
}
