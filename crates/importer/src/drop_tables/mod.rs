//! Container drop-table construction from source crate contents.
//!
//! Weapon cases use the familiar CS2 rarity ladder (Mil-Spec 79.92%, Restricted
//! 15.98%, Classified 3.20%, Covert 0.64%, rare special 0.26%) with uniform
//! distribution inside each rarity group. Sticker/pin capsules and souvenir
//! packages use normalized rarity weights and are uniform within rarity.

mod id;
mod name;
mod shared;
#[cfg(test)]
mod tests;
mod weights;

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::model::{BaseItem, DropEntry, Sku};
use crate::source::SourceCrate;
use id::{build_case_table_by_id, build_other_table_by_id};
use name::{build_case_table, build_other_table};
use shared::expected_base_types;
pub use weights::{allocate_uniform, case_group_weight, generic_group_weight, normalize_weights};

/// Probability reserved for rare knife/glove outcomes in weapon cases.
pub const RARE_SPECIAL_BPS: i64 = 26;
/// Per-outcome `StatTrak` upgrade chance for weapon cases (10%).
pub const STAT_TRAK_CHANCE_BPS: i64 = 1_000;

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
    bases_by_name: &std::collections::BTreeMap<&str, &BaseItem>,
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
    bases_by_id: &std::collections::BTreeMap<&str, &BaseItem>,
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
