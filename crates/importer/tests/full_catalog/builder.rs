use std::collections::BTreeSet;

use importer::builder::build_full_catalog;
use importer::validate::validate_catalog;
use tempfile::tempdir;

use super::support::{fixture, named, write_placeholder};

#[test]
#[allow(clippy::too_many_lines)]
fn full_catalog_includes_every_source_row_and_validates() {
    let source = fixture();
    let dir = tempdir().unwrap();
    let images = write_placeholder(dir.path());
    let built = build_full_catalog(
        &source,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    let second = build_full_catalog(
        &source,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .unwrap();
    assert_eq!(built.catalog, second.catalog);
    assert_eq!(
        serde_json::to_string(&built.catalog).unwrap(),
        serde_json::to_string(&second.catalog).unwrap()
    );
    let catalog = &built.catalog;
    catalog.validate_runtime().unwrap();
    let summary = validate_catalog(catalog, &images).unwrap();

    assert_eq!(summary.base_items, 350);
    assert_eq!(summary.skus, 351);
    assert_eq!(summary.containers, 12);
    assert_eq!(summary.keyless_containers, 9);
    assert_eq!(summary.key_required_cases, 2);
    assert_eq!(catalog.categories.len(), 17);
    assert_eq!(catalog.collections.len(), 2);
    assert_eq!(summary.category_counts.get("equipment"), Some(&1));
    assert_eq!(summary.category_counts.get("pins"), Some(&12));
    assert_eq!(summary.category_counts.get("collectibles"), Some(&5));
    let test_collection = catalog
        .collections
        .iter()
        .find(|collection| collection.id == "collection-test")
        .unwrap();
    assert_eq!(
        test_collection.contains_base_ids,
        vec![
            "crate-case",
            "graffiti-0",
            "skin-knife-0",
            "skin-rifle-0",
            "sticker-rare-0"
        ]
    );
    let unused_collection = catalog
        .collections
        .iter()
        .find(|collection| collection.id == "collection-unused")
        .unwrap();
    assert_eq!(
        unused_collection.contains_base_ids,
        vec!["graffiti-1", "skin-rifle-0"]
    );
    let rifle_zero = catalog
        .base_items
        .iter()
        .find(|base| base.id == "skin-rifle-0")
        .unwrap();
    assert_eq!(rifle_zero.collection.as_deref(), Some("collection-test"));
    assert_eq!(
        rifle_zero.collections,
        vec!["collection-test", "collection-unused"]
    );
    let graffiti_zero = catalog
        .base_items
        .iter()
        .find(|base| base.id == "graffiti-0")
        .unwrap();
    assert_eq!(graffiti_zero.collection, None);
    assert_eq!(graffiti_zero.collections, vec!["collection-test"]);
    let crate_case = catalog
        .base_items
        .iter()
        .find(|base| base.id == "crate-case")
        .unwrap();
    assert_eq!(crate_case.collection.as_deref(), Some("collection-test"));
    assert_eq!(crate_case.collections, vec!["collection-test"]);
    assert_eq!(
        catalog
            .base_items
            .iter()
            .filter(|base| base.item_type == "sticker")
            .count(),
        166
    );
    assert_eq!(
        catalog
            .base_items
            .iter()
            .filter(|base| base.item_type == "container")
            .count(),
        13
    );
    assert!(
        catalog
            .categories
            .iter()
            .any(|category| category.id == "equipment" && category.order == 17)
    );
    assert_eq!(
        summary.container_kinds.get("case"),
        Some(&2),
        "kinds: {:?}",
        summary.container_kinds
    );
    assert_eq!(summary.container_kinds.get("source_pack"), Some(&1));
    assert_eq!(summary.container_kinds.get("sticker_capsule"), Some(&2));

    // Duplicate display names survive with distinct ids; drops resolve by id.
    let duplicate_skins: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| base.name == "AK-47 | Same Name")
        .collect();
    assert_eq!(duplicate_skins.len(), 2);
    let duplicate_stickers: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| base.name == "Sticker | Duplicate Name")
        .collect();
    assert_eq!(duplicate_stickers.len(), 2);
    let duplicate_capsules: Vec<_> = catalog
        .containers
        .iter()
        .filter(|container| container.name == "Test Capsule")
        .collect();
    assert_eq!(duplicate_capsules.len(), 2);
    assert_ne!(duplicate_capsules[0].id, duplicate_capsules[1].id);

    let case = catalog
        .containers
        .iter()
        .find(|container| container.id == "crate-case")
        .unwrap();
    assert!(case.requires_key);
    assert_eq!(case.drop_table.len(), 4);
    let case_targets: BTreeSet<&str> = case
        .drop_table
        .iter()
        .map(|entry| entry.target_base_id.as_str())
        .collect();
    assert!(case_targets.contains("skin-rifle-0"));
    assert!(case_targets.contains("skin-rifle-1"));
    assert!(case_targets.contains("skin-vanilla-test"));
    assert_eq!(
        case.drop_table
            .iter()
            .filter(|entry| entry.target_sku.contains("skin-rifle-"))
            .count(),
        2
    );
    let vanilla_entry = case
        .drop_table
        .iter()
        .find(|entry| entry.target_base_id == "skin-vanilla-test")
        .unwrap();
    assert_eq!(vanilla_entry.stat_trak_chance_bps, 1_000);
    assert_eq!(
        vanilla_entry.stat_trak_sku.as_deref(),
        Some("skin-vanilla-test_stattrak")
    );
    let capsule_a = catalog
        .containers
        .iter()
        .find(|container| container.id == "crate-cap-a")
        .unwrap();
    assert!(!capsule_a.requires_key);
    assert_eq!(capsule_a.drop_table.len(), 89);
    assert!(
        capsule_a
            .drop_table
            .iter()
            .all(|entry| entry.target_base_id != "sticker-rare-0"),
        "souvenir-only stickers are excluded from capsule drop tables"
    );
    assert!(
        capsule_a
            .drop_table
            .iter()
            .any(|entry| entry.target_base_id == "sticker-ancient-0")
    );
    assert!(
        capsule_a
            .drop_table
            .iter()
            .any(|entry| entry.target_base_id == "sticker-ancient-1")
    );
    let capsule_b = catalog
        .containers
        .iter()
        .find(|container| container.id == "crate-cap-b")
        .unwrap();
    assert!(capsule_b.requires_key);
    let old_case = catalog
        .containers
        .iter()
        .find(|container| container.id == "crate-case-old")
        .unwrap();
    assert_eq!(
        old_case
            .drop_table
            .iter()
            .filter(|entry| entry.is_rare_special && entry.probability_bps == 1)
            .count(),
        30
    );
    let source_pack = catalog
        .containers
        .iter()
        .find(|container| container.id == "crate-source-pack")
        .unwrap();
    assert_eq!(source_pack.kind, "source_pack");
    assert!(
        source_pack
            .drop_table
            .iter()
            .any(|entry| entry.target_base_id == "skin-glove-0")
    );
    assert!(source_pack.drop_table.iter().any(|entry| {
        entry.target_base_id == "sticker-rare-2" && entry.target_kind == "stackable"
    }));
    for container in &catalog.containers {
        let sum: i64 = container
            .drop_table
            .iter()
            .map(|entry| entry.probability_bps)
            .sum();
        assert_eq!(sum, 10_000, "container {}", container.id);
        assert!(
            container
                .drop_table
                .iter()
                .all(|entry| entry.probability_bps > 0)
        );
    }

    // Vanilla no-wear/no-float skins are represented safely.
    let vanilla = catalog
        .base_items
        .iter()
        .find(|base| base.id == "skin-vanilla-test")
        .unwrap();
    assert_eq!(vanilla.min_float_micro, None);
    assert_eq!(vanilla.max_float_micro, None);
    assert!(vanilla.wear_available.is_empty());
    let vanilla_skus: Vec<_> = catalog
        .skus
        .iter()
        .filter(|sku| sku.base_id == "skin-vanilla-test")
        .collect();
    assert_eq!(vanilla_skus.len(), 2);
    assert!(
        vanilla_skus
            .iter()
            .all(|sku| sku.wear.is_none() && sku.min_float_micro.is_none())
    );
    let souvenir_only = catalog
        .base_items
        .iter()
        .find(|base| base.id == "skin-heavy-souvenir")
        .unwrap();
    assert_eq!(souvenir_only.editions_available, vec!["souvenir"]);
    assert!(catalog.skus.iter().any(|sku| {
        sku.base_id == "skin-heavy-souvenir" && sku.edition.as_deref() == Some("souvenir")
    }));

    // Exact duplicate variant rows merge into a deterministic source alias.
    let rifle_skus: Vec<_> = catalog
        .skus
        .iter()
        .filter(|sku| sku.base_id == "skin-rifle-4")
        .collect();
    assert_eq!(rifle_skus.len(), 1);
    assert!(
        rifle_skus[0]
            .tags
            .iter()
            .any(|tag| tag == "source_alias:skin-rifle-4_fn_normal_ge")
    );

    // Sticker taxonomy is emitted in kind and tags.
    let sticker = catalog
        .base_items
        .iter()
        .find(|base| base.id == "sticker-rare-0")
        .unwrap();
    assert_eq!(sticker.kind.as_deref(), Some("autograph"));
    assert_eq!(sticker.collection.as_deref(), Some("collection-test"));
    assert!(
        sticker.souvenir_only,
        "no-crate tournament sticker is souvenir-only"
    );
    let no_crate_no_tournament = catalog
        .base_items
        .iter()
        .find(|base| base.id == "sticker-rare-1")
        .unwrap();
    assert!(!no_crate_no_tournament.souvenir_only);
    let sticker_sku = catalog
        .skus
        .iter()
        .find(|sku| sku.base_id == "sticker-rare-0")
        .unwrap();
    for tag in [
        "sticker_type:autograph",
        "effect:holo",
        "tournament:katowice_2014",
        "team:natus_vincere",
        "souvenir_only",
    ] {
        assert!(
            sticker_sku.tags.iter().any(|value| value == tag),
            "missing tag {tag}: {:?}",
            sticker_sku.tags
        );
    }

    // Empty crate stays catalog-only/non-openable.
    let empty_base = catalog
        .base_items
        .iter()
        .find(|base| base.id == "crate-empty")
        .unwrap();
    assert_eq!(empty_base.item_type, "container");
    assert_eq!(empty_base.kind.as_deref(), Some("sticker_capsule"));
    assert!(catalog.sku("crate-empty_stack").is_some());
    assert!(catalog.container("crate-empty").is_none());
}

#[test]
fn full_catalog_rejects_collection_reference_to_unknown_base_item() {
    let mut source = fixture();
    source.collections[0].contains = vec![named("does-not-exist", "Missing Item")];
    let err = build_full_catalog(
        &source,
        "2026-12-20T00:00:00Z",
        "https://example.invalid/api/en/",
    )
    .expect_err("unknown collection member rejected");
    let rendered = format!("{err:#}");
    assert!(
        rendered
            .contains("collection `collection-test` references unknown base item `does-not-exist`"),
        "{rendered}"
    );
}
