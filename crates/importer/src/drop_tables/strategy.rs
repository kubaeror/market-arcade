use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use crate::model::BaseItem;
use crate::source::{SourceCrate, SourceCrateItem};

use super::RARE_SPECIAL_BPS;
use super::shared::expected_base_types;
use super::weights::{allocate_group_bps, normalize_weights};

/// Key-resolution and allocation strategy for building drop tables.
///
/// The curated name strategy resolves outcomes by display name, skips
/// unresolved/wrong-type items and allocates group weights with
/// [`normalize_weights`]. The full-catalog id strategy resolves outcomes by
/// source item id, reports unknown/type errors and allocates with
/// [`allocate_group_bps`].
#[derive(Clone, Copy)]
pub(super) enum KeyStrategy<'a> {
    Name(&'a BTreeMap<&'a str, &'a BaseItem>),
    Id(&'a BTreeMap<&'a str, &'a BaseItem>),
}

pub(super) fn validate_kind(kind: &str) -> Result<()> {
    if expected_base_types(kind).is_none() {
        bail!("unsupported container kind `{kind}`");
    }
    Ok(())
}

fn resolve_base<'a>(
    kind: &str,
    item_name: &str,
    bases_by_name: &'a BTreeMap<&'a str, &'a BaseItem>,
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

fn collect_groups<'a, 'i>(
    strategy: &KeyStrategy<'a>,
    krate: &SourceCrate,
    kind: &str,
    items: impl IntoIterator<Item = &'i SourceCrateItem>,
) -> Result<BTreeMap<String, Vec<&'a BaseItem>>> {
    let mut grouped: BTreeMap<String, BTreeMap<&'a str, &'a BaseItem>> = BTreeMap::new();
    for item in items {
        let Some(base) = strategy.resolve_group_item(krate, kind, item)? else {
            continue;
        };
        grouped
            .entry(base.rarity.clone())
            .or_default()
            .insert(base.id.as_str(), base);
    }
    Ok(grouped
        .into_iter()
        .map(|(rarity, map)| {
            let mut bases: Vec<&'a BaseItem> = map.into_values().collect();
            bases.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
            (rarity, bases)
        })
        .collect())
}

impl<'a> KeyStrategy<'a> {
    fn resolve_group_item(
        &self,
        krate: &SourceCrate,
        kind: &str,
        item: &SourceCrateItem,
    ) -> Result<Option<&'a BaseItem>> {
        match self {
            Self::Name(bases) => Ok(resolve_base(kind, &item.name, bases)),
            Self::Id(bases) => {
                let Some(expected) = expected_base_types(kind) else {
                    bail!("unsupported container kind `{kind}`");
                };
                let base = bases.get(item.id.as_str()).with_context(|| {
                    format!(
                        "container `{}` outcome references unknown source item `{}`",
                        krate.id, item.id
                    )
                })?;
                if !expected.contains(&base.item_type.as_str()) {
                    bail!(
                        "container `{}` outcome `{}` has type `{}`, expected {}",
                        krate.id,
                        item.id,
                        base.item_type,
                        expected.join("/")
                    );
                }
                Ok(Some(*base))
            }
        }
    }

    pub(super) fn case_groups(
        &self,
        krate: &SourceCrate,
    ) -> Result<BTreeMap<String, Vec<&'a BaseItem>>> {
        collect_groups(self, krate, "case", krate.contains.iter())
    }

    pub(super) fn other_groups(
        &self,
        krate: &SourceCrate,
        kind: &str,
    ) -> Result<BTreeMap<String, Vec<&'a BaseItem>>> {
        match self {
            Self::Name(_) => collect_groups(self, krate, kind, krate.contains.iter()),
            Self::Id(_) => collect_groups(
                self,
                krate,
                kind,
                krate.contains.iter().chain(krate.contains_rare.iter()),
            ),
        }
    }

    pub(super) fn resolve_case_rare(
        &self,
        krate: &SourceCrate,
        item: &SourceCrateItem,
    ) -> Result<Option<&'a BaseItem>> {
        match self {
            Self::Name(bases) => {
                let base = resolve_base("case", &item.name, bases);
                Ok(base.filter(|base| matches!(base.category.as_str(), "knives" | "gloves")))
            }
            Self::Id(bases) => {
                let base = bases.get(item.id.as_str()).with_context(|| {
                    format!(
                        "case `{}` rare outcome references unknown source item `{}`",
                        krate.name, item.id
                    )
                })?;
                if base.item_type != "skin"
                    || !matches!(base.category.as_str(), "knives" | "gloves")
                {
                    bail!(
                        "case `{}` rare outcome `{}` is not a knife/glove skin",
                        krate.name,
                        item.id
                    );
                }
                Ok(Some(*base))
            }
        }
    }

    pub(super) fn rare_bps(&self, krate: &SourceCrate, rare_count: usize) -> Result<i64> {
        match self {
            Self::Name(_) => Ok(if rare_count == 0 { 0 } else { RARE_SPECIAL_BPS }),
            Self::Id(_) => {
                let count = i64::try_from(rare_count).context("rare outcome count overflow")?;
                if count >= 10_000 {
                    bail!("case `{}` has too many rare outcomes", krate.name);
                }
                Ok(if rare_count == 0 {
                    0
                } else {
                    RARE_SPECIAL_BPS.max(count)
                })
            }
        }
    }

    pub(super) fn allocate_groups(
        &self,
        weights: &[i64],
        counts: &[usize],
        total: i64,
    ) -> Result<Vec<i64>> {
        match self {
            Self::Name(_) => normalize_weights(weights, total),
            Self::Id(_) => allocate_group_bps(weights, counts, total),
        }
    }

    pub(super) fn case_empty_message(&self, krate: &SourceCrate) -> String {
        match self {
            Self::Name(_) => format!(
                "case `{}` has no curated regular drop outcomes; add its skins to SELECTED_SKINS",
                krate.name
            ),
            Self::Id(_) => format!("case `{}` has no regular drop outcomes", krate.name),
        }
    }

    pub(super) fn other_empty_message(&self, krate: &SourceCrate) -> String {
        match self {
            Self::Name(_) => format!(
                "container `{}` has no curated drop outcomes; add its items to the selection",
                krate.name
            ),
            Self::Id(_) => format!("container `{}` has no drop outcomes", krate.name),
        }
    }
}
