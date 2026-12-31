use importer::content::generate::{CONTENT_FILES, generate_content};
use importer::content::validate::{
    MIN_CAMPAIGN_QUESTS, MIN_CONTACT_QUESTS, MIN_DAILY, MIN_LEGACY, MIN_TOTAL_QUESTS, MIN_WEEKLY,
    load_content, validate_bundle, validate_loot_value_bounds,
};
use importer::validate::load_catalog;

use super::support::{assert_invalid, committed, data_dir};

#[test]
fn committed_content_validates_with_required_counts() {
    let (catalog, bundle) = committed();
    let summary = validate_bundle(&catalog, &bundle).unwrap();
    let counts = &summary.quests;
    assert!(counts.total >= MIN_TOTAL_QUESTS);
    assert!(counts.campaign >= MIN_CAMPAIGN_QUESTS);
    assert!(counts.contact >= MIN_CONTACT_QUESTS);
    assert!(counts.weekly >= MIN_WEEKLY);
    assert!(counts.daily >= MIN_DAILY);
    assert!(counts.job >= 24);
    assert!(counts.armory >= 12);
    assert!(counts.legacy >= MIN_LEGACY);
    assert_eq!(summary.contacts, 12);
    assert_eq!(summary.perks, 60);
    assert_eq!(summary.paths, 4);
    assert_eq!(summary.world_events, 5);
    assert_eq!(summary.flash_events, 19);
    assert_eq!(summary.macro_events, 6);
    assert_eq!(summary.promo_campaigns, 13);
    assert_eq!(summary.boom_events, 9);
    assert!(summary.titles >= 15);
    assert!(summary.prediction_templates >= 6);
    assert_eq!(summary.prediction_templates, 12);
    assert_eq!(summary.market_events, 6);
    assert!(summary.rival_challenges >= 4);
    assert!(summary.office_themes >= 6);
    assert!(summary.analysts >= 4);
    assert_eq!(summary.league_divisions, 6);
    let firm_total: usize = summary.firms.values().sum();
    assert!((20..=40).contains(&firm_total));
    assert!(summary.campaign_quests_with_choices >= 8);
    assert_eq!(summary.campaign_quests_with_choices, 10);
}

#[test]
fn committed_content_validates_against_full_catalog() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).unwrap();
    let bundle = load_content(&dir.join("content")).unwrap();
    let summary = validate_bundle(&catalog, &bundle).unwrap();
    assert_eq!(summary.quests.total, 271);
    assert_eq!(summary.contacts, 12);
    assert_eq!(summary.perks, 60);
}

#[test]
fn container_ev_house_edge_bounds_are_validated() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.crafting.containers.ev_house_edge_bps = 999;
    assert_invalid(
        &catalog,
        &bundle,
        "crafting.containers.ev_house_edge_bps must be between 1000 and 5000 bps",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.crafting.containers.ev_house_edge_bps = 5_001;
    assert_invalid(
        &catalog,
        &bundle,
        "crafting.containers.ev_house_edge_bps must be between 1000 and 5000 bps",
    );
}

#[test]
fn committed_full_catalog_containers_meet_ev_ceiling_at_references_and_fallback() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("full catalog");
    let bundle = load_content(&dir.join("content")).expect("content");
    let pricebook =
        importer::validate::load_pricebook_file(&dir.join("pricebook.json")).expect("pricebook");
    assert_eq!(catalog.containers.len(), 473);
    importer::content::validate::validate_container_ev_ceilings(
        &catalog,
        &bundle.config.payload,
        Some(&pricebook),
    )
    .expect("all 473 containers respect the EV house-edge ceiling");

    // Conservative seed fallback must also enforce the ceiling (no PriceBook).
    importer::content::validate::validate_container_ev_ceilings(
        &catalog,
        &bundle.config.payload,
        None,
    )
    .expect("all containers respect the seed-fallback EV ceiling");

    // Lowering a fallback-priced container below its floor must fail loudly.
    let mut broken = catalog.clone();
    let container = broken
        .containers
        .iter()
        .find(|container| container.sku == "crate-4469_stack")
        .expect("repriced container");
    let container_sku = container.sku.clone();
    let sku = broken
        .skus
        .iter_mut()
        .find(|sku| sku.id == container_sku)
        .expect("container sku");
    sku.seed_price_cents = 1;
    let err = importer::content::validate::validate_container_ev_ceilings(
        &broken,
        &bundle.config.payload,
        Some(&pricebook),
    )
    .expect_err("underpriced fallback container must fail validation");
    assert!(format!("{err:#}").contains("crate-4469_stack"), "{err:#}");

    // Lowering a committed PriceBook median below its floor must fail loudly.
    let mut broken_book = pricebook.clone();
    let entry = broken_book
        .entries
        .iter_mut()
        .find(|entry| {
            entry.market_hash_name == "Sealed Dead Hand Terminal" && entry.version.is_none()
        })
        .expect("dead hand pricebook entry");
    entry.median_price_cents = Some(98);
    entry.min_price_cents = Some(1);
    entry.max_price_cents = Some(4451);
    entry.mean_price_cents = Some(187);
    let err = importer::content::validate::validate_container_ev_ceilings(
        &catalog,
        &bundle.config.payload,
        Some(&broken_book),
    )
    .expect_err("underpriced committed container must fail validation");
    assert!(format!("{err:#}").contains("crate-5181_stack"), "{err:#}");
}

#[test]
fn container_ev_ceiling_acquisition_ignores_key_when_not_required() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("full catalog");
    let bundle = load_content(&dir.join("content")).expect("content");
    let index = engine::catalog_index::CatalogIndex::from_catalog(&catalog);
    let crafting = domain::content::CraftingConfig::default();
    let sku = "crate-4669_stack";
    let container = index.container_by_sku(sku).expect("key-required case");
    assert!(container.requires_key);
    let ev = engine::items::containers::container_ev_per_open_for_catalog(
        &index,
        &crafting,
        container,
        |other| {
            index
                .sku(other)
                .map_or(1, |meta| meta.seed_price_cents.max(1))
        },
    );
    let required = engine::items::containers::container_open_required_acquisition_cents(ev, 1_000);
    let key_ref = container
        .key_sku
        .as_deref()
        .and_then(|key| index.sku(key))
        .map_or(1, |meta| meta.seed_price_cents.max(1));
    assert!(key_ref > 1);

    let mut broken = catalog.clone();
    let container_entry = broken
        .containers
        .iter_mut()
        .find(|entry| entry.sku == sku)
        .expect("container");
    container_entry.requires_key = false;
    broken
        .skus
        .iter_mut()
        .find(|entry| entry.id == sku)
        .expect("sku")
        .seed_price_cents = required.saturating_sub(1).max(1);
    let err = importer::content::validate::validate_container_ev_ceilings(
        &broken,
        &bundle.config.payload,
        None,
    )
    .expect_err("key must be ignored when requires_key is false");
    assert!(format!("{err:#}").contains(sku), "{err:#}");

    broken
        .containers
        .iter_mut()
        .find(|entry| entry.sku == sku)
        .expect("container")
        .requires_key = true;
    importer::content::validate::validate_container_ev_ceilings(
        &broken,
        &bundle.config.payload,
        None,
    )
    .expect("acquisition includes the key reference when requires_key is true");
}

#[test]
fn generation_is_deterministic_and_matches_committed_files() {
    let dir = data_dir();
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("content");
    generate_content(&dir, &out).unwrap();
    let committed_dir = dir.join("content");
    for name in CONTENT_FILES {
        let generated = std::fs::read_to_string(out.join(name)).unwrap();
        let committed = std::fs::read_to_string(committed_dir.join(name)).unwrap();
        assert_eq!(
            generated, committed,
            "generated `{name}` differs from the committed file"
        );
    }
}

#[test]
fn content_envelope_generated_at_must_be_rfc3339() {
    let (catalog, mut bundle) = committed();
    bundle.events.generated_at = "2026-12-20 00:00:00".to_owned();
    assert_invalid(&catalog, &bundle, "RFC 3339");
}

#[test]
fn generic_loot_value_bounds_are_validated() {
    let (catalog, mut bundle) = committed();
    {
        let quest = bundle
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| quest.id == "camp_3_4")
            .expect("camp_3_4");
        let loot = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("generic loot");
        loot.quantity = 100;
    }
    assert_invalid(&catalog, &bundle, "generic loot");

    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("full catalog");
    let bundle = load_content(&dir.join("content")).expect("content");
    let pricebook_text =
        std::fs::read_to_string(dir.join("pricebook.json")).expect("read pricebook");
    let pricebook = domain::pricebook::parse_pricebook(&pricebook_text).expect("parse pricebook");
    let crafting = domain::content::CraftingConfig::default();
    validate_loot_value_bounds(
        &catalog,
        &bundle.quests.payload,
        Some(&pricebook),
        &crafting,
    )
    .expect("committed generic loot stays inside value bounds");
    let mut over_cap = bundle.clone();
    {
        let quest = over_cap
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| quest.id == "camp_3_4")
            .expect("camp_3_4");
        quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("generic loot")
            .quantity = 100;
    }
    let err = validate_loot_value_bounds(
        &catalog,
        &over_cap.quests.payload,
        Some(&pricebook),
        &crafting,
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("generic loot"), "{err:#}");

    // Unique generic pools include the maximum float/pattern premium: this
    // base's only in-range variant (484c) exceeds the 500c unit bound once the
    // 30% maximum attribute premium is included.
    let (catalog, mut bundle) = committed();
    {
        let quest = bundle
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| quest.id == "camp_3_4")
            .expect("camp_3_4");
        let loot = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("generic loot");
        loot.sku = None;
        loot.category = None;
        loot.rarity = None;
        loot.base_id = Some("skin-e30d23329629".to_owned());
        loot.quantity = 1;
    }
    let err =
        validate_loot_value_bounds(&catalog, &bundle.quests.payload, None, &crafting).unwrap_err();
    assert!(format!("{err:#}").contains("inside value band"), "{err:#}");
}

#[test]
fn non_tradable_quest_loot_is_rejected() {
    let (catalog, mut bundle) = committed();
    {
        let quest = bundle
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| {
                quest
                    .rewards
                    .iter()
                    .any(|reward| reward.kind == "loot" && reward.loot.is_some())
            })
            .expect("quest with loot reward");
        let loot = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("loot spec");
        loot.sku = Some("key-1385_stack".to_owned());
        loot.base_id = None;
        loot.category = None;
        loot.rarity = None;
    }
    assert_invalid(&catalog, &bundle, "not reward-eligible");

    let (catalog, mut bundle) = committed();
    {
        let quest = bundle
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| {
                quest
                    .rewards
                    .iter()
                    .any(|reward| reward.kind == "loot" && reward.loot.is_some())
            })
            .expect("quest with loot reward");
        let loot = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("loot spec");
        loot.sku = None;
        loot.base_id = None;
        loot.category = Some("keys".to_owned());
        loot.rarity = None;
    }
    assert_invalid(&catalog, &bundle, "loot pool has no reward-eligible items");
}
