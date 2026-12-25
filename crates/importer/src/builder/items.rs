//! Base-item and SKU builders for skins, stickers, containers, keys, collectibles.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};

use crate::model::{BaseItem, Collection, EDITION_CODES, FLOAT_MICRO_MAX, Sku};
use crate::pricing::{liquidity_tier, provenance_class, skin_seed_price_cents};
use crate::selection::{weapon_category, wear_code};
use crate::source::{MicroFloat, SourceRarity, SourceSkin, SourceVariant};
use crate::text::plain_description;

/// Selects unique source entries by exact English name.
pub(super) fn select_unique<'a, T>(
    items: &'a [T],
    name_of: impl Fn(&T) -> &str,
    requested: &[&str],
    label: &str,
) -> Result<Vec<&'a T>> {
    let mut by_name: BTreeMap<&str, Vec<&T>> = BTreeMap::new();
    for item in items {
        by_name.entry(name_of(item)).or_default().push(item);
    }
    let mut out = Vec::with_capacity(requested.len());
    for &name in requested {
        match by_name.get(name).map(Vec::as_slice) {
            Some([single]) => out.push(*single),
            Some(_) => bail!("{label} name `{name}` is ambiguous in source data"),
            None => bail!("{label} name `{name}` not found in source data"),
        }
    }
    Ok(out)
}

/// Sort order for wear codes (best to worst).
pub(super) fn wear_order(code: &str) -> usize {
    match code {
        "fn" => 0,
        "mw" => 1,
        "ft" => 2,
        "ww" => 3,
        "bs" => 4,
        _ => usize::MAX,
    }
}

/// Sort order for edition codes.
pub(super) fn edition_order(edition: &str) -> usize {
    EDITION_CODES
        .iter()
        .position(|&candidate| candidate == edition)
        .unwrap_or(usize::MAX)
}

/// Records source rarity metadata, rejecting conflicting duplicates.
pub(super) fn record_rarity(
    rarities: &mut BTreeMap<String, (String, String)>,
    source: &SourceRarity,
) -> Result<()> {
    if source.color.is_empty() {
        bail!("rarity `{}` has no color in source data", source.id);
    }
    match rarities.get(&source.id) {
        Some((name, color)) if name == &source.name && color == &source.color => Ok(()),
        Some((name, color)) => bail!(
            "rarity `{}` has conflicting metadata (`{name}`/{color} vs `{}`/{})",
            source.id,
            source.name,
            source.color
        ),
        None => {
            rarities.insert(
                source.id.clone(),
                (source.name.clone(), source.color.clone()),
            );
            Ok(())
        }
    }
}

fn edition_of(variant: &SourceVariant) -> Result<&'static str> {
    if variant.stattrak && variant.souvenir {
        bail!("variant `{}` is both StatTrak and Souvenir", variant.name);
    }
    if variant.stattrak {
        Ok("stattrak")
    } else if variant.souvenir {
        Ok("souvenir")
    } else {
        Ok("normal")
    }
}

fn float_pair(min: Option<MicroFloat>, max: Option<MicroFloat>) -> Option<(i64, i64)> {
    Some((min?.0, max?.0))
}

fn check_float_range(id: &str, min: i64, max: i64) -> Result<()> {
    if !(0..=FLOAT_MICRO_MAX).contains(&min) || !(0..=FLOAT_MICRO_MAX).contains(&max) || min > max {
        bail!("item `{id}` has invalid float range {min}..{max}");
    }
    Ok(())
}

struct VariantSet {
    skus: Vec<Sku>,
    wear_available: Vec<String>,
    editions_available: Vec<String>,
}

fn derive_variants(
    skin: &SourceSkin,
    variants: &[&SourceVariant],
    category: &str,
    rarity: &str,
    prov_class: &str,
    base_range: (i64, i64),
) -> Result<VariantSet> {
    let (min_float, max_float) = base_range;
    let phase = skin
        .phase
        .clone()
        .or_else(|| variants.iter().find_map(|variant| variant.phase.clone()));
    let mut skus = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut wear_set: BTreeSet<String> = BTreeSet::new();
    let mut edition_set: BTreeSet<String> = BTreeSet::new();
    for variant in variants {
        let wear_name = variant
            .wear
            .as_ref()
            .map(|wear| wear.name.as_str())
            .with_context(|| format!("variant `{}` is missing a wear", variant.name))?;
        let wear = wear_code(wear_name).with_context(|| {
            format!("variant `{}` has unknown wear `{wear_name}`", variant.name)
        })?;
        let edition = edition_of(variant)?;
        if !seen.insert((wear.to_owned(), edition.to_owned())) {
            bail!(
                "skin `{}` has duplicate {wear}/{edition} variant",
                skin.name
            );
        }
        let (v_min, v_max) =
            float_pair(variant.min_float, variant.max_float).unwrap_or((min_float, max_float));
        check_float_range(&variant.id, v_min, v_max)?;
        let sku_id = format!("{}_{}_{}", skin.id, wear, edition);
        let price = skin_seed_price_cents(category, rarity, wear, edition, &sku_id);
        skus.push(Sku {
            id: sku_id,
            base_id: skin.id.clone(),
            kind: "unique_skin_variant".to_owned(),
            category: category.to_owned(),
            rarity: rarity.to_owned(),
            wear: Some(wear.to_owned()),
            wear_name: Some(wear_name.to_owned()),
            edition: Some(edition.to_owned()),
            min_float_micro: Some(v_min),
            max_float_micro: Some(v_max),
            display_name: variant.name.clone(),
            market_hash_name: variant.market_hash_name.clone(),
            image: "placeholder-item.svg".to_owned(),
            seed_price_cents: price,
            liquidity_tier: liquidity_tier(category, rarity, None).to_owned(),
            tags: vec![
                category.to_owned(),
                rarity.to_owned(),
                edition.to_owned(),
                wear.to_owned(),
            ],
            stackable: false,
            provenance_class: prov_class.to_owned(),
            provenance_eligible: prov_class != "none",
            phase: phase.clone(),
        });
        wear_set.insert(wear.to_owned());
        edition_set.insert(edition.to_owned());
    }
    if skus.is_empty() {
        bail!("skin `{}` has no wear/edition variants", skin.name);
    }
    skus.sort_by(|a, b| {
        wear_order(a.wear.as_deref().unwrap_or_default())
            .cmp(&wear_order(b.wear.as_deref().unwrap_or_default()))
            .then_with(|| {
                edition_order(a.edition.as_deref().unwrap_or_default())
                    .cmp(&edition_order(b.edition.as_deref().unwrap_or_default()))
            })
    });
    let wear_available = ["fn", "mw", "ft", "ww", "bs"]
        .into_iter()
        .filter(|wear| wear_set.contains(*wear))
        .map(str::to_owned)
        .collect();
    let editions_available = EDITION_CODES
        .into_iter()
        .filter(|edition| edition_set.contains(*edition))
        .map(str::to_owned)
        .collect();
    Ok(VariantSet {
        skus,
        wear_available,
        editions_available,
    })
}

/// Builds a skin base item, its variant SKUs, and its source image URL.
pub(super) fn build_skin(
    skin: &SourceSkin,
    variants: &[&SourceVariant],
    rarities: &mut BTreeMap<String, (String, String)>,
    collections: &mut BTreeMap<String, Collection>,
) -> Result<(BaseItem, Vec<Sku>, String)> {
    let category = weapon_category(&skin.category.name).with_context(|| {
        format!(
            "skin `{}` uses unsupported category `{}`",
            skin.name, skin.category.name
        )
    })?;
    let rarity = &skin.rarity.id;
    record_rarity(rarities, &skin.rarity)?;
    let range = float_pair(skin.min_float, skin.max_float)
        .with_context(|| format!("skin `{}` has no float range", skin.name))?;
    check_float_range(&skin.id, range.0, range.1)?;
    let collection_id = skin.collections.first().map(|collection| {
        collections
            .entry(collection.id.clone())
            .or_insert_with(|| Collection {
                id: collection.id.clone(),
                name: collection.name.clone(),
                release_date: None,
                contains_base_ids: Vec::new(),
            });
        collection.id.clone()
    });
    let prov_class = provenance_class("skin", category, rarity);
    let derived = derive_variants(skin, variants, category, rarity, prov_class, range)?;
    let pattern = skin.pattern.as_ref().map(|pattern| pattern.name.clone());
    let phase = skin
        .phase
        .clone()
        .or_else(|| variants.iter().find_map(|variant| variant.phase.clone()));
    let base = BaseItem {
        id: skin.id.clone(),
        name: skin.name.clone(),
        item_type: "skin".to_owned(),
        weapon: Some(skin.weapon.name.clone()),
        kind: None,
        category: category.to_owned(),
        rarity: rarity.clone(),
        collection: collection_id,
        collections: Vec::new(),
        image: "placeholder-item.svg".to_owned(),
        description: plain_description(skin.description.as_deref()),
        min_float_micro: Some(range.0),
        max_float_micro: Some(range.1),
        wear_available: derived.wear_available,
        editions_available: derived.editions_available,
        stackable: false,
        provenance_class: prov_class.to_owned(),
        provenance_eligible: prov_class != "none",
        pattern,
        phase,
        souvenir_only: false,
    };
    Ok((base, derived.skus, skin.image.clone()))
}

struct FullVariantSet {
    skus: Vec<Sku>,
    wear_available: Vec<String>,
    editions_available: Vec<String>,
}

fn variant_float_range(
    base_range: Option<(i64, i64)>,
    variant: &SourceVariant,
) -> Result<Option<(i64, i64)>> {
    if variant.wear.is_some() {
        let pair = float_pair(variant.min_float, variant.max_float)
            .with_context(|| format!("variant `{}` is missing float range", variant.name))?;
        check_float_range(&variant.id, pair.0, pair.1)?;
        let base = base_range.with_context(|| {
            format!(
                "variant `{}` has a wear but its base skin has no float range",
                variant.name
            )
        })?;
        if pair.0 < base.0 || pair.1 > base.1 {
            bail!(
                "variant `{}` float range {}..{} is outside base range {}..{}",
                variant.name,
                pair.0,
                pair.1,
                base.0,
                base.1
            );
        }
        Ok(Some(pair))
    } else {
        if variant.min_float.is_some() || variant.max_float.is_some() {
            bail!("no-wear variant `{}` has a float range", variant.name);
        }
        Ok(None)
    }
}

#[allow(clippy::too_many_lines)]
fn derive_variants_full(
    skin: &SourceSkin,
    variants: &[&SourceVariant],
    category: &str,
    rarity: &str,
    prov_class: &str,
    base_range: Option<(i64, i64)>,
) -> Result<FullVariantSet> {
    let phase = skin
        .phase
        .clone()
        .or_else(|| variants.iter().find_map(|variant| variant.phase.clone()));
    let mut grouped: BTreeMap<(Option<String>, String), Vec<&SourceVariant>> = BTreeMap::new();
    for variant in variants {
        let wear = match variant.wear.as_ref() {
            Some(wear) => Some(wear_code(&wear.name).with_context(|| {
                format!(
                    "variant `{}` has unknown wear `{}`",
                    variant.name, wear.name
                )
            })?),
            None => None,
        };
        let edition = edition_of(variant)?;
        grouped
            .entry((wear.map(str::to_owned), edition.to_owned()))
            .or_default()
            .push(*variant);
    }
    if grouped.is_empty() {
        bail!("skin `{}` has no wear/edition variants", skin.name);
    }
    let mut skus = Vec::with_capacity(grouped.len());
    let mut wear_set: BTreeSet<String> = BTreeSet::new();
    let mut edition_set: BTreeSet<String> = BTreeSet::new();
    for ((wear, edition), mut rows) in grouped {
        rows.sort_by(|a, b| (a.genuine, a.id.as_str()).cmp(&(b.genuine, b.id.as_str())));
        let (variant, aliases) = rows
            .split_first()
            .context("variant group unexpectedly empty")?;
        let range = variant_float_range(base_range, variant)?;
        let sku_id = match wear.as_deref() {
            Some(wear_code) => format!("{}_{}_{}", skin.id, wear_code, edition),
            None => format!("{}_{}", skin.id, edition),
        };
        let price = skin_seed_price_cents(
            category,
            rarity,
            wear.as_deref().unwrap_or_default(),
            &edition,
            &sku_id,
        );
        let mut tags = vec![
            category.to_owned(),
            rarity.to_owned(),
            edition.clone(),
            wear.clone().unwrap_or_else(|| "no_wear".to_owned()),
        ];
        for alias in aliases {
            tags.push(format!("source_alias:{}", alias.id));
        }
        skus.push(Sku {
            id: sku_id,
            base_id: skin.id.clone(),
            kind: "unique_skin_variant".to_owned(),
            category: category.to_owned(),
            rarity: rarity.to_owned(),
            wear: wear.clone(),
            wear_name: variant.wear.as_ref().map(|wear| wear.name.clone()),
            edition: Some(edition.clone()),
            min_float_micro: range.map(|(min, _)| min),
            max_float_micro: range.map(|(_, max)| max),
            display_name: variant.name.clone(),
            market_hash_name: variant.market_hash_name.clone(),
            image: "placeholder-item.svg".to_owned(),
            seed_price_cents: price,
            liquidity_tier: liquidity_tier(category, rarity, None).to_owned(),
            tags,
            stackable: false,
            provenance_class: prov_class.to_owned(),
            provenance_eligible: prov_class != "none",
            phase: phase.clone(),
        });
        if let Some(wear) = &wear {
            wear_set.insert(wear.clone());
        }
        edition_set.insert(edition);
    }
    skus.sort_by(|a, b| {
        wear_order(a.wear.as_deref().unwrap_or_default())
            .cmp(&wear_order(b.wear.as_deref().unwrap_or_default()))
            .then_with(|| {
                edition_order(a.edition.as_deref().unwrap_or_default())
                    .cmp(&edition_order(b.edition.as_deref().unwrap_or_default()))
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    let wear_available = ["fn", "mw", "ft", "ww", "bs"]
        .into_iter()
        .filter(|wear| wear_set.contains(*wear))
        .map(str::to_owned)
        .collect();
    let editions_available = EDITION_CODES
        .into_iter()
        .filter(|edition| edition_set.contains(*edition))
        .map(str::to_owned)
        .collect();
    Ok(FullVariantSet {
        skus,
        wear_available,
        editions_available,
    })
}

/// Builds one skin base item from every source variant, keeping source ids
/// and merging only exact duplicate wear/edition rows as deterministic aliases.
pub(super) fn build_skin_full(
    skin: &SourceSkin,
    variants: &[&SourceVariant],
    rarities: &mut BTreeMap<String, (String, String)>,
    collections: &mut BTreeMap<String, Collection>,
) -> Result<(BaseItem, Vec<Sku>, String)> {
    let category = weapon_category(&skin.category.name).with_context(|| {
        format!(
            "skin `{}` uses unsupported category `{}`",
            skin.name, skin.category.name
        )
    })?;
    let rarity = &skin.rarity.id;
    record_rarity(rarities, &skin.rarity)?;
    let base_range = match (skin.min_float, skin.max_float) {
        (Some(min), Some(max)) => {
            check_float_range(&skin.id, min.0, max.0)?;
            Some((min.0, max.0))
        }
        (None, None) => None,
        _ => bail!("skin `{}` has a partial float range", skin.name),
    };
    let collection_id = skin.collections.first().map(|collection| {
        collections
            .entry(collection.id.clone())
            .or_insert_with(|| Collection {
                id: collection.id.clone(),
                name: collection.name.clone(),
                release_date: None,
                contains_base_ids: Vec::new(),
            });
        collection.id.clone()
    });
    let prov_class = provenance_class("skin", category, rarity);
    let derived = derive_variants_full(skin, variants, category, rarity, prov_class, base_range)?;
    if base_range.is_some() == derived.wear_available.is_empty() {
        bail!(
            "skin `{}` has inconsistent wear/float availability",
            skin.name
        );
    }
    let pattern = skin.pattern.as_ref().map(|pattern| pattern.name.clone());
    let phase = skin
        .phase
        .clone()
        .or_else(|| variants.iter().find_map(|variant| variant.phase.clone()));
    let base = BaseItem {
        id: skin.id.clone(),
        name: skin.name.clone(),
        item_type: "skin".to_owned(),
        weapon: Some(skin.weapon.name.clone()),
        kind: None,
        category: category.to_owned(),
        rarity: rarity.clone(),
        collection: collection_id,
        collections: Vec::new(),
        image: "placeholder-item.svg".to_owned(),
        description: plain_description(skin.description.as_deref()),
        min_float_micro: base_range.map(|(min, _)| min),
        max_float_micro: base_range.map(|(_, max)| max),
        wear_available: derived.wear_available,
        editions_available: derived.editions_available,
        stackable: false,
        provenance_class: prov_class.to_owned(),
        provenance_eligible: prov_class != "none",
        pattern,
        phase,
        souvenir_only: false,
    };
    Ok((base, derived.skus, skin.image.clone()))
}
