//! Parses the committed catalog and content data files (the test reads the
//! files; the domain crate itself performs no filesystem I/O).

use std::collections::BTreeMap;
use std::path::PathBuf;

use domain::catalog::{Catalog, parse_catalog, parse_catalog_value};
use domain::content::{CONTENT_FILES, ContentBundle, parse_content, parse_content_values};
use domain::enums::{ContactId, Difficulty, Wallet};

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn catalog_text() -> String {
    std::fs::read_to_string(data_dir().join("catalog.json")).expect("catalog file")
}

fn content_texts() -> BTreeMap<String, String> {
    let dir = data_dir().join("content");
    CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let text = std::fs::read_to_string(dir.join(format!("{stem}.json")))
                .unwrap_or_else(|err| panic!("read {stem}.json: {err}"));
            (stem.to_string(), text)
        })
        .collect()
}

fn load_catalog() -> Catalog {
    parse_catalog(&catalog_text()).expect("catalog parses")
}

fn load_content() -> ContentBundle {
    parse_content(&content_texts()).expect("content parses")
}

#[test]
fn catalog_parses_with_documented_counts() {
    let catalog = load_catalog();
    assert_eq!(catalog.schema_version, 1);
    assert_eq!(catalog.catalog_version, "1.0.0");
    let counts = catalog.counts();
    assert_eq!(counts.categories, 10);
    assert_eq!(counts.base_items, 153);
    assert_eq!(counts.skus, 1233);
    assert_eq!(counts.containers, 14);
    assert!(catalog.base_item("crate-4669").is_some());
    assert!(catalog.sku("crate-4669_stack").is_some());
    assert!(catalog.container("crate-4669").is_some());
    let images = catalog.image_files();
    assert_eq!(images.len(), 153);
    assert!(images.iter().all(|name| !name.contains('/')));
}

#[test]
fn catalog_value_parser_matches_text_parser_and_rejects_bad_input() {
    let from_text = load_catalog();
    let value: serde_json::Value =
        serde_json::from_str(&catalog_text()).expect("catalog JSON value");
    let from_value = parse_catalog_value(value).expect("catalog value parses");
    assert_eq!(from_value, from_text);
    assert!(parse_catalog("{").is_err());
    assert!(parse_catalog(r"[1, 2, 3]").is_err());
    assert!(parse_catalog_value(serde_json::json!({})).is_err());
}

#[test]
fn content_parses_and_validates_config() {
    let bundle = load_content();
    assert_eq!(bundle.schema_version, 1);
    assert_eq!(bundle.content_version, "1.0.0");
    assert_eq!(bundle.contacts.len(), 12);
    assert_eq!(bundle.counts.quests, 271);
    assert_eq!(bundle.counts.titles, 26);
    assert_eq!(bundle.counts.firms, 28);
    assert!(bundle.raw("office").is_some());
    assert!(bundle.raw("firms").is_some());

    for id in ContactId::ALL {
        assert!(bundle.contact(id.as_str()).is_some(), "missing {id}");
    }

    let config = &bundle.config;
    assert_eq!(config.clock.tick_ms, 300_000);
    assert_eq!(
        config.clock.speed_presets,
        vec![1, 5, 10, 25, 100, 250, 1000]
    );
    assert_eq!(config.session.heartbeat_seconds, 10);
    assert_eq!(config.session.inactive_end_seconds, 30);
    assert_eq!(config.lockers.default_lockers.len(), 4);

    let casual = config.difficulty_profile(Difficulty::Casual).unwrap();
    assert_eq!(casual.starting_balance(Wallet::Market).cents(), 100_000);
    assert_eq!(casual.starting_balance(Wallet::Vault).cents(), 100_000);
    assert_eq!(casual.seller_fee_bps(50_000).bps(), 300);
    assert_eq!(
        casual
            .quest_cash_reward(domain::Money::from_cents(1000))
            .unwrap()
            .cents(),
        1250
    );

    let standard = config.difficulty_profile(Difficulty::Standard).unwrap();
    assert_eq!(standard.seller_fee_bps(99_999).bps(), 500);
    assert_eq!(standard.seller_fee_bps(100_000).bps(), 300);

    let hardcore = config.difficulty_profile(Difficulty::Hardcore).unwrap();
    assert_eq!(hardcore.starting_balance(Wallet::Market).cents(), 10_000);
    assert_eq!(hardcore.seller_fee_bps(99_999).bps(), 700);
    assert_eq!(hardcore.seller_fee_bps(100_000).bps(), 400);
}

#[test]
fn content_value_parser_matches_text_parser() {
    let from_text = load_content();
    let values: BTreeMap<String, serde_json::Value> = content_texts()
        .into_iter()
        .map(|(stem, text)| {
            (
                stem,
                serde_json::from_str(&text).expect("content document JSON value"),
            )
        })
        .collect();
    let from_values = parse_content_values(&values).expect("content values parse");
    assert_eq!(from_values.config, from_text.config);
    assert_eq!(from_values.contacts, from_text.contacts);
    assert_eq!(from_values.titles, from_text.titles);
    assert_eq!(from_values.counts, from_text.counts);
    assert_eq!(from_values.content_version, from_text.content_version);
}

#[test]
fn content_parser_reports_missing_and_malformed_documents() {
    let mut docs = content_texts();
    docs.remove("firms");
    let err = parse_content(&docs).expect_err("missing firms is rejected");
    assert!(err.to_string().contains("firms.json"));

    let mut broken = content_texts();
    broken.insert("config".to_string(), "{".to_string());
    assert!(parse_content(&broken).is_err());

    assert!(parse_content(&BTreeMap::new()).is_err());
    let mut invalid = BTreeMap::new();
    invalid.insert("config".to_string(), serde_json::json!({}));
    assert!(parse_content_values(&invalid).is_err());
}

#[test]
fn contacts_expose_trust_levels_and_starting_unlock() {
    let bundle = load_content();
    let mara = bundle.contact("mara_voss").unwrap();
    assert_eq!(mara.name, "Mara Voss");
    assert!(mara.starts_unlocked());
    assert_eq!(mara.xp_required(1), Some(0));
    assert_eq!(mara.xp_required(5), Some(15_000));
    assert_eq!(mara.contact_id().unwrap(), ContactId::MaraVoss);
}
