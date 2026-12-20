//! Loads the committed catalog and content data with the runtime schemas.

use std::path::PathBuf;

use domain::catalog::load_catalog;
use domain::content::load_content;
use domain::enums::{ContactId, Difficulty, Wallet};

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

#[test]
fn catalog_loads_with_documented_counts() {
    let catalog = load_catalog(&data_dir().join("catalog.json")).expect("catalog loads");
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
fn content_bundle_loads_and_validates_config() {
    let bundle = load_content(&data_dir().join("content")).expect("content loads");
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
fn contacts_expose_trust_levels_and_starting_unlock() {
    let bundle = load_content(&data_dir().join("content")).unwrap();
    let mara = bundle.contact("mara_voss").unwrap();
    assert_eq!(mara.name, "Mara Voss");
    assert!(mara.starts_unlocked());
    assert_eq!(mara.xp_required(1), Some(0));
    assert_eq!(mara.xp_required(5), Some(15_000));
    assert_eq!(mara.contact_id().unwrap(), ContactId::MaraVoss);
}
