//! Builder tests against a tiny in-memory fixture (no network).

use importer::builder::build_catalog;
use importer::selection::Selection;
use importer::source::{
    SourceBundle, SourceCollectible, SourceCollection, SourceCrate, SourceKey, SourceLooseNamed,
    SourceNamed, SourceSkin, SourceSticker, SourceVariant,
};

const SELECTION: Selection = Selection {
    skin_names: &["AK-47 | Test Redline"],
    skin_ids: &[],
    case_names: &["Test Case"],
    sticker_capsule_names: &["Test Capsule"],
    souvenir_package_names: &[],
    pins_capsule_names: &[],
    sticker_names: &["Sticker | Banana"],
    key_names: &["Test Case Key"],
    collectible_names: &[],
    charm_names: &[],
    agent_names: &[],
    music_kit_names: &[],
    pin_names: &[],
    patch_names: &[],
    graffiti_names: &[],
};

const DUP_SELECTION: Selection = Selection {
    skin_names: &[],
    skin_ids: &["skin-test", "skin-twin"],
    case_names: &[],
    sticker_capsule_names: &[],
    souvenir_package_names: &[],
    pins_capsule_names: &[],
    sticker_names: &[],
    key_names: &[],
    collectible_names: &[],
    charm_names: &[],
    agent_names: &[],
    music_kit_names: &[],
    pin_names: &[],
    patch_names: &[],
    graffiti_names: &[],
};

fn fixture() -> SourceBundle {
    let skins: Vec<SourceSkin> = serde_json::from_str(
        r##"[{
            "id": "skin-test",
            "name": "AK-47 | Test Redline",
            "description": "<b>Bold</b> skin",
            "weapon": {"id": "weapon_ak47", "name": "AK-47"},
            "category": {"id": "rifles", "name": "Rifles"},
            "min_float": 0.1,
            "max_float": 0.7,
            "rarity": {"id": "rarity_legendary_weapon", "name": "Classified", "color": "#d32ce6"},
            "stattrak": true,
            "souvenir": true,
            "collections": [{"id": "collection-test", "name": "The Test Collection"}],
            "image": "https://example.invalid/skin-test.png"
        }]"##,
    )
    .unwrap();
    let variants: Vec<SourceVariant> = serde_json::from_str(
        r##"[
            {"id": "skin-test_ft", "skin_id": "skin-test", "name": "AK-47 | Test Redline (Field-Tested)",
             "weapon": {"id": "weapon_ak47", "name": "AK-47"}, "category": {"id": "rifles", "name": "Rifles"},
             "min_float": 0.1, "max_float": 0.7, "wear": {"id": "wear_ft", "name": "Field-Tested"},
             "stattrak": false, "souvenir": false,
             "rarity": {"id": "rarity_legendary_weapon", "name": "Classified", "color": "#d32ce6"},
             "market_hash_name": "AK-47 | Test Redline (Field-Tested)"},
            {"id": "skin-test_ft_st", "skin_id": "skin-test", "name": "StatTrak™ AK-47 | Test Redline (Field-Tested)",
             "weapon": {"id": "weapon_ak47", "name": "AK-47"}, "category": {"id": "rifles", "name": "Rifles"},
             "min_float": 0.1, "max_float": 0.7, "wear": {"id": "wear_ft", "name": "Field-Tested"},
             "stattrak": true, "souvenir": false,
             "rarity": {"id": "rarity_legendary_weapon", "name": "Classified", "color": "#d32ce6"},
             "market_hash_name": "StatTrak™ AK-47 | Test Redline (Field-Tested)"},
            {"id": "skin-test_ft_sv", "skin_id": "skin-test", "name": "Souvenir AK-47 | Test Redline (Field-Tested)",
             "weapon": {"id": "weapon_ak47", "name": "AK-47"}, "category": {"id": "rifles", "name": "Rifles"},
             "min_float": 0.1, "max_float": 0.7, "wear": {"id": "wear_ft", "name": "Field-Tested"},
             "stattrak": false, "souvenir": true,
             "rarity": {"id": "rarity_legendary_weapon", "name": "Classified", "color": "#d32ce6"},
             "market_hash_name": "Souvenir AK-47 | Test Redline (Field-Tested)"}
        ]"##,
    )
    .unwrap();
    let stickers: Vec<SourceSticker> = serde_json::from_str(
        r##"[{
            "id": "sticker-test", "name": "Sticker | Banana", "description": "A <i>banana</i>",
            "rarity": {"id": "rarity_rare", "name": "High Grade", "color": "#4b69ff"},
            "type": "Other", "market_hash_name": "Sticker | Banana",
            "image": "https://example.invalid/sticker.png"
        }]"##,
    )
    .unwrap();
    let crates: Vec<SourceCrate> = serde_json::from_str(
        r##"[
            {"id": "crate-test", "name": "Test Case", "description": "A test case", "type": "Case",
             "rarity": {"id": "rarity_common", "name": "Base Grade", "color": "#b0c3d9"},
             "contains": [{"id": "skin-test", "name": "AK-47 | Test Redline",
                           "rarity": {"id": "rarity_legendary_weapon", "name": "Classified", "color": "#d32ce6"}}],
             "contains_rare": [], "image": "https://example.invalid/case.png"},
            {"id": "crate-cap", "name": "Test Capsule", "description": null, "type": "Sticker Capsule",
             "rarity": {"id": "rarity_common", "name": "Base Grade", "color": "#b0c3d9"},
             "contains": [{"id": "sticker-test", "name": "Banana",
                           "rarity": {"id": "rarity_rare", "name": "High Grade", "color": "#4b69ff"}}],
             "contains_rare": [], "image": "https://example.invalid/cap.png"}
        ]"##,
    )
    .unwrap();
    let keys: Vec<SourceKey> = serde_json::from_str(
        r#"[{
            "id": "key-test", "name": "Test Case Key", "description": "Opens test case",
            "crates": [{"id": "crate-test", "name": "Test Case"}],
            "market_hash_name": "Test Case Key", "image": "https://example.invalid/key.png"
        }]"#,
    )
    .unwrap();
    let collections: Vec<SourceCollection> = serde_json::from_str(
        r#"[{"id": "collection-test", "name": "The Test Collection", "release_date": "2020-01-01", "crates": []}]"#,
    )
    .unwrap();
    let collectibles: Vec<SourceCollectible> = Vec::new();
    SourceBundle {
        skins,
        variants,
        stickers,
        crates,
        keys,
        collectibles,
        collections,
        keychains: Vec::new(),
        agents: Vec::new(),
        music_kits: Vec::new(),
        patches: Vec::new(),
        graffiti: Vec::new(),
        snapshot_sha256: "a".repeat(64),
    }
}

#[test]
fn builds_identical_json_for_identical_inputs() {
    let source = fixture();
    let first = build_catalog(
        &source,
        &SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let second = build_catalog(
        &source,
        &SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    assert_eq!(first.catalog, second.catalog);
    assert_eq!(
        serde_json::to_string(&first.catalog).unwrap(),
        serde_json::to_string(&second.catalog).unwrap()
    );
}

#[test]
fn builds_skins_variants_collections_and_image_sources() {
    let built = build_catalog(
        &fixture(),
        &SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let catalog = &built.catalog;
    assert_eq!(catalog.base_items.len(), 5);
    assert_eq!(catalog.skus.len(), 7);
    assert_eq!(catalog.containers.len(), 2);

    let skin = catalog
        .base_items
        .iter()
        .find(|base| base.id == "skin-test")
        .unwrap();
    assert_eq!(skin.category, "rifles");
    assert_eq!(skin.wear_available, vec!["ft"]);
    assert_eq!(
        skin.editions_available,
        vec!["normal", "stattrak", "souvenir"]
    );
    assert_eq!(skin.description.as_deref(), Some("Bold skin"));
    assert_eq!(skin.min_float_micro, Some(100_000));
    assert_eq!(skin.max_float_micro, Some(700_000));
    assert_eq!(skin.provenance_class, "rare");
    assert!(skin.provenance_eligible);
    assert_eq!(skin.collection.as_deref(), Some("collection-test"));

    let skin_skus: Vec<_> = catalog
        .skus
        .iter()
        .filter(|sku| sku.base_id == "skin-test")
        .collect();
    assert_eq!(skin_skus.len(), 3);
    assert_eq!(
        skin_skus
            .iter()
            .map(|sku| sku.id.as_str())
            .collect::<Vec<_>>(),
        vec![
            "skin-test_ft_normal",
            "skin-test_ft_stattrak",
            "skin-test_ft_souvenir"
        ]
    );
    assert!(skin_skus.iter().all(|sku| sku.seed_price_cents > 0));
    assert!(
        skin_skus
            .iter()
            .all(|sku| sku.image == "placeholder-item.svg")
    );
    assert_eq!(
        skin_skus[0].display_name,
        "AK-47 | Test Redline (Field-Tested)"
    );
    assert_eq!(skin_skus[1].liquidity_tier, "medium");
    assert!(!skin_skus[0].tags.is_empty());

    let collection = catalog
        .collections
        .iter()
        .find(|collection| collection.id == "collection-test")
        .unwrap();
    assert_eq!(collection.release_date.as_deref(), Some("2020-01-01"));
    assert_eq!(built.image_sources.len(), 5);
    assert_eq!(
        built.image_sources.get("skin-test").map(String::as_str),
        Some("https://example.invalid/skin-test.png")
    );
}

#[test]
fn builds_keyed_case_and_keyless_capsule_drop_tables() {
    let built = build_catalog(
        &fixture(),
        &SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let catalog = &built.catalog;
    let case = catalog
        .containers
        .iter()
        .find(|container| container.kind == "case")
        .unwrap();
    assert!(case.requires_key);
    assert_eq!(case.key_sku.as_deref(), Some("key-test_stack"));
    assert_eq!(case.stat_trak_chance_bps, 1_000);
    assert_eq!(case.drop_table.len(), 1);
    assert_eq!(case.drop_table[0].probability_bps, 10_000);
    assert_eq!(case.drop_table[0].target_sku, "skin-test_ft_normal");
    assert_eq!(case.drop_table[0].stat_trak_chance_bps, 1_000);
    assert_eq!(
        case.drop_table[0].stat_trak_sku.as_deref(),
        Some("skin-test_ft_stattrak")
    );

    let capsule = catalog
        .containers
        .iter()
        .find(|container| container.kind == "sticker_capsule")
        .unwrap();
    assert!(!capsule.requires_key);
    assert_eq!(capsule.drop_table.len(), 1);
    assert_eq!(capsule.drop_table[0].probability_bps, 10_000);
    assert_eq!(capsule.drop_table[0].target_sku, "sticker-test_stack");
    assert_eq!(capsule.drop_table[0].target_kind, "stackable");
    assert_eq!(capsule.drop_table[0].stat_trak_chance_bps, 0);
}

#[test]
fn curated_sticker_souvenir_only_detection_and_tag() {
    let tournament = || {
        Some(SourceLooseNamed {
            id: None,
            name: "Katowice 2014".to_owned(),
        })
    };

    // No crate + tournament => souvenir-only with additive tag.
    let mut source = fixture();
    source.stickers[0].crates.clear();
    source.stickers[0].tournament = tournament();
    let built = build_catalog(
        &source,
        &SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let base = built
        .catalog
        .base_items
        .iter()
        .find(|base| base.id == "sticker-test")
        .unwrap();
    assert!(base.souvenir_only);
    let sku = built
        .catalog
        .skus
        .iter()
        .find(|sku| sku.id == "sticker-test_stack")
        .unwrap();
    assert!(sku.tags.iter().any(|tag| tag == "souvenir_only"));

    // No crate + no tournament => regular sticker, not souvenir-only.
    let source = fixture();
    let built = build_catalog(
        &source,
        &SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let base = built
        .catalog
        .base_items
        .iter()
        .find(|base| base.id == "sticker-test")
        .unwrap();
    assert!(!base.souvenir_only);

    // Crate source + tournament => regular capsule sticker.
    let mut source = fixture();
    source.stickers[0].tournament = tournament();
    source.stickers[0].crates = vec![SourceNamed {
        id: "crate-cap".to_owned(),
        name: "Test Capsule".to_owned(),
    }];
    let built = build_catalog(
        &source,
        &SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let base = built
        .catalog
        .base_items
        .iter()
        .find(|base| base.id == "sticker-test")
        .unwrap();
    assert!(!base.souvenir_only);
    let sku = built
        .catalog
        .skus
        .iter()
        .find(|sku| sku.id == "sticker-test_stack")
        .unwrap();
    assert!(!sku.tags.iter().any(|tag| tag == "souvenir_only"));
}

#[test]
fn container_builder_passes_source_market_hash_name() {
    let mut source = fixture();
    source.crates[0].market_hash_name = Some("Test Case".to_owned());
    let built = build_catalog(
        &source,
        &SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let sku = built
        .catalog
        .skus
        .iter()
        .find(|sku| sku.id == "crate-test_stack")
        .unwrap();
    assert_eq!(sku.market_hash_name.as_deref(), Some("Test Case"));
}

#[test]
fn missing_or_ambiguous_curated_names_fail_loudly() {
    let source = fixture();
    let mut bad = SELECTION;
    bad.skin_names = &["Missing | Skin"];
    let err = build_catalog(
        &source,
        &bad,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/",
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("not found in source data"));

    let err = build_catalog(&fixture(), &SELECTION, " ", "https://example.invalid/").unwrap_err();
    assert!(format!("{err:#}").contains("generated_at"));
    let err = build_catalog(
        &fixture(),
        &SELECTION,
        "20-12-2026",
        "https://example.invalid/",
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("RFC 3339"));
}

#[test]
fn duplicate_base_names_are_sorted_deterministically_and_tolerated() {
    let mut source = fixture();
    let mut duplicate_skin = source.skins[0].clone();
    duplicate_skin.id = "skin-twin".to_owned();
    source.skins.push(duplicate_skin);
    let mut duplicate_variant = source.variants[0].clone();
    duplicate_variant.id = "skin-twin_ft".to_owned();
    duplicate_variant.skin_id = "skin-twin".to_owned();
    source.variants.push(duplicate_variant);
    let first = build_catalog(
        &source,
        &DUP_SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let second = build_catalog(
        &source,
        &DUP_SELECTION,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    assert_eq!(first.catalog, second.catalog);
    let ids: Vec<&str> = first
        .catalog
        .base_items
        .iter()
        .map(|base| base.id.as_str())
        .collect();
    assert_eq!(ids, vec!["skin-test", "skin-twin"]);
    assert!(
        first
            .catalog
            .base_items
            .iter()
            .all(|base| base.name == "AK-47 | Test Redline")
    );
    assert_eq!(first.catalog.skus.len(), 4);
}

#[test]
fn docs_generator_and_committed_catalog_docs_keep_related_docs_header() {
    let data_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let docs_dir =
        std::env::temp_dir().join(format!("vault730-catalog-docs-{}", std::process::id()));
    let catalog = importer::validate::load_catalog(&data_dir).unwrap();
    let summary = importer::validate::validate_data_dir(&data_dir).unwrap();
    importer::docs::write_catalog_docs(&catalog, &summary, &data_dir, &docs_dir).unwrap();
    let header = "> Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/BALANCE.md`](BALANCE.md) · [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md)";
    let generated = std::fs::read_to_string(docs_dir.join("CATALOG.md")).unwrap();
    assert!(generated.contains(header));
    let committed = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/CATALOG.md"),
    )
    .unwrap();
    assert!(committed.contains(header));
    assert_eq!(
        generated, committed,
        "docs/CATALOG.md drifted from the generated full-catalog documentation"
    );
    let _ = std::fs::remove_dir_all(&docs_dir);
}
