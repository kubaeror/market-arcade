//! `PriceBook` importer and validator tests (offline fixtures, local CLI only).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use domain::pricebook::{
    Availability, PRICEBOOK_VERSION, PriceBook, PriceBookCoverage, SCHEMA_VERSION, parse_pricebook,
};
use importer::pricebook::{
    PriceBookImportOptions, SOURCE_HISTORY_FILE, SOURCE_ITEMS_FILE, build_pricebook,
    import_pricebook,
};
use importer::validate::{validate_pricebook, validate_pricebook_dir, validate_pricebook_file};
use serde_json::Value;
use tempfile::tempdir;

const FETCHED_AT: &str = "2026-12-22T00:00:00Z";

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pricebook")
}

fn fixture_bytes(file: &str) -> Vec<u8> {
    fs::read(fixture_dir().join(file)).expect("fixture file")
}

fn fixture_book() -> PriceBook {
    build_pricebook(
        &fixture_bytes(SOURCE_ITEMS_FILE),
        &fixture_bytes(SOURCE_HISTORY_FILE),
        FETCHED_AT,
    )
    .expect("fixture pricebook builds")
}

fn minimal_items(rows: &str) -> Vec<u8> {
    format!("[{rows}]").into_bytes()
}

fn item_row(name: &str, version: Option<&str>, quantity: i64, prices: &str) -> String {
    let version = version.map_or_else(|| "null".to_owned(), |v| format!("\"{v}\""));
    format!(
        r#"{{"market_hash_name":"{name}","version":{version},"currency":"USD",{prices},"quantity":{quantity},"updated_at":1700000000}}"#
    )
}

#[test]
#[allow(clippy::too_many_lines)]
fn fixture_build_classifies_entries_and_joins_history_by_version() {
    let book = fixture_book();
    assert_eq!(book.schema_version, SCHEMA_VERSION);
    assert_eq!(book.pricebook_version, PRICEBOOK_VERSION);
    assert_eq!(book.fetched_at, FETCHED_AT);
    assert_eq!(book.entries.len(), 6);

    let keys: Vec<(String, Option<String>)> = book
        .entries
        .iter()
        .map(|entry| (entry.market_hash_name.clone(), entry.version.clone()))
        .collect();
    let expected_keys = vec![
        ("AK-47 | Redline (Field-Tested)".to_owned(), None),
        (
            "Glock-18 | Gamma Doppler (Factory New)".to_owned(),
            Some("Ruby".to_owned()),
        ),
        (
            "Glock-18 | Gamma Doppler (Factory New)".to_owned(),
            Some("Sapphire".to_owned()),
        ),
        ("MAC-10 | Gold Brick (Well-Worn)".to_owned(), None),
        (
            "Souvenir AK-47 | Blue Laminate (Factory New)".to_owned(),
            None,
        ),
        ("Sticker | Banana".to_owned(), None),
    ];
    assert_eq!(keys, expected_keys);

    let redline = book
        .entry("AK-47 | Redline (Field-Tested)", None)
        .expect("redline entry");
    assert_eq!(redline.availability, Availability::LiveListing);
    assert_eq!(redline.quantity, 42);
    assert_eq!(redline.suggested_price_cents, Some(2_000));
    assert_eq!(redline.min_price_cents, Some(1_850));
    assert_eq!(redline.median_price_cents, Some(2_100));
    assert_eq!(redline.mean_price_cents, Some(2_275));
    assert_eq!(redline.max_price_cents, Some(3_500));
    assert_eq!(redline.updated_at, "2023-11-14T22:13:20Z");
    let history = redline.history.as_ref().expect("redline history");
    let day = history.last_24_hours.as_ref().expect("24h window");
    assert_eq!(day.min_cents, 1_800);
    assert_eq!(day.max_cents, 2_200);
    assert_eq!(day.avg_cents, 2_000);
    assert_eq!(day.median_cents, 1_950);
    assert_eq!(day.volume, 3);
    assert!(history.last_7_days.is_none());
    assert!(history.last_30_days.is_some());
    assert!(history.last_90_days.is_some());

    let ruby = book
        .entry("Glock-18 | Gamma Doppler (Factory New)", Some("Ruby"))
        .expect("ruby entry");
    let sapphire = book
        .entry("Glock-18 | Gamma Doppler (Factory New)", Some("Sapphire"))
        .expect("sapphire entry");
    assert_eq!(ruby.availability, Availability::LiveListing);
    assert_eq!(ruby.quantity, 2);
    assert_eq!(ruby.suggested_price_cents, Some(70_000));
    let ruby_history = ruby.history.as_ref().expect("ruby history");
    assert!(ruby_history.last_24_hours.is_none());
    assert_eq!(
        ruby_history
            .last_7_days
            .as_ref()
            .expect("ruby 7d window")
            .volume,
        5
    );
    assert!(ruby_history.last_30_days.is_none());
    assert!(ruby_history.last_90_days.is_none());

    assert_eq!(sapphire.availability, Availability::SuggestedOnly);
    assert_eq!(sapphire.quantity, 0);
    assert_eq!(sapphire.suggested_price_cents, Some(110_000));
    assert!(sapphire.min_price_cents.is_none());
    assert!(sapphire.median_price_cents.is_none());
    assert!(sapphire.mean_price_cents.is_none());
    assert!(sapphire.max_price_cents.is_none());
    let sapphire_history = sapphire.history.as_ref().expect("sapphire history");
    assert!(sapphire_history.last_24_hours.is_none());
    assert_eq!(
        sapphire_history
            .last_90_days
            .as_ref()
            .expect("sapphire 90d window")
            .volume,
        1
    );
    assert_ne!(ruby.composite_key(), sapphire.composite_key());

    let gold_brick = book
        .entry("MAC-10 | Gold Brick (Well-Worn)", None)
        .expect("gold brick entry");
    assert_eq!(gold_brick.availability, Availability::SuggestedOnly);
    assert_eq!(gold_brick.suggested_price_cents, Some(1_742));
    assert!(gold_brick.history.is_none());

    let blue_laminate = book
        .entry("Souvenir AK-47 | Blue Laminate (Factory New)", None)
        .expect("blue laminate entry");
    assert_eq!(blue_laminate.availability, Availability::Unavailable);
    assert_eq!(blue_laminate.suggested_price_cents, None);
    assert!(blue_laminate.history.is_none());

    let banana = book.entry("Sticker | Banana", None).expect("banana entry");
    assert_eq!(banana.availability, Availability::LiveListing);
    assert_eq!(banana.quantity, 7);
    assert_eq!(banana.suggested_price_cents, None);
    assert_eq!(banana.min_price_cents, Some(2));
    assert_eq!(banana.max_price_cents, Some(5));
    assert_eq!(banana.mean_price_cents, Some(3));
    assert_eq!(banana.median_price_cents, Some(3));
    let banana_history = banana.history.as_ref().expect("banana history");
    assert!(banana_history.last_24_hours.is_none());
    assert_eq!(
        banana_history
            .last_90_days
            .as_ref()
            .expect("banana 90d window")
            .min_cents,
        2
    );

    assert_eq!(
        book.coverage,
        PriceBookCoverage {
            total_entries: 6,
            live_listing: 3,
            suggested_only: 2,
            unavailable: 1,
            illiquid_entries: 3,
            with_history: 4,
            with_24h_history: 1,
            with_7d_history: 1,
            with_30d_history: 1,
            with_90d_history: 3,
        }
    );
    assert_eq!(book.source.items.row_count, 6);
    assert_eq!(book.source.history.row_count, 6);
    assert_eq!(book.source.items.sha256.len(), 64);
    assert_eq!(book.source.history.sha256.len(), 64);
    assert_eq!(book.source.snapshot_sha256.len(), 64);

    let summary = validate_pricebook(&book).expect("fixture validates");
    assert_eq!(summary.total_entries, 6);
    assert_eq!(summary.live_listing, 3);
    assert_eq!(summary.suggested_only, 2);
    assert_eq!(summary.unavailable, 1);
    assert_eq!(summary.illiquid_entries, 3);
    assert_eq!(summary.with_history, 4);
    assert_eq!(summary.snapshot_sha256, book.source.snapshot_sha256);
}

#[test]
fn duplicate_composite_keys_are_rejected_for_items_and_history() {
    let live = r#""suggested_price":1,"min_price":1,"max_price":1,"mean_price":1,"median_price":1"#;
    let duplicate_items = minimal_items(&format!(
        "{},{}",
        item_row("AK-47 | Redline (Field-Tested)", None, 1, live),
        item_row("AK-47 | Redline (Field-Tested)", None, 1, live)
    ));
    let err = build_pricebook(&duplicate_items, b"[]", FETCHED_AT).unwrap_err();
    assert!(
        format!("{err:#}").contains("duplicate items row"),
        "unexpected error: {err:#}"
    );

    let empty_history_window = r#""last_24_hours":{"min":null,"max":null,"avg":null,"median":null,"volume":0},"last_7_days":{"min":null,"max":null,"avg":null,"median":null,"volume":0},"last_30_days":{"min":null,"max":null,"avg":null,"median":null,"volume":0},"last_90_days":{"min":null,"max":null,"avg":null,"median":null,"volume":0}"#;
    let history_row = format!(
        r#"{{"market_hash_name":"AK-47 | Redline (Field-Tested)","version":null,"currency":"USD",{empty_history_window}}}"#
    );
    let duplicate_history = format!("[{history_row},{history_row}]");
    let one_item = minimal_items(&item_row("AK-47 | Redline (Field-Tested)", None, 1, live));
    let err = build_pricebook(&one_item, duplicate_history.as_bytes(), FETCHED_AT).unwrap_err();
    assert!(
        format!("{err:#}").contains("duplicate sales history row"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn invalid_source_rows_are_rejected() {
    let live = r#""suggested_price":1,"min_price":1,"max_price":1,"mean_price":1,"median_price":1"#;
    let empty_live = r#""suggested_price":null,"min_price":null,"max_price":null,"mean_price":null,"median_price":null"#;
    let cases = [
        (
            minimal_items(&item_row("A", None, 0, live)),
            "quantity 0 but carries live prices",
        ),
        (
            minimal_items(&item_row("A", None, 3, empty_live)),
            "quantity > 0 but is missing live prices",
        ),
        (
            minimal_items(&item_row("A", Some("Imaginary Phase"), 1, live)),
            "unknown version",
        ),
        (
            minimal_items(&item_row("A", None, -1, empty_live)),
            "negative quantity",
        ),
        (
            minimal_items(
                r#"{"market_hash_name":"A","version":null,"currency":"EUR","suggested_price":null,"min_price":null,"max_price":null,"mean_price":null,"median_price":null,"quantity":0,"updated_at":1700000000}"#,
            ),
            "expected USD",
        ),
    ];
    for (items, needle) in cases {
        let err = build_pricebook(&items, b"[]", FETCHED_AT).unwrap_err();
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains(needle),
            "expected `{needle}` in error: {rendered}"
        );
    }

    let err = build_pricebook(
        &minimal_items(&item_row(
            "A",
            None,
            1,
            r#""suggested_price":1,"min_price":-1,"max_price":1,"mean_price":1,"median_price":1"#,
        )),
        b"[]",
        FETCHED_AT,
    )
    .unwrap_err();
    assert!(
        format!("{err:#}").contains("negative price"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn deterministic_serialization_roundtrips_and_hashes_change_with_source() {
    let first = fixture_book();
    let second = fixture_book();
    assert_eq!(first, second);
    let json_first = serde_json::to_string_pretty(&first).unwrap();
    let json_second = serde_json::to_string_pretty(&second).unwrap();
    assert_eq!(json_first, json_second);
    let parsed = parse_pricebook(&json_first).expect("roundtrip parse");
    assert_eq!(parsed, first);
    validate_pricebook(&parsed).expect("roundtrip validates");

    let mut changed_items = String::from_utf8(fixture_bytes(SOURCE_ITEMS_FILE)).unwrap();
    changed_items = changed_items.replacen("\"quantity\": 42", "\"quantity\": 43", 1);
    let changed = build_pricebook(
        changed_items.as_bytes(),
        &fixture_bytes(SOURCE_HISTORY_FILE),
        FETCHED_AT,
    )
    .expect("changed fixture builds");
    assert_ne!(changed.source.items.sha256, first.source.items.sha256);
    assert_ne!(changed.source.snapshot_sha256, first.source.snapshot_sha256);
    assert_eq!(changed.source.history.sha256, first.source.history.sha256);
}

#[test]
fn fixture_import_and_validate_succeed_then_corrupted_artifact_fails() {
    let temp = tempdir().unwrap();
    let output = temp.path().join("pricebook.json");
    let summary = import_pricebook(&PriceBookImportOptions {
        data_dir: temp.path().to_path_buf(),
        output: output.clone(),
        source_dir: Some(fixture_dir()),
        refresh: false,
        currency: "USD".to_owned(),
        fetched_at: Some(FETCHED_AT.to_owned()),
    })
    .expect("fixture import succeeds");
    assert_eq!(summary.output, output);
    assert_eq!(summary.fetched_at, FETCHED_AT);
    assert_eq!(summary.validation.total_entries, 6);
    assert!(output.is_file());
    assert!(
        !temp.path().join(".cache").exists(),
        "local source mode must not touch the network cache"
    );
    let raw = fs::read_to_string(&output).unwrap();
    assert!(raw.ends_with('\n'));
    let parsed = parse_pricebook(&raw).unwrap();
    assert_eq!(parsed.entries.len(), 6);

    let validated = validate_pricebook_dir(temp.path()).expect("written artifact validates");
    assert_eq!(validated, summary.validation);

    let mut corrupted: Value = serde_json::from_str(&raw).unwrap();
    corrupted["entries"][0]["availability"] = Value::String("unavailable".to_owned());
    let corrupted_path = temp.path().join("corrupted-pricebook.json");
    fs::write(
        &corrupted_path,
        serde_json::to_vec_pretty(&corrupted).unwrap(),
    )
    .unwrap();
    let err = validate_pricebook_file(&corrupted_path).unwrap_err();
    assert!(
        format!("{err:#}").contains("availability"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn corrupted_fixture_fails_import_without_writing_output() {
    let fixture = tempdir().unwrap();
    for file in [SOURCE_ITEMS_FILE, SOURCE_HISTORY_FILE] {
        fs::copy(fixture_dir().join(file), fixture.path().join(file)).unwrap();
    }
    let items_path = fixture.path().join(SOURCE_ITEMS_FILE);
    let mut items: Value = serde_json::from_slice(&fs::read(&items_path).unwrap()).unwrap();
    items[0]["min_price"] = serde_json::json!(-1);
    fs::write(&items_path, serde_json::to_vec_pretty(&items).unwrap()).unwrap();

    let output = fixture.path().join("out").join("pricebook.json");
    let err = import_pricebook(&PriceBookImportOptions {
        data_dir: fixture.path().to_path_buf(),
        output: output.clone(),
        source_dir: Some(fixture.path().to_path_buf()),
        refresh: false,
        currency: "USD".to_owned(),
        fetched_at: Some(FETCHED_AT.to_owned()),
    })
    .unwrap_err();
    assert!(
        format!("{err:#}").contains("negative price"),
        "unexpected error: {err:#}"
    );
    assert!(!output.exists(), "invalid import must not write output");
}

#[test]
fn validator_rejects_unsorted_and_duplicate_entries() {
    let mut unsorted = fixture_book();
    unsorted.entries.swap(0, 1);
    let err = validate_pricebook(&unsorted).unwrap_err();
    assert!(
        format!("{err:#}").contains("not sorted"),
        "unexpected error: {err:#}"
    );

    let mut duplicate = fixture_book();
    let first = duplicate.entries[0].clone();
    duplicate.entries.insert(0, first);
    let err = validate_pricebook(&duplicate).unwrap_err();
    assert!(
        format!("{err:#}").contains("duplicate composite key"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn cli_imports_local_fixture_and_validates_to_temp_dir() {
    let temp = tempdir().unwrap();
    let binary = env!("CARGO_BIN_EXE_vault730-importer");
    let import = Command::new(binary)
        .args([
            "import-pricebook",
            "--data-dir",
            temp.path().to_str().unwrap(),
            "--source-dir",
            fixture_dir().to_str().unwrap(),
            "--fetched-at",
            FETCHED_AT,
            "--currency",
            "USD",
        ])
        .output()
        .expect("run import-pricebook");
    assert!(
        import.status.success(),
        "import failed: {}",
        String::from_utf8_lossy(&import.stderr)
    );
    let stdout = String::from_utf8_lossy(&import.stdout);
    assert!(
        stdout.contains("pricebook imported: 6 entries"),
        "unexpected stdout: {stdout}"
    );
    let output_path = temp.path().join("pricebook.json");
    assert!(output_path.is_file());
    assert!(!temp.path().join(".cache").exists());

    let validate = Command::new(binary)
        .args([
            "validate-pricebook",
            "--data-dir",
            temp.path().to_str().unwrap(),
        ])
        .output()
        .expect("run validate-pricebook");
    assert!(
        validate.status.success(),
        "validate failed: {}",
        String::from_utf8_lossy(&validate.stderr)
    );
    let validate_stdout = String::from_utf8_lossy(&validate.stdout);
    assert!(
        validate_stdout.contains("pricebook valid: 6 entries"),
        "unexpected stdout: {validate_stdout}"
    );

    let invalid_currency = Command::new(binary)
        .args([
            "import-pricebook",
            "--data-dir",
            temp.path().to_str().unwrap(),
            "--source-dir",
            fixture_dir().to_str().unwrap(),
            "--currency",
            "EUR",
        ])
        .output()
        .expect("run import-pricebook with EUR");
    assert!(!invalid_currency.status.success());

    let mut corrupted: Value = serde_json::from_slice(&fs::read(&output_path).unwrap()).unwrap();
    corrupted["coverage"]["live_listing"] = serde_json::json!(999);
    fs::write(&output_path, serde_json::to_vec_pretty(&corrupted).unwrap()).unwrap();
    let failed = Command::new(binary)
        .args([
            "validate-pricebook",
            "--data-dir",
            temp.path().to_str().unwrap(),
        ])
        .output()
        .expect("run validate-pricebook on corrupted file");
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("coverage"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&failed.stderr)
    );
}
