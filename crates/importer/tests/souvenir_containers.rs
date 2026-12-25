//! Committed catalog/game data checks for souvenir-only stickers and container
//! `market_hash_name` mappings.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use domain::games::{parse_games_artifact, validate_games_catalog_refs};
use importer::validate::{load_catalog, load_pricebook_file};

fn data_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

#[test]
#[allow(clippy::too_many_lines)]
fn committed_catalog_flags_exact_souvenir_only_stickers() {
    let catalog = load_catalog(&data_dir()).expect("load committed catalog");
    let pricebook =
        load_pricebook_file(&data_dir().join("pricebook.json")).expect("load pricebook");

    assert_eq!(catalog.base_items.len(), 17_985);
    assert_eq!(catalog.skus.len(), 38_346);
    assert_eq!(catalog.containers.len(), 482);

    let bases: BTreeMap<&str, _> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    let skus: BTreeMap<&str, _> = catalog
        .skus
        .iter()
        .map(|sku| (sku.id.as_str(), sku))
        .collect();

    let sticker_bases = catalog
        .base_items
        .iter()
        .filter(|base| base.item_type == "sticker")
        .count();
    assert_eq!(sticker_bases, 11_927);
    let souvenir_only: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| base.souvenir_only)
        .collect();
    assert_eq!(souvenir_only.len(), 924);
    assert_eq!(sticker_bases - souvenir_only.len(), 11_003);

    let mut types = BTreeMap::new();
    let mut effects = BTreeMap::new();
    let mut tournaments = BTreeSet::new();
    let mut with_mhn = 0_usize;
    let mut mhn_matches_pricebook = 0_usize;
    for base in &souvenir_only {
        assert_eq!(base.item_type, "sticker");
        let sku = skus
            .get(format!("{}_stack", base.id).as_str())
            .unwrap_or_else(|| panic!("missing SKU for {}", base.id));
        assert!(
            sku.tags.iter().any(|tag| tag == "souvenir_only"),
            "missing souvenir_only tag on {}",
            sku.id
        );
        if let Some(mhn) = &sku.market_hash_name {
            with_mhn += 1;
            if pricebook.entry(mhn, None).is_some() {
                mhn_matches_pricebook += 1;
            }
        }
        for tag in &sku.tags {
            if let Some(value) = tag.strip_prefix("sticker_type:") {
                *types.entry(value.to_owned()).or_insert(0_usize) += 1;
            } else if let Some(value) = tag.strip_prefix("effect:") {
                *effects.entry(value.to_owned()).or_insert(0_usize) += 1;
            } else if let Some(value) = tag.strip_prefix("tournament:") {
                tournaments.insert(value.to_owned());
            }
        }
    }
    assert_eq!(
        types,
        BTreeMap::from([
            ("team".to_owned(), 486),
            ("autograph".to_owned(), 400),
            ("event".to_owned(), 38),
        ])
    );
    assert_eq!(
        effects,
        BTreeMap::from([
            ("gold".to_owned(), 641),
            ("other".to_owned(), 243),
            ("foil".to_owned(), 40),
        ])
    );
    assert_eq!(tournaments.len(), 15);
    assert_eq!(
        souvenir_only
            .iter()
            .filter(|base| {
                skus[format!("{}_stack", base.id).as_str()]
                    .tags
                    .iter()
                    .any(|tag| tag == "tournament:2013_dreamhack_winter")
            })
            .count(),
        12
    );
    assert_eq!(
        souvenir_only
            .iter()
            .filter(|base| {
                skus[format!("{}_stack", base.id).as_str()]
                    .tags
                    .iter()
                    .any(|tag| tag == "tournament:2014_dreamhack_winter")
            })
            .count(),
        37
    );
    assert_eq!(with_mhn, 237);
    assert_eq!(mhn_matches_pricebook, 237);
    assert_eq!(souvenir_only.len() - with_mhn, 687);
    assert_eq!(
        catalog
            .skus
            .iter()
            .filter(|sku| sku.tags.iter().any(|tag| tag == "souvenir_only"))
            .count(),
        924
    );

    for (name, expected) in [
        ("Sticker | NAF (Gold) | Cologne 2016", true),
        ("Sticker | Astralis | Atlanta 2017", true),
        ("Sticker | 100 Thieves | Boston 2018", true),
        ("Sticker | Fnatic | Katowice 2015", true),
        ("Sticker | Howling Dawn", false),
        ("Sticker | King on the Field", false),
    ] {
        let base = catalog
            .base_items
            .iter()
            .find(|base| base.name == name)
            .unwrap_or_else(|| panic!("missing base `{name}`"));
        assert_eq!(base.souvenir_only, expected, "base {name}");
    }

    let drop_bases: BTreeSet<&str> = catalog
        .containers
        .iter()
        .flat_map(|container| container.drop_table.iter())
        .map(|entry| entry.target_base_id.as_str())
        .collect();
    for base_id in &drop_bases {
        assert!(
            !bases[base_id].souvenir_only,
            "souvenir-only base `{base_id}` appears in a container drop table"
        );
    }
    let drop_skus: BTreeSet<&str> = catalog
        .containers
        .iter()
        .flat_map(|container| container.drop_table.iter())
        .map(|entry| entry.target_sku.as_str())
        .collect();
    for sku_id in &drop_skus {
        assert!(
            !skus[sku_id].tags.iter().any(|tag| tag == "souvenir_only"),
            "souvenir-only SKU `{sku_id}` appears in a container drop table"
        );
    }
}

#[test]
fn committed_catalog_maps_container_market_hash_names() {
    let catalog = load_catalog(&data_dir()).expect("load committed catalog");
    let pricebook =
        load_pricebook_file(&data_dir().join("pricebook.json")).expect("load pricebook");

    let bases: BTreeMap<&str, _> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    let container_bases: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| base.item_type == "container")
        .collect();
    assert_eq!(container_bases.len(), 486);
    assert_eq!(catalog.containers.len(), 482);

    let container_skus: Vec<_> = catalog
        .skus
        .iter()
        .filter(|sku| bases[sku.base_id.as_str()].item_type == "container")
        .collect();
    assert_eq!(container_skus.len(), 486);
    let with_mhn: Vec<_> = container_skus
        .iter()
        .filter(|sku| sku.market_hash_name.is_some())
        .collect();
    let without_mhn: Vec<_> = container_skus
        .iter()
        .filter(|sku| sku.market_hash_name.is_none())
        .collect();
    assert_eq!(with_mhn.len(), 467);
    assert_eq!(without_mhn.len(), 19);
    let pricebook_matches = with_mhn
        .iter()
        .filter(|sku| {
            pricebook
                .entry(sku.market_hash_name.as_deref().unwrap_or_default(), None)
                .is_some()
        })
        .count();
    assert_eq!(pricebook_matches, 466);

    let skus: BTreeMap<&str, _> = catalog
        .skus
        .iter()
        .map(|sku| (sku.id.as_str(), sku))
        .collect();
    assert_eq!(
        skus["crate-4084_stack"].market_hash_name.as_deref(),
        Some("ESL One Katowice 2015 Cobblestone Souvenir Package")
    );
    assert_eq!(
        skus["crate-4036_stack"].market_hash_name.as_deref(),
        Some("DreamHack 2014 Cobblestone Souvenir Package")
    );
    let cobblestone = catalog
        .skus
        .iter()
        .filter(|sku| {
            sku.market_hash_name
                .as_deref()
                .is_some_and(|name| name.contains("Cobblestone Souvenir Package"))
        })
        .count();
    assert_eq!(cobblestone, 10);
}

#[test]
fn committed_games_exclude_souvenir_only_skus() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("load committed catalog");
    let text = std::fs::read_to_string(dir.join("games.json")).expect("read games.json");
    let artifact = parse_games_artifact(&text).expect("games.json parses");
    validate_games_catalog_refs(&artifact, &catalog).expect("games catalog refs valid");

    let skus: BTreeMap<&str, _> = catalog
        .skus
        .iter()
        .map(|sku| (sku.id.as_str(), sku))
        .collect();
    let bases: BTreeMap<&str, _> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    let mut distinct = BTreeSet::new();
    let mut drop_entries = 0_usize;
    for case in &artifact.cases {
        for entry in &case.drop_table {
            drop_entries += 1;
            distinct.insert(entry.sku.as_str());
            let sku = &skus[entry.sku.as_str()];
            assert!(
                !bases[sku.base_id.as_str()].souvenir_only,
                "souvenir-only SKU `{}` appears in game case `{}` drop_table",
                entry.sku,
                case.id
            );
            assert!(
                !sku.tags.iter().any(|tag| tag == "souvenir_only"),
                "souvenir-only tag leaked into game case `{}`",
                case.id
            );
        }
        for hero_sku in &case.theme.hero_skus {
            let sku = &skus[hero_sku.as_str()];
            assert!(
                !bases[sku.base_id.as_str()].souvenir_only,
                "souvenir-only SKU `{hero_sku}` appears in game case `{}` hero_skus",
                case.id
            );
        }
    }
    assert_eq!(drop_entries, 1_028);
    assert_eq!(distinct.len(), 890);
    assert!(
        !distinct.contains("sticker-306_stack"),
        "sticker-306_stack must be removed from game pools"
    );
}
