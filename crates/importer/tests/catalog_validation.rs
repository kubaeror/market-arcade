//! Validator tests: the committed catalog passes and corruptions fail loudly.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use importer::model::Catalog;
use importer::validate::{load_catalog, validate_catalog, validate_data_dir};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn curated_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
}

/// Mutation tests use the committed curated fixture catalog for fast
/// validation while production `data/` is validated whole below.
fn committed() -> (Catalog, PathBuf) {
    let dir = curated_dir();
    let catalog = load_catalog(&dir).unwrap();
    (catalog, dir)
}

fn assert_invalid(catalog: &Catalog, dir: &Path, needle: &str) {
    let err = validate_catalog(catalog, &dir.join("images")).unwrap_err();
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains(needle),
        "expected error containing `{needle}`, got: {rendered}"
    );
}

#[test]
fn committed_catalog_validates_with_required_counts() {
    let summary = validate_data_dir(&data_dir()).unwrap();
    assert_eq!(summary.base_items, 17_985);
    assert_eq!(summary.skus, 38_346);
    assert_eq!(summary.containers, 482);
    assert_eq!(summary.images_referenced, 17_985);
    assert!(summary.keyless_containers >= 1);
    assert!(summary.key_required_cases >= 1);
    for (category, minimum) in importer::validate::MIN_CATEGORY_COUNTS {
        let count = summary.category_counts.get(*category).copied().unwrap_or(0);
        assert!(
            count >= *minimum,
            "category {category} has {count} < {minimum}"
        );
    }
    assert_eq!(
        summary.category_counts.values().sum::<usize>(),
        summary.base_items
    );
    assert_eq!(summary.sku_kinds.values().sum::<usize>(), summary.skus);
    assert_eq!(
        summary.container_kinds.values().sum::<usize>(),
        summary.containers
    );
    let catalog = load_catalog(&data_dir()).unwrap();
    assert_eq!(catalog.categories.len(), 17);
    assert_eq!(catalog.collections.len(), 110);
    let err = validate_catalog(&catalog, &data_dir().join("images")).err();
    assert!(err.is_none());
}

#[test]
fn committed_catalog_includes_new_authored_categories_as_stackables() {
    let (catalog, _) = committed();
    for category in [
        "charms",
        "agents",
        "music_kits",
        "pins",
        "patches",
        "graffiti",
    ] {
        let bases: Vec<_> = catalog
            .base_items
            .iter()
            .filter(|base| base.category == category)
            .collect();
        assert!(!bases.is_empty(), "category {category} has items");
        for base in bases {
            assert!(base.stackable, "{} must be stackable", base.id);
            assert!(base.weapon.is_none());
            assert!(base.min_float_micro.is_none() && base.max_float_micro.is_none());
            assert!(base.wear_available.is_empty() && base.editions_available.is_empty());
            let skus: Vec<_> = catalog
                .skus
                .iter()
                .filter(|sku| sku.base_id == base.id)
                .collect();
            assert_eq!(skus.len(), 1);
            assert_eq!(skus[0].kind, "stackable");
            assert!(skus[0].wear.is_none() && skus[0].min_float_micro.is_none());
        }
    }
    let phases: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| base.phase.is_some())
        .collect();
    assert_eq!(phases.len(), 4);
    for base in phases {
        assert_eq!(base.pattern.as_deref(), Some("Doppler"));
        for sku in catalog.skus.iter().filter(|sku| sku.base_id == base.id) {
            assert_eq!(sku.phase, base.phase);
        }
    }
}

#[test]
fn unknown_phase_value_is_rejected() {
    let (mut catalog, dir) = committed();
    let target = catalog
        .base_items
        .iter()
        .position(|base| base.phase.is_some())
        .unwrap();
    let id = catalog.base_items[target].id.clone();
    let bad = "Imaginary Phase".to_owned();
    catalog.base_items[target].phase = Some(bad.clone());
    for sku in &mut catalog.skus {
        if sku.base_id == id {
            sku.phase = Some(bad.clone());
        }
    }
    assert_invalid(&catalog, &dir, "unknown phase");
}

#[test]
fn duplicate_sku_id_is_rejected() {
    let (mut catalog, dir) = committed();
    let first_id = catalog.skus[0].id.clone();
    catalog.skus[1].id = first_id;
    assert_invalid(&catalog, &dir, "duplicate SKU id");
}

#[test]
fn orphan_sku_base_reference_is_rejected() {
    let (mut catalog, dir) = committed();
    catalog.skus[0].base_id = "skin-does-not-exist".to_owned();
    assert_invalid(&catalog, &dir, "references missing base");
}

#[test]
fn nonpositive_seed_price_is_rejected() {
    let (mut catalog, dir) = committed();
    catalog.skus[0].seed_price_cents = 0;
    assert_invalid(&catalog, &dir, "non-positive seed price");
}

#[test]
fn base_item_count_outside_range_is_rejected() {
    let (mut catalog, dir) = committed();
    catalog.base_items.truncate(100);
    assert_invalid(&catalog, &dir, "outside the target range");
}

#[test]
fn category_below_minimum_is_rejected() {
    let (mut catalog, dir) = committed();
    catalog.base_items.retain(|base| base.category != "gloves");
    assert_invalid(&catalog, &dir, "category `gloves`");
}

#[test]
fn drop_table_sum_must_equal_10000_bps() {
    let (mut catalog, dir) = committed();
    catalog.containers[0].drop_table[0].probability_bps += 1;
    assert_invalid(&catalog, &dir, "expected 10000");
}

#[test]
fn drop_table_odds_must_be_uniform_within_group() {
    let (mut catalog, dir) = committed();
    let container = catalog
        .containers
        .iter_mut()
        .find(|container| {
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            container.drop_table.iter().any(|entry| {
                let count = counts.entry(entry.group.as_str()).or_insert(0);
                *count += 1;
                *count >= 2
            })
        })
        .unwrap();
    let group = {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        container
            .drop_table
            .iter()
            .find_map(|entry| {
                let count = counts.entry(entry.group.as_str()).or_insert(0);
                *count += 1;
                (*count == 2).then(|| entry.group.clone())
            })
            .unwrap()
    };
    let indices: Vec<usize> = container
        .drop_table
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.group == group)
        .map(|(idx, _)| idx)
        .take(2)
        .collect();
    container.drop_table[indices[0]].probability_bps += 2;
    container.drop_table[indices[1]].probability_bps -= 2;
    assert_invalid(&catalog, &dir, "not uniform within rarity");
}

#[test]
fn invalid_key_sku_reference_is_rejected() {
    let (mut catalog, dir) = committed();
    let container = catalog
        .containers
        .iter_mut()
        .find(|container| container.requires_key)
        .unwrap();
    container.key_sku = Some("key-missing_stack".to_owned());
    assert_invalid(&catalog, &dir, "key SKU");
}

#[test]
fn container_must_have_at_least_one_keyless_outcome() {
    let (mut catalog, dir) = committed();
    let key = catalog
        .base_items
        .iter()
        .find(|base| base.item_type == "key")
        .unwrap()
        .clone();
    let key_sku = catalog
        .skus
        .iter()
        .find(|sku| sku.base_id == key.id && sku.kind == "stackable")
        .unwrap()
        .id
        .clone();
    for container in &mut catalog.containers {
        if !container.requires_key {
            container.requires_key = true;
            container.key_base_id = Some(key.id.clone());
            container.key_sku = Some(key_sku.clone());
            container.key_name = Some(key.name.clone());
        }
    }
    assert_invalid(&catalog, &dir, "at least one keyless container");
}

#[test]
fn weapon_case_must_require_key() {
    let (mut catalog, dir) = committed();
    let container = catalog
        .containers
        .iter_mut()
        .find(|container| container.kind == "case")
        .unwrap();
    container.requires_key = false;
    container.key_base_id = None;
    container.key_sku = None;
    container.key_name = None;
    assert_invalid(&catalog, &dir, "must require a key");
}

#[test]
fn drop_entry_target_mismatch_is_rejected() {
    let (mut catalog, dir) = committed();
    let other_base = catalog
        .base_items
        .iter()
        .find(|base| base.item_type == "skin")
        .unwrap()
        .id
        .clone();
    let entry = &mut catalog.containers[0].drop_table[0];
    entry.target_base_id.clone_from(&other_base);
    assert_invalid(&catalog, &dir, "kind/type/base mismatch");
}

#[test]
fn missing_image_file_is_rejected() {
    let (mut catalog, dir) = committed();
    let base = catalog
        .base_items
        .iter_mut()
        .find(|base| base.item_type == "skin")
        .unwrap();
    let base_id = base.id.clone();
    base.image = "missing-image.png".to_owned();
    for sku in &mut catalog.skus {
        if sku.base_id == base_id {
            sku.image = "missing-image.png".to_owned();
        }
    }
    assert_invalid(&catalog, &dir, "is missing");
}

#[test]
fn placeholder_svg_is_allowed_for_catalog_entries() {
    let (mut catalog, dir) = committed();
    let base = catalog
        .base_items
        .iter_mut()
        .find(|base| base.item_type == "sticker")
        .unwrap();
    let base_id = base.id.clone();
    base.image = importer::images::PLACEHOLDER_FILENAME.to_owned();
    for sku in &mut catalog.skus {
        if sku.base_id == base_id {
            sku.image = importer::images::PLACEHOLDER_FILENAME.to_owned();
        }
    }
    let err = validate_catalog(&catalog, &dir.join("images")).err();
    assert!(err.is_none(), "placeholder should be accepted: {err:?}");
}

#[test]
fn decimal_price_fails_json_decoding() {
    let (catalog, _) = committed();
    let mut value = serde_json::to_value(&catalog).unwrap();
    value["skus"][0]["seed_price_cents"] = serde_json::json!(12.5);
    assert!(serde_json::from_value::<Catalog>(value).is_err());
}

#[test]
fn non_rfc3339_generated_at_is_rejected() {
    let (mut catalog, dir) = committed();
    catalog.generated_at = "2026-12-20 00:00:00".to_owned();
    assert_invalid(&catalog, &dir, "RFC 3339");
}

#[test]
fn collection_contains_unknown_base_item_is_rejected() {
    let (mut catalog, dir) = committed();
    catalog.collections[0]
        .contains_base_ids
        .push("base-does-not-exist".to_owned());
    assert_invalid(&catalog, &dir, "contains unknown base item");
}

#[test]
fn base_collections_unknown_collection_is_rejected() {
    let (mut catalog, dir) = committed();
    catalog.base_items[0]
        .collections
        .push("collection-does-not-exist".to_owned());
    assert_invalid(&catalog, &dir, "unknown collection");
}

#[test]
fn collection_membership_duplicates_are_rejected() {
    let (mut catalog, dir) = committed();
    let base_id = catalog.base_items[0].id.clone();
    let collection_id = catalog.collections[0].id.clone();
    catalog.collections[0].contains_base_ids = vec![base_id.clone(), base_id.clone()];
    catalog.base_items[0].collections = vec![collection_id.clone()];
    assert_invalid(&catalog, &dir, "lists duplicate base item");

    let (mut reverse, dir) = committed();
    let base_id = reverse.base_items[0].id.clone();
    let collection_id = reverse.collections[0].id.clone();
    reverse.collections[0].contains_base_ids = vec![base_id];
    reverse.base_items[0].collections = vec![collection_id.clone(), collection_id];
    assert_invalid(&reverse, &dir, "lists duplicate collection");
}

#[test]
fn one_sided_collection_membership_is_rejected() {
    let (mut catalog, dir) = committed();
    let base_id = catalog.base_items[0].id.clone();
    catalog.collections[0].contains_base_ids = vec![base_id];
    assert_invalid(&catalog, &dir, "does not list that collection");

    let (mut reverse, dir) = committed();
    let base = reverse
        .base_items
        .iter_mut()
        .find(|base| base.collection.is_some())
        .unwrap();
    let collection_id = base.collection.clone().unwrap();
    base.collections = vec![collection_id];
    assert_invalid(&reverse, &dir, "does not contain that base");
}

#[test]
fn non_tradable_container_drop_target_is_rejected() {
    let (mut catalog, dir) = committed();
    let key_base = catalog
        .base_items
        .iter()
        .find(|base| base.id == "key-1385")
        .cloned()
        .expect("key base");
    let key_sku = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "key-1385_stack")
        .cloned()
        .expect("key sku");
    let mut mutated = false;
    for container in &mut catalog.containers {
        if let Some(entry) = container.drop_table.first_mut() {
            entry.target_base_id = key_base.id.clone();
            entry.target_sku = key_sku.id.clone();
            entry.target_kind = key_sku.kind.clone();
            entry.target_type = key_base.item_type.clone();
            entry.rarity = key_base.rarity.clone();
            entry.group = key_base.rarity.clone();
            entry.is_rare_special = false;
            entry.stat_trak_chance_bps = 0;
            entry.stat_trak_sku = None;
            mutated = true;
            break;
        }
    }
    assert!(
        mutated,
        "curated catalog must contain a container drop table"
    );
    assert_invalid(&catalog, &dir, "targets non-tradable item");
}
