//! Container entity assembly: key mapping and drop-table wiring.

use std::collections::BTreeMap;

use anyhow::{Context, Result};

use crate::drop_tables::{
    STAT_TRAK_CHANCE_BPS, build_drop_table, build_drop_table_by_id, check_drop_table_sum,
};
use crate::model::{BaseItem, Container, Sku};
use crate::selection::container_kind;
use crate::source::{SourceBundle, SourceCrate, SourceKey};

use super::SelectedCrate;

fn key_map(source: &SourceBundle) -> BTreeMap<&str, &SourceKey> {
    let mut key_for_crate: BTreeMap<&str, &SourceKey> = BTreeMap::new();
    for key in &source.keys {
        for crate_ref in &key.crates {
            key_for_crate
                .entry(crate_ref.id.as_str())
                .and_modify(|existing| {
                    if (key.name.as_str(), key.id.as_str())
                        < (existing.name.as_str(), existing.id.as_str())
                    {
                        *existing = key;
                    }
                })
                .or_insert(key);
        }
    }
    key_for_crate
}

fn resolve_key(
    key_for_crate: &BTreeMap<&str, &SourceKey>,
    krate: &SourceCrate,
    base_items: &[BaseItem],
    stackable_sku_by_base: &BTreeMap<&str, &Sku>,
) -> Result<(Option<String>, Option<String>, Option<String>)> {
    let Some(key) = key_for_crate.get(krate.id.as_str()) else {
        return Ok((None, None, None));
    };
    let key_base = base_items
        .iter()
        .find(|candidate| candidate.id == key.id && candidate.item_type == "key")
        .with_context(|| {
            format!(
                "container `{}` requires key `{}` which is not in SELECTED_KEYS",
                krate.name, key.name
            )
        })?;
    let key_stack = stackable_sku_by_base
        .get(key_base.id.as_str())
        .with_context(|| format!("key SKU for `{}` missing", key.name))?;
    Ok((
        Some(key_base.id.clone()),
        Some(key_stack.id.clone()),
        Some(key_base.name.clone()),
    ))
}

fn kind_rank(kind: &str) -> usize {
    match kind {
        "case" => 0,
        "sticker_capsule" => 1,
        "autograph_capsule" => 2,
        "souvenir_package" => 3,
        "souvenir_highlight" => 4,
        "pins_capsule" => 5,
        "patch_capsule" => 6,
        "music_kit_box" => 7,
        "graffiti_box" => 8,
        "source_pack" => 9,
        _ => 10,
    }
}

/// Builds container entities with keys and explicit drop tables.
///
/// # Errors
///
/// Fails when a container base/SKU is missing, a required key is not in the
/// catalog, or a drop table cannot be built/validated.
pub(super) fn build_containers(
    source: &SourceBundle,
    selected_crates: &[SelectedCrate],
    base_items: &[BaseItem],
    skus: &[Sku],
    bases_by_name: &BTreeMap<&str, &BaseItem>,
) -> Result<Vec<Container>> {
    let stackable_sku_by_base: BTreeMap<&str, &Sku> = skus
        .iter()
        .filter(|sku| sku.kind == "stackable")
        .map(|sku| (sku.base_id.as_str(), sku))
        .collect();
    let key_for_crate = key_map(source);
    let mut containers = Vec::with_capacity(selected_crates.len());
    for selected in selected_crates {
        let krate = selected.krate;
        let base = bases_by_name
            .get(krate.name.as_str())
            .with_context(|| format!("container base `{}` missing", krate.name))?;
        let sku = stackable_sku_by_base
            .get(base.id.as_str())
            .with_context(|| format!("container SKU for `{}` missing", krate.name))?;
        let (key_base_id, key_sku, key_name) =
            resolve_key(&key_for_crate, krate, base_items, &stackable_sku_by_base)?;
        let drop_table = build_drop_table(krate, selected.kind, bases_by_name, skus)
            .with_context(|| format!("building drop table for `{}`", krate.name))?;
        check_drop_table_sum(&drop_table)
            .with_context(|| format!("invalid drop table for `{}`", krate.name))?;
        containers.push(Container {
            id: base.id.clone(),
            base_id: base.id.clone(),
            sku: sku.id.clone(),
            name: krate.name.clone(),
            kind: selected.kind.to_owned(),
            rarity: base.rarity.clone(),
            image: base.image.clone(),
            requires_key: key_sku.is_some(),
            key_base_id,
            key_sku,
            key_name,
            stat_trak_chance_bps: if selected.kind == "case" {
                STAT_TRAK_CHANCE_BPS
            } else {
                0
            },
            drop_table,
        });
    }
    containers.sort_by(|a, b| {
        (kind_rank(&a.kind), a.name.as_str(), a.id.as_str()).cmp(&(
            kind_rank(&b.kind),
            b.name.as_str(),
            b.id.as_str(),
        ))
    });
    Ok(containers)
}

fn resolve_key_by_id(
    key_for_crate: &BTreeMap<&str, &SourceKey>,
    krate: &SourceCrate,
    bases_by_id: &BTreeMap<&str, &BaseItem>,
    stackable_sku_by_base: &BTreeMap<&str, &Sku>,
) -> Result<(Option<String>, Option<String>, Option<String>)> {
    let Some(key) = key_for_crate.get(krate.id.as_str()) else {
        return Ok((None, None, None));
    };
    let key_base = bases_by_id
        .get(key.id.as_str())
        .filter(|base| base.item_type == "key")
        .with_context(|| {
            format!(
                "container `{}` requires key `{}` which is not in the catalog",
                krate.name, key.name
            )
        })?;
    let key_stack = stackable_sku_by_base
        .get(key_base.id.as_str())
        .with_context(|| format!("key SKU for `{}` missing", key.name))?;
    Ok((
        Some(key_base.id.clone()),
        Some(key_stack.id.clone()),
        Some(key_base.name.clone()),
    ))
}

/// Builds containers for every non-empty crate in full-catalog mode, resolving
/// targets by source item id and preserving duplicate display names.
pub(super) fn build_full_containers(
    source: &SourceBundle,
    openable_crates: &[&SourceCrate],
    base_items: &[BaseItem],
    skus: &[Sku],
) -> Result<Vec<Container>> {
    let bases_by_id: BTreeMap<&str, &BaseItem> = base_items
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    let stackable_sku_by_base: BTreeMap<&str, &Sku> = skus
        .iter()
        .filter(|sku| sku.kind == "stackable")
        .map(|sku| (sku.base_id.as_str(), sku))
        .collect();
    let key_for_crate = key_map(source);
    let mut containers = Vec::with_capacity(openable_crates.len());
    for &krate in openable_crates {
        if super::is_excluded_base_item(&krate.id) {
            continue;
        }
        let kind = container_kind(krate.crate_type.as_deref()).with_context(|| {
            format!(
                "crate `{}` has unsupported type `{:?}`",
                krate.name, krate.crate_type
            )
        })?;
        let base = bases_by_id
            .get(krate.id.as_str())
            .with_context(|| format!("container base `{}` missing", krate.id))?;
        let sku = stackable_sku_by_base
            .get(base.id.as_str())
            .with_context(|| format!("container SKU for `{}` missing", krate.name))?;
        let (key_base_id, key_sku, key_name) =
            resolve_key_by_id(&key_for_crate, krate, &bases_by_id, &stackable_sku_by_base)?;
        let drop_table = build_drop_table_by_id(krate, kind, &bases_by_id, skus)
            .with_context(|| format!("building drop table for `{}`", krate.name))?;
        check_drop_table_sum(&drop_table)
            .with_context(|| format!("invalid drop table for `{}`", krate.name))?;
        containers.push(Container {
            id: base.id.clone(),
            base_id: base.id.clone(),
            sku: sku.id.clone(),
            name: krate.name.clone(),
            kind: kind.to_owned(),
            rarity: base.rarity.clone(),
            image: base.image.clone(),
            requires_key: key_sku.is_some(),
            key_base_id,
            key_sku,
            key_name,
            stat_trak_chance_bps: if kind == "case" {
                STAT_TRAK_CHANCE_BPS
            } else {
                0
            },
            drop_table,
        });
    }
    containers.sort_by(|a, b| {
        (kind_rank(&a.kind), a.name.as_str(), a.id.as_str()).cmp(&(
            kind_rank(&b.kind),
            b.name.as_str(),
            b.id.as_str(),
        ))
    });
    Ok(containers)
}
