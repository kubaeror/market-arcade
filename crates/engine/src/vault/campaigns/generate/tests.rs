use std::collections::{BTreeMap, BTreeSet, VecDeque};

use domain::catalog::parse_catalog;
use domain::content::{CONTENT_FILES, parse_content};

use super::PromoCampaignTemplate;
use crate::vault::IntakeState;
use crate::vault::supply::SupplyTier;
use crate::vault::virtual_stock::VIRTUAL_STOCK_SKU_THRESHOLD;
use crate::world::initialize_new_world;

fn load_virtual_world() -> crate::world::World {
    load_virtual_world_with_container_seed(None)
}

fn load_virtual_world_with_container_seed(container_seed: Option<i64>) -> crate::world::World {
    let data_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read repository catalog");
    let mut catalog = parse_catalog(&catalog_text).expect("catalog parses");
    if let Some(seed_price) = container_seed {
        let container_skus: BTreeSet<String> = catalog
            .containers
            .iter()
            .map(|container| container.sku.clone())
            .collect();
        for sku in &mut catalog.skus {
            if container_skus.contains(&sku.id) {
                sku.seed_price_cents = seed_price;
            }
        }
    }
    let documents = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let path = data_dir.join("content").join(format!("{stem}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            (stem.to_string(), text)
        })
        .collect::<BTreeMap<_, _>>();
    let content = parse_content(&documents).expect("content parses");
    let template = catalog
        .skus
        .iter()
        .find(|sku| sku.stackable)
        .cloned()
        .expect("stackable template");
    let mut index = 0usize;
    while catalog.skus.len() < VIRTUAL_STOCK_SKU_THRESHOLD + 3 {
        let mut sku = template.clone();
        sku.id = format!("{}_virt_template_{index}", sku.id);
        catalog.skus.push(sku);
        index += 1;
    }
    initialize_new_world(&catalog, &content, &content.config, 730, 1_700_006_400_000)
        .expect("virtual world initializes")
}

#[test]
fn template_candidates_excludes_non_tradable_keys_and_collectibles() {
    let world = load_virtual_world();
    let key_template = PromoCampaignTemplate {
        categories: vec!["keys".to_string()],
        ..PromoCampaignTemplate::default()
    };
    assert!(
        world
            .template_candidates(&key_template, None, &BTreeSet::new(), world.world_time_ms)
            .is_empty(),
        "keys are never eligible for campaign promos"
    );
    let all_template = PromoCampaignTemplate {
        categories: vec!["stickers".to_string(), "keys".to_string()],
        ..PromoCampaignTemplate::default()
    };
    let candidates =
        world.template_candidates(&all_template, None, &BTreeSet::new(), world.world_time_ms);
    assert!(!candidates.is_empty());
    assert!(
        candidates
            .iter()
            .all(|sku| world.is_sku_promo_eligible(sku))
    );
    assert!(candidates.iter().all(|sku| !sku.starts_with("key-")));
}

#[test]
fn template_candidates_excludes_virtual_effective_full_state() {
    let mut world = load_virtual_world();
    assert!(world.vault_virtual_stock_enabled());
    let category = "stickers".to_string();
    let active: BTreeSet<String> = world
        .vault
        .promos
        .iter()
        .filter(|promo| promo.is_active(world.world_time_ms))
        .map(|promo| promo.sku.clone())
        .collect();
    let mut open_skus: VecDeque<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| {
            meta.category == category
                && !active.contains(*sku)
                && world.vault_effective_intake_state(sku) != IntakeState::Full
        })
        .map(|(sku, _)| sku.clone())
        .collect();
    let full_sku = open_skus.pop_front().expect("open virtual sticker SKU");
    let keep_open = open_skus
        .pop_front()
        .expect("second open virtual sticker SKU");
    let hard = world.vault_hard_cap_units(&full_sku).max(1);
    world.vault.stock_units.insert(full_sku.clone(), hard);
    world.vault_ensure_sku_state(&full_sku).intake_state = IntakeState::Full;
    assert_eq!(
        world.vault_effective_intake_state(&full_sku),
        IntakeState::Full
    );
    let template = PromoCampaignTemplate {
        categories: vec![category],
        ..PromoCampaignTemplate::default()
    };
    let candidates =
        world.template_candidates(&template, None, &BTreeSet::new(), world.world_time_ms);
    assert!(
        !candidates.contains(&full_sku),
        "effective Full virtual SKU must be excluded from campaign candidates"
    );
    assert!(
        candidates.contains(&keep_open),
        "open virtual SKU should remain a candidate"
    );
}

#[test]
fn template_candidates_skip_scarce_and_finite_and_campaign_restock_is_noop() {
    let mut world = load_virtual_world();
    assert!(world.vault_virtual_stock_enabled());
    let category = "stickers".to_string();
    let active: BTreeSet<String> = world
        .vault
        .promos
        .iter()
        .filter(|promo| promo.is_active(world.world_time_ms))
        .map(|promo| promo.sku.clone())
        .collect();
    let mut open_skus: VecDeque<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| {
            meta.category == category
                && !active.contains(*sku)
                && !world.vault_finite_or_scarce_supply(sku)
                && world.vault_stock_units(sku) > 0
        })
        .map(|(sku, _)| sku.clone())
        .collect();
    let scarce_sku = open_skus.pop_front().expect("open sticker SKU");
    let finite_sku = open_skus.pop_front().expect("second open sticker SKU");
    let keep_open = open_skus.pop_front().expect("third open sticker SKU");
    world
        .market
        .supply_tiers
        .insert(scarce_sku.clone(), SupplyTier::Scarce);
    world
        .market
        .supply_tiers
        .insert(finite_sku.clone(), SupplyTier::Finite);
    assert!(world.vault_finite_supply(&finite_sku));
    assert!(world.vault_finite_or_scarce_supply(&scarce_sku));
    assert_eq!(world.vault_stock_units(&finite_sku), 0);

    let template = PromoCampaignTemplate {
        categories: vec![category],
        ..PromoCampaignTemplate::default()
    };
    let candidates =
        world.template_candidates(&template, None, &BTreeSet::new(), world.world_time_ms);
    assert!(
        !candidates.contains(&scarce_sku),
        "scarce tier must be excluded from campaign candidates"
    );
    assert!(
        !candidates.contains(&finite_sku),
        "tier-0 finite SKU must be excluded from campaign candidates"
    );
    assert!(candidates.contains(&keep_open));

    let now = world.world_time_ms;
    let scarce_before = world.vault_stock_units(&scarce_sku);
    let finite_before = world.vault_stock_units(&finite_sku);
    assert_eq!(world.ensure_campaign_stock(&scarce_sku, now), 0);
    assert_eq!(world.ensure_campaign_stock(&finite_sku, now), 0);
    assert_eq!(world.vault_stock_units(&scarce_sku), scarce_before);
    assert_eq!(world.vault_stock_units(&finite_sku), finite_before);
}

#[test]
fn virtual_price_filtered_candidates_match_naive_catalog_scan() {
    let world = load_virtual_world();
    let template = PromoCampaignTemplate {
        categories: vec!["stickers".to_string()],
        min_price_cents: Some(50),
        max_price_cents: Some(500),
        ..PromoCampaignTemplate::default()
    };
    let candidates =
        world.template_candidates(&template, None, &BTreeSet::new(), world.world_time_ms);
    let active: BTreeSet<&str> = world
        .vault
        .promos
        .iter()
        .filter(|promo| promo.is_active(world.world_time_ms))
        .map(|promo| promo.sku.as_str())
        .collect();
    let mut expected = Vec::new();
    for (sku, meta) in &world.catalog.skus {
        if meta.category != "stickers"
            || !world.catalog.sku_meta_is_tradable(meta)
            || active.contains(sku.as_str())
            || world.vault_effective_intake_state(sku) == IntakeState::Full
        {
            continue;
        }
        let derived = world.derived_market_state(sku).expect("derived");
        let sale = crate::vault::pricing::sku_normal_sale_from_reference(
            &world,
            sku,
            None,
            derived.reference_cents,
        )
        .expect("sale");
        if (50..=500).contains(&sale) {
            expected.push(sku.clone());
        }
    }
    assert!(!expected.is_empty());
    assert_eq!(candidates, expected);
}

#[test]
fn campaign_fast_reference_matches_market_reference_across_ticks() {
    let mut world = load_virtual_world();
    let sample: Vec<String> = world.catalog.skus.keys().take(128).cloned().collect();
    for round in 0..2 {
        if round == 1 {
            world.advance_ticks(2);
        }
        let context = crate::valuation::dynamics::DerivedBaselineContext::for_world(&world);
        let mut compared = 0usize;
        for sku in &sample {
            let fast = world.campaign_reference_and_fvm_fast(&context, sku);
            let expected = world.market_reference_and_fvm(sku);
            match (fast, expected) {
                (Ok(fast), Ok(expected)) => {
                    assert_eq!(fast, expected, "fast reference mismatch for {sku}");
                    compared += 1;
                }
                (Err(_), Err(_)) => {}
                (fast, expected) => {
                    panic!("fast/expected error mismatch for {sku}: {fast:?} vs {expected:?}")
                }
            }
        }
        assert!(compared > 0, "sample must resolve reference values");
    }
}

#[test]
fn virtual_collection_filter_matches_second_candidate_scan() {
    let world = load_virtual_world();
    let template = PromoCampaignTemplate {
        kind: "collection_spotlight".to_string(),
        ..PromoCampaignTemplate::default()
    };
    let baseline = crate::vault::intake::caps::cached_vault_virtual_baseline(
        &world.catalog,
        &world.market,
        &world.rules,
        world.seed,
    );
    let (probe, collections) = world.template_candidates_virtual(
        &template,
        None,
        &BTreeSet::new(),
        world.world_time_ms,
        &baseline,
    );
    let collection = collections
        .iter()
        .next()
        .expect("at least one candidate collection")
        .to_string();
    let mut filtered = probe;
    filtered.retain(|sku| {
        baseline
            .sku_baseline(sku)
            .and_then(|entry| entry.collection.as_deref())
            == Some(collection.as_str())
    });
    let expected = world
        .template_candidates_virtual(
            &template,
            Some(&collection),
            &BTreeSet::new(),
            world.world_time_ms,
            &baseline,
        )
        .0;
    assert!(!expected.is_empty());
    assert_eq!(filtered, expected);
}

#[test]
fn collection_scoped_templates_require_a_valid_collection() {
    let spotlight = PromoCampaignTemplate {
        kind: "collection_spotlight".to_string(),
        ..PromoCampaignTemplate::default()
    };
    assert!(super::missing_required_valid_collection(
        &spotlight, true, true
    ));
    assert!(!super::missing_required_valid_collection(
        &spotlight, false, true
    ));
    assert!(!super::missing_required_valid_collection(
        &spotlight, true, false
    ));

    let explicit_collection = PromoCampaignTemplate {
        kind: "flash_sale".to_string(),
        collections: vec!["collection-a".to_string()],
        ..PromoCampaignTemplate::default()
    };
    assert!(super::missing_required_valid_collection(
        &explicit_collection,
        true,
        true
    ));

    // Category-wide templates may fall back to mixed candidates when no
    // single collection reaches the minimum featured count.
    let category_wide = PromoCampaignTemplate {
        kind: "sticker_boom".to_string(),
        categories: vec!["stickers".to_string()],
        ..PromoCampaignTemplate::default()
    };
    assert!(!super::missing_required_valid_collection(
        &category_wide,
        true,
        true
    ));
}

#[test]
fn campaign_creation_skips_containers_without_safe_promo_discount() {
    let mut world = load_virtual_world_with_container_seed(Some(1));
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    let template = PromoCampaignTemplate {
        kind: "capsule_case_sale".to_string(),
        categories: vec!["cases_capsules".to_string()],
        featured_skus_range: vec![4, 5],
        discount_range_bps: vec![2_500, 3_000],
        duration_range_ms: vec![21_600_000, 43_200_000],
        ..PromoCampaignTemplate::default()
    };
    let mut index = super::super::rotate::CampaignLeftIndex::new(&world);
    let now = world.world_time_ms;
    let created =
        world.create_campaign_from_template(&template, now, now, &BTreeSet::new(), 8, &mut index);
    assert!(
        created.is_none(),
        "campaign with only unsafe container discounts must be skipped"
    );
    assert_eq!(world.vault.next_campaign_serial, 1);
    assert_eq!(world.vault.next_promo_serial, 1);
    assert!(world.vault.promo_campaigns.is_empty());
    assert!(world.vault.promos.is_empty());
}
