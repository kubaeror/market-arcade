//! Deterministic indicative Market Maker depth (Phase MM-0/1) tests:
//! formulas, supply tiers, confidence/staleness, volatility, clamps,
//! inventory skew, disabled behavior and full production catalog smoke.

mod common;

use domain::content::config::MarketMakerConfig;
use domain::pricebook::{
    APP_ID, Availability, CURRENCY, GAME, PRICE_UNIT, PRICEBOOK_VERSION, PriceBook,
    PriceBookCoverage, PriceBookEntry, PriceBookSource, SCHEMA_VERSION, SKINPORT_API_BASE,
    SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL, SourceEndpoint,
};
use engine::error::WorldError;
use engine::market::{
    Candle, INDICATIVE_SOURCE, IndicativeConfidence, IndicativeSide, PRICEBOOK_STALE_AFTER_MS,
};
use engine::valuation::{mul_div_sat, scale_bps};
use engine::vault::SupplyTier;
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_000_000_000_000;
const REDLINE: &str = "skin-91a429af4a60_ft_normal";
const BANANA: &str = "sticker-34_stack";
const ACES: &str = "sticker-14_stack";
const KARAMBIT: &str = "skin-e9fb2b0e49e8_fn_normal";

fn curated_world() -> World {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world initializes")
}

fn live_entry(name: &str, quantity: i64, median: i64) -> PriceBookEntry {
    PriceBookEntry {
        market_hash_name: name.to_string(),
        version: None,
        currency: CURRENCY.to_string(),
        quantity,
        availability: Availability::LiveListing,
        suggested_price_cents: Some(median / 2),
        min_price_cents: Some(median - 100),
        median_price_cents: Some(median),
        mean_price_cents: Some(median),
        max_price_cents: Some(median + 100),
        updated_at: "2023-11-14T22:13:20Z".to_string(),
        history: None,
    }
}

fn pricebook(entries: Vec<PriceBookEntry>) -> PriceBook {
    let mut entries = entries;
    entries.sort_by(|a, b| {
        (a.market_hash_name.as_str(), a.version.as_deref())
            .cmp(&(b.market_hash_name.as_str(), b.version.as_deref()))
    });
    let coverage = PriceBookCoverage::compute(&entries);
    PriceBook {
        schema_version: SCHEMA_VERSION,
        pricebook_version: PRICEBOOK_VERSION.to_string(),
        game: GAME.to_string(),
        app_id: APP_ID,
        currency: CURRENCY.to_string(),
        price_unit: PRICE_UNIT.to_string(),
        fetched_at: "2026-12-22T00:00:00Z".to_string(),
        source: PriceBookSource {
            name: "Synthetic indicative test book".to_string(),
            base_url: SKINPORT_API_BASE.to_string(),
            items: SourceEndpoint {
                url: SKINPORT_ITEMS_URL.to_string(),
                sha256: "1".repeat(64),
                row_count: entries.len() as u64,
            },
            history: SourceEndpoint {
                url: SKINPORT_HISTORY_URL.to_string(),
                sha256: "2".repeat(64),
                row_count: 0,
            },
            snapshot_sha256: "3".repeat(64),
            attribution: "Synthetic fixture for tests.".to_string(),
            caveats: "Test only.".to_string(),
        },
        coverage,
        entries,
    }
}

fn assert_balanced(levels: &[engine::market::IndicativeLevel], per_side: usize) {
    assert_eq!(levels.len(), per_side * 2);
    let bids = &levels[..per_side];
    let asks = &levels[per_side..];
    for (index, level) in bids.iter().enumerate() {
        assert_eq!(level.side, IndicativeSide::Bid);
        assert_eq!(usize::from(level.level), index + 1);
        assert!(level.price_cents > 0);
        assert!(level.qty > 0);
        if index > 0 {
            assert!(
                level.price_cents < bids[index - 1].price_cents,
                "bids strictly descend"
            );
        }
    }
    for (index, level) in asks.iter().enumerate() {
        assert_eq!(level.side, IndicativeSide::Ask);
        assert_eq!(usize::from(level.level), index + 1);
        assert!(level.price_cents > 0);
        assert!(level.qty > 0);
        if index > 0 {
            assert!(
                level.price_cents > asks[index - 1].price_cents,
                "asks strictly ascend"
            );
        }
    }
    assert!(bids[0].price_cents < asks[0].price_cents, "no crossed book");
}

#[test]
fn default_indicative_book_is_balanced_deterministic_and_immutable() {
    let world = curated_world();
    let market_before = serde_json::to_value(&world.market).expect("market json");
    let revision_before = world.revision;
    let book = world
        .indicative_book(REDLINE)
        .expect("book result")
        .expect("enabled by default");
    let again = world
        .indicative_book(REDLINE)
        .expect("book result")
        .expect("enabled by default");
    assert_eq!(book, again, "pure and deterministic");
    assert_eq!(book.sku, REDLINE);
    assert!(!book.executable);
    assert_eq!(book.source, INDICATIVE_SOURCE);
    assert_eq!(book.confidence, IndicativeConfidence::Heuristic);
    assert_eq!(book.liquidity_tier, "medium");
    assert_eq!(book.supply_tier, None);
    // mid 1287, medium base 150 + fallback medium tier penalty 100 +
    // heuristic penalty 40 + zero volatility = 290 bps.
    assert_eq!(book.mid_cents, 1_287);
    assert_eq!(book.spread_bps, 290);
    assert_balanced(&book.levels, 3);
    // Fallback uses the shared effective baseline (unique fallback range
    // 1..=6, price/rarity capped) with weights [10000, 6000, 3500] bps.
    let fallback_qty = world
        .vault_virtual_base_stock_for(REDLINE)
        .expect("curated fallback baseline");
    assert_eq!(fallback_qty, 3);
    assert_eq!(book.levels[0].qty, fallback_qty);
    let fallback_qty_i64 = i64::try_from(fallback_qty).expect("baseline fits i64");
    assert_eq!(
        book.levels[1].qty,
        u64::try_from(mul_div_sat(fallback_qty_i64, 6_000, 10_000).max(1)).unwrap_or(1)
    );
    assert_eq!(
        book.levels[2].qty,
        u64::try_from(mul_div_sat(fallback_qty_i64, 3_500, 10_000).max(1)).unwrap_or(1)
    );
    assert_eq!(world.revision, revision_before);
    assert_eq!(
        serde_json::to_value(&world.market).expect("market json"),
        market_before,
        "indicative calculation never persists or mutates market state"
    );
}

#[test]
fn quote_center_uses_effective_fvm_anchor_when_reference_diverges() {
    let mut world = curated_world();
    world.rules.market_maker.inventory_skew_max_bps = 0;
    let pricebook_value = {
        let state = world.market.ensure_state(REDLINE).expect("state");
        state.reference_price_cents = 1_000;
        state.reference_anchor_cents = 1_000;
        state.fvm_cents = 1_600;
        state.fvm_tick_start_cents = 1_600;
        state.reference_price_cents
    };
    assert_ne!(pricebook_value, 1_600);
    let book = world
        .indicative_book(REDLINE)
        .expect("book result")
        .expect("enabled");
    // Quote center is the effective stored FVM anchor (not reference), with
    // spread still driven by liquidity/tier/confidence/volatility.
    assert_eq!(book.mid_cents, 1_600);
    assert_eq!(book.spread_bps, 150 + 100 + 40);
    assert_balanced(&book.levels, 3);
    // Inventory skew is applied to the FVM center (tier 0 finite = +max).
    world.rules.market_maker.inventory_skew_max_bps = 30;
    world
        .market
        .supply_tiers
        .insert(REDLINE.to_string(), SupplyTier::Finite);
    let skewed = world
        .indicative_book(REDLINE)
        .expect("book result")
        .expect("enabled");
    assert_eq!(skewed.mid_cents, scale_bps(1_600, 10_030));
    assert_ne!(skewed.mid_cents, 1_000);
}

#[test]
fn shared_pricebook_staleness_helper_uses_strict_game_time_threshold() {
    let fetched = "2026-12-22T00:00:00Z";
    let fetched_ms = domain::pricebook::parse_utc_rfc3339_seconds(fetched).expect("ts") * 1_000;
    assert_eq!(
        engine::market::pricebook_age_ms(fetched, fetched_ms - 1),
        Some(0)
    );
    assert_eq!(
        engine::market::pricebook_age_ms(fetched, fetched_ms + PRICEBOOK_STALE_AFTER_MS),
        Some(PRICEBOOK_STALE_AFTER_MS)
    );
    assert!(!engine::market::pricebook_is_stale_at(
        fetched,
        fetched_ms + PRICEBOOK_STALE_AFTER_MS
    ));
    assert!(engine::market::pricebook_is_stale_at(
        fetched,
        fetched_ms + PRICEBOOK_STALE_AFTER_MS + 1
    ));
    assert_eq!(
        engine::market::pricebook_age_ms("not-a-timestamp", fetched_ms),
        None
    );
    assert!(!engine::market::pricebook_is_stale_at(
        "not-a-timestamp",
        fetched_ms
    ));
}

#[test]
fn disabled_config_returns_none_and_unknown_sku_is_invalid() {
    let mut world = curated_world();
    world.rules.market_maker.enabled = false;
    assert!(world.indicative_book(REDLINE).expect("known sku").is_none());
    assert!(matches!(
        world.indicative_book("not-a-sku"),
        Err(WorldError::InvalidSku(_))
    ));
}

#[test]
fn supply_tiers_drive_spread_qty_inventory_skew_and_labels() {
    let mut world = curated_world();
    world.rules.market_maker.inventory_skew_max_bps = 30;
    let redline_meta = world.catalog.sku(REDLINE).expect("redline meta").clone();
    let redline_price = world
        .market
        .seed(REDLINE)
        .expect("redline seed")
        .seed_price_cents;
    let redline_rarity = world.catalog.sku_rarity_tier(&redline_meta);
    for tier in SupplyTier::ALL {
        world.market.supply_tiers.insert(REDLINE.to_string(), tier);
        let book = world
            .indicative_book(REDLINE)
            .expect("book result")
            .expect("enabled");
        let expected_spread = 150
            + i64::try_from(
                world.rules.market_maker.supply_tier_spread_bps[usize::from(tier.number())],
            )
            .expect("penalty")
            + 40;
        assert_eq!(book.spread_bps, expected_spread, "tier {}", tier.number());
        assert_eq!(book.supply_tier.as_deref(), Some(tier.label()));
        let expected_skew = mul_div_sat(30, 5_i64 - i64::from(tier.number()).saturating_mul(2), 5);
        assert_eq!(book.mid_cents, scale_bps(1_287, 10_000 + expected_skew));
        let expected_qty = tier
            .effective_base_units(
                redline_meta.stackable,
                &redline_meta.category,
                redline_price,
                redline_rarity,
            )
            .max(1);
        assert_eq!(
            book.levels[0].qty,
            expected_qty,
            "effective unique baseline qty for tier {}",
            tier.number()
        );
        assert_balanced(&book.levels, 3);
    }

    world
        .market
        .supply_tiers
        .insert(BANANA.to_string(), SupplyTier::Abundant);
    let banana_meta = world.catalog.sku(BANANA).expect("banana meta").clone();
    let banana_price = world
        .market
        .seed(BANANA)
        .expect("banana seed")
        .seed_price_cents;
    let stack = world
        .indicative_book(BANANA)
        .expect("book result")
        .expect("enabled");
    let expected_sticker_qty = SupplyTier::Abundant
        .effective_base_units(
            banana_meta.stackable,
            &banana_meta.category,
            banana_price,
            world.catalog.sku_rarity_tier(&banana_meta),
        )
        .max(1);
    assert_eq!(expected_sticker_qty, 400);
    assert_eq!(stack.levels[0].qty, expected_sticker_qty);
    assert_eq!(stack.supply_tier.as_deref(), Some("abundant"));
}

#[test]
fn confidence_penalties_track_live_heuristic_and_stale_references() {
    let mut world = curated_world();
    world.rules.market_maker.volatility_spread_bps = 0;
    world.rules.market_maker.inventory_skew_max_bps = 0;
    // Before any PriceBook mapping every SKU is heuristic.
    let heuristic = world
        .indicative_book(REDLINE)
        .expect("book")
        .expect("enabled");
    assert_eq!(heuristic.confidence, IndicativeConfidence::Heuristic);
    assert_eq!(heuristic.spread_bps, 150 + 100 + 40);

    let book = pricebook(vec![live_entry("AK-47 | Redline (Field-Tested)", 5, 1_500)]);
    world
        .apply_pricebook(&book, &"a".repeat(64))
        .expect("apply pricebook");
    let live = world
        .indicative_book(REDLINE)
        .expect("book")
        .expect("enabled");
    assert_eq!(live.confidence, IndicativeConfidence::Live);
    assert_eq!(live.supply_tier.as_deref(), Some("scarce"));
    // medium base 150 + tier 1 (350) + live 0 = 500.
    assert_eq!(live.spread_bps, 150 + 350);
    assert_eq!(live.mid_cents, 1_500);
    // Unmapped SKUs retain the heuristic fallback even when a PriceBook is applied.
    let fallback = world
        .indicative_book(BANANA)
        .expect("book")
        .expect("enabled");
    assert_eq!(fallback.confidence, IndicativeConfidence::Heuristic);
    assert_eq!(fallback.spread_bps, 80 + 40 + 40);

    let fetched_ms =
        domain::pricebook::parse_utc_rfc3339_seconds("2026-12-22T00:00:00Z").expect("ts") * 1_000;
    world.world_time_ms = fetched_ms + PRICEBOOK_STALE_AFTER_MS + 1;
    let stale = world
        .indicative_book(REDLINE)
        .expect("book")
        .expect("enabled");
    assert_eq!(stale.confidence, IndicativeConfidence::Stale);
    assert_eq!(stale.spread_bps, 150 + 350 + 80);
}

#[test]
fn volatility_uses_bounded_candles_with_regime_fallback_and_cap() {
    let mut world = curated_world();
    world.rules.market_maker.inventory_skew_max_bps = 0;
    world.rules.market_maker.volatility_spread_bps = 250;
    let base = 150 + 100 + 40;
    assert_eq!(
        world
            .indicative_book(REDLINE)
            .expect("book")
            .expect("enabled")
            .spread_bps,
        base
    );
    {
        let state = world.market.ensure_state(REDLINE).expect("state");
        state.candles.push(Candle {
            tick: 1,
            start_ms: T0,
            open_cents: 1_287,
            high_cents: 1_300,
            low_cents: 1_280,
            close_cents: 1_287,
            volume_qty: 1,
            volume_gross_cents: 1_287,
            trades: 1,
        });
    }
    let expected_vol = mul_div_sat(20, 10_000, 1_287).clamp(0, 250);
    assert_eq!(
        world
            .indicative_book(REDLINE)
            .expect("book")
            .expect("enabled")
            .spread_bps,
        base + expected_vol
    );
    // A huge candle range is clamped to the configured cap.
    {
        let state = world.market.ensure_state(REDLINE).expect("state");
        state.candles.push(Candle {
            tick: 2,
            start_ms: T0 + 300_000,
            open_cents: 1_287,
            high_cents: 20_000,
            low_cents: 1,
            close_cents: 1_287,
            volume_qty: 1,
            volume_gross_cents: 1_287,
            trades: 1,
        });
    }
    assert_eq!(
        world
            .indicative_book(REDLINE)
            .expect("book")
            .expect("enabled")
            .spread_bps,
        base + 250
    );

    // Without candles the global regime volatility fallback is capped too.
    world.market.skus.remove(REDLINE);
    world.bots.regime.metrics.volatility_bps = 900;
    assert_eq!(
        world
            .indicative_book(REDLINE)
            .expect("book")
            .expect("enabled")
            .spread_bps,
        base + 250
    );
}

#[test]
fn spread_clamps_and_level_configuration_are_respected() {
    let mut world = curated_world();
    world.rules.market_maker = MarketMakerConfig {
        enabled: true,
        indicative_levels: 5,
        base_spread_bps: [
            ("high".to_string(), 80),
            ("medium".to_string(), 150),
            ("low".to_string(), 300),
        ]
        .into_iter()
        .collect(),
        supply_tier_spread_bps: vec![600, 350, 200, 100, 40, 0],
        confidence_penalty_bps: domain::content::config::MarketMakerConfidencePenalty {
            live: 0,
            heuristic: 0,
            stale: 0,
        },
        volatility_spread_bps: 0,
        inventory_skew_max_bps: 0,
        level_step_bps: 100,
        level_qty_weights_bps: vec![10_000, 5_000, 2_500, 1_000, 1],
        min_spread_bps: 100,
        max_spread_bps: 200,
        ..MarketMakerConfig::default()
    };
    world
        .market
        .supply_tiers
        .insert(ACES.to_string(), SupplyTier::Abundant);
    let aces_meta = world.catalog.sku(ACES).expect("aces meta").clone();
    let aces_price = world.market.seed(ACES).expect("aces seed").seed_price_cents;
    let aces_rarity = world.catalog.sku_rarity_tier(&aces_meta);
    let expected_qty = SupplyTier::Abundant
        .effective_base_units(
            aces_meta.stackable,
            &aces_meta.category,
            aces_price,
            aces_rarity,
        )
        .max(1);
    assert_eq!(expected_qty, 400);
    let clamped_min = world.indicative_book(ACES).expect("book").expect("enabled");
    assert_eq!(clamped_min.spread_bps, 100);
    assert_balanced(&clamped_min.levels, 5);
    assert_eq!(clamped_min.levels[0].qty, expected_qty);
    assert_eq!(clamped_min.levels[4].qty, 1, "min qty is 1");

    world
        .market
        .supply_tiers
        .insert(KARAMBIT.to_string(), SupplyTier::Finite);
    let clamped_max = world
        .indicative_book(KARAMBIT)
        .expect("book")
        .expect("enabled");
    assert_eq!(clamped_max.spread_bps, 200, "max spread clamp");
    assert_balanced(&clamped_max.levels, 5);
}

#[test]
fn full_production_catalog_smoke_builds_display_only_depth_for_every_sku() {
    let (catalog, content) = common::load_catalog_and_content(&common::repository_data_dir());
    let mut content = content.clone();
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    assert!(catalog.skus.len() >= 38_000);
    let revision = world.revision;
    let mut count = 0_usize;
    for sku in &catalog.skus {
        let book = world
            .indicative_book(&sku.id)
            .expect("known sku")
            .expect("enabled default");
        assert!(!book.executable);
        assert_eq!(book.source, INDICATIVE_SOURCE);
        assert_eq!(book.levels.len(), 6);
        assert!(book.mid_cents > 0);
        assert!(book.spread_bps >= 20 && book.spread_bps <= 1_200);
        assert!(
            book.levels
                .iter()
                .all(|level| level.price_cents > 0 && level.qty > 0)
        );
        count += 1;
    }
    assert_eq!(count, catalog.skus.len());
    assert_eq!(world.revision, revision);
}
