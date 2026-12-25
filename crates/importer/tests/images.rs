//! Image cache unit tests (no network; fetcher is injected).

use std::collections::BTreeMap;
use std::fs;

use importer::fetch::Downloaded;
use importer::images::{
    ImageKind, PLACEHOLDER_FILENAME, ensure_images, fetch_remote_image, is_safe_base_id,
    kind_from_content_type, validate_download,
};
use importer::model::{
    BaseItem, CATALOG_VERSION, Catalog, Category, Rarity, SCHEMA_VERSION, Sku, SourceInfo,
};
use tempfile::tempdir;

fn minimal_catalog() -> Catalog {
    let base = BaseItem {
        id: "skin-test".to_owned(),
        name: "Test Skin".to_owned(),
        item_type: "skin".to_owned(),
        weapon: Some("AK-47".to_owned()),
        kind: None,
        category: "rifles".to_owned(),
        rarity: "rarity_rare_weapon".to_owned(),
        collection: None,
        collections: Vec::new(),
        image: PLACEHOLDER_FILENAME.to_owned(),
        description: None,
        min_float_micro: Some(0),
        max_float_micro: Some(1_000_000),
        wear_available: vec!["fn".to_owned()],
        editions_available: vec!["normal".to_owned()],
        stackable: false,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
        pattern: None,
        phase: None,
        souvenir_only: false,
    };
    let sku = Sku {
        id: "skin-test_fn_normal".to_owned(),
        base_id: "skin-test".to_owned(),
        kind: "unique_skin_variant".to_owned(),
        category: "rifles".to_owned(),
        rarity: "rarity_rare_weapon".to_owned(),
        wear: Some("fn".to_owned()),
        wear_name: Some("Factory New".to_owned()),
        edition: Some("normal".to_owned()),
        min_float_micro: Some(0),
        max_float_micro: Some(1_000_000),
        display_name: "Test Skin (Factory New)".to_owned(),
        market_hash_name: None,
        image: PLACEHOLDER_FILENAME.to_owned(),
        seed_price_cents: 100,
        liquidity_tier: "high".to_owned(),
        tags: vec!["rifles".to_owned()],
        stackable: false,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
        phase: None,
    };
    Catalog {
        schema_version: SCHEMA_VERSION,
        catalog_version: CATALOG_VERSION.to_owned(),
        generated_at: "2026-12-20T00:00:00Z".to_owned(),
        game: "Counter-Strike 2".to_owned(),
        currency: "USD".to_owned(),
        price_unit: "usd_cents".to_owned(),
        probability_unit: "bps".to_owned(),
        float_unit: "micro".to_owned(),
        source: SourceInfo {
            name: "ByMykel/CSGO-API".to_owned(),
            repository_url: "https://github.com/ByMykel/CSGO-API".to_owned(),
            license: "MIT".to_owned(),
            data_base_url: "https://example.invalid/".to_owned(),
            files: Vec::new(),
            snapshot_sha256: "0".repeat(64),
            attribution: "test".to_owned(),
        },
        categories: vec![Category {
            id: "rifles".to_owned(),
            name: "Rifles".to_owned(),
            slug: "rifles".to_owned(),
            order: 1,
        }],
        rarities: vec![Rarity {
            id: "rarity_rare_weapon".to_owned(),
            name: "Mil-Spec Grade".to_owned(),
            color: "#4b69ff".to_owned(),
            tier: 3,
        }],
        collections: Vec::new(),
        base_items: vec![base],
        skus: vec![sku],
        containers: Vec::new(),
    }
}

const PNG_BYTES: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];

#[test]
fn validates_content_types_magic_and_size() {
    assert_eq!(kind_from_content_type("image/png"), Some(ImageKind::Png));
    assert_eq!(
        kind_from_content_type("image/jpeg; charset=x"),
        Some(ImageKind::Jpeg)
    );
    assert_eq!(kind_from_content_type("image/webp"), Some(ImageKind::Webp));
    assert_eq!(kind_from_content_type("text/html"), None);
    assert_eq!(
        validate_download(Some("image/png"), PNG_BYTES).unwrap(),
        ImageKind::Png
    );
    assert!(validate_download(Some("image/png"), b"not-a-png").is_err());
    assert!(validate_download(Some("text/html"), PNG_BYTES).is_err());
    assert!(validate_download(None, PNG_BYTES).is_err());
    assert!(validate_download(Some("image/png"), &[]).is_err());
    assert!(
        validate_download(
            Some("image/png"),
            &vec![0_u8; importer::images::MAX_IMAGE_BYTES + 1]
        )
        .is_err()
    );
    let mut webp = vec![0_u8; 16];
    webp[0..4].copy_from_slice(b"RIFF");
    webp[8..12].copy_from_slice(b"WEBP");
    assert_eq!(
        validate_download(Some("image/webp"), &webp).unwrap(),
        ImageKind::Webp
    );
    assert_eq!(
        validate_download(Some("image/jpeg"), &[0xff, 0xd8, 0xff, 0]).unwrap(),
        ImageKind::Jpeg
    );
}

#[test]
fn downloads_update_catalog_and_write_placeholder() {
    let dir = tempdir().unwrap();
    let mut catalog = minimal_catalog();
    let sources = BTreeMap::from([(
        "skin-test".to_owned(),
        "https://example.invalid/image.png".to_owned(),
    )]);
    let report = ensure_images(
        &mut catalog,
        &sources,
        dir.path(),
        false,
        false,
        &mut |_| {
            Ok(Downloaded {
                content_type: Some("image/png".to_owned()),
                bytes: PNG_BYTES.to_vec(),
            })
        },
    )
    .unwrap();
    assert_eq!(report.downloaded, 1);
    assert_eq!(report.failed, 0);
    assert_eq!(catalog.base_items[0].image, "skin-test.png");
    assert_eq!(catalog.skus[0].image, "skin-test.png");
    assert!(dir.path().join("skin-test.png").is_file());
    let placeholder = fs::read_to_string(dir.path().join(PLACEHOLDER_FILENAME)).unwrap();
    assert!(placeholder.starts_with("<svg"));
}

#[test]
fn download_failures_fall_back_to_placeholder_and_reuse_existing() {
    let dir = tempdir().unwrap();
    let mut catalog = minimal_catalog();
    let sources = BTreeMap::from([(
        "skin-test".to_owned(),
        "https://example.invalid/image.png".to_owned(),
    )]);
    let report = ensure_images(
        &mut catalog,
        &sources,
        dir.path(),
        false,
        false,
        &mut |_| Err("network down".to_owned()),
    )
    .unwrap();
    assert_eq!(report.failed, 1);
    assert_eq!(report.placeholder_used, 1);
    assert_eq!(catalog.base_items[0].image, PLACEHOLDER_FILENAME);
    assert_eq!(catalog.skus[0].image, PLACEHOLDER_FILENAME);

    fs::write(dir.path().join("skin-test.png"), PNG_BYTES).unwrap();
    let report = ensure_images(&mut catalog, &sources, dir.path(), true, false, &mut |_| {
        Err("still down".to_owned())
    })
    .unwrap();
    assert_eq!(report.failed, 1);
    assert_eq!(catalog.base_items[0].image, "skin-test.png");
    assert_eq!(report.existing, 1);
}

#[test]
fn offline_mode_uses_existing_or_placeholder_without_fetching() {
    let dir = tempdir().unwrap();
    let mut catalog = minimal_catalog();
    let sources = BTreeMap::new();
    let report = ensure_images(&mut catalog, &sources, dir.path(), false, true, &mut |_| {
        panic!("offline mode must not fetch")
    })
    .unwrap();
    assert_eq!(report.failed, 1);
    assert_eq!(report.placeholder_used, 1);
    assert!(dir.path().join(PLACEHOLDER_FILENAME).is_file());
}

#[test]
fn filename_safety_and_fetch_helper_are_defensive() {
    assert!(is_safe_base_id("skin-91a429af4a60"));
    assert!(is_safe_base_id("sticker-1"));
    assert!(!is_safe_base_id("../evil"));
    assert!(!is_safe_base_id("a/b"));
    assert!(!is_safe_base_id(""));
    assert!(fetch_remote_image("not-a-url").is_err());
}
