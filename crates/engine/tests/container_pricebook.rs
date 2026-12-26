//! Fresh-world full-catalog container `PriceBook` reference and promo pricing
//! regression for Cobblestone Souvenir Packages.

mod common;

use domain::pricebook::parse_pricebook;
use engine::vault::pricing::round_bps;
use engine::vault::sku_quote;
use engine::world::initialize_new_world_with_pricebook;

const T0: i64 = 1_000_000_000_000;
const DAY_MS: i64 = 86_400_000;
const KATOWICE_COBBLESTONE: &str = "crate-4084_stack";
const DREAMHACK_COBBLESTONE: &str = "crate-4036_stack";
const PROMO_DISCOUNT_BPS: u64 = 2_500;

fn fresh_full_world() -> engine::world::World {
    let dir = common::repository_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&dir);
    let pricebook_text =
        std::fs::read_to_string(dir.join("pricebook.json")).expect("read full pricebook.json");
    let book = parse_pricebook(&pricebook_text).expect("full pricebook parses");
    let sha = "a".repeat(64);
    let (mut world, outcome) = initialize_new_world_with_pricebook(
        &catalog,
        &content,
        &content.config,
        730,
        T0,
        Some((&book, &sha)),
    )
    .expect("fresh full world initializes with PriceBook");
    assert!(
        outcome.is_some_and(|outcome| outcome.is_applied()),
        "fresh world applies the committed PriceBook"
    );
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    world
}

#[test]
fn fresh_world_resolves_cobblestone_pricebook_references_and_promo_prices() {
    let mut world = fresh_full_world();

    for (sku, expected_reference) in [
        (KATOWICE_COBBLESTONE, 96_838_i64),
        (DREAMHACK_COBBLESTONE, 1_023_286_i64),
    ] {
        let market_quote = world.quote(sku, None).expect("market quote");
        assert_eq!(
            market_quote.reference_price_cents, expected_reference,
            "fresh-world PriceBook reference for {sku}"
        );
        let normal_quote = sku_quote(&world, sku, None).expect("normal vault quote");
        assert!(
            normal_quote.sale_cents > expected_reference / 2,
            "{sku} sale {} must derive from live reference {expected_reference}, not heuristic fallback",
            normal_quote.sale_cents
        );
        assert!(
            normal_quote.sale_cents >= expected_reference,
            "{sku} normal sale {} should be at least the live reference {expected_reference}",
            normal_quote.sale_cents
        );
    }

    let start = world.world_time_ms;
    for (sku, expected_reference, expected_promo_sale) in [
        (KATOWICE_COBBLESTONE, 96_838_i64, 72_629_i64),
        (DREAMHACK_COBBLESTONE, 1_023_286_i64, 767_465_i64),
    ] {
        world
            .create_vault_promo(
                sku,
                "scheduled",
                PROMO_DISCOUNT_BPS,
                10,
                start,
                start + DAY_MS,
            )
            .expect("active container promo");
        let quote = sku_quote(&world, sku, None).expect("promo vault quote");
        assert!(quote.promo.is_some(), "active promo exposed for {sku}");
        assert_eq!(
            quote.sale_cents,
            round_bps(expected_reference, 7_500),
            "promo sale derives from live reference for {sku}"
        );
        assert_eq!(
            quote.sale_cents, expected_promo_sale,
            "25% promo discount applies to container reference for {sku}"
        );
    }
}
