//! Runtime `PriceBook` application tests: deterministic mapping, phase-aware
//! lookup, live-median references, explicit fallback, idempotence, snapshot
//! roundtrip/hydration and catch-up determinism.

mod common;

use domain::pricebook::{
    APP_ID, Availability, CURRENCY, GAME, PRICE_UNIT, PRICEBOOK_VERSION, PriceBook,
    PriceBookCoverage, PriceBookEntry, PriceBookSource, SCHEMA_VERSION, SKINPORT_API_BASE,
    SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL, SourceEndpoint,
};
use engine::market::{PriceBookApplyOutcome, PriceBookFallbackCounts};
use engine::vault::{SUPPLY_TIER_COUNT, SUPPLY_TIER_FORMAT_VERSION, SupplyTier};
use engine::world::{World, initialize_new_world};
use std::path::PathBuf;

const T0: i64 = 1_000_000_000_000;
const REDLINE: &str = "skin-91a429af4a60_ft_normal";
const RUBY_KARAMBIT: &str = "skin-e9fb2b0e49e8_fn_normal";
const BANANA: &str = "sticker-34_stack";
const ACES_HIGH: &str = "sticker-14_stack";

fn data_dir() -> PathBuf {
    common::curated_data_dir()
}

fn new_world() -> (World, domain::catalog::Catalog) {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    (world, catalog)
}

fn live_entry(name: &str, version: Option<&str>, median: i64) -> PriceBookEntry {
    live_entry_with_qty(name, version, 5, median)
}

fn live_entry_with_qty(
    name: &str,
    version: Option<&str>,
    quantity: i64,
    median: i64,
) -> PriceBookEntry {
    PriceBookEntry {
        market_hash_name: name.to_string(),
        version: version.map(str::to_string),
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

fn entry(
    name: &str,
    version: Option<&str>,
    quantity: i64,
    availability: Availability,
    suggested: Option<i64>,
) -> PriceBookEntry {
    PriceBookEntry {
        market_hash_name: name.to_string(),
        version: version.map(str::to_string),
        currency: CURRENCY.to_string(),
        quantity,
        availability,
        suggested_price_cents: suggested,
        min_price_cents: None,
        median_price_cents: None,
        mean_price_cents: None,
        max_price_cents: None,
        updated_at: "2023-11-14T22:13:20Z".to_string(),
        history: None,
    }
}

fn pricebook_from_entries(mut entries: Vec<PriceBookEntry>) -> PriceBook {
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
            name: "Synthetic test PriceBook".to_string(),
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
            caveats: "Suggested prices are non-live references.".to_string(),
        },
        coverage,
        entries,
    }
}

fn book_with_redline_median(median: i64) -> PriceBook {
    pricebook_from_entries(vec![
        live_entry("AK-47 | Redline (Field-Tested)", None, median),
        entry(
            "Sticker | Aces High",
            None,
            0,
            Availability::Unavailable,
            None,
        ),
        entry(
            "Sticker | Banana",
            None,
            0,
            Availability::SuggestedOnly,
            Some(999),
        ),
        live_entry("★ Karambit | Doppler (Factory New)", Some("Ruby"), 50_000),
    ])
}

fn book_without_live_redline() -> PriceBook {
    pricebook_from_entries(vec![
        entry(
            "AK-47 | Redline (Field-Tested)",
            None,
            0,
            Availability::SuggestedOnly,
            Some(1_200),
        ),
        entry(
            "Sticker | Aces High",
            None,
            0,
            Availability::Unavailable,
            None,
        ),
        entry(
            "Sticker | Banana",
            None,
            0,
            Availability::SuggestedOnly,
            Some(999),
        ),
        live_entry("★ Karambit | Doppler (Factory New)", Some("Ruby"), 50_000),
    ])
}

fn book() -> PriceBook {
    book_with_redline_median(1_500)
}

#[test]
#[allow(clippy::too_many_lines)]
fn apply_maps_live_median_phase_and_fallbacks_deterministically() {
    let (mut world, catalog) = new_world();
    let original_redline_seed = world.market.seed(REDLINE).expect("seed").seed_price_cents;
    let original_banana_seed = world.market.seed(BANANA).expect("seed").seed_price_cents;
    let original_aces_seed = world.market.seed(ACES_HIGH).expect("seed").seed_price_cents;
    assert_eq!(original_redline_seed, 1_287);
    assert_eq!(original_banana_seed, 33);
    assert_eq!(original_aces_seed, 35);

    // Materialize a state before apply to verify existing state fields update
    // while trade/volume history is preserved.
    {
        let state = world.market.ensure_state(REDLINE).expect("state");
        state.last_price_cents = Some(1_111);
        state.volume_qty = 7;
    }

    let first = book();
    let revision_before = world.revision;
    let outcome = world
        .apply_pricebook(&first, &"a".repeat(64))
        .expect("apply");
    assert!(matches!(outcome, PriceBookApplyOutcome::Applied { .. }));
    assert_eq!(world.revision, revision_before + 1);

    let applied = world.applied_pricebook.as_ref().expect("applied metadata");
    assert_eq!(applied.pricebook_version, PRICEBOOK_VERSION);
    assert_eq!(applied.sha256, "a".repeat(64));
    assert_eq!(applied.coverage, first.coverage);
    assert_eq!(applied.catalog_skus, 4_108);
    assert_eq!(applied.applied_live, 2);
    assert_eq!(
        applied.fallback_counts,
        PriceBookFallbackCounts {
            missing_market_hash_name: 44,
            missing_entry: 4_060,
            suggested_only: 1,
            unavailable: 1,
            invalid_reference: 0,
        }
    );
    assert_eq!(applied.fallback_counts.total(), 4_106);
    assert_eq!(applied.supply_tier_format, SUPPLY_TIER_FORMAT_VERSION);
    assert_eq!(applied.supply_tier_mapped, 4);
    let expected_tier_counts = {
        let mut counts = [0_u64; SUPPLY_TIER_COUNT];
        counts[0] = 2; // BANANA + ACES_HIGH (quantity 0)
        counts[1] = 2; // REDLINE + RUBY_KARAMBIT (quantity 5)
        counts
    };
    assert_eq!(applied.supply_tier_counts, expected_tier_counts);
    assert_eq!(world.market.supply_tiers.len(), 4);
    assert_eq!(world.applied_supply_tier(REDLINE), Some(SupplyTier::Scarce));
    assert_eq!(
        world.applied_supply_tier(RUBY_KARAMBIT),
        Some(SupplyTier::Scarce)
    );
    assert_eq!(world.applied_supply_tier(BANANA), Some(SupplyTier::Finite));
    assert_eq!(
        world.applied_supply_tier(ACES_HIGH),
        Some(SupplyTier::Finite)
    );
    assert_eq!(
        world.applied_supply_tier("skin-missing-from-book"),
        None,
        "unmapped SKUs keep fallback behavior"
    );

    // Non-phased live row uses (market_hash_name, None).
    assert_eq!(world.market.seeds[REDLINE].seed_price_cents, 1_500);
    assert_eq!(world.market.pricebook_references[REDLINE], 1_500);
    let redline_state = &world.market.skus[REDLINE];
    assert_eq!(redline_state.seed_price_cents, 1_500);
    assert_eq!(redline_state.reference_price_cents, 1_500);
    assert_eq!(redline_state.reference_anchor_cents, 1_500);
    assert_eq!(redline_state.fvm_cents, 1_500);
    assert_eq!(redline_state.last_price_cents, Some(1_111));
    assert_eq!(redline_state.volume_qty, 7);

    // Phased catalog SKU maps by its catalog phase (Ruby), not the bare name.
    assert_eq!(world.market.seeds[RUBY_KARAMBIT].seed_price_cents, 50_000);
    assert_eq!(
        world
            .quote(RUBY_KARAMBIT, None)
            .expect("quote")
            .reference_price_cents,
        50_000
    );
    assert_eq!(
        world.quote(RUBY_KARAMBIT, None).expect("quote").fvm_cents,
        50_000
    );

    // Suggested-only/unavailable rows never contribute their suggested price;
    // they keep the catalog heuristic reference.
    assert_eq!(world.market.seeds[BANANA].seed_price_cents, 33);
    assert_eq!(
        world
            .quote(BANANA, None)
            .expect("quote")
            .reference_price_cents,
        33
    );
    assert_eq!(world.market.seeds[ACES_HIGH].seed_price_cents, 35);
    assert_eq!(
        world
            .quote(ACES_HIGH, None)
            .expect("quote")
            .reference_price_cents,
        35
    );
    assert!(!world.market.pricebook_references.contains_key(BANANA));
    assert!(!world.market.pricebook_references.contains_key(ACES_HIGH));

    // Same version/hash is a deterministic no-op.
    let before = world.clone();
    let repeated = world
        .apply_pricebook(&first, &"a".repeat(64))
        .expect("reapply");
    assert!(matches!(repeated, PriceBookApplyOutcome::Unchanged { .. }));
    assert_eq!(repeated.revision(), revision_before + 1);
    assert_eq!(world, before);

    // New artifact hash (same version) reapplies reference fields.
    let changed = book_with_redline_median(1_600);
    let second = world
        .apply_pricebook(&changed, &"b".repeat(64))
        .expect("apply changed");
    assert!(matches!(second, PriceBookApplyOutcome::Applied { .. }));
    assert_eq!(world.revision, revision_before + 2);
    assert_eq!(world.market.seeds[REDLINE].seed_price_cents, 1_600);
    assert_eq!(world.market.skus[REDLINE].reference_price_cents, 1_600);
    assert_eq!(world.market.skus[REDLINE].reference_anchor_cents, 1_600);
    assert_eq!(world.market.skus[REDLINE].fvm_cents, 1_600);
    assert_eq!(world.market.skus[REDLINE].last_price_cents, Some(1_111));
    assert_eq!(world.market.skus[REDLINE].volume_qty, 7);

    // Snapshot roundtrip + hydration restores applied refs and validates.
    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot.get("applied_pricebook").is_some());
    assert!(snapshot["market"].get("pricebook_references").is_some());
    assert!(snapshot["market"].get("supply_tiers").is_some());
    let mut decoded = World::from_snapshot_value(snapshot.clone()).expect("decode");
    assert!(decoded.applied_pricebook.is_some());
    assert!(decoded.market.seeds.is_empty());
    let (_, content) = common::load_catalog_and_content(&data_dir());
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(decoded.market.seeds[REDLINE].seed_price_cents, 1_600);
    assert_eq!(decoded.market.seeds[RUBY_KARAMBIT].seed_price_cents, 50_000);
    assert_eq!(
        decoded.market.supply_tiers, world.market.supply_tiers,
        "supply tier metadata survives snapshot hydration"
    );
    decoded
        .validate_against_catalog(&catalog)
        .expect("hydrated world validates");
    assert_eq!(decoded.to_snapshot_value().expect("reserialize"), snapshot);
}

#[test]
#[allow(clippy::too_many_lines)]
fn supply_tiers_map_quantity_boundaries_versioned_rows_and_rotation() {
    let (mut world, catalog) = new_world();
    let curated_stock_before = world.vault.stock_units.get(BANANA).copied();
    assert!(curated_stock_before.is_some());
    let quantities = [0_i64, 1, 5, 6, 20, 21, 100, 101, 500, 501];
    let mut seen_names = std::collections::BTreeSet::new();
    let mut targets = Vec::new();
    for sku in &catalog.skus {
        if sku.phase.is_some() {
            continue;
        }
        let Some(name) = sku.market_hash_name.as_deref() else {
            continue;
        };
        if seen_names.insert(name.to_string()) {
            targets.push((sku.id.clone(), name.to_string()));
        }
        if targets.len() == quantities.len() {
            break;
        }
    }
    assert_eq!(targets.len(), quantities.len(), "curated boundary SKUs");
    let mut entries = Vec::new();
    for (index, ((_, name), quantity)) in targets.iter().zip(quantities).enumerate() {
        if quantity == 0 {
            entries.push(entry(name, None, 0, Availability::Unavailable, None));
        } else {
            entries.push(live_entry_with_qty(
                name,
                None,
                quantity,
                2_000 + i64::try_from(index).expect("index") * 10,
            ));
        }
    }
    let boundaries_book = pricebook_from_entries(entries);
    let outcome = world
        .apply_pricebook(&boundaries_book, &"6".repeat(64))
        .expect("apply boundary book");
    assert!(outcome.is_applied());
    let mut expected_counts = [0_u64; SUPPLY_TIER_COUNT];
    for ((sku_id, _), quantity) in targets.iter().zip(quantities) {
        let expected = SupplyTier::from_quantity(quantity);
        assert_eq!(
            world.applied_supply_tier(sku_id),
            Some(expected),
            "quantity {quantity} -> {expected}"
        );
        expected_counts[usize::from(expected.number())] += 1;
    }
    assert_eq!(world.market.supply_tiers.len(), quantities.len());
    assert_eq!(
        world
            .applied_pricebook
            .as_ref()
            .expect("summary")
            .supply_tier_counts,
        expected_counts
    );
    // Curated (<6,000 SKU) stock behavior stays eager/unchanged even though
    // tier metadata is recorded.
    assert!(!world.vault_virtual_stock_enabled());
    assert_eq!(
        world.vault.stock_units.get(BANANA).copied(),
        curated_stock_before,
        "curated stock map untouched by tier application"
    );

    // Versioned composite key maps the phased SKU, not the bare hash name.
    let (mut versioned_world, _) = new_world();
    let versioned_book = pricebook_from_entries(vec![
        live_entry_with_qty("★ Karambit | Doppler (Factory New)", None, 1, 10_000),
        live_entry_with_qty(
            "★ Karambit | Doppler (Factory New)",
            Some("Ruby"),
            501,
            50_000,
        ),
    ]);
    versioned_world
        .apply_pricebook(&versioned_book, &"7".repeat(64))
        .expect("apply versioned book");
    assert_eq!(
        versioned_world.applied_supply_tier(RUBY_KARAMBIT),
        Some(SupplyTier::Abundant)
    );
    assert_eq!(
        versioned_world
            .applied_pricebook
            .as_ref()
            .expect("summary")
            .resolved_entries,
        1,
        "only the phased Ruby catalog SKU matches"
    );

    // Rotating to a smaller artifact resets old tier metadata for removed
    // rows deterministically (fallback path), and re-applying the same
    // version/hash stays idempotent.
    assert!(
        world
            .apply_pricebook(&versioned_book, &"8".repeat(64))
            .expect("rotate")
            .is_applied()
    );
    assert_eq!(world.market.supply_tiers.len(), 1);
    assert_eq!(
        world.applied_supply_tier(RUBY_KARAMBIT),
        Some(SupplyTier::Abundant)
    );
    for (sku_id, _) in &targets {
        assert_eq!(
            world.applied_supply_tier(sku_id),
            None,
            "removed supply-tier metadata must reset for {sku_id}"
        );
    }
    let summary = world.applied_pricebook.as_ref().expect("summary");
    assert_eq!(summary.supply_tier_format, SUPPLY_TIER_FORMAT_VERSION);
    assert_eq!(summary.supply_tier_mapped, 1);
    assert_eq!(summary.supply_tier_counts[5], 1);
    assert_eq!(summary.supply_tier_counts.iter().sum::<u64>(), 1);
    let before = world.clone();
    let repeated = world
        .apply_pricebook(&versioned_book, &"8".repeat(64))
        .expect("idempotent rotate");
    assert!(matches!(repeated, PriceBookApplyOutcome::Unchanged { .. }));
    assert_eq!(world, before);
}

#[test]
fn legacy_applied_pricebook_snapshot_upgrades_missing_supply_tiers_once() {
    let (mut world, catalog) = new_world();
    let book = book();
    let sha = "9".repeat(64);
    world.apply_pricebook(&book, &sha).expect("apply");
    let mut snapshot = world.to_snapshot_value().expect("snapshot");
    snapshot["market"]
        .as_object_mut()
        .expect("market object")
        .remove("supply_tiers")
        .expect("supply tiers present");
    let applied = snapshot["applied_pricebook"]
        .as_object_mut()
        .expect("applied object");
    applied.remove("supply_tier_format");
    applied.remove("supply_tier_mapped");
    applied.remove("supply_tier_counts");
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode legacy snapshot");
    let (_, content) = common::load_catalog_and_content(&data_dir());
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate legacy snapshot");
    assert!(decoded.market.supply_tiers.is_empty());
    decoded
        .validate_against_catalog(&catalog)
        .expect("legacy applied metadata without tiers validates");
    let revision = decoded.revision;
    let upgraded = decoded
        .apply_pricebook(&book, &sha)
        .expect("upgrade same artifact");
    assert!(upgraded.is_applied(), "missing tier metadata must re-apply");
    assert_eq!(decoded.revision, revision + 1);
    assert_eq!(decoded.market.supply_tiers.len(), 4);
    assert_eq!(
        decoded
            .applied_pricebook
            .as_ref()
            .expect("summary")
            .supply_tier_format,
        SUPPLY_TIER_FORMAT_VERSION
    );
    let repeated = decoded
        .apply_pricebook(&book, &sha)
        .expect("reapply upgraded");
    assert!(matches!(repeated, PriceBookApplyOutcome::Unchanged { .. }));
    assert_eq!(decoded.revision, revision + 1);
}

#[test]
fn absent_pricebook_leaves_snapshot_shape_and_pricing_unchanged() {
    let (mut world, _catalog) = new_world();
    let value = world.to_snapshot_value().expect("snapshot");
    assert!(value.get("applied_pricebook").is_none());
    assert!(
        value["market"]
            .as_object()
            .expect("market")
            .get("pricebook_references")
            .is_none()
    );
    assert!(world.applied_pricebook.is_none());
    assert_eq!(
        world
            .quote(REDLINE, None)
            .expect("quote")
            .reference_price_cents,
        1_287
    );

    // Two identical worlds applying the same book and advancing ticks remain
    // deterministic snapshot-for-snapshot.
    let book = book();
    let (mut a, _) = new_world();
    let (mut b, _) = new_world();
    a.apply_pricebook(&book, &"c".repeat(64)).expect("apply a");
    b.apply_pricebook(&book, &"c".repeat(64)).expect("apply b");
    let _ = world.advance_ticks(1);
    let _ = a.advance_ticks(3);
    let _ = b.advance_ticks(3);
    assert_eq!(
        a.to_snapshot_value().expect("a"),
        b.to_snapshot_value().expect("b")
    );
}

#[test]
fn apply_rejects_invalid_book_and_active_catchup() {
    let (mut world, _catalog) = new_world();
    let mut invalid = book();
    invalid.coverage.total_entries = 999;
    let err = world
        .apply_pricebook(&invalid, &"d".repeat(64))
        .expect_err("invalid book rejected");
    assert!(err.to_string().contains("coverage"), "{err}");
    assert!(world.applied_pricebook.is_none());

    let profile = world
        .create_profile("Busy", domain::Difficulty::Standard, None, T0)
        .expect("profile");
    let start = world
        .select_session(&profile.id, false, T0)
        .expect("session");
    let mut session = start.session;
    session.catching_up = true;
    world.active_session = Some(session);
    let err = world
        .apply_pricebook(&book(), &"e".repeat(64))
        .expect_err("busy");
    assert!(matches!(err, engine::WorldError::PriceBookBusy(_)));
}

#[test]
fn artifact_downgrade_resets_materialized_state_to_heuristic_and_preserves_history() {
    let (mut world, _catalog) = new_world();
    {
        let state = world.market.ensure_state(REDLINE).expect("state");
        state.last_price_cents = Some(1_111);
        state.last_trade_time_ms = Some(T0 + 123);
        state.volume_qty = 7;
        state.volume_gross_cents = 7_777;
        state.candles.push(engine::market::Candle {
            tick: 1,
            start_ms: T0,
            open_cents: 1_100,
            high_cents: 1_200,
            low_cents: 1_000,
            close_cents: 1_111,
            volume_qty: 7,
            volume_gross_cents: 7_777,
            trades: 3,
        });
    }
    world
        .apply_pricebook(&book_with_redline_median(1_500), &"1".repeat(64))
        .expect("apply live");
    assert_eq!(world.market.skus[REDLINE].reference_price_cents, 1_500);
    assert_eq!(world.market.skus[REDLINE].fvm_cents, 1_500);
    assert_eq!(world.market.pricebook_references[REDLINE], 1_500);

    let downgraded = book_without_live_redline();
    world
        .apply_pricebook(&downgraded, &"2".repeat(64))
        .expect("apply fallback artifact");

    // Effective seeds/references return to the catalog heuristic (1287) for
    // this both seeds and any materialized SkuMarketState.
    assert_eq!(world.market.seeds[REDLINE].seed_price_cents, 1_287);
    assert!(!world.market.pricebook_references.contains_key(REDLINE));
    let state = &world.market.skus[REDLINE];
    assert_eq!(state.seed_price_cents, 1_287);
    assert_eq!(state.reference_price_cents, 1_287);
    assert_eq!(state.reference_anchor_cents, 1_287);
    assert_eq!(state.fvm_cents, 1_287);
    assert_eq!(state.fvm_tick_start_cents, 1_287);
    let quote = world.quote(REDLINE, None).expect("quote");
    assert_eq!(quote.seed_price_cents, 1_287);
    assert_eq!(quote.reference_price_cents, 1_287);
    assert_eq!(quote.fvm_cents, 1_287);
    assert_eq!(world.market_reference_price(REDLINE).expect("ref"), 1_287);
    // Trades/candles/volume survive the fallback reset.
    let state = &world.market.skus[REDLINE];
    assert_eq!(state.last_price_cents, Some(1_111));
    assert_eq!(state.last_trade_time_ms, Some(T0 + 123));
    assert_eq!(state.volume_qty, 7);
    assert_eq!(state.volume_gross_cents, 7_777);
    assert_eq!(state.candles.len(), 1);
    assert_eq!(state.candles[0].close_cents, 1_111);
    assert_eq!(state.candles[0].volume_qty, 7);
}

#[test]
#[allow(clippy::too_many_lines)]
fn boot_apply_before_restart_recovery_is_budget_independent_and_busy_guard_matches() {
    let (mut base, catalog) = new_world();
    let profile = base
        .create_profile("Recovery", domain::Difficulty::Standard, None, T0)
        .expect("profile");
    let _ = base
        .select_session(&profile.id, false, T0)
        .expect("session");
    let tick_ms = base.rules.tick_ms;
    let restart_at = T0 + 12 * tick_ms;
    let _ = base
        .recover_after_restart_with_budget(restart_at, 0)
        .expect("clears active session");
    assert!(base.restart_catchup_pending());
    assert!(base.catchup_in_progress());
    // Materialize Redline state so any ordering difference is observable.
    let _ = base.market.ensure_state(REDLINE).expect("state");
    let pending_snapshot = base.to_snapshot_value().expect("snapshot");

    let mut full = World::from_snapshot_value(pending_snapshot.clone()).expect("decode full");
    let mut split = World::from_snapshot_value(pending_snapshot).expect("decode split");
    let (_, content) = common::load_catalog_and_content(&data_dir());
    full.hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate full");
    split
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate split");

    let changed = book_with_redline_median(1_600);
    let sha = "f".repeat(64);
    // Runtime apply rejects deferred restart catch-up as well as active
    // session catch-up (covered by the dedicated test above).
    let err = full
        .apply_pricebook(&changed, &sha)
        .expect_err("restart recovery must block runtime apply");
    assert!(matches!(err, engine::WorldError::PriceBookBusy(_)));

    // Explicit boot path installs the artifact before any recovery ticks.
    assert!(
        full.apply_pricebook_at_boot(&changed, &sha)
            .expect("boot full")
            .is_applied()
    );
    assert!(
        split
            .apply_pricebook_at_boot(&changed, &sha)
            .expect("boot split")
            .is_applied()
    );

    let _ = full.recover_after_restart_with_budget(restart_at, u64::MAX);
    assert!(full.catchup_progress.is_none());

    let _ = split.recover_after_restart_with_budget(restart_at, 2);
    assert!(split.restart_catchup_pending());
    let mut chunk = 1u64;
    while let Some(progress) = split.catchup_progress.clone() {
        let step = split.advance_catchup_step(chunk);
        if step.done {
            let _ = split.finish_deferred_catchup(progress.target_real_ms);
        }
        chunk = (chunk % 3) + 1;
    }
    assert!(split.catchup_progress.is_none());
    assert_eq!(full.world_time_ms, split.world_time_ms);
    assert_eq!(full.ticks_processed, split.ticks_processed);
    assert_eq!(full.revision, split.revision);
    assert_eq!(
        full.to_snapshot_value().expect("full snapshot"),
        split.to_snapshot_value().expect("split snapshot")
    );
    assert_eq!(
        full.applied_pricebook.as_ref().expect("applied").sha256,
        sha
    );
    assert_eq!(full.market.seeds[REDLINE].seed_price_cents, 1_600);
    assert_eq!(split.market.seeds[REDLINE].seed_price_cents, 1_600);
    assert_eq!(
        full.market.skus[REDLINE].seed_price_cents,
        split.market.skus[REDLINE].seed_price_cents
    );
}
