//! Offline catalog audit tests: the curated/full catalogs audit clean with
//! deterministic JSON, synthetic issues are reported with stable field order
//! and the CLI exits nonzero on any issue without touching the network.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use domain::catalog::is_base_item_tradable;
use importer::audit::{CatalogAudit, audit_catalog, audit_data_dir};
use importer::builder::EXCLUDED_BASE_ITEM_IDS;
use importer::model::Catalog;
use importer::validate::{NON_TRADABLE_CATEGORY_POLICIES, load_catalog};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn curated_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vault730-importer"))
        .args(args)
        .output()
        .expect("run importer CLI")
}

fn write_catalog(dir: &Path, catalog: &Catalog) {
    let text = serde_json::to_string_pretty(catalog).expect("serialize synthetic catalog");
    fs::write(dir.join("catalog.json"), text).expect("write synthetic catalog.json");
}

fn assert_issue_fields_ordered(json: &str) {
    let code = json.find("\"code\"").expect("issue code field");
    let subject = json.find("\"subject\"").expect("issue subject field");
    let message = json.find("\"message\"").expect("issue message field");
    assert!(code < subject, "issue code must precede subject");
    assert!(subject < message, "issue subject must precede message");
}

fn assert_report_fields_ordered(json: &str) {
    let fields = [
        "\"schema_version\"",
        "\"catalog_version\"",
        "\"generated_at\"",
        "\"summary\"",
        "\"categories\"",
        "\"containers\"",
        "\"excluded_ids\"",
        "\"non_tradable\"",
        "\"issues\"",
    ];
    let mut previous = 0;
    for field in fields {
        let needle = format!("\n  {field}");
        let index = json
            .find(&needle)
            .unwrap_or_else(|| panic!("missing top-level report field {field}"));
        assert!(
            index > previous,
            "report field {field} is out of deterministic order"
        );
        previous = index;
    }
}

fn assert_summary_fields_ordered(json: &str) {
    let start = json
        .find("\"summary\": {")
        .expect("summary object in report JSON");
    let summary = &json[start..];
    let fields = [
        "\"base_items\"",
        "\"skus\"",
        "\"containers\"",
        "\"categories\"",
        "\"tradable_base_items\"",
        "\"non_tradable_base_items\"",
        "\"missing_names\"",
        "\"missing_images\"",
        "\"missing_odds\"",
        "\"issue_count\"",
        "\"clean\"",
    ];
    let mut previous = 0;
    for field in fields {
        let needle = format!("\n    {field}");
        let index = summary
            .find(&needle)
            .unwrap_or_else(|| panic!("missing summary field {field}"));
        assert!(
            index > previous,
            "summary field {field} is out of deterministic order"
        );
        previous = index;
    }
}

#[test]
fn curated_fixture_audit_is_clean_and_counts_match_catalog() {
    let catalog = load_catalog(&curated_dir()).expect("curated catalog");
    let report: CatalogAudit = audit_data_dir(&curated_dir()).expect("audit curated fixture");
    assert_eq!(report, audit_catalog(&catalog));
    assert!(report.summary.clean, "issues: {:#?}", report.issues);
    assert_eq!(report.issues, Vec::new());
    assert_eq!(report.summary.base_items, catalog.base_items.len());
    assert_eq!(report.summary.skus, catalog.skus.len());
    assert_eq!(report.summary.containers, catalog.containers.len());
    assert_eq!(report.summary.categories, catalog.categories.len());
    assert_eq!(report.summary.missing_names, 0);
    assert_eq!(report.summary.missing_images, 0);
    assert_eq!(report.summary.missing_odds, 0);
    assert_eq!(report.containers.total, catalog.containers.len());
    assert!(report.containers.openable > 0);
    assert_eq!(
        report.containers.missing_odds,
        catalog
            .containers
            .iter()
            .filter(|container| container.drop_table.is_empty())
            .count()
    );
    assert_eq!(
        report.containers.key_required + report.containers.keyless,
        report.containers.total
    );
    assert_eq!(
        report.containers.by_kind.values().sum::<usize>(),
        report.containers.total
    );

    let non_tradable = catalog
        .base_items
        .iter()
        .filter(|base| !is_base_item_tradable(base))
        .count();
    assert_eq!(report.summary.non_tradable_base_items, non_tradable);
    assert_eq!(
        report.summary.tradable_base_items + report.summary.non_tradable_base_items,
        report.summary.base_items
    );
    for (category, policy) in NON_TRADABLE_CATEGORY_POLICIES {
        let entry = report
            .non_tradable
            .categories
            .get(category)
            .unwrap_or_else(|| panic!("missing non-tradable policy summary for {category}"));
        assert_eq!(entry.policy.as_deref(), Some(policy));
        let expected = catalog
            .base_items
            .iter()
            .filter(|base| base.category == category && !is_base_item_tradable(base))
            .count();
        assert_eq!(entry.non_tradable_base_items, expected, "{category}");
    }
}

#[test]
fn full_catalog_audit_is_clean_and_deterministic() {
    let report = audit_data_dir(&data_dir()).expect("audit full data");
    assert!(
        report.summary.clean,
        "full audit issues: {:#?}",
        report.issues
    );
    assert_eq!(report.issues, Vec::new());
    assert_eq!(report.summary.issue_count, 0);
    assert_eq!(report.summary.missing_names, 0);
    assert_eq!(report.summary.missing_images, 0);
    assert_eq!(report.summary.missing_odds, 0);
    assert_eq!(report.excluded_ids.len(), EXCLUDED_BASE_ITEM_IDS.len());
    assert!(
        report
            .non_tradable
            .categories
            .get("stickers")
            .is_some_and(|entry| entry.non_tradable_base_items > 0),
        "full catalog includes souvenir-only stickers"
    );

    let expected_excluded: Vec<String> = BTreeSet::from(EXCLUDED_BASE_ITEM_IDS)
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    assert_eq!(report.excluded_ids, expected_excluded);

    let first = report.to_json_pretty().expect("serialize audit report");
    let second = audit_data_dir(&data_dir())
        .expect("audit full data again")
        .to_json_pretty()
        .expect("serialize audit report again");
    assert_eq!(first, second, "audit JSON must be deterministic");
    assert_report_fields_ordered(&first);

    let parsed: serde_json::Value = serde_json::from_str(&first).expect("parse report JSON");
    assert_eq!(parsed["summary"]["clean"], serde_json::json!(true));
    assert_eq!(parsed["summary"]["missing_names"], serde_json::json!(0));
    assert_eq!(parsed["summary"]["missing_images"], serde_json::json!(0));
    assert_eq!(parsed["summary"]["missing_odds"], serde_json::json!(0));
    assert_eq!(
        parsed["excluded_ids"]
            .as_array()
            .expect("excluded ids")
            .len(),
        EXCLUDED_BASE_ITEM_IDS.len()
    );
    assert!(parsed["categories"].get("rifles").is_some());
    assert!(parsed["containers"]["by_kind"].get("case").is_some());
    assert_eq!(parsed["issues"], serde_json::json!([]));
}

#[test]
fn cli_full_data_json_exit_status_and_text_output() {
    let data = data_dir();
    let data_arg = data.to_str().expect("utf-8 data dir");
    let first = run_cli(&["audit-catalog", "--data-dir", data_arg, "--json"]);
    let second = run_cli(&["audit-catalog", "--data-dir", data_arg, "--json"]);
    assert!(
        first.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(
        first.stdout, second.stdout,
        "CLI JSON must be deterministic"
    );
    let report = audit_data_dir(&data).expect("audit full data");
    let expected = format!(
        "{}\n",
        report.to_json_pretty().expect("serialize audit report")
    );
    assert_eq!(String::from_utf8_lossy(&first.stdout), expected);

    let text = run_cli(&["audit-catalog", "--data-dir", data_arg]);
    assert!(
        text.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&text.stderr)
    );
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("catalog audit: clean"), "{stdout}");
    assert!(stdout.contains("excluded ids: 16"), "{stdout}");
    assert!(stdout.contains("non-tradable categories:"), "{stdout}");
    assert!(stdout.contains("issues: 0"), "{stdout}");
}

#[test]
fn synthetic_missing_odds_and_name_reports_deterministic_json_and_nonzero_exit() {
    let curated = load_catalog(&curated_dir()).expect("curated catalog");
    let mut synthetic = curated.clone();
    let target_id = synthetic.containers[0].id.clone();
    let target = &mut synthetic.containers[0];
    target.drop_table.clear();
    target.name.clear();
    target.image.clear();

    let dir = tempfile::tempdir().expect("temp dir");
    write_catalog(dir.path(), &synthetic);
    let report = audit_data_dir(dir.path()).expect("audit synthetic catalog");
    assert!(!report.summary.clean);
    assert_eq!(report.summary.issue_count, report.issues.len());
    assert!(report.issues.iter().all(|issue| issue.subject == target_id));
    let codes: Vec<&str> = report
        .issues
        .iter()
        .map(|issue| issue.code.as_str())
        .collect();
    assert!(codes.contains(&"missing_container_odds"), "{codes:?}");
    assert!(codes.contains(&"missing_container_name"), "{codes:?}");
    assert!(codes.contains(&"missing_container_image"), "{codes:?}");
    assert_eq!(report.containers.missing_odds, 1);
    assert_eq!(report.summary.missing_names, 1);
    assert_eq!(report.summary.missing_images, 1);
    assert_eq!(report.summary.missing_odds, 1);

    let first = report.to_json_pretty().expect("serialize audit report");
    assert_report_fields_ordered(&first);
    assert_summary_fields_ordered(&first);
    assert_issue_fields_ordered(&first);
    let parsed: serde_json::Value =
        serde_json::from_str(&first).expect("parse synthetic report JSON");
    assert_eq!(parsed["summary"]["missing_names"], serde_json::json!(1));
    assert_eq!(parsed["summary"]["missing_images"], serde_json::json!(1));
    assert_eq!(parsed["summary"]["missing_odds"], serde_json::json!(1));
    let again = audit_data_dir(dir.path())
        .expect("audit synthetic catalog again")
        .to_json_pretty()
        .expect("serialize audit report again");
    assert_eq!(first, again, "synthetic JSON must be deterministic");

    let data_arg = dir.path().to_str().expect("utf-8 temp dir");
    let cli = run_cli(&["audit-catalog", "--data-dir", data_arg, "--json"]);
    assert!(!cli.status.success(), "issues must exit nonzero");
    assert_eq!(String::from_utf8_lossy(&cli.stdout), format!("{first}\n"));
    let stderr = String::from_utf8_lossy(&cli.stderr);
    assert!(stderr.contains("catalog audit found"), "{stderr}");
    assert!(stderr.contains("issue"), "{stderr}");

    let text = run_cli(&["audit-catalog", "--data-dir", data_arg]);
    assert!(
        !text.status.success(),
        "issues must exit nonzero in text mode"
    );
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("missing_container_odds"), "{stdout}");
    assert!(stdout.contains("missing_container_name"), "{stdout}");
    assert!(stdout.contains(&target_id), "{stdout}");
}

#[test]
fn synthetic_undocumented_non_tradable_policy_fails_audit_cli() {
    let mut synthetic = load_catalog(&curated_dir()).expect("curated catalog");
    let pin = synthetic
        .base_items
        .iter_mut()
        .find(|base| base.category == "pins")
        .expect("pin base item");
    pin.souvenir_only = true;

    let dir = tempfile::tempdir().expect("temp dir");
    write_catalog(dir.path(), &synthetic);
    let report = audit_data_dir(dir.path()).expect("audit synthetic catalog");
    assert!(
        report
            .issues
            .iter()
            .any(|issue| issue.code == "undocumented_non_tradable_category"
                && issue.subject == "pins"),
        "{:#?}",
        report.issues
    );
    let pins = report
        .non_tradable
        .categories
        .get("pins")
        .expect("pins policy entry");
    assert!(pins.policy.is_none());
    assert!(pins.non_tradable_base_items > 0);

    let data_arg = dir.path().to_str().expect("utf-8 temp dir");
    let cli = run_cli(&["audit-catalog", "--data-dir", data_arg, "--json"]);
    assert!(!cli.status.success(), "unknown issue must exit nonzero");
    let stdout = String::from_utf8_lossy(&cli.stdout);
    assert!(
        stdout.contains("\"undocumented_non_tradable_category\""),
        "{stdout}"
    );
}

#[test]
fn audit_reads_only_catalog_json_without_images_or_network() {
    let curated = load_catalog(&curated_dir()).expect("curated catalog");
    let dir = tempfile::tempdir().expect("temp dir");
    write_catalog(dir.path(), &curated);
    assert!(!dir.path().join("images").exists());
    assert!(!dir.path().join("pricebook.json").exists());
    let report = audit_data_dir(dir.path()).expect("offline audit");
    assert!(report.summary.clean, "{:#?}", report.issues);
}

#[test]
fn synthetic_missing_counters_aggregate_base_sku_and_container_issues() {
    let mut synthetic = load_catalog(&curated_dir()).expect("curated catalog");
    let container_id = synthetic.containers[0].id.clone();
    let container = &mut synthetic.containers[0];
    container.drop_table.clear();
    container.name.clear();
    container.image.clear();

    let base = synthetic
        .base_items
        .iter_mut()
        .find(|base| base.id != container_id)
        .expect("base item distinct from container");
    base.name.clear();
    base.image.clear();

    let sku = synthetic.skus.first_mut().expect("sku");
    sku.display_name.clear();
    sku.image.clear();

    let dir = tempfile::tempdir().expect("temp dir");
    write_catalog(dir.path(), &synthetic);
    let report = audit_data_dir(dir.path()).expect("audit synthetic catalog");
    let count_code = |predicate: fn(&str) -> bool| {
        report
            .issues
            .iter()
            .filter(|issue| predicate(issue.code.as_str()))
            .count()
    };
    let missing_names = count_code(|code| code.ends_with("_name"));
    let missing_images = count_code(|code| code.ends_with("_image"));
    let missing_odds = count_code(|code| code == "missing_container_odds");
    assert_eq!(report.summary.missing_names, missing_names);
    assert_eq!(report.summary.missing_images, missing_images);
    assert_eq!(report.summary.missing_odds, missing_odds);
    assert_eq!(report.summary.missing_names, 3);
    assert_eq!(report.summary.missing_images, 3);
    assert_eq!(report.summary.missing_odds, 1);
    assert_eq!(report.summary.missing_odds, report.containers.missing_odds);

    let first = report.to_json_pretty().expect("serialize synthetic report");
    let second = audit_data_dir(dir.path())
        .expect("audit again")
        .to_json_pretty()
        .expect("serialize again");
    assert_eq!(first, second);
    assert_report_fields_ordered(&first);
    assert_summary_fields_ordered(&first);
    let parsed: serde_json::Value = serde_json::from_str(&first).expect("parse report JSON");
    assert_eq!(parsed["summary"]["missing_names"], serde_json::json!(3));
    assert_eq!(parsed["summary"]["missing_images"], serde_json::json!(3));
    assert_eq!(parsed["summary"]["missing_odds"], serde_json::json!(1));
}
