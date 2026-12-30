//! Container opening EV house-edge ceiling: committed data validation, unique
//! premium/preview consistency and promo undercut guard.

mod common;

use std::sync::Arc;

use domain::enums::Difficulty;
use domain::pricebook::parse_pricebook;
use engine::items::{
    ContainerOpenRequest, container_ev_per_open_for_catalog, container_ev_per_open_with_price,
    container_ev_within_ceiling, container_open_required_acquisition_cents,
};
use engine::vault::pricing::{effective_retail_ask_cents, sku_normal_sale_cents};
use engine::vault::{IntakeState, SkuVaultState, buyback_guard_cap, sku_quote};
use engine::world::{World, initialize_new_world, initialize_new_world_with_pricebook};

const T0: i64 = 1_700_006_400_000;

fn full_world_with_pricebook() -> World {
    let dir = common::repository_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&dir);
    let pricebook_text =
        std::fs::read_to_string(dir.join("pricebook.json")).expect("read pricebook");
    let book = parse_pricebook(&pricebook_text).expect("pricebook parses");
    let sha = "b".repeat(64);
    let (world, outcome) = initialize_new_world_with_pricebook(
        &catalog,
        &content,
        &content.config,
        730,
        T0,
        Some((&book, &sha)),
    )
    .expect("full world with pricebook");
    assert!(outcome.is_some_and(|outcome| outcome.is_applied()));
    world
}

#[test]
fn committed_full_catalog_containers_respect_ev_ceiling_committed_and_fallback() {
    let world = full_world_with_pricebook();
    let edge = world.rules.crafting.containers.ev_house_edge_bps;
    assert_eq!(edge, 1_000);
    let seed_price = |sku: &str| {
        world
            .catalog
            .sku(sku)
            .map_or(1, |meta| meta.seed_price_cents.max(1))
    };
    let committed_price = |sku: &str| {
        world
            .market
            .pricebook_references
            .get(sku)
            .copied()
            .unwrap_or_else(|| seed_price(sku))
    };
    assert_eq!(world.catalog.containers_by_sku.len(), 473);
    let mut max_committed_ratio_bps = 0_i64;
    let mut max_fallback_ratio_bps = 0_i64;
    for container in world.catalog.containers_by_sku.values() {
        for (label, price_of, max_ratio) in [
            (
                "committed",
                &committed_price as &dyn Fn(&str) -> i64,
                &mut max_committed_ratio_bps,
            ),
            (
                "fallback",
                &seed_price as &dyn Fn(&str) -> i64,
                &mut max_fallback_ratio_bps,
            ),
        ] {
            let ev = container_ev_per_open_for_catalog(
                &world.catalog,
                &world.rules.crafting,
                container,
                price_of,
            );
            let key_price = if container.requires_key {
                container.key_sku.as_deref().map_or(0, price_of)
            } else {
                0
            };
            let acquisition = price_of(&container.sku).saturating_add(key_price);
            assert!(
                container_ev_within_ceiling(ev, acquisition, edge),
                "{} ({label}) EV {ev} > acquisition {acquisition} × ceiling",
                container.sku
            );
            let ratio_bps = i64::try_from(i128::from(ev) * 10_000 / i128::from(acquisition.max(1)))
                .unwrap_or(i64::MAX);
            *max_ratio = (*max_ratio).max(ratio_bps);
        }
    }
    assert!(
        max_committed_ratio_bps <= 10_000 - i64::try_from(edge).unwrap(),
        "committed max EV/cost ratio {max_committed_ratio_bps} bps exceeds ceiling"
    );
    assert!(
        max_fallback_ratio_bps <= 10_000 - i64::try_from(edge).unwrap(),
        "fallback max EV/cost ratio {max_fallback_ratio_bps} bps exceeds ceiling"
    );
    // Historical outliers are fixed at committed references.
    for sku in ["crate-5181_stack", "crate-4090_stack", "crate-4458_stack"] {
        let container = world
            .catalog
            .container_by_sku(sku)
            .expect("container exists");
        let ev = container_ev_per_open_for_catalog(
            &world.catalog,
            &world.rules.crafting,
            container,
            committed_price,
        );
        let key_price = if container.requires_key {
            container.key_sku.as_deref().map_or(0, &committed_price)
        } else {
            0
        };
        let acquisition = committed_price(&container.sku) + key_price;
        assert!(
            container_ev_within_ceiling(ev, acquisition, edge),
            "{sku}: EV {ev} exceeds acquisition {acquisition} × ceiling"
        );
    }
}

#[test]
fn preview_ev_includes_unique_open_resolution_and_premium() {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile("Preview EV", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    let case_sku = "crate-4669_stack";
    let preview = world
        .preview_container_open(
            &profile,
            &ContainerOpenRequest {
                sku: case_sku.to_string(),
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("preview");
    let mut saw_premium_uplift = false;
    for entry in &preview.odds {
        let meta = world.catalog.sku(&entry.target_sku).expect("target sku");
        if meta.stackable {
            continue;
        }
        let base_fvm = world.sku_fvm_cents(&entry.target_sku).max(1);
        if entry.estimated_value_cents > base_fvm {
            saw_premium_uplift = true;
        }
        if let Some(stattrak_sku) = entry.stat_trak_sku.as_deref() {
            let st_base = world.sku_fvm_cents(stattrak_sku).max(1);
            if entry
                .estimated_stat_trak_value_cents
                .is_some_and(|value| value > st_base)
            {
                saw_premium_uplift = true;
            }
        }
    }
    assert!(
        saw_premium_uplift,
        "unique row preview estimates must include expected float/pattern premium and wear resolution"
    );
    // Preview EV equals the weighted sum of displayed (expected) row values.
    let weighted: i64 = preview
        .odds
        .iter()
        .map(|row| {
            let expected = match row.estimated_stat_trak_value_cents {
                Some(st) if row.stat_trak_chance_bps > 0 => {
                    let chance = row.stat_trak_chance_bps.clamp(0, 10_000);
                    engine::valuation::mul_div_sat(
                        row.estimated_value_cents,
                        10_000 - chance,
                        10_000,
                    )
                    .saturating_add(engine::valuation::mul_div_sat(st, chance, 10_000))
                }
                _ => row.estimated_value_cents,
            };
            engine::valuation::mul_div_sat(expected, row.probability_bps.clamp(0, 10_000), 10_000)
        })
        .fold(0i64, i64::saturating_add);
    assert_eq!(preview.ev_per_open_cents, weighted);
    let container = world.catalog.container_by_sku(case_sku).expect("container");
    let mut price_of = |sku: &str| world.sku_fvm_cents(sku).max(1);
    let helper_ev = container_ev_per_open_with_price(&world, container, &mut price_of);
    assert_eq!(preview.ev_per_open_cents, helper_ev);
}

#[test]
fn promo_discount_cannot_undercut_container_ev_ceiling() {
    let mut world = full_world_with_pricebook();
    let me = world
        .create_profile("Promo Guard", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    // Dead Hand Terminal is repriced to the ceiling, so no positive promo
    // discount can be accepted without breaching the EV house edge.
    let err = world
        .create_vault_promo(
            "crate-5181_stack",
            "scheduled",
            2_500,
            10,
            T0,
            T0 + 3_600_000,
        )
        .expect_err("repriced ceiling container must reject unsafe promo");
    assert!(
        err.to_string().contains("EV house-edge ceiling"),
        "unexpected error: {err:?}"
    );
    // A very low-EV container still accepts a promo whose sale remains above
    // the EV acquisition floor (Cobblestone promo pricing stays intact).
    let promo = world
        .create_vault_promo(
            "crate-4084_stack",
            "scheduled",
            2_500,
            10,
            T0,
            T0 + 3_600_000,
        )
        .expect("low-EV container promo");
    assert_eq!(promo.discount_bps, 2_500);
    let quote =
        engine::vault::sku_quote(&world, "crate-4084_stack", Some(&me)).expect("promo quote");
    assert!(quote.promo.is_some());
    assert!(quote.sale_cents > 0);
    if let Some(buyback) = quote.buyback_cents {
        assert!(buyback < quote.sale_cents);
    }
}

#[test]
fn normal_sale_paths_hold_container_ev_floor_under_pressure() {
    let mut world = full_world_with_pricebook();
    let profile = world
        .create_profile("Pressure", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let sku = "crate-5181_stack";
    let mut state = world.vault_effective_sku_state(sku);
    state.target_units_micro = 1_000_000;
    state.demand_bps = 2_000;
    state.buyback_pressure_bps = 3_000;
    state.intake_state = IntakeState::Open;
    state.last_promo_at_ms = Some(T0);
    world.vault.skus.insert(sku.to_string(), state);
    world.vault.stock_units.insert(sku.to_string(), 500);

    let quote = sku_quote(&world, sku, Some(&profile)).expect("quote");
    let preview = world
        .preview_container_open(
            &profile,
            &ContainerOpenRequest {
                sku: sku.to_string(),
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("preview");
    let edge = world.rules.crafting.containers.ev_house_edge_bps;
    let container = world.catalog.container_by_sku(sku).expect("container");
    let key_ref = if container.requires_key {
        container.key_sku.as_deref().map_or(0, |key| {
            world.market_reference_price(key).unwrap_or(1).max(1)
        })
    } else {
        0
    };
    let required_acquisition =
        container_open_required_acquisition_cents(preview.ev_per_open_cents, edge)
            .saturating_sub(key_ref);
    assert!(
        quote.sale_cents >= required_acquisition,
        "quote sale {} below EV floor {required_acquisition} under pressure",
        quote.sale_cents
    );
    assert!(
        container_ev_within_ceiling(
            preview.ev_per_open_cents,
            quote.sale_cents.saturating_add(key_ref),
            edge
        ),
        "EV {} exceeds acquisition {} after floor",
        preview.ev_per_open_cents,
        quote.sale_cents.saturating_add(key_ref)
    );
    let normal = sku_normal_sale_cents(&world, sku, Some(&profile)).expect("normal sale");
    assert!(normal >= required_acquisition);
    let retail = effective_retail_ask_cents(&world, sku).expect("retail ask");
    assert!(retail >= required_acquisition);
    if let Some(buyback) = quote.buyback_cents {
        let margin = i64::try_from(world.rules.vault.min_buyback_margin_bps).unwrap_or(300);
        assert!(buyback <= buyback_guard_cap(quote.sale_cents, margin));
    }
    // The unique-instance normal sale helper applies the same container floor.
    let mut container_instance = world
        .inventory
        .instances
        .values()
        .next()
        .expect("existing instance template")
        .clone();
    container_instance.sku = sku.to_string();
    container_instance.float_micro = 0;
    container_instance.wear = None;
    container_instance.edition = None;
    container_instance.pattern_seed = None;
    container_instance.pattern_label = None;
    container_instance.pattern_tier = None;
    container_instance.stickers.clear();
    let instance_sale =
        engine::vault::instance_normal_sale_cents(&world, &container_instance, Some(&profile))
            .expect("instance normal sale");
    assert!(
        instance_sale >= required_acquisition,
        "instance normal sale {instance_sale} below container floor {required_acquisition}"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn container_floor_cache_reuses_and_invalidates_with_rules_epoch() {
    let world = full_world_with_pricebook();
    let sku = "crate-5181_stack";
    let first = world
        .container_sale_floor_cents(sku)
        .expect("container floor");
    assert_eq!(
        world.container_sale_floor_cents(sku),
        Some(first),
        "repeated floor reads share the same cached value"
    );
    // The transient cache is excluded from equality and clone semantics:
    // clones compare equal to the warmed world, do not serialize cache state,
    // and recompute the same floor from scratch.
    let clone = world.clone();
    assert_eq!(
        world, clone,
        "warmed container floor cache must not affect World equality"
    );
    assert_eq!(
        clone.container_sale_floor_cents(sku),
        Some(first),
        "clone resets the cache and recomputes the same floor"
    );
    assert!(
        world
            .to_snapshot_value()
            .expect("snapshot")
            .get("transient_caches")
            .is_none(),
        "container floor cache must never serialize into snapshots"
    );

    // Rules are part of the transient cache epoch; a stricter edge must
    // recompute a higher acquisition floor instead of serving a stale entry.
    let mut rules_world = world.clone();
    let _ = rules_world.container_sale_floor_cents(sku);
    rules_world.rules.crafting.containers.ev_house_edge_bps = 5_000;
    let stricter = rules_world
        .container_sale_floor_cents(sku)
        .expect("stricter container floor");
    assert!(
        stricter > first,
        "raised EV edge must invalidate cache: first {first}, stricter {stricter}"
    );

    let container = world.catalog.container_by_sku(sku).expect("container");
    let target = container
        .drop_table
        .iter()
        .filter(|row| row.probability_bps > 0 && world.is_sku_tradable(&row.target_sku))
        .max_by_key(|row| row.probability_bps)
        .map(|row| row.target_sku.clone())
        .expect("tradable best-probability drop target");

    // FVM mutation above the reference price raises the EV basis and floor.
    let mut fvm_world = world.clone();
    let _ = fvm_world.container_sale_floor_cents(sku);
    {
        let state = fvm_world
            .market
            .ensure_state(&target)
            .expect("materialize drop target state");
        state.fvm_cents = 10_000_000;
        state.fvm_tick_start_cents = 10_000_000;
    }
    let fvm_floor = fvm_world
        .container_sale_floor_cents(sku)
        .expect("fvm-mutated container floor");
    assert!(
        fvm_floor > first,
        "FVM mutation must invalidate cache: first {first}, after {fvm_floor}"
    );

    // Reference mutation above FVM raises the EV basis and floor.
    let mut reference_world = world.clone();
    let _ = reference_world.container_sale_floor_cents(sku);
    {
        let state = reference_world
            .market
            .ensure_state(&target)
            .expect("materialize drop target state");
        state.fvm_cents = 1;
        state.fvm_tick_start_cents = 1;
        state.seed_price_cents = 10_000_000;
        state.reference_price_cents = 10_000_000;
        state.reference_anchor_cents = 10_000_000;
    }
    let reference_floor = reference_world
        .container_sale_floor_cents(sku)
        .expect("reference-mutated container floor");
    assert!(
        reference_floor > first,
        "reference mutation must invalidate cache: first {first}, after {reference_floor}"
    );

    // Market slot, world seed and catalog identity mutations all invalidate
    // the epoch; the cached read must match a cold clone recomputation.
    let mut market_world = world.clone();
    let _ = market_world.container_sale_floor_cents(sku);
    market_world.market.make_mut().dynamics_speed_time_ms += 1;
    assert_eq!(
        market_world.container_sale_floor_cents(sku),
        world.clone().container_sale_floor_cents(sku),
        "market mutation must recompute the floor"
    );

    let mut seed_world = world.clone();
    let _ = seed_world.container_sale_floor_cents(sku);
    seed_world.seed = seed_world.seed.wrapping_add(1);
    assert_eq!(
        seed_world.container_sale_floor_cents(sku),
        world.clone().container_sale_floor_cents(sku),
        "world seed mutation must recompute the floor"
    );

    let mut catalog_world = world.clone();
    let _ = catalog_world.container_sale_floor_cents(sku);
    catalog_world.catalog = Arc::new((*catalog_world.catalog).clone());
    assert_eq!(
        catalog_world.container_sale_floor_cents(sku),
        world.clone().container_sale_floor_cents(sku),
        "catalog identity mutation must recompute the floor"
    );
}

#[test]
fn positive_container_promo_discount_is_clamped_and_non_container_preserved() {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile("Promo Clamp", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    let sku = "crate-4184_stack";
    world.vault.stock_units.insert(sku.to_string(), 100);
    let promo = world
        .create_vault_promo(sku, "scheduled", 9_000, 10, T0, T0 + 3_600_000)
        .expect("container promo");
    assert!(promo.discount_bps > 0 && promo.discount_bps < 9_000);
    let quote = sku_quote(&world, sku, Some(&profile)).expect("promo quote");
    let preview = world
        .preview_container_open(
            &profile,
            &ContainerOpenRequest {
                sku: sku.to_string(),
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("preview");
    let edge = world.rules.crafting.containers.ev_house_edge_bps;
    let container = world.catalog.container_by_sku(sku).expect("container");
    let key_ref = if container.requires_key {
        container.key_sku.as_deref().map_or(0, |key| {
            world.market_reference_price(key).unwrap_or(1).max(1)
        })
    } else {
        0
    };
    let required_acquisition =
        container_open_required_acquisition_cents(preview.ev_per_open_cents, edge)
            .saturating_sub(key_ref);
    assert!(quote.sale_cents >= required_acquisition);
    assert!(container_ev_within_ceiling(
        preview.ev_per_open_cents,
        quote.sale_cents.saturating_add(key_ref),
        edge
    ));

    let sticker = "sticker-34_stack";
    world.vault.stock_units.insert(sticker.to_string(), 100);
    let sticker_promo = world
        .create_vault_promo(sticker, "scheduled", 9_500, 10, T0, T0 + 3_600_000)
        .expect("sticker promo");
    assert_eq!(sticker_promo.discount_bps, 9_500);
}

#[test]
fn clearance_skips_containers_without_a_safe_promo_discount() {
    let dir = common::curated_data_dir();
    let (mut catalog, content) = common::load_catalog_and_content(&dir);
    let sku = "crate-4184_stack";
    catalog
        .skus
        .iter_mut()
        .find(|item| item.id == sku)
        .expect("container sku")
        .seed_price_cents = 1;
    let config = content.config.clone();
    let mut world =
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("curated world");
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promo_overhangs.clear();
    world.vault.stock_units.clear();
    world.vault.stock_units.insert(sku.to_string(), 100);
    world.vault.skus.clear();
    let state = SkuVaultState {
        target_units_micro: 1_000_000,
        intake_state: IntakeState::Open,
        ..SkuVaultState::default()
    };
    world.vault.skus.insert(sku.to_string(), state);
    // Keep only the blocked ceiling container eligible so the test proves it
    // is skipped rather than letting an unrelated seeded candidate promote.
    let now = world.world_time_ms;
    for candidate in world.vault_clearance_candidates() {
        if candidate.sku != sku {
            world
                .vault
                .skus
                .entry(candidate.sku)
                .or_default()
                .last_promo_at_ms = Some(now);
        }
    }
    let serial = world.vault.next_promo_serial;
    assert!(world.refresh_vault_promos_tick().is_none());
    assert_eq!(world.vault.next_promo_serial, serial);
    assert!(!world.vault.promos.iter().any(|promo| promo.sku == sku));
}

#[test]
fn clearance_skips_blocked_top_ranked_ceiling_container_and_promotes_next() {
    let mut world = full_world_with_pricebook();
    world.bots.regime.current = "calm".to_string();
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promo_overhangs.clear();

    let blocked_container = "crate-5181_stack";
    let eligible_second = "sticker-34_stack";
    for (sku, stock) in [(blocked_container, 100_000_u64), (eligible_second, 100_u64)] {
        world.vault.stock_units.insert(sku.to_string(), stock);
        world.vault.skus.insert(
            sku.to_string(),
            SkuVaultState {
                target_units_micro: 1_000_000,
                intake_state: IntakeState::Open,
                ..SkuVaultState::default()
            },
        );
    }

    let floor = world
        .container_sale_floor_cents(blocked_container)
        .expect("ceiling container floor");
    let reference = world
        .market_reference_price(blocked_container)
        .expect("ceiling container reference");
    assert!(
        floor >= reference,
        "fixture needs zero container promo discount (floor {floor} >= reference {reference})"
    );
    assert!(!world.vault_finite_or_scarce_supply(blocked_container));
    assert!(world.vault_purchasable_stock_units(blocked_container) > 0);
    assert!(!world.vault_finite_or_scarce_supply(eligible_second));
    assert!(world.vault_purchasable_stock_units(eligible_second) > 0);

    let candidates = world.vault_clearance_candidates();
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate.sku == blocked_container)
    );
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate.sku == eligible_second)
    );
    let blocked_weight = candidates
        .iter()
        .find(|candidate| candidate.sku == blocked_container)
        .map(|candidate| world.vault_promo_regime_weight_bps(candidate, "calm"))
        .expect("blocked candidate");
    let eligible_weight = candidates
        .iter()
        .find(|candidate| candidate.sku == eligible_second)
        .map(|candidate| world.vault_promo_regime_weight_bps(candidate, "calm"))
        .expect("eligible candidate");
    assert!(
        blocked_weight > eligible_weight,
        "blocked ceiling container must be top-ranked: blocked {blocked_weight}, eligible {eligible_weight}"
    );

    let promo = world
        .refresh_vault_promos_tick()
        .expect("eligible second candidate must be promoted past blocked container");
    assert_eq!(promo.kind, "clearance");
    assert_eq!(promo.sku, eligible_second);
    assert!(promo.discount_bps > 0);
    assert!(
        !world
            .vault
            .promos
            .iter()
            .any(|promo| promo.sku == blocked_container)
    );
}

#[test]
fn promo_quote_and_pricing_guard_clamp_container_sale_to_ev_floor() {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut world = initialize_new_world(&catalog, &content, &content.config, 730, T0)
        .expect("curated world initializes");
    let sku = "crate-4481_stack";
    let now = world.world_time_ms;
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promo_overhangs.clear();
    world.vault.promos.push(engine::vault::Promo {
        id: "promo_floor_check".to_string(),
        kind: "scheduled".to_string(),
        sku: sku.to_string(),
        discount_bps: 5_000,
        qty_limit: 5,
        qty_sold: 0,
        start_at_ms: now.saturating_sub(1),
        end_at_ms: now.saturating_add(86_400_000),
        created_at_ms: now,
        campaign_id: None,
        campaign_kind: None,
    });
    let floor = world
        .container_sale_floor_cents(sku)
        .expect("crate-4481 container floor");
    let reference = world
        .market_reference_price(sku)
        .expect("crate-4481 reference")
        .max(1);
    let min_sale = world.rules.vault.pricing.min_sale_cents.max(1);
    let raw_discounted = engine::vault::pricing::round_bps(reference, 5_000).max(min_sale);
    assert!(
        floor > raw_discounted,
        "fixture requires floor {floor} above raw discounted sale {raw_discounted}"
    );
    let quote = sku_quote(&world, sku, None).expect("promo quote");
    assert!(quote.promo.is_some());
    assert_eq!(
        quote.sale_cents, floor,
        "promo quote must clamp to the container EV floor"
    );
    let report = engine::invariants::check_world(
        &world,
        &engine::invariants::InvariantScope::explicit([sku.to_string()]),
    );
    assert!(
        report.passed(),
        "vault_pricing_guard must accept floor-clamped promo sale: {:?}",
        report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| (check.id.clone(), check.failure.clone()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn ev_ceiling_helper_rounding_is_exact() {
    assert!(container_ev_within_ceiling(900, 1_000, 1_000));
    assert!(!container_ev_within_ceiling(901, 1_000, 1_000));
    assert!(container_ev_within_ceiling(0, 0, 1_000));
    assert_eq!(
        engine::items::container_open_required_acquisition_cents(901, 1_000),
        1_002
    );
}
