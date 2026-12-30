//! Container opening EV house-edge ceiling: committed data validation, unique
//! premium/preview consistency and promo undercut guard.

mod common;

use domain::enums::Difficulty;
use domain::pricebook::parse_pricebook;
use engine::items::{
    ContainerOpenRequest, container_ev_per_open_for_catalog, container_ev_per_open_with_price,
    container_ev_within_ceiling,
};
use engine::world::{World, initialize_new_world_with_pricebook};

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
            let acquisition = price_of(&container.sku)
                .saturating_add(container.key_sku.as_deref().map_or(0, price_of));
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
        let acquisition = committed_price(&container.sku)
            + container.key_sku.as_deref().map_or(0, &committed_price);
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
fn ev_ceiling_helper_rounding_is_exact() {
    assert!(container_ev_within_ceiling(900, 1_000, 1_000));
    assert!(!container_ev_within_ceiling(901, 1_000, 1_000));
    assert!(container_ev_within_ceiling(0, 0, 1_000));
    assert_eq!(
        engine::items::container_open_required_acquisition_cents(901, 1_000),
        1_002
    );
}
