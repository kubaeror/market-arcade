//! Expanded catalog quality lint tests: full data passes with documented
//! exclusions, curated fixture passes, synthetic containers fail loudly and
//! the lint is wired into validate/validate-content.

use std::path::{Path, PathBuf};

use importer::builder::EXCLUDED_BASE_ITEM_IDS;
use importer::model::Catalog;
use importer::validate::{
    LintIssue, NON_TRADABLE_CATEGORY_POLICIES, load_catalog, validate_catalog,
    validate_catalog_quality,
};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn curated_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
}

fn curated() -> Catalog {
    load_catalog(&curated_dir()).expect("curated catalog")
}

fn codes(issues: &[LintIssue]) -> Vec<&str> {
    issues.iter().map(|issue| issue.code.as_str()).collect()
}

fn has_issue(issues: &[LintIssue], code: &str, subject: &str) -> bool {
    issues
        .iter()
        .any(|issue| issue.code == code && issue.subject == subject)
}

#[test]
fn full_catalog_lint_passes_with_documented_exclusions() {
    let catalog = load_catalog(&data_dir()).expect("full catalog");
    let issues = validate_catalog_quality(&catalog);
    assert!(issues.is_empty(), "full catalog lint issues: {issues:#?}");

    assert_eq!(EXCLUDED_BASE_ITEM_IDS.len(), 16);
    for id in EXCLUDED_BASE_ITEM_IDS {
        assert!(
            !catalog.base_items.iter().any(|base| base.id == id),
            "excluded base `{id}` must be absent"
        );
    }
    assert!(
        NON_TRADABLE_CATEGORY_POLICIES
            .iter()
            .any(|(category, _)| *category == "keys")
    );
    assert!(
        NON_TRADABLE_CATEGORY_POLICIES
            .iter()
            .any(|(category, _)| *category == "collectibles")
    );
    assert!(
        NON_TRADABLE_CATEGORY_POLICIES
            .iter()
            .any(|(category, _)| *category == "stickers")
    );
}

#[test]
fn curated_fixture_lint_is_clean() {
    let catalog = curated();
    let issues = validate_catalog_quality(&catalog);
    assert!(issues.is_empty(), "curated lint issues: {issues:#?}");
}

#[test]
fn synthetic_capsule_without_odds_and_name_fails_lint() {
    let mut catalog = curated();
    let target = catalog
        .containers
        .iter()
        .position(|container| container.kind == "sticker_capsule")
        .expect("sticker capsule container");
    let container_id = catalog.containers[target].id.clone();
    let container = &mut catalog.containers[target];
    container.drop_table.clear();
    container.name.clear();
    container.image.clear();

    let issues = validate_catalog_quality(&catalog);
    assert!(
        has_issue(&issues, "missing_container_odds", &container_id),
        "{issues:#?}"
    );
    assert!(
        has_issue(&issues, "missing_container_name", &container_id),
        "{issues:#?}"
    );
    assert!(
        has_issue(&issues, "missing_container_image", &container_id),
        "{issues:#?}"
    );
}

#[test]
fn invalid_container_odds_sum_is_reported() {
    let mut catalog = curated();
    let container_id = catalog.containers[0].id.clone();
    catalog.containers[0].drop_table[0].probability_bps += 1;

    let issues = validate_catalog_quality(&catalog);
    assert!(
        has_issue(&issues, "invalid_container_odds", &container_id),
        "{issues:#?}"
    );
}

#[test]
fn market_name_less_unopenable_container_fails_lint() {
    let mut catalog = curated();
    let target = catalog
        .containers
        .iter()
        .position(|container| container.kind != "case")
        .expect("non-case container");
    let id = catalog.containers[target].id.clone();
    catalog.containers.remove(target);
    for base in &mut catalog.base_items {
        if base.id == id {
            base.name.clear();
            base.image.clear();
        }
    }
    for sku in &mut catalog.skus {
        if sku.base_id == id {
            sku.market_hash_name = None;
        }
    }

    let issues = validate_catalog_quality(&catalog);
    assert!(
        has_issue(&issues, "unobtainable_container", &id),
        "{issues:#?}"
    );
    assert!(has_issue(&issues, "missing_base_name", &id), "{issues:#?}");
    assert!(has_issue(&issues, "missing_base_image", &id), "{issues:#?}");
}

#[test]
fn non_openable_container_with_market_name_is_allowed() {
    let mut catalog = curated();
    let target = catalog
        .containers
        .iter()
        .position(|container| !container.requires_key)
        .expect("keyless container");
    let id = catalog.containers[target].id.clone();
    catalog.containers.remove(target);
    for sku in &mut catalog.skus {
        if sku.base_id == id {
            sku.market_hash_name = Some("Collector Source Pack".to_owned());
        }
    }

    let issues = validate_catalog_quality(&catalog);
    assert!(
        !has_issue(&issues, "unobtainable_container", &id),
        "{issues:#?}"
    );
}

#[test]
fn documented_excluded_container_is_not_flagged_as_unobtainable() {
    let mut catalog = curated();
    let excluded_id = EXCLUDED_BASE_ITEM_IDS[0];
    let mut base = catalog
        .base_items
        .iter()
        .find(|base| base.item_type == "container")
        .expect("container base")
        .clone();
    base.id = excluded_id.to_owned();
    base.name = "Unreleased Capsule".to_owned();
    catalog.base_items.push(base);

    let issues = validate_catalog_quality(&catalog);
    assert!(
        !has_issue(&issues, "unobtainable_container", excluded_id),
        "{issues:#?}"
    );
}

#[test]
fn undocumented_non_tradable_category_fails_lint() {
    let mut catalog = curated();
    let pin = catalog
        .base_items
        .iter_mut()
        .find(|base| base.category == "pins")
        .expect("pin base");
    pin.souvenir_only = true;

    let issues = validate_catalog_quality(&catalog);
    assert!(
        has_issue(&issues, "undocumented_non_tradable_category", "pins"),
        "{issues:#?}"
    );
}

#[test]
fn lint_issues_are_deterministically_sorted() {
    let mut catalog = curated();
    catalog.containers[0].drop_table.clear();
    catalog.containers[1].name.clear();
    catalog.containers[2].drop_table.clear();
    let first = validate_catalog_quality(&catalog);
    let second = validate_catalog_quality(&catalog);
    assert_eq!(first, second);
    let mut sorted = first.clone();
    sorted
        .sort_by(|a, b| (&a.code, &a.subject, &a.message).cmp(&(&b.code, &b.subject, &b.message)));
    assert_eq!(first, sorted);
    assert!(codes(&first).contains(&"missing_container_odds"));
}

#[test]
fn lint_is_wired_into_validate_catalog_and_validate_content() {
    let mut catalog = curated();
    let target = catalog
        .containers
        .iter()
        .position(|container| container.kind != "case")
        .expect("non-case container");
    let id = catalog.containers[target].id.clone();
    catalog.containers.remove(target);
    for sku in &mut catalog.skus {
        if sku.base_id == id {
            sku.market_hash_name = None;
        }
    }

    let err = validate_catalog(&catalog, &curated_dir().join("images"))
        .expect_err("validate_catalog must surface lint issues");
    assert!(
        err.to_string().contains("unobtainable_container"),
        "{err:#}"
    );
    assert!(err.to_string().contains(&id), "{err:#}");

    let bundle = importer::content::validate::load_content(&curated_dir().join("content"))
        .expect("curated content loads");
    let err = importer::content::validate::validate_bundle(&catalog, &bundle)
        .expect_err("validate_bundle must surface lint issues");
    assert!(
        err.to_string().contains("unobtainable_container"),
        "{err:#}"
    );
}
