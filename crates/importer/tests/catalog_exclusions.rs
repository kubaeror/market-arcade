//! Committed-catalog and full-builder checks for excluded base items.
//!
//! Unreleased 2026 Major sticker capsules and non-tradable default/exclusive
//! music kits must stay out of the full catalog while event stickers, graffiti,
//! collectibles, coins, passes and trophies remain.

use std::path::{Path, PathBuf};

use domain::catalog::is_base_item_tradable;
use importer::builder::{EXCLUDED_BASE_ITEM_IDS, build_full_catalog};
use importer::source::{
    SourceBundle, SourceCrate, SourceCrateItem, SourceMusicKit, SourceRarity, SourceSticker,
};
use importer::validate::{load_catalog, validate_catalog};

const EXCLUDED_CAPSULE_IDS: [&str; 10] = [
    "crate-4040",
    "crate-5316",
    "crate-5329",
    "crate-5317",
    "crate-5318",
    "crate-5416",
    "crate-5423",
    "crate-5425",
    "crate-5417",
    "crate-5418",
];
const EXCLUDED_MUSIC_KIT_IDS: [&str; 6] = [
    "music_kit-1",
    "music_kit-2",
    "music_kit-70",
    "music_kit-40",
    "music_kit-42",
    "music_kit-51",
];

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn rarity(id: &str, name: &str, color: &str) -> SourceRarity {
    SourceRarity {
        id: id.to_owned(),
        name: name.to_owned(),
        color: color.to_owned(),
    }
}

#[test]
fn excluded_base_item_ids_cover_capsules_and_music_kits() {
    let expected: Vec<&str> = EXCLUDED_CAPSULE_IDS
        .iter()
        .chain(EXCLUDED_MUSIC_KIT_IDS.iter())
        .copied()
        .collect();
    let actual: Vec<&str> = EXCLUDED_BASE_ITEM_IDS.to_vec();
    assert_eq!(actual.len(), 16);
    assert_eq!(actual, expected);
}

#[test]
#[allow(clippy::too_many_lines)]
fn committed_catalog_excludes_unreleased_capsules_and_nontradable_music_kits() {
    let catalog = load_catalog(&data_dir()).expect("load committed catalog");

    // 17,985 -> 17,969 base items and 38,346 -> 38,330 SKUs (-16).
    // 482 -> 473 containers (-9): crate-5423 is an empty capsule definition
    // that already produced a catalog-only base/SKU without a Container entity.
    assert_eq!(catalog.base_items.len(), 17_969);
    assert_eq!(catalog.skus.len(), 38_330);
    assert_eq!(catalog.containers.len(), 473);

    for id in EXCLUDED_BASE_ITEM_IDS {
        assert!(
            !catalog.base_items.iter().any(|base| base.id == *id),
            "excluded base item `{id}` is still in catalog base_items"
        );
        assert!(
            !catalog.skus.iter().any(|sku| sku.base_id == *id),
            "excluded base item `{id}` still owns catalog SKUs"
        );
        assert!(
            !catalog
                .containers
                .iter()
                .any(|container| container.id == *id),
            "excluded base item `{id}` is still a catalog container"
        );
        for collection in &catalog.collections {
            assert!(
                !collection
                    .contains_base_ids
                    .iter()
                    .any(|base_id| base_id == id),
                "collection `{}` still references excluded base `{id}`",
                collection.id
            );
        }
    }

    // Cologne/Singapore stickers, graffiti, collectibles, coins, passes and
    // trophies stay in the catalog; collectibles remain non-tradable.
    let event_items: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| base.name.contains("Cologne 2026") || base.name.contains("Singapore 2026"))
        .collect();
    assert_eq!(
        event_items
            .iter()
            .filter(|base| base.item_type == "sticker")
            .count(),
        2_163
    );
    assert_eq!(
        event_items
            .iter()
            .filter(|base| base.category == "graffiti")
            .count(),
        66
    );
    let event_collectibles: Vec<_> = event_items
        .iter()
        .filter(|base| base.category == "collectibles")
        .copied()
        .collect();
    assert_eq!(event_collectibles.len(), 20);
    assert!(
        event_collectibles
            .iter()
            .all(|base| !is_base_item_tradable(base)),
        "event coins, passes and trophies stay non-tradable"
    );
    assert!(
        catalog
            .base_items
            .iter()
            .any(|base| base.id == "sticker-10610" && base.name == "Sticker | 910 | Cologne 2026")
    );
    assert!(
        catalog
            .base_items
            .iter()
            .any(|base| base.id == "sticker-11902"
                && base.name == "Sticker | 100 Thieves | Singapore 2026")
    );
    assert!(
        catalog
            .base_items
            .iter()
            .any(|base| base.id == "graffiti-10516"
                && base.name == "Sealed Graffiti | 9z Team | Cologne 2026")
    );
    assert!(
        catalog
            .base_items
            .iter()
            .any(|base| base.id == "collectible-5310" && base.name == "Cologne 2026 Viewer Pass")
    );

    // Catalog lint: no container is a known unreleased 2026 Major capsule.
    for container in &catalog.containers {
        assert!(
            !EXCLUDED_CAPSULE_IDS.contains(&container.id.as_str()),
            "excluded capsule `{}` is still a container",
            container.id
        );
        assert!(
            !(container.name.contains("Cologne 2026") || container.name.contains("Singapore 2026")),
            "unreleased 2026 Major capsule `{}` is still obtainable",
            container.name
        );
    }

    // No games/content artifact may reference an excluded id.
    let data = data_dir();
    let games = std::fs::read_to_string(data.join("games.json")).expect("read games.json");
    for id in EXCLUDED_BASE_ITEM_IDS {
        assert!(
            !games.contains(&format!("\"{id}\"")),
            "games.json references excluded id `{id}`"
        );
        for entry in std::fs::read_dir(data.join("content")).expect("read data/content") {
            let path = entry.expect("content entry").path();
            let text = std::fs::read_to_string(&path).expect("read content file");
            assert!(
                !text.contains(id),
                "{} references excluded id `{id}`",
                path.display()
            );
        }
    }

    validate_catalog(&catalog, &data.join("images")).expect("regenerated catalog validates");
}

#[test]
#[allow(clippy::too_many_lines)]
fn full_builder_skips_excluded_sources_before_materialization() {
    let sticker = SourceSticker {
        id: "sticker-test".to_owned(),
        name: "Sticker | Test".to_owned(),
        description: None,
        rarity: rarity("rarity_rare", "High Grade", "#4b69ff"),
        sticker_type: Some("Other".to_owned()),
        effect: Some("Other".to_owned()),
        tournament: None,
        team: None,
        crates: Vec::new(),
        collections: Vec::new(),
        market_hash_name: Some("Sticker | Test".to_owned()),
        image: "https://example.invalid/sticker-test.png".to_owned(),
    };
    let crate_ref = SourceCrateItem {
        id: sticker.id.clone(),
        name: sticker.name.clone(),
        rarity: sticker.rarity.clone(),
    };
    let excluded_crate = SourceCrate {
        id: "crate-4040".to_owned(),
        name: "Cologne 2026 Sticker Capsule".to_owned(),
        description: None,
        def_index: None,
        crate_type: Some("Sticker Capsule".to_owned()),
        first_sale_date: None,
        market_hash_name: None,
        loot_list: None,
        original: None,
        rarity: rarity("rarity_common", "Base Grade", "#b0c3d9"),
        contains: vec![crate_ref],
        contains_rare: Vec::new(),
        image: "https://example.invalid/crate-4040.png".to_owned(),
    };
    let music_kit = |id: &str, name: &str| SourceMusicKit {
        id: id.to_owned(),
        name: name.to_owned(),
        description: None,
        rarity: rarity("rarity_rare", "High Grade", "#4b69ff"),
        exclusive: false,
        market_hash_name: Some(name.to_owned()),
        image: format!("https://example.invalid/{id}.png"),
    };
    let source = SourceBundle {
        skins: Vec::new(),
        variants: Vec::new(),
        stickers: vec![sticker],
        crates: vec![excluded_crate],
        keys: Vec::new(),
        collectibles: Vec::new(),
        collections: Vec::new(),
        keychains: Vec::new(),
        agents: Vec::new(),
        music_kits: vec![
            music_kit("music_kit-1", "Valve, Counter-Strike 2"),
            music_kit("music_kit-99", "Kept Music Kit"),
        ],
        patches: Vec::new(),
        graffiti: Vec::new(),
        snapshot_sha256: "a".repeat(64),
    };
    let built = build_full_catalog(
        &source,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .expect("build full catalog");
    let catalog = &built.catalog;
    assert!(
        catalog
            .base_items
            .iter()
            .all(|base| base.id != "crate-4040" && base.id != "music_kit-1")
    );
    assert!(
        catalog
            .skus
            .iter()
            .all(|sku| sku.base_id != "crate-4040" && sku.base_id != "music_kit-1")
    );
    assert!(
        catalog
            .containers
            .iter()
            .all(|container| container.id != "crate-4040")
    );
    assert!(
        catalog
            .base_items
            .iter()
            .any(|base| base.id == "sticker-test")
    );
    assert!(
        catalog
            .base_items
            .iter()
            .any(|base| base.id == "music_kit-99")
    );
    assert!(
        built
            .image_sources
            .keys()
            .all(|id| id != "crate-4040" && id != "music_kit-1")
    );
    catalog
        .validate_runtime()
        .expect("synthetic catalog references are valid");
}

#[test]
fn validator_rejects_excluded_base_item() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let mut catalog = load_catalog(&dir).expect("load curated catalog");
    let mut excluded = catalog
        .base_items
        .iter()
        .find(|base| base.item_type == "music_kit")
        .expect("curated music kit")
        .clone();
    excluded.id = "music_kit-1".to_owned();
    catalog.base_items.push(excluded);
    let err = validate_catalog(&catalog, &dir.join("images"))
        .expect_err("excluded base item must be rejected");
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains("excluded base item `music_kit-1`"),
        "{rendered}"
    );
}
