//! Expanded catalog quality lint.
//!
//! This is a pure, deterministic quality pass over an already-decoded
//! [`Catalog`] (no filesystem or network access). It complements the strict
//! `validate_catalog` invariants with obtainability/odds/name/image checks and
//! an explicit non-tradable policy allowlist so drift is reported as stable
//! [`LintIssue`] rows rather than a single first failure.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::builder::{EXCLUDED_BASE_ITEM_IDS, is_excluded_base_item};
use crate::model::{Catalog, is_base_item_tradable};

/// Machine-readable non-tradable category policies documented in
/// `docs/CATALOG.md`. Every category containing a non-tradable base item must
/// be covered here or the lint reports an undocumented policy.
pub const NON_TRADABLE_CATEGORY_POLICIES: [(&str, &str); 3] = [
    (
        "keys",
        "Keys are non-tradable: retail-sellable at normal price only, never traded, no promos or buyback.",
    ),
    (
        "collectibles",
        "Collectibles are non-tradable regardless of kind and hidden from retail, promos, intake, buyback and trading.",
    ),
    (
        "stickers",
        "Souvenir-only stickers are non-tradable and hidden from retail, promos, intake, buyback and trading; capsule stickers stay tradable.",
    ),
];

/// One deterministic catalog quality lint finding.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LintIssue {
    /// Stable machine code (for example `unobtainable_container`).
    pub code: String,
    /// Offending entity id (or category id for policy issues).
    pub subject: String,
    /// Human-readable explanation.
    pub message: String,
}

impl fmt::Display for LintIssue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} `{}`: {}",
            self.code, self.subject, self.message
        )
    }
}

impl LintIssue {
    fn new(code: &str, subject: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            subject: subject.to_owned(),
            message: message.into(),
        }
    }
}

/// Checks expanded catalog quality rules and returns sorted issues.
///
/// Rules:
/// - every container base is openable (has a non-empty drop table), carries a
///   SKU market name, or is a documented exclusion;
/// - container drop tables must be present and sum to 10,000 bps with positive
///   probabilities;
/// - base items, SKUs and container entries must have non-empty names/images;
/// - every non-tradable base category is covered by
///   [`NON_TRADABLE_CATEGORY_POLICIES`];
/// - documented exclusions must not be present in the catalog.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn validate_catalog_quality(catalog: &Catalog) -> Vec<LintIssue> {
    let mut issues = Vec::new();
    let mut skus_by_base: BTreeMap<&str, Vec<&crate::model::Sku>> = BTreeMap::new();
    for sku in &catalog.skus {
        skus_by_base
            .entry(sku.base_id.as_str())
            .or_default()
            .push(sku);
        if sku.display_name.trim().is_empty() {
            issues.push(LintIssue::new(
                "missing_sku_name",
                &sku.id,
                "SKU display_name must not be empty",
            ));
        }
        if sku.image.trim().is_empty() {
            issues.push(LintIssue::new(
                "missing_sku_image",
                &sku.id,
                "SKU image filename must not be empty",
            ));
        }
    }

    let mut openable_containers = BTreeSet::new();
    for container in &catalog.containers {
        if container.name.trim().is_empty() {
            issues.push(LintIssue::new(
                "missing_container_name",
                &container.id,
                "container name must not be empty",
            ));
        }
        if container.image.trim().is_empty() {
            issues.push(LintIssue::new(
                "missing_container_image",
                &container.id,
                "container image filename must not be empty",
            ));
        }
        if container.drop_table.is_empty() {
            issues.push(LintIssue::new(
                "missing_container_odds",
                &container.id,
                "container drop table must contain at least one odds row",
            ));
        } else {
            openable_containers.insert(container.id.as_str());
            let sum: i64 = container
                .drop_table
                .iter()
                .map(|entry| entry.probability_bps)
                .sum();
            let has_non_positive = container
                .drop_table
                .iter()
                .any(|entry| entry.probability_bps <= 0);
            if sum != crate::model::BPS_DENOMINATOR || has_non_positive {
                issues.push(LintIssue::new(
                    "invalid_container_odds",
                    &container.id,
                    format!(
                        "container drop table must sum to {} bps with positive rows (found {sum})",
                        crate::model::BPS_DENOMINATOR
                    ),
                ));
            }
        }
        if is_excluded_base_item(&container.id) {
            issues.push(LintIssue::new(
                "excluded_item_present",
                &container.id,
                "documented excluded id must not be present in the catalog",
            ));
        }
    }

    let policy_categories: BTreeSet<&str> = NON_TRADABLE_CATEGORY_POLICIES
        .iter()
        .map(|(category, _)| *category)
        .collect();
    let mut non_tradable_categories = BTreeSet::new();

    for base in &catalog.base_items {
        if base.name.trim().is_empty() {
            issues.push(LintIssue::new(
                "missing_base_name",
                &base.id,
                "base item name must not be empty",
            ));
        }
        if base.image.trim().is_empty() {
            issues.push(LintIssue::new(
                "missing_base_image",
                &base.id,
                "base item image filename must not be empty",
            ));
        }
        if is_excluded_base_item(&base.id) {
            issues.push(LintIssue::new(
                "excluded_item_present",
                &base.id,
                "documented excluded id must not be present in the catalog",
            ));
        }
        if base.item_type == "container" {
            let has_market_name = skus_by_base.get(base.id.as_str()).is_some_and(|skus| {
                skus.iter().any(|sku| {
                    sku.market_hash_name
                        .as_deref()
                        .is_some_and(|name| !name.trim().is_empty())
                })
            });
            if !openable_containers.contains(base.id.as_str())
                && !has_market_name
                && !is_excluded_base_item(&base.id)
            {
                issues.push(LintIssue::new(
                    "unobtainable_container",
                    &base.id,
                    "container must have a drop table, a SKU market name or a documented exclusion",
                ));
            }
        }
        if !is_base_item_tradable(base) {
            non_tradable_categories.insert(base.category.as_str());
        }
    }

    for category in non_tradable_categories {
        if !policy_categories.contains(category) {
            issues.push(LintIssue::new(
                "undocumented_non_tradable_category",
                category,
                "category contains non-tradable items without a documented policy",
            ));
        }
    }

    // Mention the allowlist so callers/tests can assert the full known set is
    // considered without reading builder internals.
    debug_assert_eq!(EXCLUDED_BASE_ITEM_IDS.len(), 16);

    issues.sort();
    issues.dedup();
    issues
}

/// Returns a descriptive error when [`validate_catalog_quality`] reports any
/// issue. Used to wire the lint into `validate` and `validate-content`.
pub(crate) fn ensure_catalog_quality(catalog: &Catalog) -> Result<()> {
    let issues = validate_catalog_quality(catalog);
    if issues.is_empty() {
        return Ok(());
    }
    let rendered = issues
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ");
    bail!("catalog quality lint failed: {rendered}");
}
