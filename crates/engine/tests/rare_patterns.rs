//! Source-authored rare phases (Doppler/Gamma Doppler) drive deterministic
//! pattern labels across seeded stock, virtual offers, container opens,
//! trade-ups, hydration and catch-up.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use engine::inventory::ItemInstance;
use engine::items::{ContainerOpenRequest, TradeUpRequest};
use engine::vault::pricing::{pattern_for, pattern_from_phase};
use engine::vault::{
    CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, VIRTUAL_STOCK_SKU_THRESHOLD,
    instance_quote, parse_virtual_instance_id, virtual_instance_id,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

fn expected_phase(phase: &str) -> (Option<&str>, String) {
    match phase {
        "Ruby" => (Some("ruby"), "Ruby".to_string()),
        "Sapphire" => (Some("sapphire"), "Sapphire".to_string()),
        "Black Pearl" => (Some("black_pearl"), "Black Pearl".to_string()),
        "Emerald" => (Some("emerald"), "Emerald".to_string()),
        other => (None, other.to_string()),
    }
}

fn assert_instance_matches_phase(instance: &ItemInstance, phase: &str) {
    let (tier, label) = expected_phase(phase);
    assert_eq!(instance.pattern_label.as_deref(), Some(label.as_str()));
    assert_eq!(instance.pattern_tier.as_deref(), tier);
    assert!(instance.pattern_seed.is_some());
}

fn phased_skus(catalog: &Catalog) -> Vec<(String, String)> {
    let base_phases: BTreeMap<&str, &str> = catalog
        .base_items
        .iter()
        .filter_map(|base| base.phase.as_deref().map(|phase| (base.id.as_str(), phase)))
        .collect();
    catalog
        .skus
        .iter()
        .filter_map(|sku| {
            base_phases
                .get(sku.base_id.as_str())
                .map(|phase| (sku.id.clone(), (*phase).to_string()))
        })
        .collect()
}

fn synthetic_virtual_fixture(seed: u64) -> (Catalog, ContentBundle, World) {
    let (mut catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let stack_template = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "sticker-34_stack")
        .or_else(|| catalog.skus.iter().find(|sku| sku.stackable))
        .cloned()
        .expect("stackable template");
    let unique_template = catalog
        .skus
        .iter()
        .find(|sku| sku.id == "skin-24736fc09703_fn_normal")
        .or_else(|| {
            catalog
                .skus
                .iter()
                .filter(|sku| !sku.stackable && sku.wear.is_some())
                .min_by_key(|sku| sku.seed_price_cents)
        })
        .cloned()
        .expect("unique template");
    let mut index = 0usize;
    while catalog.skus.len() < VIRTUAL_STOCK_SKU_THRESHOLD + 7 {
        let mut sku = if index.is_multiple_of(2) {
            stack_template.clone()
        } else {
            unique_template.clone()
        };
        sku.id = format!("{}_virt_fill_{index}", sku.id);
        catalog.skus.push(sku);
        index += 1;
    }
    let world = initialize_new_world(&catalog, &content, &content.config, seed, T0)
        .expect("virtual synthetic world initializes");
    (catalog, content, world)
}

#[test]
fn source_phase_mapping_is_canonical_and_unphased_rolls_stay_compatible() {
    for (phase, tier, label) in [
        ("Ruby", Some("ruby"), "Ruby"),
        ("Sapphire", Some("sapphire"), "Sapphire"),
        ("Black Pearl", Some("black_pearl"), "Black Pearl"),
        ("Emerald", Some("emerald"), "Emerald"),
        ("Phase 1", None, "Phase 1"),
        ("Phase 2", None, "Phase 2"),
        ("Phase 3", None, "Phase 3"),
        ("Phase 4", None, "Phase 4"),
    ] {
        let (mapped_tier, mapped_label) = pattern_from_phase(phase).expect("non-empty phase maps");
        assert_eq!(mapped_tier.as_deref(), tier);
        assert_eq!(mapped_label.as_deref(), Some(label));
    }
    assert!(pattern_from_phase("   ").is_none());
    let (tier, label) = pattern_from_phase(" ruby ").expect("trimmed lowercase");
    assert_eq!(tier.as_deref(), Some("ruby"));
    assert_eq!(label.as_deref(), Some("Ruby"));

    // Clone a phased Ruby base as an unphased Doppler base: legacy roll logic
    // remains unchanged when no source phase exists.
    let (mut catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let ruby_base = catalog
        .base_items
        .iter()
        .find(|base| base.phase.as_deref() == Some("Ruby"))
        .cloned()
        .expect("curated Ruby base");
    let ruby_sku = catalog
        .skus
        .iter()
        .find(|sku| sku.base_id == ruby_base.id && sku.edition.as_deref() == Some("normal"))
        .cloned()
        .expect("curated Ruby sku");
    let mut unphased_base = ruby_base;
    unphased_base.id = "skin-unphased-doppler-test".to_string();
    unphased_base.phase = None;
    unphased_base.collection = None;
    let unphased_sku = format!("{}_fn_normal", unphased_base.id);
    let mut unphased_sku_meta = ruby_sku;
    unphased_sku_meta.id.clone_from(&unphased_sku);
    unphased_sku_meta.base_id.clone_from(&unphased_base.id);
    unphased_sku_meta.phase = None;
    unphased_sku_meta.display_name = "★ Unphased Test | Doppler (Factory New)".to_string();
    unphased_sku_meta.market_hash_name = None;
    catalog.base_items.push(unphased_base);
    catalog.skus.push(unphased_sku_meta);
    let world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("world with unphased Doppler initializes");
    for (seed, expected_label, expected_tier) in [
        (5u32, "Ruby", Some("ruby")),
        (15, "Sapphire", Some("sapphire")),
        (25, "Black Pearl", Some("black_pearl")),
        (35, "Emerald", Some("emerald")),
        (42, "Phase 3", None),
    ] {
        let (tier, label) = pattern_for(&world, &unphased_sku, seed);
        assert_eq!(label.as_deref(), Some(expected_label));
        assert_eq!(tier.as_deref(), expected_tier);
    }
    // Phased base ignores the seed and keeps its source phase.
    let phased_sku = "skin-e9fb2b0e49e8_fn_normal";
    for seed in [5u32, 15, 25, 35, 42] {
        let (tier, label) = pattern_for(&world, phased_sku, seed);
        assert_eq!(label.as_deref(), Some("Ruby"));
        assert_eq!(tier.as_deref(), Some("ruby"));
    }
}

#[test]
fn seeded_world_instances_honor_phases_and_survive_hydration_and_catchup() {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("curated world initializes");
    let another = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("second curated world initializes");
    assert_eq!(world.inventory.instances, another.inventory.instances);

    let phased = phased_skus(&catalog);
    assert!(
        !phased.is_empty(),
        "curated fixture has phased Doppler SKUs"
    );
    let mut checked = 0usize;
    for (sku, phase) in &phased {
        let sku_meta = world.catalog.sku(sku).expect("sku meta");
        assert_eq!(sku_meta.phase.as_deref(), Some(phase.as_str()));
        let base = world.catalog.base(&sku_meta.base_id).expect("base meta");
        assert_eq!(base.phase.as_deref(), Some(phase.as_str()));
        let instances: Vec<&ItemInstance> = world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.sku == *sku)
            .collect();
        for instance in &instances {
            assert_instance_matches_phase(instance, phase);
            checked += 1;
        }
        if *sku == phased.first().expect("first phased sku").0 {
            assert!(!instances.is_empty(), "seeded stock for phased SKU `{sku}`");
        }
    }
    assert!(checked > 0, "seeded phased instances were checked");

    // Snapshot round-trip + hydration keeps phase-consistent attributes and
    // rebuilds BaseMeta.phase from the source catalog.
    let snapshot = world.to_snapshot_value().expect("snapshot value");
    let mut loaded = World::from_snapshot_value(snapshot).expect("snapshot decodes");
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("snapshot hydrates");
    assert_eq!(loaded, world);
    for (sku, phase) in &phased {
        let base_id = loaded.catalog.sku(sku).expect("sku meta").base_id.clone();
        assert_eq!(
            loaded
                .catalog
                .base(&base_id)
                .expect("base meta")
                .phase
                .as_deref(),
            Some(phase.as_str())
        );
    }

    let tick_ms = world.rules.tick_ms.max(1);
    let mut caught_up = world.clone();
    let summary = caught_up.catch_up_offline(caught_up.last_clock_real_ms + tick_ms);
    assert!(summary.ticks >= 1);
    for instance in caught_up.inventory.instances.values() {
        if let Some((_, phase)) = phased.iter().find(|(sku, _)| sku == &instance.sku) {
            assert_instance_matches_phase(instance, phase);
        }
    }
}

#[test]
fn virtual_phased_offers_are_consistent_unique_and_restart_safe() {
    let (catalog, content, mut world) = synthetic_virtual_fixture(730);
    let (_, _, other_world) = synthetic_virtual_fixture(730);
    assert!(world.vault_virtual_stock_enabled());
    let phased = phased_skus(&catalog);
    assert!(!phased.is_empty());
    let mut all_offer_ids = BTreeSet::new();
    for (sku, phase) in &phased {
        let base_id = world.catalog.sku(sku).expect("sku meta").base_id.clone();
        assert_eq!(
            world
                .catalog
                .base(&base_id)
                .expect("base meta")
                .phase
                .as_deref(),
            Some(phase.as_str())
        );
        let offers = world.vault_available_offer_instances(sku);
        assert!(!offers.is_empty(), "virtual offers for `{sku}`");
        assert_eq!(offers, other_world.vault_available_offer_instances(sku));
        for offer in &offers {
            assert_eq!(offer.owner_id, HOUSE_RETAIL_ACTOR);
            assert_instance_matches_phase(offer, phase);
            assert!(offer.id.starts_with("vinst_"));
            let (parsed_sku, slot) = parse_virtual_instance_id(&offer.id).expect("virtual id");
            assert_eq!(parsed_sku, sku);
            assert_eq!(offer.id, virtual_instance_id(sku, slot));
            assert!(
                all_offer_ids.insert(offer.id.clone()),
                "duplicate virtual offer id {}",
                offer.id
            );
        }
    }

    // Buy one phased virtual offer, catch up a tick, then snapshot/restart and
    // verify sold slots, uniqueness and phase-consistent attributes survive.
    let (sku, phase) = phased[0].clone();
    let profile = world
        .create_profile("Phased Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let current = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    if 5_000_000_000 > current {
        let now = world.world_time_ms;
        engine::economy::fund_external_contribution(
            &mut world,
            &profile,
            domain::enums::Wallet::Vault,
            5_000_000_000 - current,
            engine::economy::ExternalFundingKind::EntrantCapital,
            Some("test_rare_pattern_funding".to_string()),
            "test rare pattern funding",
            now,
        )
        .expect("fund test profile");
    }
    let offer = world.vault_available_offer_instances(&sku)[0].clone();
    let quote = instance_quote(&world, &offer, Some(&profile)).expect("offer quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &request, world.world_time_ms)
        .expect("phased virtual checkout");
    let bought_id = bought.purchased_instances[0].clone();
    let bought_instance = world.instance(&bought_id).expect("bought instance").clone();
    assert_instance_matches_phase(&bought_instance, &phase);
    let (_, sold_slot) = parse_virtual_instance_id(&offer.id).expect("offer id");
    let sold_slots = world.vault_virtual_sold_slots(&sku);
    assert!(sold_slots.contains(&sold_slot));
    let tick_ms = world.rules.tick_ms.max(1);
    let summary = world.catch_up_offline(world.last_clock_real_ms + tick_ms);
    assert!(summary.ticks >= 1);
    assert_eq!(world.vault_virtual_sold_slots(&sku), sold_slots);
    let remaining = world.vault_available_offer_instances(&sku);
    assert!(
        remaining.iter().all(|item| item.id != offer.id),
        "sold virtual offer is not reissued"
    );
    for item in &remaining {
        assert_instance_matches_phase(item, &phase);
    }

    let snapshot = world.to_snapshot_value().expect("snapshot value");
    let mut loaded = World::from_snapshot_value(snapshot).expect("snapshot decodes");
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("virtual snapshot hydrates");
    assert_eq!(loaded, world);
    assert_eq!(loaded.vault_virtual_sold_slots(&sku), sold_slots);
    assert_eq!(
        loaded.instance(&bought_id).map(|instance| {
            (
                instance.pattern_seed,
                instance.pattern_tier.clone(),
                instance.pattern_label.clone(),
            )
        }),
        Some((
            bought_instance.pattern_seed,
            bought_instance.pattern_tier.clone(),
            bought_instance.pattern_label.clone(),
        ))
    );
    for (phased_sku, phase) in &phased {
        let offers = loaded.vault_available_offer_instances(phased_sku);
        if *phased_sku == sku {
            assert_eq!(
                offers,
                world.vault_available_offer_instances(phased_sku),
                "sold phased SKU offers survive restart"
            );
        } else {
            assert!(
                !offers.is_empty(),
                "offers survive restart for `{phased_sku}`"
            );
        }
        for offer in &offers {
            assert_instance_matches_phase(offer, phase);
        }
        let ids: BTreeSet<&str> = offers.iter().map(|offer| offer.id.as_str()).collect();
        assert_eq!(
            ids.len(),
            offers.len(),
            "no duplicate offer ids for `{phased_sku}`"
        );
    }
}

#[test]
fn container_open_outputs_keep_source_phase_and_are_deterministic() {
    let (mut catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let target_sku = catalog
        .skus
        .iter()
        .find(|sku| sku.phase.as_deref() == Some("Phase 2") && sku.wear.as_deref() == Some("fn"))
        .cloned()
        .expect("phased SKU");
    let target_base = catalog
        .base_items
        .iter()
        .find(|base| base.id == target_sku.base_id)
        .cloned()
        .expect("phased base");
    let container = catalog
        .containers
        .iter_mut()
        .find(|container| !container.requires_key)
        .expect("keyless container");
    let mut row = container.drop_table[0].clone();
    row.target_base_id.clone_from(&target_sku.base_id);
    row.target_sku.clone_from(&target_sku.id);
    row.target_kind.clone_from(&target_sku.kind);
    row.target_type.clone_from(&target_base.item_type);
    row.rarity.clone_from(&target_sku.rarity);
    row.group.clone_from(&target_sku.rarity);
    row.probability_bps = 10_000;
    row.is_rare_special = false;
    row.stat_trak_chance_bps = 0;
    row.stat_trak_sku = None;
    container.drop_table = vec![row];
    let container_sku = container.sku.clone();

    let run = || {
        let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
            .expect("mutated curated world initializes");
        let profile = world
            .create_profile("Opener", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        world
            .mint_stack(&profile, &container_sku, 4, 4_000, "test", None, None)
            .expect("container stack");
        let result = world
            .open_containers(
                &profile,
                &ContainerOpenRequest {
                    sku: container_sku.clone(),
                    qty: Some(4),
                    all_possible: None,
                },
                T0,
            )
            .expect("container open");
        let instance_ids: Vec<String> = result
            .results
            .iter()
            .filter_map(|outcome| outcome.instance_id.clone())
            .collect();
        assert_eq!(instance_ids.len(), 4);
        for outcome in &result.results {
            assert_eq!(outcome.base_id, target_sku.base_id);
            assert_eq!(outcome.pattern_label.as_deref(), Some("Phase 2"));
            let instance = world
                .inventory
                .instances
                .get(outcome.instance_id.as_deref().expect("instance id"))
                .expect("opened instance");
            assert_instance_matches_phase(instance, "Phase 2");
        }
        let instances: Vec<ItemInstance> = instance_ids
            .iter()
            .map(|id| world.inventory.instances.get(id).expect("instance").clone())
            .collect();
        (result, instances)
    };
    let first = run();
    let second = run();
    assert_eq!(first, second, "container outputs are deterministic");
}

#[test]
fn trade_up_outputs_keep_source_phase_and_are_deterministic() {
    let (mut catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let input_sku = "skin-82dc98e09ba6_fn_normal";
    let input_collection = catalog
        .skus
        .iter()
        .find(|sku| sku.id == input_sku)
        .map(|sku| sku.base_id.clone())
        .and_then(|base_id| {
            catalog
                .base_items
                .iter()
                .find(|base| base.id == base_id)
                .and_then(|base| base.collection.clone())
        })
        .expect("input collection");
    let target = catalog
        .base_items
        .iter()
        .find(|base| base.phase.as_deref() == Some("Ruby"))
        .cloned()
        .expect("Ruby base");
    for base in &mut catalog.base_items {
        if base.category == "knives" || base.category == "gloves" {
            base.collection = if base.id == target.id {
                Some(input_collection.clone())
            } else {
                Some("collection-set-vertigo".to_string())
            };
        }
    }
    let target_phase = target.phase.clone().expect("target phase");
    let target_id = target.id.clone();

    let run = || {
        let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
            .expect("mutated curated world initializes");
        let profile = world
            .create_profile("Alchemist", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        let mut inputs = Vec::new();
        for index in 0..5 {
            inputs.push(
                world
                    .mint_instance(
                        &profile, input_sku, 40_000, None, None, 100, "test", None, None,
                    )
                    .unwrap_or_else(|err| panic!("mint input #{index}: {err}")),
            );
        }
        let preview = world
            .preview_trade_up(
                &profile,
                &TradeUpRequest {
                    instance_ids: inputs.clone(),
                },
            )
            .expect("preview");
        assert_eq!(preview.contract_kind, "covert");
        assert!(
            preview
                .possible_outputs
                .iter()
                .all(|output| output.base_id == target_id)
        );
        let result = world
            .execute_trade_up(
                &profile,
                &TradeUpRequest {
                    instance_ids: inputs,
                },
                T0,
            )
            .expect("execute");
        assert_eq!(result.output_base_id, target_id);
        assert_eq!(result.pattern_label.as_deref(), Some(target_phase.as_str()));
        let output = world
            .inventory
            .instances
            .get(&result.output_instance_id)
            .expect("output instance")
            .clone();
        assert_instance_matches_phase(&output, &target_phase);

        let snapshot = world.to_snapshot_value().expect("snapshot");
        let mut loaded = World::from_snapshot_value(snapshot).expect("decode snapshot");
        loaded
            .hydrate_loaded_snapshot(&catalog, &content)
            .expect("hydrate after trade-up");
        let loaded_output = loaded
            .inventory
            .instances
            .get(&result.output_instance_id)
            .expect("loaded output");
        assert_instance_matches_phase(loaded_output, &target_phase);
        (result, output)
    };
    let first = run();
    let second = run();
    assert_eq!(first, second, "trade-up outputs are deterministic");
}

#[test]
fn full_catalog_initialization_exposes_and_honors_source_phases() {
    let data_dir = common::repository_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("full catalog world initializes");
    let phased_bases: Vec<_> = catalog
        .base_items
        .iter()
        .filter(|base| base.phase.is_some())
        .collect();
    assert!(
        phased_bases.len() >= 181,
        "full catalog has source-phased bases: {}",
        phased_bases.len()
    );
    for base in &phased_bases {
        let meta = world.catalog.base(&base.id).expect("base meta");
        assert_eq!(meta.phase, base.phase, "base `{}` phase", base.id);
        assert_eq!(meta.pattern, base.pattern, "base `{}` pattern", base.id);
    }
    let phased = phased_skus(&catalog);
    assert!(!phased.is_empty());
    let mut checked_offers = 0usize;
    for (sku, phase) in &phased {
        let sku_meta = world.catalog.sku(sku).expect("sku meta");
        assert_eq!(sku_meta.phase.as_deref(), Some(phase.as_str()));
        let offers = world.vault_available_offer_instances(sku);
        assert!(!offers.is_empty(), "full catalog offers for `{sku}`");
        for offer in &offers {
            assert_instance_matches_phase(offer, phase);
            checked_offers += 1;
        }
    }
    assert!(checked_offers > 0);
}
