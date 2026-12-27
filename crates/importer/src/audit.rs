//! Offline deterministic catalog audit and drift report.
//!
//! Reads only `<data-dir>/catalog.json` (no images, pricebook, database or
//! network) and combines per-category counts, container availability,
//! non-tradable policy coverage, the documented excluded-id allowlist and the
//! expanded [`crate::validate::validate_catalog_quality`] lint issues into one
//! stable report. Every collection is sorted or keyed by `BTreeMap`, so the
//! human and `--json` output is byte-for-byte reproducible.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::builder::EXCLUDED_BASE_ITEM_IDS;
use crate::model::{Catalog, is_base_item_tradable};
use crate::validate::{
    LintIssue, NON_TRADABLE_CATEGORY_POLICIES, load_catalog, validate_catalog_quality,
};

/// Per-category base/SKU/container counts in one catalog audit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryAudit {
    /// Human-readable category name from `catalog.categories`.
    pub name: String,
    /// Total base items in this category.
    pub base_items: usize,
    /// Tradable base items in this category.
    pub tradable_base_items: usize,
    /// Non-tradable base items in this category.
    pub non_tradable_base_items: usize,
    /// Total SKUs in this category.
    pub skus: usize,
    /// Openable/defined container entities whose base item is in this category.
    pub containers: usize,
}

impl CategoryAudit {
    fn new(name: String) -> Self {
        Self {
            name,
            base_items: 0,
            tradable_base_items: 0,
            non_tradable_base_items: 0,
            skus: 0,
            containers: 0,
        }
    }
}

/// Container availability summary for one catalog audit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerAudit {
    /// Total container entities in `catalog.containers`.
    pub total: usize,
    /// Containers with a non-empty drop table.
    pub openable: usize,
    /// Containers whose drop table is empty.
    pub missing_odds: usize,
    /// Containers that consume a matching key.
    pub key_required: usize,
    /// Containers that open without a key.
    pub keyless: usize,
    /// Container counts keyed by container kind.
    pub by_kind: BTreeMap<String, usize>,
}

/// Non-tradable policy detail for one category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NonTradableCategoryAudit {
    /// Documented policy text, or `None` when the category is not allowlisted.
    pub policy: Option<String>,
    /// Total base items in this category.
    pub base_items: usize,
    /// Tradable base items in this category.
    pub tradable_base_items: usize,
    /// Non-tradable base items in this category.
    pub non_tradable_base_items: usize,
    /// Total SKUs in this category.
    pub skus: usize,
}

/// Non-tradable policy summary for one catalog audit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NonTradableAudit {
    /// Total tradable base items.
    pub tradable_base_items: usize,
    /// Total non-tradable base items.
    pub non_tradable_base_items: usize,
    /// Documented policy categories plus any undocumented non-tradable category.
    pub categories: BTreeMap<String, NonTradableCategoryAudit>,
}

/// Top-level summary counters for one catalog audit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditSummary {
    /// Total base items.
    pub base_items: usize,
    /// Total SKUs.
    pub skus: usize,
    /// Total container entities.
    pub containers: usize,
    /// Number of audited category rows.
    pub categories: usize,
    /// Total tradable base items.
    pub tradable_base_items: usize,
    /// Total non-tradable base items.
    pub non_tradable_base_items: usize,
    /// Aggregate count of missing base/SKU/container name issues.
    pub missing_names: usize,
    /// Aggregate count of missing base/SKU/container image issues.
    pub missing_images: usize,
    /// Aggregate count of containers with a missing drop table/odds.
    pub missing_odds: usize,
    /// Number of lint issues.
    pub issue_count: usize,
    /// Whether the audit found no issues.
    pub clean: bool,
}

/// Complete deterministic offline catalog audit report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogAudit {
    /// Catalog schema version.
    pub schema_version: u32,
    /// Catalog semantic version.
    pub catalog_version: String,
    /// Catalog generation timestamp (metadata only; never rewritten).
    pub generated_at: String,
    /// Top-level summary counters.
    pub summary: AuditSummary,
    /// Per-category counts sorted by category id.
    pub categories: BTreeMap<String, CategoryAudit>,
    /// Container availability counts and kind breakdown.
    pub containers: ContainerAudit,
    /// Sorted documented excluded base item ids.
    pub excluded_ids: Vec<String>,
    /// Non-tradable classification and policy coverage summary.
    pub non_tradable: NonTradableAudit,
    /// Sorted catalog quality lint issues.
    pub issues: Vec<LintIssue>,
}

impl CatalogAudit {
    /// Whether the audit reported no issues.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }

    /// Serializes the report as deterministic pretty-printed JSON.
    ///
    /// # Errors
    ///
    /// Returns an error if JSON serialization fails.
    pub fn to_json_pretty(&self) -> Result<String> {
        serde_json::to_string_pretty(self).context("failed to serialize catalog audit report")
    }
}

fn count_issues_with_codes(issues: &[LintIssue], codes: &[&str]) -> usize {
    issues
        .iter()
        .filter(|issue| codes.contains(&issue.code.as_str()))
        .count()
}

/// Loads `<data_dir>/catalog.json` and returns its deterministic audit report.
///
/// Performs no network access and reads no images, pricebook or database.
///
/// # Errors
///
/// Returns an error when `catalog.json` is missing or cannot be decoded.
pub fn audit_data_dir(data_dir: &Path) -> Result<CatalogAudit> {
    let catalog = load_catalog(data_dir).with_context(|| {
        format!(
            "failed to load catalog for audit in `{}`",
            data_dir.display()
        )
    })?;
    Ok(audit_catalog(&catalog))
}

/// Audits an already-decoded catalog without performing any I/O.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn audit_catalog(catalog: &Catalog) -> CatalogAudit {
    let issues = validate_catalog_quality(catalog);
    let excluded_ids: Vec<String> = EXCLUDED_BASE_ITEM_IDS
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();

    let mut categories: BTreeMap<String, CategoryAudit> = catalog
        .categories
        .iter()
        .map(|category| {
            (
                category.id.clone(),
                CategoryAudit::new(category.name.clone()),
            )
        })
        .collect();

    let mut tradable_base_items = 0_usize;
    let mut non_tradable_base_items = 0_usize;
    let mut base_categories: BTreeMap<&str, &str> = BTreeMap::new();
    for base in &catalog.base_items {
        base_categories.insert(base.id.as_str(), base.category.as_str());
        let category = categories
            .entry(base.category.clone())
            .or_insert_with(|| CategoryAudit::new(base.category.clone()));
        category.base_items += 1;
        if is_base_item_tradable(base) {
            category.tradable_base_items += 1;
            tradable_base_items += 1;
        } else {
            category.non_tradable_base_items += 1;
            non_tradable_base_items += 1;
        }
    }

    for sku in &catalog.skus {
        let category = categories
            .entry(sku.category.clone())
            .or_insert_with(|| CategoryAudit::new(sku.category.clone()));
        category.skus += 1;
    }

    let mut by_kind = BTreeMap::new();
    let mut openable = 0_usize;
    let mut container_missing_odds = 0_usize;
    let mut key_required = 0_usize;
    let mut keyless = 0_usize;
    for container in &catalog.containers {
        *by_kind.entry(container.kind.clone()).or_insert(0) += 1;
        if container.drop_table.is_empty() {
            container_missing_odds += 1;
        } else {
            openable += 1;
        }
        if container.requires_key {
            key_required += 1;
        } else {
            keyless += 1;
        }
        if let Some(category) = base_categories.get(container.id.as_str())
            && let Some(entry) = categories.get_mut(*category)
        {
            entry.containers += 1;
        }
    }

    let policy_map: BTreeMap<&str, &str> = NON_TRADABLE_CATEGORY_POLICIES.iter().copied().collect();
    let mut non_tradable_categories: BTreeMap<String, NonTradableCategoryAudit> = policy_map
        .iter()
        .map(|(category, policy)| {
            (
                (*category).to_owned(),
                NonTradableCategoryAudit {
                    policy: Some((*policy).to_owned()),
                    base_items: 0,
                    tradable_base_items: 0,
                    non_tradable_base_items: 0,
                    skus: 0,
                },
            )
        })
        .collect();
    for base in &catalog.base_items {
        let tradable = is_base_item_tradable(base);
        if policy_map.contains_key(base.category.as_str()) || !tradable {
            let entry = non_tradable_categories
                .entry(base.category.clone())
                .or_insert_with(|| NonTradableCategoryAudit {
                    policy: policy_map
                        .get(base.category.as_str())
                        .map(|policy| (*policy).to_owned()),
                    base_items: 0,
                    tradable_base_items: 0,
                    non_tradable_base_items: 0,
                    skus: 0,
                });
            entry.base_items += 1;
            if tradable {
                entry.tradable_base_items += 1;
            } else {
                entry.non_tradable_base_items += 1;
            }
        }
    }
    for sku in &catalog.skus {
        if let Some(entry) = non_tradable_categories.get_mut(&sku.category) {
            entry.skus += 1;
        }
    }

    let missing_names = count_issues_with_codes(
        &issues,
        &[
            "missing_base_name",
            "missing_sku_name",
            "missing_container_name",
        ],
    );
    let missing_images = count_issues_with_codes(
        &issues,
        &[
            "missing_base_image",
            "missing_sku_image",
            "missing_container_image",
        ],
    );
    let missing_odds = count_issues_with_codes(&issues, &["missing_container_odds"]);

    let summary = AuditSummary {
        base_items: catalog.base_items.len(),
        skus: catalog.skus.len(),
        containers: catalog.containers.len(),
        categories: categories.len(),
        tradable_base_items,
        non_tradable_base_items,
        missing_names,
        missing_images,
        missing_odds,
        issue_count: issues.len(),
        clean: issues.is_empty(),
    };

    CatalogAudit {
        schema_version: catalog.schema_version,
        catalog_version: catalog.catalog_version.clone(),
        generated_at: catalog.generated_at.clone(),
        summary,
        categories,
        containers: ContainerAudit {
            total: catalog.containers.len(),
            openable,
            missing_odds: container_missing_odds,
            key_required,
            keyless,
            by_kind,
        },
        excluded_ids,
        non_tradable: NonTradableAudit {
            tradable_base_items,
            non_tradable_base_items,
            categories: non_tradable_categories,
        },
        issues,
    }
}
