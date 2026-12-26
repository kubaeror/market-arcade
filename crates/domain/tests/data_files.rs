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
    assert_eq!(counts.categories, 17);
    assert_eq!(counts.rarities, 19);
    assert_eq!(counts.collections, 110);
    assert_eq!(counts.base_items, 17_985);
    assert_eq!(counts.skus, 38_346);
    assert_eq!(counts.containers, 482);
    assert!(catalog.base_item("crate-4669").is_some());
    assert!(catalog.sku("crate-4669_stack").is_some());
    assert!(catalog.container("crate-4669").is_some());
    let images = catalog.image_files();
    assert_eq!(images.len(), 17_985);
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
    assert_eq!(bundle.counts.titles, 28);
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

#[test]
fn catalog_runtime_validation_rejects_broken_references() {
    let value: serde_json::Value = serde_json::from_str(&catalog_text()).expect("catalog value");
    let mut bad_base = value.clone();
    bad_base["base_items"][0]["rarity"] = serde_json::json!("rarity_missing");
    let err = parse_catalog_value(bad_base).expect_err("unknown rarity rejected");
    assert!(err.to_string().contains("unknown rarity"), "{err}");

    let mut bad_sku = value.clone();
    bad_sku["skus"][0]["base_id"] = serde_json::json!("skin_missing");
    let err = parse_catalog_value(bad_sku).expect_err("unknown base rejected");
    assert!(err.to_string().contains("unknown base item"), "{err}");

    let mut duplicate = value.clone();
    let first = duplicate["skus"][0].clone();
    duplicate["skus"].as_array_mut().expect("skus").push(first);
    let err = parse_catalog_value(duplicate).expect_err("duplicate sku rejected");
    assert!(err.to_string().contains("duplicate catalog sku"), "{err}");

    let mut duplicate_container = value.clone();
    let first_container = duplicate_container["containers"][0].clone();
    duplicate_container["containers"]
        .as_array_mut()
        .expect("containers")
        .push(first_container);
    let err = parse_catalog_value(duplicate_container).expect_err("duplicate container rejected");
    assert!(
        err.to_string().contains("duplicate catalog container id"),
        "{err}"
    );

    let mut empty_container_id = value.clone();
    empty_container_id["containers"][0]["id"] = serde_json::json!(" ");
    let err = parse_catalog_value(empty_container_id).expect_err("empty container id rejected");
    assert!(
        err.to_string().contains("container id must not be empty"),
        "{err}"
    );

    let mut missing_key_base = value.clone();
    missing_key_base["containers"][0]["key_base_id"] = serde_json::Value::Null;
    let err = parse_catalog_value(missing_key_base).expect_err("missing key base rejected");
    assert!(
        err.to_string()
            .contains("requires_key but has no key_base_id"),
        "{err}"
    );

    let mut missing_key_sku = value.clone();
    missing_key_sku["containers"][0]["key_sku"] = serde_json::Value::Null;
    let err = parse_catalog_value(missing_key_sku).expect_err("missing key sku rejected");
    assert!(
        err.to_string().contains("requires_key but has no key_sku"),
        "{err}"
    );

    let mut keyless_with_key = value.clone();
    let keyless = keyless_with_key["containers"]
        .as_array_mut()
        .expect("containers")
        .iter_mut()
        .find(|container| container["requires_key"] == serde_json::json!(false))
        .expect("keyless container");
    keyless["key_sku"] = serde_json::json!("key-1385_stack");
    let err = parse_catalog_value(keyless_with_key).expect_err("keyless key fields rejected");
    assert!(
        err.to_string()
            .contains("declares key fields but requires_key is false"),
        "{err}"
    );

    let mut bad_drop_probability = value.clone();
    bad_drop_probability["containers"][0]["drop_table"][0]["probability_bps"] =
        serde_json::json!(-1);
    let err = parse_catalog_value(bad_drop_probability).expect_err("negative drop rejected");
    assert!(
        err.to_string().contains("non-positive drop probability"),
        "{err}"
    );

    let mut bad_stat_trak_chance = value;
    bad_stat_trak_chance["containers"][0]["drop_table"][0]["stat_trak_chance_bps"] =
        serde_json::json!(10_001);
    let err = parse_catalog_value(bad_stat_trak_chance).expect_err("bad StatTrak chance rejected");
    assert!(err.to_string().contains("invalid StatTrak chance"), "{err}");
}

#[test]
fn content_runtime_validation_rejects_envelope_and_section_drift() {
    let mut docs = content_texts();
    let mut config: serde_json::Value =
        serde_json::from_str(docs.get("config").expect("config")).expect("config json");
    config["schema_version"] = serde_json::json!(2);
    docs.insert("config".to_string(), config.to_string());
    let err = parse_content(&docs).expect_err("unsupported content schema rejected");
    assert!(err.to_string().contains("schema_version"), "{err}");

    let mut docs = content_texts();
    let mut contacts: serde_json::Value =
        serde_json::from_str(docs.get("contacts").expect("contacts")).expect("contacts json");
    contacts["content_version"] = serde_json::json!("9.9.9");
    docs.insert("contacts".to_string(), contacts.to_string());
    let err = parse_content(&docs).expect_err("content version mismatch rejected");
    assert!(err.to_string().contains("content_version"), "{err}");

    let mut docs = content_texts();
    let mut events: serde_json::Value =
        serde_json::from_str(docs.get("events").expect("events")).expect("events json");
    events["news"] = serde_json::json!({});
    docs.insert("events".to_string(), events.to_string());
    let err = parse_content(&docs).expect_err("missing news channels rejected");
    assert!(err.to_string().contains("news.channels"), "{err}");

    let mut docs = content_texts();
    let mut quests: serde_json::Value =
        serde_json::from_str(docs.get("quests").expect("quests")).expect("quests json");
    let first = quests["quests"][0].clone();
    quests["quests"].as_array_mut().expect("quests").push(first);
    docs.insert("quests".to_string(), quests.to_string());
    let err = parse_content(&docs).expect_err("duplicate quest rejected");
    assert!(err.to_string().contains("duplicate quest id"), "{err}");
}

#[test]
fn cross_crate_content_envelope_version_matches_importer_schema() {
    let bundle = load_content();
    assert_eq!(
        bundle.schema_version,
        domain::content::CONTENT_SCHEMA_VERSION
    );
    assert_eq!(bundle.schema_version, 1);
    assert_eq!(bundle.content_version, "1.0.0");
}

#[test]
fn catalog_runtime_validation_rejects_broken_collection_membership() {
    let value: serde_json::Value = serde_json::from_str(&catalog_text()).expect("catalog value");

    let mut bad_collection_member = value.clone();
    let base_id = bad_collection_member["base_items"][0]["id"]
        .as_str()
        .expect("base id")
        .to_owned();
    let collection = bad_collection_member["collections"]
        .as_array_mut()
        .expect("collections")
        .iter_mut()
        .find(|collection| collection["id"] == "collection-set-spy-tech")
        .expect("collection");
    collection["contains_base_ids"] = serde_json::json!([base_id, "base-missing"]);
    let err =
        parse_catalog_value(bad_collection_member).expect_err("unknown collection member rejected");
    assert!(
        err.to_string()
            .contains("references unknown base item `base-missing`"),
        "{err}"
    );

    let mut bad_base_collection = value;
    bad_base_collection["base_items"][0]["collections"] = serde_json::json!(["collection-missing"]);
    let err =
        parse_catalog_value(bad_base_collection).expect_err("unknown base collection rejected");
    assert!(
        err.to_string()
            .contains("references unknown collection `collection-missing`"),
        "{err}"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn catalog_non_tradable_classification_covers_exact_full_catalog_counts() {
    use domain::catalog::{is_base_item_tradable, is_collectible_classification};

    let catalog = load_catalog();
    let non_tradable: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| !is_base_item_tradable(base))
        .collect();
    let keys: Vec<_> = non_tradable
        .iter()
        .filter(|base| base.item_type == "key" || base.category == "keys")
        .collect();
    assert_eq!(keys.len(), 39, "all 39 key base items are non-tradable");
    let collectibles: Vec<_> = non_tradable
        .iter()
        .filter(|base| is_collectible_classification(&base.item_type, &base.category))
        .collect();
    assert_eq!(
        collectibles.len(),
        604,
        "all 604 collectible base items are non-tradable"
    );
    assert_eq!(
        collectibles
            .iter()
            .filter(|base| base.kind.is_none())
            .count(),
        2,
        "null-kind badges are non-tradable collectibles"
    );
    assert!(
        collectibles.iter().all(|base| !is_base_item_tradable(base)),
        "every collectible kind is non-tradable"
    );
    let souvenir_only: Vec<_> = non_tradable
        .iter()
        .filter(|base| base.souvenir_only)
        .collect();
    assert_eq!(
        souvenir_only.len(),
        924,
        "all 924 souvenir-only stickers are non-tradable"
    );
    assert!(
        souvenir_only
            .iter()
            .all(|base| base.item_type == "sticker" && base.category == "stickers")
    );
    assert_eq!(
        non_tradable.len(),
        604 + 39 + 924,
        "1,567 total non-tradable base items"
    );
    let without_souvenir_only: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| {
            !base.souvenir_only
                && (is_collectible_classification(&base.item_type, &base.category)
                    || base.item_type == "key"
                    || base.category == "keys")
        })
        .collect();
    assert_eq!(without_souvenir_only.len(), 604 + 39);
    let non_tradable_ids: std::collections::BTreeSet<&str> =
        non_tradable.iter().map(|base| base.id.as_str()).collect();
    let non_tradable_skus = catalog
        .skus
        .iter()
        .filter(|sku| non_tradable_ids.contains(sku.base_id.as_str()))
        .count();
    assert_eq!(non_tradable_skus, 604 + 39 + 924);
    let pins: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| base.item_type == "pin" || base.category == "pins")
        .collect();
    assert_eq!(pins.len(), 79);
    assert!(
        pins.iter().all(|base| is_base_item_tradable(base)),
        "pins stay tradable"
    );
    assert!(
        catalog
            .base_items
            .iter()
            .filter(|base| base.item_type == "key")
            .all(|base| !is_base_item_tradable(base))
    );
    assert!(
        catalog
            .base_items
            .iter()
            .filter(|base| base.item_type == "collectible" || base.category == "collectibles")
            .all(|base| !is_base_item_tradable(base))
    );
    assert!(
        catalog
            .base_items
            .iter()
            .filter(|base| base.souvenir_only)
            .all(|base| !is_base_item_tradable(base))
    );
}
