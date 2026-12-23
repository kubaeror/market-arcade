//! `PriceBook` runtime integration through server bootstrap and
//! `GET /api/market-data/status`.

mod common;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::{OPERATOR_KEY, bearer, create_profile, send_json, test_app, test_config};
use persistence::{MemoryWorldStore, WorldStore};
use serde_json::Value;
use server::app::build_router;
use server::bootstrap::{BootstrapError, bootstrap_with_store, default_data_dir};
use server::pricebook::PRICEBOOK_FILENAME;

const REDLINE: &str = "skin-91a429af4a60_ft_normal";
const RUBY_KARAMBIT: &str = "skin-e9fb2b0e49e8_fn_normal";
const BANANA: &str = "sticker-34_stack";
const ACES_HIGH: &str = "sticker-14_stack";

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pricebook.json")
}

fn temp_data_dir(pricebook: Option<&[u8]>) -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("tempdir");
    let repo_data = default_data_dir();
    std::os::unix::fs::symlink(
        repo_data.join("catalog.json"),
        temp.path().join("catalog.json"),
    )
    .expect("link catalog");
    std::os::unix::fs::symlink(repo_data.join("content"), temp.path().join("content"))
        .expect("link content");
    if let Some(bytes) = pricebook {
        fs::write(temp.path().join(PRICEBOOK_FILENAME), bytes).expect("write pricebook");
    }
    temp
}

fn fixture_bytes() -> Vec<u8> {
    fs::read(fixture_path()).expect("read fixture")
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

async fn boot_temp(temp: &Path, store: Arc<MemoryWorldStore>) -> server::state::AppState {
    let mut config = test_config(11);
    config.data_dir = temp.to_path_buf();
    bootstrap_with_store(config, store)
        .await
        .expect("bootstrap with temp data")
}

#[tokio::test]
async fn absent_pricebook_status_is_unavailable_and_pricing_unchanged() {
    let (app, state) = test_app(21).await;
    let response = send_json(&app, Method::GET, "/api/market-data/status", &[], None).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["available"], false);
    assert_eq!(response.json["filename"], PRICEBOOK_FILENAME);
    assert!(response.json["source"].is_null());
    assert!(response.json["fetched_at"].is_null());
    assert!(response.json["applied_version"].is_null());
    assert!(response.json["applied_sha256"].is_null());
    assert_eq!(response.json["up_to_date"], false);
    assert!(response.json["coverage"].is_null());
    assert_eq!(response.json["entry_counts"]["total"], 0);
    assert_eq!(response.json["fallback_counts"]["total"], 0);
    assert!(response.json["age_seconds"].is_null());
    assert_eq!(response.json["stale"], false);
    assert_eq!(
        response.json["stale_after_seconds"],
        server::pricebook::PRICEBOOK_STALE_AFTER_SECS
    );
    assert!(state.pricebook.is_none());
    let world = state.world.lock().await;
    assert!(world.applied_pricebook.is_none());
    assert_eq!(
        world
            .quote(REDLINE, None)
            .expect("quote")
            .reference_price_cents,
        1_287
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn loaded_pricebook_applies_live_median_reports_status_and_survives_restart() {
    let bytes = fixture_bytes();
    let temp = temp_data_dir(Some(&bytes));
    let store = Arc::new(MemoryWorldStore::new());
    let state = boot_temp(temp.path(), Arc::clone(&store)).await;
    let app = build_router(state.clone());
    let expected_sha = sha256_hex(&bytes);

    {
        let world = state.world.lock().await;
        let applied = world.applied_pricebook.as_ref().expect("applied metadata");
        assert_eq!(applied.pricebook_version, "1.0.0");
        assert_eq!(applied.sha256, expected_sha);
        assert_eq!(applied.coverage.total_entries, 4);
        assert_eq!(applied.applied_live, 2);
        assert_eq!(applied.fallback_counts.suggested_only, 1);
        assert_eq!(applied.fallback_counts.unavailable, 1);
        assert_eq!(applied.fallback_counts.missing_market_hash_name, 44);
        assert!(applied.fallback_counts.missing_entry > 0);
        assert_eq!(applied.fallback_counts.total(), 4_106);

        assert_eq!(world.market.seeds[REDLINE].seed_price_cents, 1_500);
        assert_eq!(world.market.seeds[RUBY_KARAMBIT].seed_price_cents, 50_000);
        assert_eq!(world.market.seeds[BANANA].seed_price_cents, 33);
        assert_eq!(world.market.seeds[ACES_HIGH].seed_price_cents, 35);
        assert_eq!(
            world
                .quote(REDLINE, None)
                .expect("quote")
                .reference_price_cents,
            1_500
        );
        assert_eq!(
            world
                .quote(RUBY_KARAMBIT, None)
                .expect("quote")
                .reference_price_cents,
            50_000
        );
        assert_eq!(
            world
                .quote(BANANA, None)
                .expect("quote")
                .reference_price_cents,
            33
        );
    }

    let response = send_json(&app, Method::GET, "/api/market-data/status", &[], None).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["available"], true);
    assert_eq!(response.json["loaded_version"], "1.0.0");
    assert_eq!(response.json["loaded_sha256"], expected_sha);
    assert_eq!(response.json["applied_version"], "1.0.0");
    assert_eq!(response.json["applied_sha256"], expected_sha);
    assert_eq!(response.json["applied_schema_version"], 1);
    assert_eq!(response.json["applied_fetched_at"], "2026-12-22T00:00:00Z");
    assert_eq!(response.json["fetched_at"], "2026-12-22T00:00:00Z");
    assert_eq!(response.json["up_to_date"], true);
    assert_eq!(response.json["source"]["name"], "Synthetic test PriceBook");
    assert_eq!(response.json["coverage"]["total_entries"], 4);
    assert_eq!(response.json["coverage"]["live_listing"], 2);
    assert_eq!(response.json["entry_counts"]["total"], 4);
    assert_eq!(response.json["entry_counts"]["catalog_skus"], 4_108);
    assert_eq!(response.json["entry_counts"]["mapped_skus"], 4_064);
    assert_eq!(response.json["entry_counts"]["applied_live"], 2);
    assert_eq!(response.json["fallback_counts"]["suggested_only"], 1);
    assert_eq!(response.json["fallback_counts"]["unavailable"], 1);
    assert_eq!(response.json["fallback_counts"]["total"], 4_106);
    assert_eq!(
        response.json["confidence_counts"]["pricebook_live_median"],
        2
    );
    assert_eq!(
        response.json["confidence_counts"]["catalog_heuristic_fallback"],
        4_106
    );
    let age = response.json["age_seconds"].as_i64().expect("age");
    assert!(age >= 0);
    assert_eq!(
        response.json["stale"],
        u64::try_from(age).unwrap_or(0) > server::pricebook::PRICEBOOK_STALE_AFTER_SECS
    );

    // Persisted snapshot contains applied version/hash and reference map.
    let stored = store.load().await.expect("load").expect("stored");
    assert_eq!(
        stored.state["applied_pricebook"]["pricebook_version"],
        "1.0.0"
    );
    assert_eq!(stored.state["applied_pricebook"]["sha256"], expected_sha);
    assert_eq!(
        stored.state["market"]["pricebook_references"][REDLINE],
        1_500
    );

    // Restart with the same artifact is idempotent and does not bump revision.
    let revision = stored.revision;
    let restarted = boot_temp(temp.path(), Arc::clone(&store)).await;
    {
        let world = restarted.world.lock().await;
        assert_eq!(world.revision, revision);
        assert_eq!(
            world
                .quote(REDLINE, None)
                .expect("quote")
                .reference_price_cents,
            1_500
        );
    }

    // A changed artifact (new hash) applies on the next boot and persists.
    let mut changed: Value = serde_json::from_slice(&bytes).expect("fixture JSON");
    changed["entries"][0]["median_price_cents"] = 1_600.into();
    changed["entries"][0]["mean_price_cents"] = 1_600.into();
    let changed_bytes = serde_json::to_vec_pretty(&changed).expect("encode");
    fs::write(temp.path().join(PRICEBOOK_FILENAME), &changed_bytes).expect("rewrite");
    let updated = boot_temp(temp.path(), Arc::clone(&store)).await;
    {
        let world = updated.world.lock().await;
        assert_eq!(
            world
                .quote(REDLINE, None)
                .expect("quote")
                .reference_price_cents,
            1_600
        );
        assert_eq!(
            world.applied_pricebook.as_ref().expect("applied").sha256,
            sha256_hex(&changed_bytes)
        );
    }
    // Build a world from the changed artifact too.
    let fresh = boot_temp(temp.path(), Arc::new(MemoryWorldStore::new())).await;
    {
        let world = fresh.world.lock().await;
        assert_eq!(world.market.seeds[REDLINE].seed_price_cents, 1_600);
        assert_eq!(
            world
                .quote(REDLINE, None)
                .expect("quote")
                .reference_price_cents,
            1_600
        );
    }

    // Operator reset reapplies the loaded in-memory PriceBook to the fresh world.
    let reset = send_json(
        &app,
        Method::POST,
        "/api/operator/world/reset",
        &[("Authorization", bearer(OPERATOR_KEY).as_str())],
        Some(serde_json::json!({ "confirm": "RESET", "seed": 77 })),
    )
    .await;
    assert_eq!(reset.status, StatusCode::OK, "{:?}", reset.json);
    {
        let world = state.world.lock().await;
        assert_eq!(world.seed, 77);
        assert_eq!(
            world.applied_pricebook.as_ref().expect("applied").sha256,
            expected_sha
        );
        assert_eq!(world.market.seeds[REDLINE].seed_price_cents, 1_500);
    }
    let _ = create_profile(&app, "After Reset", "standard").await;
}

#[tokio::test]
async fn changed_pricebook_applies_before_pending_restart_recovery() {
    let temp = temp_data_dir(Some(&fixture_bytes()));
    let store = Arc::new(MemoryWorldStore::new());
    let state = boot_temp(temp.path(), Arc::clone(&store)).await;
    let now = server::state::now_ms();
    {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms;
        let base = now.div_euclid(tick_ms) * tick_ms;
        world.world_time_ms = base;
        world.last_clock_real_ms = base;
        let profile = world
            .create_profile("Recovery", domain::Difficulty::Standard, None, base)
            .expect("profile");
        let _ = world
            .select_session(&profile.id, false, base)
            .expect("session");
        let restart_at = base + 12 * tick_ms;
        let _ = world.recover_after_restart_with_budget(restart_at, 0);
        assert!(world.restart_catchup_pending());
    }
    state
        .persist_world()
        .await
        .expect("persist pending recovery");
    drop(state);

    let mut changed: Value = serde_json::from_slice(&fixture_bytes()).expect("fixture");
    changed["entries"][0]["median_price_cents"] = 1_600.into();
    changed["entries"][0]["mean_price_cents"] = 1_600.into();
    let changed_bytes = serde_json::to_vec_pretty(&changed).expect("encode");
    fs::write(temp.path().join(PRICEBOOK_FILENAME), &changed_bytes).expect("rewrite");
    let changed_sha = sha256_hex(&changed_bytes);

    let mut config = test_config(11);
    config.data_dir = temp.path().to_path_buf();
    config.startup_catchup_max_ticks = Some(0);
    let store_dyn: Arc<dyn WorldStore> = store.clone();
    let restarted = bootstrap_with_store(config, store_dyn)
        .await
        .expect("bootstrap with pending recovery and changed artifact");
    restarted.abort_catchup_task().await;
    {
        let world = restarted.world.lock().await;
        assert_eq!(
            world.applied_pricebook.as_ref().expect("applied").sha256,
            changed_sha
        );
        assert_eq!(world.market.seeds[REDLINE].seed_price_cents, 1_600);
    }
    let stored = store.load().await.expect("load").expect("stored snapshot");
    assert_eq!(stored.state["applied_pricebook"]["sha256"], changed_sha);
}

#[tokio::test]
async fn malformed_present_pricebook_fails_bootstrap_closed() {
    for bytes in [b"{}".as_slice(), b"not json".as_slice()] {
        let temp = temp_data_dir(Some(bytes));
        let mut config = test_config(31);
        config.data_dir = temp.path().to_path_buf();
        let err = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
            .await
            .err()
            .expect("malformed pricebook must fail bootstrap");
        assert!(matches!(err, BootstrapError::Domain(_)), "{err:?}");
    }
}

#[tokio::test]
async fn removing_pricebook_file_keeps_persisted_applied_metadata() {
    let temp = temp_data_dir(Some(&fixture_bytes()));
    let store = Arc::new(MemoryWorldStore::new());
    let _ = boot_temp(temp.path(), Arc::clone(&store)).await;
    fs::remove_file(temp.path().join(PRICEBOOK_FILENAME)).expect("remove pricebook");
    let state = boot_temp(temp.path(), Arc::clone(&store)).await;
    let app = build_router(state);
    let response = send_json(&app, Method::GET, "/api/market-data/status", &[], None).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["available"], false);
    assert_eq!(response.json["applied_version"], "1.0.0");
    assert!(response.json["applied_sha256"].is_string());
    assert_eq!(response.json["up_to_date"], false);
    assert_eq!(response.json["coverage"]["total_entries"], 4);
    assert_eq!(response.json["fallback_counts"]["total"], 4_106);
}
