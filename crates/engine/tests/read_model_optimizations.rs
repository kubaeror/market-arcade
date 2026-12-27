//! Regression coverage for fast read-model paths: compact analyst snapshots,
//! core quote equivalence and exact fast 24h change scans.

mod common;

use std::collections::BTreeMap;

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::market::{Candle, OrderSide};
use engine::valuation::TopOfBookSnapshot;
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

fn curated_world(configure: impl FnOnce(&mut GameConfig)) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    configure(&mut content.config);
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

fn small_population_bands() -> BTreeMap<String, u32> {
    [
        ("market_maker", 2_u32),
        ("flipper", 1),
        ("sniper", 1),
        ("collector_fund", 1),
        ("whale", 1),
        ("casual_cohort", 1),
        ("unboxer_alchemist", 1),
        ("analyst", 1),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect()
}

#[test]
fn compact_analyst_day_boundary_omits_persisted_estimates_but_hydrates_on_demand() {
    let mut world = curated_world(|_| {});
    let day_now = T0 + 86_400_000;
    world.on_day_boundary(day_now);
    assert!(!world.leagues.analyst.consensus.is_empty());
    assert!(
        world
            .leagues
            .analyst
            .consensus
            .values()
            .all(|snapshot| snapshot.estimates.is_empty()),
        "stored daily consensus must stay compact"
    );
    let summaries = world.analyst_consensus_summaries(day_now);
    assert_eq!(summaries.len(), world.leagues.analyst.consensus.len());
    assert!(
        summaries
            .iter()
            .all(|snapshot| snapshot.estimates.is_empty())
    );
    let sample_sku = summaries[0].sku.clone();
    let stored = &world.leagues.analyst.consensus[&sample_sku];
    let full = world
        .analyst_consensus_for_sku(&sample_sku, day_now)
        .expect("full consensus");
    assert_eq!(full.median_target_cents, stored.median_target_cents);
    assert_eq!(full.expected_change_bps, stored.expected_change_bps);
    assert_eq!(full.estimates.len(), full.analyst_count);
    let list = world.analyst_consensus_list(day_now);
    assert_eq!(list.len(), summaries.len());
    assert_eq!(list[0].estimates.len(), list[0].analyst_count);
}

#[test]
fn quote_price_core_matches_full_lite_quote_for_public_and_viewer_books() {
    let mut world = curated_world(|config| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = small_population_bands();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 16;
        config.simulation.population.max_archived = 16;
    });
    assert!(world.liquidity_executable_enabled());
    world.advance_ticks(1);
    let profile = world
        .create_profile("Viewer", Difficulty::Standard, None, world.world_time_ms)
        .expect("profile")
        .id;
    for (viewer, books) in [
        (None, TopOfBookSnapshot::new(&world.market, None)),
        (
            Some(profile.as_str()),
            TopOfBookSnapshot::new(&world.market, Some(profile.as_str())),
        ),
    ] {
        let mut checked = 0usize;
        for sku in world.catalog.skus.keys() {
            if !world.is_sku_tradable(sku) {
                continue;
            }
            let full = world
                .quote_lite_with_book(sku, viewer, &books)
                .expect("full lite quote");
            let core = world
                .quote_price_core_with_book(sku, viewer, &books)
                .expect("core quote");
            assert_eq!(core.reference_price_cents, full.reference_price_cents);
            assert_eq!(core.fvm_cents, full.fvm_cents);
            assert_eq!(core.best_bid_cents, full.best_bid_cents);
            assert_eq!(core.best_ask_cents, full.best_ask_cents);
            assert_eq!(core.volume_24h_qty, full.volume_24h_qty);
            assert_eq!(core.volume_24h_gross_cents, full.volume_24h_gross_cents);
            checked += 1;
            if checked >= 80 {
                break;
            }
        }
        assert!(checked > 0);
    }
}

#[test]
fn fast_change_24h_matches_full_quote_for_touched_and_untouched_skus() {
    let mut world = curated_world(|_| {});
    let skus: Vec<String> = world.catalog.skus.keys().take(20).cloned().collect();
    // Touch one SKU with stored candles so both quote-stat branches are covered.
    let touched_sku = skus[0].clone();
    {
        let state = world.market.ensure_state(&touched_sku).expect("state");
        state.last_price_cents = Some(1_250);
        state.candles = vec![
            Candle {
                tick: 1,
                start_ms: T0,
                open_cents: 1_000,
                high_cents: 1_050,
                low_cents: 950,
                close_cents: 1_000,
                volume_qty: 3,
                volume_gross_cents: 3_000,
                trades: 2,
            },
            Candle {
                tick: 2,
                start_ms: T0 + 300_000,
                open_cents: 1_000,
                high_cents: 1_300,
                low_cents: 1_000,
                close_cents: 1_250,
                volume_qty: 2,
                volume_gross_cents: 2_400,
                trades: 1,
            },
        ];
    }
    world.world_time_ms = T0 + 3 * 300_000;
    world.advance_ticks(1);
    for sku in &skus {
        let expected = world.quote(sku, None).expect("full quote").change_24h_bps;
        let fast = world.change_24h_bps_for_sku(sku).expect("fast change");
        assert_eq!(fast, expected, "change_24h mismatch for {sku}");
    }
}

#[test]
fn screener_quote_core_matches_full_lite_quote_fields() {
    let mut world = curated_world(|config| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = small_population_bands();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 16;
        config.simulation.population.max_archived = 16;
    });
    world.advance_ticks(1);
    let books = TopOfBookSnapshot::new(&world.market, None);
    let mut checked = 0usize;
    for sku in world.catalog.skus.keys() {
        if !world.is_sku_tradable(sku) {
            continue;
        }
        let full = world
            .quote_lite_with_book(sku, None, &books)
            .expect("lite quote");
        let core = world
            .quote_screener_core_with_book(sku, None, &books)
            .expect("screener core");
        assert_eq!(core.reference_price_cents, full.reference_price_cents);
        assert_eq!(core.fvm_cents, full.fvm_cents);
        assert_eq!(core.confidence_bps, full.confidence_bps);
        assert_eq!(core.best_bid_cents, full.best_bid_cents);
        assert_eq!(core.best_ask_cents, full.best_ask_cents);
        assert_eq!(core.spread_bps, full.spread_bps);
        assert_eq!(core.change_24h_bps, full.change_24h_bps);
        assert_eq!(core.change_7d_bps, full.change_7d_bps);
        assert_eq!(core.volume_24h_qty, full.volume_24h_qty);
        assert_eq!(core.volume_24h_gross_cents, full.volume_24h_gross_cents);
        checked += 1;
        if checked >= 80 {
            break;
        }
    }
    assert!(checked > 0);
}

#[test]
fn virtual_baseline_cache_invalidates_on_seed_and_supply_tier_mutation() {
    use engine::vault::SupplyTier;

    let (catalog, mut content) = common::load_catalog_and_content(&common::repository_data_dir());
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    assert!(world.vault_virtual_stock_enabled());
    let category = "stickers";
    let before = world.vault_category_cap_status(category);
    let sku = world
        .catalog
        .skus_in_category(category)
        .iter()
        .find(|sku| world.is_sku_retail_sellable(sku))
        .cloned()
        .expect("retail-sellable sticker");
    let seed_price = world
        .market
        .seeds
        .get(&sku)
        .expect("seed")
        .seed_price_cents
        .max(1);
    world
        .market
        .seeds
        .get_mut(&sku)
        .expect("seed mutable")
        .seed_price_cents = seed_price.saturating_mul(100);
    let after_seed = world.vault_category_cap_status(category);
    assert!(
        after_seed.fvm_cents > before.fvm_cents,
        "seed value mutation must invalidate the cached virtual baseline"
    );
    world
        .market
        .supply_tiers
        .insert(sku.clone(), SupplyTier::Finite);
    let after_tier = world.vault_category_cap_status(category);
    assert_ne!(
        after_tier.units, after_seed.units,
        "supply tier value mutation must invalidate the cached virtual baseline"
    );
}

#[test]
fn fast_scan_prices_match_liquidity_book_on_populated_world() {
    let mut world = curated_world(|config| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = small_population_bands();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 16;
        config.simulation.population.max_archived = 16;
    });
    world.advance_ticks(1);
    let books = TopOfBookSnapshot::new(&world.market, None);
    let mut checked = 0usize;
    for sku in world.catalog.skus.keys() {
        if !world.is_sku_tradable(sku) {
            continue;
        }
        let derived = world.liquidity_book(sku).expect("liquidity book");
        let derived_bid = derived.bids.first().map(|level| level.price_cents);
        let derived_ask = derived.asks.first().map(|level| level.price_cents);
        let real_bid = world
            .market
            .book_index
            .best_level(sku, OrderSide::Buy)
            .map(|(price, _)| price);
        let real_ask = world
            .market
            .book_index
            .best_level(sku, OrderSide::Sell)
            .map(|(price, _)| price);
        let expected_bid = match (real_bid, derived_bid) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let expected_ask = match (real_ask, derived_ask) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let quote = world
            .quote_lite_with_book(sku, None, &books)
            .expect("lite quote");
        assert_eq!(
            quote.best_bid_cents, expected_bid,
            "bid mismatch for {sku}: real={real_bid:?} derived={derived_bid:?}"
        );
        assert_eq!(
            quote.best_ask_cents, expected_ask,
            "ask mismatch for {sku}: real={real_ask:?} derived={derived_ask:?}"
        );
        checked += 1;
        if checked >= 120 {
            break;
        }
    }
    assert!(checked > 0);
}
