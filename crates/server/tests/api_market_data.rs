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
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::{BootstrapError, bootstrap_with_store, default_data_dir};
use server::pricebook::PRICEBOOK_FILENAME;

const REDLINE: &str = "skin-91a429af4a60_ft_normal";
const RUBY_KARAMBIT: &str = "skin-e9fb2b0e49e8_fn_normal";
const BANANA: &str = "sticker-34_stack";
const ACES_HIGH: &str = "sticker-14_stack";

fn query_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pricebook.json")
}

fn temp_data_dir(pricebook: Option<&[u8]>) -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("tempdir");
    let repo_data = common::curated_data_dir();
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
    assert_eq!(response.json["supply_tier_counts"]["total"], 0);
    assert_eq!(response.json["supply_tier_counts"]["tier_0"], 0);
    assert!(response.json["age_seconds"].is_null());
    assert_eq!(response.json["stale"], false);
    assert_eq!(
        response.json["stale_after_seconds"],
        u64::try_from(engine::market::PRICEBOOK_STALE_AFTER_MS / 1_000).unwrap_or(0)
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
    assert_eq!(response.json["supply_tier_counts"]["tier_0"], 2);
    assert_eq!(response.json["supply_tier_counts"]["tier_1"], 2);
    assert_eq!(response.json["supply_tier_counts"]["tier_2"], 0);
    assert_eq!(response.json["supply_tier_counts"]["tier_3"], 0);
    assert_eq!(response.json["supply_tier_counts"]["tier_4"], 0);
    assert_eq!(response.json["supply_tier_counts"]["tier_5"], 0);
    assert_eq!(response.json["supply_tier_counts"]["total"], 4);
    let age = response.json["age_seconds"].as_i64().expect("age");
    assert!(age >= 0);
    assert_eq!(
        response.json["stale"],
        engine::market::pricebook_is_stale_at(
            "2026-12-22T00:00:00Z",
            response.json["world_time_ms"].as_i64().expect("world time"),
        )
    );

    // Persisted snapshot contains applied version/hash and reference map.
    let stored = store.load().await.expect("load").expect("stored");
    let stored_value = stored.decoded_value().expect("decode stored snapshot");
    assert_eq!(
        stored_value["applied_pricebook"]["pricebook_version"],
        "1.0.0"
    );
    assert_eq!(stored_value["applied_pricebook"]["sha256"], expected_sha);
    assert_eq!(
        stored_value["market"]["pricebook_references"][REDLINE],
        1_500
    );
    assert_eq!(
        stored_value["market"]["supply_tiers"][REDLINE], 1,
        "quantity 5 maps to tier 1"
    );
    assert_eq!(
        stored_value["market"]["supply_tiers"][BANANA], 0,
        "quantity 0 maps to tier 0"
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
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot")["applied_pricebook"]["sha256"],
        changed_sha
    );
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

async fn indicative_confidence(app: &axum::Router) -> String {
    let detail = send_json(
        app,
        Method::GET,
        &format!("/api/market/items/{REDLINE}"),
        &[],
        None,
    )
    .await;
    assert_eq!(detail.status, StatusCode::OK);
    detail.json["indicative_book"]["confidence"]
        .as_str()
        .expect("confidence")
        .to_string()
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn indicative_and_status_agree_on_game_time_staleness_across_idle_speed_and_restart() {
    let temp = temp_data_dir(Some(&fixture_bytes()));
    let store = Arc::new(MemoryWorldStore::new());
    let state = boot_temp(temp.path(), Arc::clone(&store)).await;
    let app = build_router(state.clone());
    let fetched_ms =
        domain::pricebook::parse_utc_rfc3339_seconds("2026-12-22T00:00:00Z").expect("ts") * 1_000;
    let threshold = engine::market::PRICEBOOK_STALE_AFTER_MS;
    let stale_after_seconds = u64::try_from(threshold / 1_000).unwrap_or(0);

    // Fresh game-time age below the 7-day threshold.
    {
        let mut world = state.world.lock().await;
        world.world_time_ms = fetched_ms + 3_600_000;
        world.last_clock_real_ms = server::state::now_ms();
    }
    assert_eq!(indicative_confidence(&app).await, "live");
    let status = send_json(&app, Method::GET, "/api/market-data/status", &[], None).await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["world_time_ms"], fetched_ms + 3_600_000);
    assert_eq!(status.json["age_seconds"], 3_600);
    assert_eq!(status.json["stale"], false);
    assert_eq!(status.json["stale_after_seconds"], stale_after_seconds);

    // Wall-clock idle time (30 days) must not project the status clock:
    // stored game time exactly at the threshold is still not stale.
    {
        let mut world = state.world.lock().await;
        world.world_time_ms = fetched_ms + threshold;
        world.last_clock_real_ms = server::state::now_ms() - 30 * 24 * 60 * 60 * 1_000;
    }
    assert_eq!(indicative_confidence(&app).await, "live");
    let status = send_json(&app, Method::GET, "/api/market-data/status", &[], None).await;
    assert_eq!(status.json["world_time_ms"], fetched_ms + threshold);
    assert_eq!(status.json["age_seconds"], stale_after_seconds);
    assert_eq!(status.json["stale"], false);

    // Active x1000 session with stored game time just past the threshold:
    // both surfaces report stale against the same deterministic game clock.
    let now = server::state::now_ms();
    {
        let mut world = state.world.lock().await;
        world.last_clock_real_ms = now;
        world.world_time_ms = fetched_ms + threshold;
        let profile = world
            .create_profile("Game Time", domain::enums::Difficulty::Standard, None, now)
            .expect("profile");
        let _ = world
            .select_session(&profile.id, false, now)
            .expect("session");
        world.world_time_ms = fetched_ms + threshold + 1_000;
        world.last_clock_real_ms = now;
        if let Some(session) = world.active_session.as_mut() {
            session.speed = 1_000;
        }
    }
    assert_eq!(indicative_confidence(&app).await, "stale");
    let detail = send_json(
        &app,
        Method::GET,
        &format!("/api/market/items/{REDLINE}"),
        &[],
        None,
    )
    .await;
    let status = send_json(&app, Method::GET, "/api/market-data/status", &[], None).await;
    assert_eq!(status.json["world_time_ms"], fetched_ms + threshold + 1_000);
    assert_eq!(status.json["world_time_ms"], detail.json["world_time_ms"]);
    assert_eq!(status.json["age_seconds"], stale_after_seconds + 1);
    assert_eq!(status.json["stale"], true);
    assert_eq!(status.json["world_time_ms"], detail.json["world_time_ms"]);

    // Restart keeps the same deterministic game-time verdict.
    {
        let mut world = state.world.lock().await;
        world.active_session = None;
        world.speed = 1;
    }
    state.persist_world().await.expect("persist stale state");
    drop(app);
    drop(state);
    let restarted = boot_temp(temp.path(), Arc::clone(&store)).await;
    let app2 = build_router(restarted.clone());
    assert_eq!(indicative_confidence(&app2).await, "stale");
    let status = send_json(&app2, Method::GET, "/api/market-data/status", &[], None).await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["world_time_ms"], fetched_ms + threshold + 1_000);
    assert_eq!(status.json["age_seconds"], stale_after_seconds + 1);
    assert_eq!(status.json["stale"], true);
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn full_production_catalog_and_pricebook_bootstrap_status_and_snapshot() {
    let mut config = test_config(41);
    config.data_dir = default_data_dir();
    let store = Arc::new(MemoryWorldStore::new());
    let store_dyn: Arc<dyn WorldStore> = Arc::clone(&store) as Arc<dyn WorldStore>;
    let state = bootstrap_with_store(config, store_dyn)
        .await
        .expect("full production data and pricebook bootstrap");
    let app = build_router(state.clone());

    let health = send_json(&app, Method::GET, "/api/health", &[], None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json["catalog_counts"]["categories"], 17);
    assert_eq!(health.json["catalog_counts"]["rarities"], 19);
    assert_eq!(health.json["catalog_counts"]["collections"], 110);
    assert_eq!(health.json["catalog_counts"]["base_items"], 17_969);
    assert_eq!(health.json["catalog_counts"]["skus"], 38_330);
    assert_eq!(health.json["catalog_counts"]["containers"], 473);

    let bootstrap = send_json(&app, Method::GET, "/api/bootstrap", &[], None).await;
    assert_eq!(bootstrap.status, StatusCode::OK);
    assert_eq!(bootstrap.json["catalog_counts"]["base_items"], 17_969);
    assert_eq!(bootstrap.json["catalog_counts"]["skus"], 38_330);
    assert_eq!(
        bootstrap.json["categories"].as_array().map(Vec::len),
        Some(17)
    );

    let facets = send_json(&app, Method::GET, "/api/market/facets", &[], None).await;
    assert_eq!(facets.status, StatusCode::OK);
    assert_eq!(facets.json["total_skus"], 36_763);
    assert_eq!(facets.json["categories"].as_array().map(Vec::len), Some(17));
    assert_eq!(facets.json["rarities"].as_array().map(Vec::len), Some(19));
    assert_eq!(
        facets.json["collections"].as_array().map(Vec::len),
        Some(110)
    );

    let market_items = send_json(
        &app,
        Method::GET,
        "/api/market/items?per_page=2&sort=price_to_steam_asc",
        &[],
        None,
    )
    .await;
    assert_eq!(market_items.status, StatusCode::OK);
    assert_eq!(market_items.json["total"], 36_763);
    assert_eq!(market_items.json["total_pages"], 18_382);
    assert_eq!(market_items.json["items"].as_array().map(Vec::len), Some(2));

    let vault_items = send_json(
        &app,
        Method::GET,
        "/api/vault/items?per_page=2&sort=price_to_steam_asc",
        &[],
        None,
    )
    .await;
    assert_eq!(vault_items.status, StatusCode::OK);
    assert_eq!(vault_items.json["total"], 36_802);
    assert_eq!(vault_items.json["total_pages"], 18_401);
    assert_eq!(vault_items.json["items"].as_array().map(Vec::len), Some(2));

    let screener = send_json(&app, Method::GET, "/api/screener", &[], None).await;
    assert_eq!(screener.status, StatusCode::OK);
    assert_eq!(screener.json["total"], 36_763);
    assert_eq!(screener.json["market_count"], 36_763);
    assert_eq!(screener.json["consensus_count"], 36_763);

    // Collectibles and souvenir-only stickers are excluded from Market/Vault/
    // analyst reads and direct detail routes return 404 (keys remain Vault-visible).
    let hidden_sku = {
        let catalog = &state.catalog;
        catalog
            .skus
            .iter()
            .find(|sku| {
                catalog
                    .base_item(&sku.base_id)
                    .is_some_and(|base| base.kind.as_deref() == Some("service_medal"))
            })
            .expect("hidden service_medal SKU")
            .id
            .clone()
    };
    for uri in [
        format!("/api/vault/items/{hidden_sku}"),
        format!("/api/market/items/{hidden_sku}"),
        format!("/api/analyst/consensus?sku={hidden_sku}"),
    ] {
        let hidden = send_json(&app, Method::GET, &uri, &[], None).await;
        assert_eq!(hidden.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(hidden.json["error"]["code"], "sku_not_found", "{uri}");
    }
    for uri in [
        format!("/api/vault/items?search={hidden_sku}&per_page=10"),
        format!("/api/market/items?search={hidden_sku}&per_page=10"),
        format!("/api/vault/intake?skus={hidden_sku}"),
        format!("/api/screener?search={hidden_sku}"),
    ] {
        let hidden = send_json(&app, Method::GET, &uri, &[], None).await;
        assert_eq!(hidden.status, StatusCode::OK, "{uri}");
        assert_eq!(hidden.json["total"], 0, "{uri}");
    }
    let souvenir_sku = {
        let catalog = &state.catalog;
        catalog
            .skus
            .iter()
            .find(|sku| {
                catalog
                    .base_item(&sku.base_id)
                    .is_some_and(|base| base.souvenir_only)
            })
            .expect("souvenir-only sticker SKU")
            .id
            .clone()
    };
    for uri in [
        format!("/api/vault/items/{souvenir_sku}"),
        format!("/api/market/items/{souvenir_sku}"),
        format!("/api/analyst/consensus?sku={souvenir_sku}"),
    ] {
        let hidden = send_json(&app, Method::GET, &uri, &[], None).await;
        assert_eq!(hidden.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(hidden.json["error"]["code"], "sku_not_found", "{uri}");
    }
    for uri in [
        format!("/api/vault/items?search={souvenir_sku}&per_page=10"),
        format!("/api/market/items?search={souvenir_sku}&per_page=10"),
        format!("/api/vault/intake?skus={souvenir_sku}"),
        format!("/api/screener?search={souvenir_sku}"),
    ] {
        let hidden = send_json(&app, Method::GET, &uri, &[], None).await;
        assert_eq!(hidden.status, StatusCode::OK, "{uri}");
        assert_eq!(hidden.json["total"], 0, "{uri}");
    }
    assert_eq!(screener.json["page"], 1);
    assert_eq!(screener.json["per_page"], 50);
    assert_eq!(screener.json["total_pages"], 736);
    assert_eq!(screener.json["items"].as_array().map(Vec::len), Some(50));
    assert_eq!(screener.json["screens"], json!([]));
    let screener_row = &screener.json["items"][0];
    assert!(screener_row["sku"].is_string());
    assert!(screener_row["name"].is_string());
    assert!(screener_row["image"].is_string());
    assert!(screener_row["category"].is_string());
    assert!(screener_row["price_cents"].as_i64().unwrap_or(0) > 0);
    assert!(screener_row["reference_price_cents"].as_i64().unwrap_or(0) > 0);
    assert!(screener_row["fvm_cents"].as_i64().unwrap_or(0) > 0);
    assert!(screener_row["confidence_bps"].as_i64().is_some());
    assert!(screener_row["intake_state"].is_string());
    assert!(screener_row["demand_label"].is_string());
    assert!(screener_row.get("best_ask_cents").is_none());

    let keys_conditions = json!([
        {"field": "category", "op": "eq", "value": "keys"}
    ]);
    let keys_query = format!(
        "conditions={}&per_page=100",
        query_encode(&serde_json::to_string(&keys_conditions).expect("conditions"))
    );
    let keys = send_json(
        &app,
        Method::GET,
        &format!("/api/screener?{keys_query}"),
        &[],
        None,
    )
    .await;
    assert_eq!(keys.status, StatusCode::OK);
    let keys_total = keys.json["total"].as_u64().expect("keys total");
    assert_eq!(
        keys_total, 0,
        "non-tradable keys are excluded from screener rows"
    );
    assert_eq!(keys.json["items"], json!([]));
    let screens = json!([
        {
            "id": "keys_alert",
            "logic": "and",
            "conditions": keys_conditions,
            "include_skus": true
        }
    ]);
    let screens_query = format!(
        "screens={}&per_page=5",
        query_encode(&serde_json::to_string(&screens).expect("screens"))
    );
    let screen_response = send_json(
        &app,
        Method::GET,
        &format!("/api/screener?{screens_query}"),
        &[],
        None,
    )
    .await;
    assert_eq!(screen_response.status, StatusCode::OK);
    assert_eq!(screen_response.json["screens"][0]["id"], "keys_alert");
    assert_eq!(screen_response.json["screens"][0]["total"], keys_total);
    let screen_skus = screen_response.json["screens"][0]["skus"]
        .as_array()
        .expect("screen skus");
    assert_eq!(
        u64::try_from(screen_skus.len()).unwrap_or(u64::MAX),
        keys_total
    );
    assert_eq!(
        screen_skus.first(),
        keys.json["items"]
            .as_array()
            .and_then(|items| items.first())
            .and_then(|row| row.get("sku"))
    );
    let keys_etag = keys
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("keys etag")
        .to_string();
    let keys_304 = send_json(
        &app,
        Method::GET,
        &format!("/api/screener?{keys_query}"),
        &[("If-None-Match", &keys_etag)],
        None,
    )
    .await;
    assert_eq!(keys_304.status, StatusCode::NOT_MODIFIED);
    assert!(keys_304.json.is_null());

    let response = send_json(&app, Method::GET, "/api/market-data/status", &[], None).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.json["available"], true);
    assert_eq!(response.json["loaded_version"], "1.0.0");
    assert_eq!(response.json["applied_version"], "1.0.0");
    assert_eq!(response.json["up_to_date"], true);
    assert_eq!(
        response.json["loaded_sha256"],
        response.json["applied_sha256"]
    );
    assert_eq!(
        response.json["loaded_sha256"].as_str().map(str::len),
        Some(64)
    );
    assert_eq!(response.json["coverage"]["total_entries"], 38_021);
    assert_eq!(response.json["coverage"]["live_listing"], 24_989);
    assert_eq!(response.json["coverage"]["suggested_only"], 12_870);
    assert_eq!(response.json["coverage"]["unavailable"], 162);
    assert_eq!(response.json["entry_counts"]["total"], 38_021);
    assert_eq!(response.json["entry_counts"]["catalog_skus"], 38_330);
    assert_eq!(response.json["entry_counts"]["mapped_skus"], 36_671);
    assert_eq!(response.json["entry_counts"]["resolved_entries"], 32_059);
    assert_eq!(response.json["entry_counts"]["applied_live"], 24_372);
    assert_eq!(
        response.json["fallback_counts"]["missing_market_hash_name"],
        1_659
    );
    assert_eq!(response.json["fallback_counts"]["missing_entry"], 4_612);
    assert_eq!(response.json["fallback_counts"]["suggested_only"], 7_526);
    assert_eq!(response.json["fallback_counts"]["unavailable"], 161);
    assert_eq!(response.json["fallback_counts"]["invalid_reference"], 0);
    assert_eq!(response.json["fallback_counts"]["total"], 13_958);
    assert_eq!(
        response.json["confidence_counts"]["pricebook_live_median"],
        24_372
    );
    assert_eq!(
        response.json["confidence_counts"]["catalog_heuristic_fallback"],
        13_958
    );
    assert_eq!(response.json["supply_tier_counts"]["tier_0"], 7_687);
    assert_eq!(response.json["supply_tier_counts"]["tier_1"], 8_058);
    assert_eq!(response.json["supply_tier_counts"]["tier_2"], 6_953);
    assert_eq!(response.json["supply_tier_counts"]["tier_3"], 5_580);
    assert_eq!(response.json["supply_tier_counts"]["tier_4"], 2_282);
    assert_eq!(response.json["supply_tier_counts"]["tier_5"], 1_499);
    assert_eq!(response.json["supply_tier_counts"]["total"], 32_059);

    {
        let world = state.world.lock().await;
        assert!(world.vault_virtual_stock_enabled());
        assert!(world.vault.skus.len() < 128);
        assert!(world.vault.stock_units.len() < 128);
        assert_eq!(world.market.supply_tiers.len(), 32_059);
        assert_eq!(
            world
                .applied_pricebook
                .as_ref()
                .expect("applied")
                .supply_tier_counts,
            [7_687, 8_058, 6_953, 5_580, 2_282, 1_499]
        );
        let statuses = world.vault_all_category_statuses();
        assert!(
            statuses.values().all(|s| !s.at_cap),
            "full-catalog categories at cap at init: {:?}",
            statuses
                .iter()
                .filter(|(_, s)| s.at_cap)
                .map(|(k, s)| (
                    k.clone(),
                    s.units,
                    s.max_units,
                    s.fvm_cents,
                    s.max_fvm_cents
                ))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            world.market.seeds["skin-91a429af4a60_ft_normal"].seed_price_cents,
            5_030
        );
        assert_eq!(
            world.market.seeds["skin-e9fb2b0e49e8_fn_normal"].seed_price_cents,
            749_722
        );
        assert_eq!(world.market.seeds["sticker-34_stack"].seed_price_cents, 85);
        assert_eq!(
            world
                .quote("skin-91a429af4a60_ft_normal", None)
                .expect("quote")
                .reference_price_cents,
            5_030
        );
    }

    let stored = store
        .load()
        .await
        .expect("load")
        .expect("stored full snapshot");
    let stored_value = stored.decoded_value().expect("decode stored snapshot");
    let encoded = &stored.state;
    assert!(
        stored_value["market"]["supply_tiers"].is_object(),
        "supply tier metadata persisted"
    );
    eprintln!(
        "full production PriceBook snapshot_uncompressed_bytes={} snapshot_stored_bytes={} supply_tiers={}",
        stored.uncompressed_bytes,
        encoded.len(),
        stored_value["market"]["supply_tiers"]
            .as_object()
            .map_or(0, serde_json::Map::len)
    );
    assert!(
        encoded.len() < 32 * 1024 * 1024,
        "full compressed snapshot must stay below 32 MB, got {}",
        encoded.len()
    );

    // Restart hydrates the full snapshot with the unchanged PriceBook artifact.
    let revision = stored.revision;
    let applied_sha = stored_value["applied_pricebook"]["sha256"]
        .as_str()
        .expect("applied sha")
        .to_string();
    let mut restart_config = test_config(41);
    restart_config.data_dir = default_data_dir();
    let restart_store: Arc<dyn WorldStore> = Arc::clone(&store) as Arc<dyn WorldStore>;
    let restarted = bootstrap_with_store(restart_config, restart_store)
        .await
        .expect("full production snapshot hydration");
    {
        let world = restarted.world.lock().await;
        assert_eq!(world.revision, revision);
        assert_eq!(
            world.applied_pricebook.as_ref().expect("applied").sha256,
            applied_sha
        );
        assert!(world.vault_virtual_stock_enabled());
        assert!(world.vault.skus.len() < 128);
        assert_eq!(world.market.supply_tiers.len(), 32_059);
        assert!(
            world
                .vault_all_category_statuses()
                .values()
                .all(|s| !s.at_cap)
        );
        assert_eq!(
            world
                .quote("skin-91a429af4a60_ft_normal", None)
                .expect("quote")
                .reference_price_cents,
            5_030
        );
    }
}
