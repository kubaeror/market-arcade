//! Base item, skin, stackable, description and category-minimum checks.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};

use crate::model::{BaseItem, Catalog, EDITION_CODES, FLOAT_MICRO_MAX, WEAR_CODES};
use crate::text::DESCRIPTION_MAX_CHARS;

use super::{
    CATEGORY_TYPES, CONTAINER_KINDS, MAX_BASE_ITEMS, MIN_BASE_ITEMS, MIN_CATEGORY_COUNTS,
    is_safe_filename, is_safe_id, validate_nonempty,
};

fn validate_description(base: &BaseItem) -> Result<()> {
    if let Some(description) = &base.description {
        if description.contains('<') || description.contains('>') {
            bail!("base `{}` description contains HTML markup", base.id);
        }
        if description.chars().count() > DESCRIPTION_MAX_CHARS {
            bail!(
                "base `{}` description exceeds {DESCRIPTION_MAX_CHARS} chars",
                base.id
            );
        }
    }
    Ok(())
}

pub(super) fn validate_base_items<'a>(
    catalog: &'a Catalog,
    category_ids: &BTreeSet<&str>,
    rarity_ids: &BTreeSet<&str>,
    collection_ids: &BTreeSet<&str>,
) -> Result<BTreeMap<&'a str, &'a BaseItem>> {
    if !(MIN_BASE_ITEMS..=MAX_BASE_ITEMS).contains(&catalog.base_items.len()) {
        bail!(
            "base item count {} is outside the target range {MIN_BASE_ITEMS}..={MAX_BASE_ITEMS}",
            catalog.base_items.len()
        );
    }
    let mut bases = BTreeMap::new();
    for base in &catalog.base_items {
        if !is_safe_id(&base.id) {
            bail!("base id `{}` is not safe", base.id);
        }
        if bases.insert(base.id.as_str(), base).is_some() {
            bail!("duplicate base item id `{}`", base.id);
        }
        validate_nonempty(&base.name, "base item name")?;
        validate_description(base)?;
        if !is_safe_filename(&base.image) {
            bail!(
                "base `{}` has unsafe image filename `{}`",
                base.id,
                base.image
            );
        }
        if !category_ids.contains(base.category.as_str()) {
            bail!(
                "base `{}` references unknown category `{}`",
                base.id,
                base.category
            );
        }
        if !rarity_ids.contains(base.rarity.as_str()) {
            bail!(
                "base `{}` references unknown rarity `{}`",
                base.id,
                base.rarity
            );
        }
        if let Some(collection) = &base.collection
            && !collection_ids.contains(collection.as_str())
        {
            bail!(
                "base `{}` references unknown collection `{collection}`",
                base.id
            );
        }
        let mut seen_collections = BTreeSet::new();
        for collection in &base.collections {
            if !collection_ids.contains(collection.as_str()) {
                bail!(
                    "base `{}` references unknown collection `{collection}` in collections",
                    base.id
                );
            }
            if !seen_collections.insert(collection.as_str()) {
                bail!(
                    "base `{}` lists duplicate collection `{collection}`",
                    base.id
                );
            }
        }
        let expected_type = CATEGORY_TYPES
            .iter()
            .find(|(category, _)| *category == base.category)
            .map(|(_, item_type)| *item_type);
        if expected_type != Some(base.item_type.as_str()) {
            bail!(
                "base `{}` type `{}` does not match category `{}`",
                base.id,
                base.item_type,
                base.category
            );
        }
        let expected_stackable = base.item_type != "skin";
        if base.stackable != expected_stackable {
            bail!("base `{}` has wrong stackable flag", base.id);
        }
        if base.provenance_eligible != (base.provenance_class != "none") {
            bail!("base `{}` provenance flag/class disagree", base.id);
        }
        if !matches!(base.provenance_class.as_str(), "none" | "rare" | "premium") {
            bail!("base `{}` has unknown provenance class", base.id);
        }
        if base.item_type == "skin" {
            validate_skin_base(base)?;
        } else {
            validate_stackable_base(base)?;
        }
    }
    Ok(bases)
}

const PHASE_VALUES: [&str; 8] = [
    "Ruby",
    "Sapphire",
    "Emerald",
    "Black Pearl",
    "Phase 1",
    "Phase 2",
    "Phase 3",
    "Phase 4",
];

fn validate_skin_base(base: &BaseItem) -> Result<()> {
    if base.souvenir_only {
        bail!("skin `{}` must not be marked souvenir_only", base.id);
    }
    if base.weapon.as_deref().unwrap_or("").trim().is_empty() || base.kind.is_some() {
        bail!("skin `{}` must have a weapon and no subtype kind", base.id);
    }
    if let Some(phase) = &base.phase
        && !PHASE_VALUES.contains(&phase.as_str())
    {
        bail!("skin `{}` has unknown phase `{phase}`", base.id);
    }
    if base.pattern.as_deref().is_some_and(str::is_empty) {
        bail!("skin `{}` has an empty pattern name", base.id);
    }
    match (base.min_float_micro, base.max_float_micro) {
        (Some(min), Some(max)) => {
            if !(0..=FLOAT_MICRO_MAX).contains(&min)
                || !(0..=FLOAT_MICRO_MAX).contains(&max)
                || min > max
            {
                bail!("skin `{}` has invalid float range {min}..{max}", base.id);
            }
            if base.wear_available.is_empty() {
                bail!("skin `{}` has a float range but no wears", base.id);
            }
        }
        (None, None) => {
            if !base.wear_available.is_empty() {
                bail!("skin `{}` has wears but no min/max float", base.id);
            }
        }
        _ => bail!("skin `{}` must have both min and max float", base.id),
    }
    validate_code_list(&base.wear_available, &WEAR_CODES, &base.id, "wear", true)?;
    validate_code_list(
        &base.editions_available,
        &EDITION_CODES,
        &base.id,
        "edition",
        false,
    )?;
    Ok(())
}

fn validate_code_list(
    values: &[String],
    allowed: &[&str],
    id: &str,
    label: &str,
    allow_empty: bool,
) -> Result<()> {
    if values.is_empty() && !allow_empty {
        bail!("skin `{id}` has no available {label}s");
    }
    let mut last = None;
    for value in values {
        let Some(idx) = allowed.iter().position(|candidate| *candidate == value) else {
            bail!("skin `{id}` has unknown {label} `{value}`");
        };
        if let Some(previous) = last
            && idx <= previous
        {
            bail!("skin `{id}` {label} list is duplicated or out of order");
        }
        last = Some(idx);
    }
    Ok(())
}

fn validate_stackable_base(base: &BaseItem) -> Result<()> {
    if base.weapon.is_some()
        || base.min_float_micro.is_some()
        || base.max_float_micro.is_some()
        || !base.wear_available.is_empty()
        || !base.editions_available.is_empty()
        || base.provenance_class != "none"
        || base.phase.is_some()
        || base.pattern.is_some()
    {
        bail!("stackable base `{}` carries skin-only fields", base.id);
    }
    if base.souvenir_only && base.item_type != "sticker" {
        bail!(
            "base `{}` of type `{}` must not be marked souvenir_only",
            base.id,
            base.item_type
        );
    }
    match base.item_type.as_str() {
        "container" => {
            if !CONTAINER_KINDS.contains(&base.kind.as_deref().unwrap_or("")) {
                bail!("container base `{}` has invalid kind", base.id);
            }
        }
        "collectible" | "sticker" | "key" | "charm" | "agent" | "music_kit" | "pin" | "patch"
        | "graffiti" => {
            if base.kind.as_deref().is_some_and(str::is_empty) {
                bail!("base `{}` has empty kind", base.id);
            }
        }
        _ => bail!(
            "base `{}` has unsupported type `{}`",
            base.id,
            base.item_type
        ),
    }
    Ok(())
}

pub(super) fn validate_category_minimums(catalog: &Catalog) -> Result<()> {
    for (category, minimum) in MIN_CATEGORY_COUNTS {
        let count = catalog
            .base_items
            .iter()
            .filter(|base| base.category == *category)
            .count();
        if count < *minimum {
            bail!("category `{category}` has {count} base items, minimum is {minimum}");
        }
    }
    Ok(())
}
