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
use engine::world::{World, initialize_new_world};
use std::path::PathBuf;

const T0: i64 = 1_000_000_000_000;
const REDLINE: &str = "skin-91a429af4a60_ft_normal";
const RUBY_KARAMBIT: &str = "skin-e9fb2b0e49e8_fn_normal";
const BANANA: &str = "sticker-34_stack";
const ACES_HIGH: &str = "sticker-14_stack";

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn new_world() -> (World, domain::catalog::Catalog) {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    (world, catalog)
}

fn live_entry(name: &str, version: Option<&str>, median: i64) -> PriceBookEntry {
    PriceBookEntry {
        market_hash_name: name.to_string(),
        version: version.map(str::to_string),
        currency: CURRENCY.to_string(),
        quantity: 5,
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

fn book_with_redline_median(median: i64) -> PriceBook {
    let mut entries = vec![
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
    ];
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
    let mut decoded = World::from_snapshot_value(snapshot.clone()).expect("decode");
    assert!(decoded.applied_pricebook.is_some());
    assert!(decoded.market.seeds.is_empty());
    let (_, content) = common::load_catalog_and_content(&data_dir());
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(decoded.market.seeds[REDLINE].seed_price_cents, 1_600);
    assert_eq!(decoded.market.seeds[RUBY_KARAMBIT].seed_price_cents, 50_000);
    decoded
        .validate_against_catalog(&catalog)
        .expect("hydrated world validates");
    assert_eq!(decoded.to_snapshot_value().expect("reserialize"), snapshot);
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
