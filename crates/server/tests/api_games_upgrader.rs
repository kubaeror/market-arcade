//! Phase-B Upgrader HTTP tests: public/session target search, read-only
//! preview business errors, idempotent execute/replay/restart behavior,
//! structured error parity and docs route rows.
#![allow(clippy::too_many_lines)]

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use common::{
    create_profile, send_json, session_cookie, test_app, test_app_full, test_config_full,
};
use domain::enums::LockKind;
use domain::rng::StreamRng;
use engine::world::World;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;
use tower::ServiceExt;

const STAKE_STACK: &str = "sticker-34_stack";
const STACK_LOCKED: &str = "patch-4562_stack";
const STACK_PROMO: &str = "keychain-6_stack";
const TARGET_WIN: &str = "keychain-5_stack";
const TARGET_OTHER: &str = "agent-4619_stack";
const TARGET_CHEAP: &str = "music_kit-29_stack";
const TARGET_LOW: &str = "sticker-103_stack";
const TARGET_VANILLA: &str = "skin-vanilla-weapon_bayonet_normal";
const KEY: &str = "key-1385_stack";

struct RawResponse {
    status: StatusCode,
    headers: HeaderMap,
    bytes: Vec<u8>,
}

impl RawResponse {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

async fn request_raw(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> RawResponse {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("request builds"),
        None => builder.body(Body::empty()).expect("request builds"),
    };
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes()
        .to_vec();
    RawResponse {
        status,
        headers,
        bytes,
    }
}

async fn full_app_with_store(seed: u64, store: Arc<MemoryWorldStore>) -> (Router, AppState) {
    let fresh = store.peek().await.is_none();
    let state = bootstrap_with_store(test_config_full(seed), store)
        .await
        .expect("bootstrap full app");
    if fresh {
        common::align_fresh_world_clock(&state).await;
    }
    let router = build_router(state.clone());
    (router, state)
}

async fn world_snapshot(state: &AppState) -> Value {
    let world = state.world.lock().await;
    serde_json::to_value(&*world).expect("world snapshot")
}

fn set_reference(world: &mut World, sku: &str, cents: i64) {
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), cents);
}

fn mint_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    qty: u64,
    basis: i64,
    unlock_at_ms: Option<i64>,
) -> String {
    let lock_kind = unlock_at_ms.map(|_| LockKind::Reward);
    world
        .mint_stack(profile, sku, qty, basis, "market", unlock_at_ms, lock_kind)
        .expect("mint stack")
}

fn find_seed_for_win(serial: u64, chance_bps: i64) -> u64 {
    for seed in 0..=2_000_000_u64 {
        let mut rng = StreamRng::derive(seed, "games_upgrade", serial);
        let roll = i64::try_from(rng.below(10_000)).expect("roll fits i64");
        if roll < chance_bps {
            return seed;
        }
    }
    panic!("no seed found for guaranteed first-step win");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn upgrader_targets_post_public_and_session_favorites_presets() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = full_app_with_store(301, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Target Searcher", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let patch = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "favorite-target"),
        ],
        Some(json!({ "favorite_target_skus": [TARGET_WIN] })),
    )
    .await;
    assert_eq!(patch.status, StatusCode::OK, "{:?}", patch.json);
    assert_eq!(patch.json["favorite_target_skus"], json!([TARGET_WIN]));

    let snapshot_before = world_snapshot(&state).await;
    let uri = "/api/games/upgrader/targets";

    // Public first request exercises the bounded expected-premium cache on
    // full data and must complete within the test timeout (no hang/timeout).
    let public_raw = tokio::time::timeout(
        Duration::from_secs(60),
        request_raw(&app, Method::POST, uri, &[], Some(r#"{"limit":5}"#)),
    )
    .await
    .expect("full-data target search completes within timeout");
    assert_eq!(public_raw.status, StatusCode::OK, "{:?}", public_raw.json());
    assert_eq!(
        public_raw.header("etag"),
        None,
        "targets POST must not be cached"
    );
    assert_eq!(public_raw.header("cache-control"), None);
    let public = public_raw.json();
    assert!(public["revision"].is_u64());
    assert!(public["world_time_ms"].is_i64());
    let items = public["items"].as_array().expect("items");
    assert_eq!(items.len(), 5);
    assert!(public["total"].as_u64().unwrap_or(0) > 1_000);
    assert_eq!(public["next_cursor"], json!("o:5"));
    for item in items {
        for key in [
            "sku",
            "name",
            "category",
            "rarity",
            "image",
            "stackable",
            "expected_value_cents",
            "advisory_chance_bps",
            "favorite",
        ] {
            assert!(
                item.get(key).is_some(),
                "target item missing `{key}`: {item}"
            );
        }
        assert_eq!(item["favorite"], json!(false));
        assert!(item["expected_value_cents"].as_i64().unwrap_or(0) > 0);
        assert_eq!(item["advisory_chance_bps"], Value::Null);
        assert!(!matches!(
            item["category"].as_str(),
            Some("cases_capsules" | "keys")
        ));
    }

    let (cache_len, computes) = {
        let world = state.world.lock().await;
        (
            world.games_catalog.expected_premium_cache_len(),
            world.games_catalog.expected_premium_cache_computes(),
        )
    };
    let sku_count = {
        let world = state.world.lock().await;
        world.catalog.skus.len()
    };
    assert!(computes > 0);
    assert!(cache_len > 0);
    assert!(cache_len <= sku_count);
    assert!(computes <= u64::try_from(cache_len).unwrap_or(u64::MAX));

    // Preset request sorts by advisory values (50/50 active chance) and reuses
    // the bounded cache without recomputing expected premiums.
    let preset_raw = request_raw(
        &app,
        Method::POST,
        uri,
        &[],
        Some(r#"{"preset":"fifty_fifty","stake_value_cents":100000,"limit":50}"#),
    )
    .await;
    assert_eq!(preset_raw.status, StatusCode::OK, "{:?}", preset_raw.json());
    assert_eq!(preset_raw.header("etag"), None);
    assert_eq!(preset_raw.header("cache-control"), None);
    let preset = preset_raw.json();
    let preset_items = preset["items"].as_array().expect("preset items");
    assert_eq!(preset_items.len(), 50);
    let mut previous_delta = 0_i64;
    for item in preset_items {
        let chance = item["advisory_chance_bps"]
            .as_i64()
            .expect("advisory chance present");
        let delta = (chance - 5_000).abs();
        assert!(
            delta >= previous_delta,
            "50/50 preset must sort by distance from 5000 bps: {chance} after {previous_delta}"
        );
        previous_delta = delta;
        assert_eq!(item["favorite"], json!(false));
    }
    {
        let world = state.world.lock().await;
        assert_eq!(world.games_catalog.expected_premium_cache_len(), cache_len);
        assert_eq!(
            world.games_catalog.expected_premium_cache_computes(),
            computes,
            "cached full-data target search must not recompute premiums"
        );
    }

    // Anonymous favorites_only is unauthorized.
    let anonymous_favorites = send_json(
        &app,
        Method::POST,
        uri,
        &[],
        Some(json!({ "favorites_only": true })),
    )
    .await;
    assert_eq!(
        anonymous_favorites.status,
        StatusCode::UNAUTHORIZED,
        "{:?}",
        anonymous_favorites.json
    );
    assert_eq!(anonymous_favorites.json["error"]["code"], "unauthorized");

    // Session search merges only the active profile's favorite target SKUs.
    let session_target = send_json(
        &app,
        Method::POST,
        uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({ "q": TARGET_WIN })),
    )
    .await;
    assert_eq!(
        session_target.status,
        StatusCode::OK,
        "{:?}",
        session_target.json
    );
    let favorite_rows = session_target.json["items"].as_array().expect("items");
    assert!(!favorite_rows.is_empty());
    let favored = favorite_rows
        .iter()
        .find(|item| item["sku"] == json!(TARGET_WIN))
        .expect("favorite target row");
    assert_eq!(favored["favorite"], json!(true));
    assert!(session_target.headers.get("etag").is_none());

    let favorites_only = send_json(
        &app,
        Method::POST,
        uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({ "favorites_only": true, "q": TARGET_WIN })),
    )
    .await;
    assert_eq!(favorites_only.status, StatusCode::OK);
    let only_rows = favorites_only.json["items"].as_array().expect("items");
    assert_eq!(favorites_only.json["total"], json!(only_rows.len()));
    assert!(
        only_rows
            .iter()
            .all(|item| item["favorite"] == json!(true) && item["sku"] == json!(TARGET_WIN))
    );

    // Same public query remains anonymous (favorite false) even while a
    // session exists elsewhere.
    let public_again = send_json(
        &app,
        Method::POST,
        uri,
        &[],
        Some(json!({ "q": TARGET_WIN })),
    )
    .await;
    assert_eq!(public_again.status, StatusCode::OK);
    assert_eq!(public_again.json["items"][0]["favorite"], json!(false));

    // Invalid filters/bodies: engine bounds are 400 invalid_game_request;
    // serde wrong enum/unknown fields are 422 invalid_request.
    for (body, expected_status, expected_code) in [
        (
            json!({ "limit": 0 }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            json!({ "limit": 51 }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            json!({ "cursor": "bad" }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            json!({ "preset": "x2" }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            json!({ "preset": "x3", "stake_value_cents": 1000 }),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        ),
        (
            json!({ "bogus": true }),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        ),
    ] {
        let response = send_json(&app, Method::POST, uri, &[], Some(body.clone())).await;
        assert_eq!(
            response.status, expected_status,
            "body {body}: {:?}",
            response.json
        );
        assert_eq!(
            response.json["error"]["code"], expected_code,
            "body {body}: {:?}",
            response.json
        );
    }

    assert_eq!(
        world_snapshot(&state).await,
        snapshot_before,
        "target search and rejected requests must not mutate world state"
    );

    // Curated world without an artifact fails closed with 503.
    let (curated, _curated_state) = test_app(302).await;
    let unavailable = send_json(
        &curated,
        Method::POST,
        uri,
        &[],
        Some(json!({ "limit": 5 })),
    )
    .await;
    assert_eq!(unavailable.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(unavailable.json["error"]["code"], "games_unavailable");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn upgrader_preview_business_invalid_returns_200_valid_false_and_no_mutation() {
    let (app, state) = test_app_full(303).await;
    let profile_id = create_profile(&app, "Preview Tester", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    {
        let mut world = state.world.lock().await;
        set_reference(&mut world, STAKE_STACK, 10_000);
        set_reference(&mut world, TARGET_WIN, 20_000);
        set_reference(&mut world, TARGET_CHEAP, 10_000);
        set_reference(&mut world, TARGET_LOW, 1_000_000_000);
        set_reference(&mut world, STACK_LOCKED, 10_000);
        set_reference(&mut world, STACK_PROMO, 10_000);
        let now = world.world_time_ms;
        let _good = mint_stack(&mut world, &profile_id, STAKE_STACK, 1, 500, None);
        let _locked = mint_stack(
            &mut world,
            &profile_id,
            STACK_LOCKED,
            1,
            500,
            Some(now + 100_000),
        );
        let promo = mint_stack(&mut world, &profile_id, STACK_PROMO, 1, 500, None);
        world
            .inventory
            .stacks
            .get_mut(&promo)
            .expect("promo stack")
            .promo_purchase = true;
        let _key = mint_stack(&mut world, &profile_id, KEY, 1, 100, None);
    }

    let preview_uri = "/api/games/upgrader/preview";

    // A valid request previews successfully without mutation.
    let valid_body = json!({
        "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
        "target_sku": TARGET_WIN
    });
    let snapshot_before = world_snapshot(&state).await;
    let valid = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(valid_body.clone()),
    )
    .await;
    assert_eq!(valid.status, StatusCode::OK, "{:?}", valid.json);
    assert_eq!(valid.json["valid"], json!(true));
    assert_eq!(valid.json["errors"], json!([]));
    assert_eq!(
        valid.json["preview"]["steps"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(valid.json["preview"]["stake_value_cents"], json!(10_000));
    assert_eq!(
        valid.json["preview"]["steps"][0]["chance_bps"],
        json!(4_750)
    );

    let invalid_cases = [
        (
            "locked",
            json!({
                "stacks": [{ "sku": STACK_LOCKED, "qty": 1 }],
                "target_sku": TARGET_WIN
            }),
            "upgrade_item_unavailable",
        ),
        (
            "promo",
            json!({
                "stacks": [{ "sku": STACK_PROMO, "qty": 1 }],
                "target_sku": TARGET_WIN
            }),
            "upgrade_item_unavailable",
        ),
        (
            "too_many",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 21 }],
                "target_sku": TARGET_WIN
            }),
            "upgrade_too_many_items",
        ),
        (
            "cheap",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
                "target_sku": TARGET_CHEAP
            }),
            "upgrade_target_too_cheap",
        ),
        (
            "low",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
                "target_sku": TARGET_LOW
            }),
            "upgrade_chance_too_low",
        ),
        (
            "vanilla",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
                "target_sku": TARGET_VANILLA
            }),
            "upgrade_target_invalid",
        ),
        (
            "invalid_plan",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }]
            }),
            "invalid_upgrade_plan",
        ),
        (
            "non_tradable_stake",
            json!({
                "stacks": [{ "sku": KEY, "qty": 1 }],
                "target_sku": TARGET_WIN
            }),
            "item_not_tradable",
        ),
        (
            "non_tradable_target",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
                "target_sku": KEY
            }),
            "item_not_tradable",
        ),
    ];
    for (label, body, expected_code) in invalid_cases {
        let response = send_json(
            &app,
            Method::POST,
            preview_uri,
            &[("Cookie", cookie.as_str())],
            Some(body),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{label}: {:?}",
            response.json
        );
        assert_eq!(response.json["valid"], json!(false), "{label}");
        assert!(response.json.get("preview").is_none(), "{label}");
        let errors = response.json["errors"]
            .as_array()
            .unwrap_or_else(|| panic!("{label}: errors array"));
        assert!(!errors.is_empty(), "{label}");
        assert_eq!(
            errors[0]["code"],
            json!(expected_code),
            "{label}: {errors:?}"
        );
        assert!(errors[0]["message"].is_string(), "{label}");
    }

    // Missing session is 401.
    let no_session = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[],
        Some(valid_body.clone()),
    )
    .await;
    assert_eq!(no_session.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_session.json["error"]["code"], "unauthorized");

    // Malformed JSON is 400 invalid_request; unknown fields including
    // stop_on_win are 422 invalid_request (never invalid_upgrade_plan).
    let malformed = request_raw(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some("{"),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.json()["error"]["code"], "invalid_request");

    for body in [
        json!({
            "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
            "target_sku": TARGET_WIN,
            "stop_on_win": true
        }),
        json!({
            "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
            "steps": [{ "target_sku": TARGET_WIN, "stop": true }]
        }),
    ] {
        let rejected = send_json(
            &app,
            Method::POST,
            preview_uri,
            &[("Cookie", cookie.as_str())],
            Some(body),
        )
        .await;
        assert_eq!(
            rejected.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{:?}",
            rejected.json
        );
        assert_eq!(rejected.json["error"]["code"], "invalid_request");
    }

    assert_eq!(
        world_snapshot(&state).await,
        snapshot_before,
        "preview success, business errors and rejected bodies must not mutate"
    );

    // Curated world without an artifact fails closed with 503.
    let (curated, _curated_state) = test_app(304).await;
    let curated_profile = create_profile(&curated, "Curated Preview", "standard").await;
    let (curated_cookie, _) = common::select_profile(&curated, &curated_profile, false).await;
    let unavailable = send_json(
        &curated,
        Method::POST,
        preview_uri,
        &[("Cookie", curated_cookie.as_str())],
        Some(valid_body),
    )
    .await;
    assert_eq!(unavailable.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(unavailable.json["error"]["code"], "games_unavailable");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn upgrader_execute_requires_key_replays_after_restart_and_errors_structured() {
    let chance_bps = 4_750;
    let seed = find_seed_for_win(1, chance_bps);
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Execute Tester", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let stake_id = {
        let mut world = state.world.lock().await;
        set_reference(&mut world, STAKE_STACK, 10_000);
        set_reference(&mut world, TARGET_WIN, 20_000);
        set_reference(&mut world, TARGET_OTHER, 20_000);
        set_reference(&mut world, TARGET_CHEAP, 10_000);
        set_reference(&mut world, TARGET_LOW, 1_000_000_000);
        let _key_stack = mint_stack(&mut world, &profile_id, KEY, 2, 100, None);
        mint_stack(&mut world, &profile_id, STAKE_STACK, 5, 5_000, None)
    };

    let execute_uri = "/api/games/upgrader/execute";
    let valid_body = json!({
        "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
        "target_sku": TARGET_WIN
    });
    let valid_text = valid_body.to_string();

    // Missing key, invalid key chars, missing session.
    let missing_key = send_json(
        &app,
        Method::POST,
        execute_uri,
        &[("Cookie", cookie.as_str())],
        Some(valid_body.clone()),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");

    let invalid_key = send_json(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "bad key"),
        ],
        Some(valid_body.clone()),
    )
    .await;
    assert_eq!(invalid_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_key.json["error"]["code"], "invalid_request");

    let no_cookie = send_json(
        &app,
        Method::POST,
        execute_uri,
        &[("X-Idempotency-Key", "no-session")],
        Some(valid_body.clone()),
    )
    .await;
    assert_eq!(no_cookie.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_cookie.json["error"]["code"], "unauthorized");

    // Unknown fields including stop_on_win are 422 invalid_request.
    for body in [
        json!({
            "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
            "target_sku": TARGET_WIN,
            "stop_on_win": true
        }),
        json!({
            "stacks": [{ "sku": STAKE_STACK, "qty": 1, "extra": true }],
            "target_sku": TARGET_WIN
        }),
    ] {
        let rejected = send_json(
            &app,
            Method::POST,
            execute_uri,
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", "rejected-body"),
            ],
            Some(body),
        )
        .await;
        assert_eq!(
            rejected.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{:?}",
            rejected.json
        );
        assert_eq!(rejected.json["error"]["code"], "invalid_request");
    }

    let snapshot_before_first = world_snapshot(&state).await;
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "upg-exec-1"),
    ];
    let first = request_raw(&app, Method::POST, execute_uri, &headers, Some(&valid_text)).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    let result = first.json();
    assert_eq!(result["record_id"], json!("game_000001"));
    assert_eq!(result["serial"], json!(1));
    assert_eq!(result["won"], json!(true));
    assert_eq!(result["terminal_step"], json!(1));
    assert_eq!(result["stake_value_cents"], json!(10_000));
    assert_eq!(result["consumed_basis_cents"], json!(1_000));
    assert_eq!(result["expected_basis_cents"], json!(1_000));
    assert_eq!(result["steps"].as_array().map(Vec::len), Some(1));
    assert_eq!(result["steps"][0]["chance_bps"], json!(chance_bps));
    assert!(result["steps"][0]["roll_bps"].as_i64().unwrap_or(i64::MAX) < chance_bps);
    let delivered = &result["delivered"];
    assert_eq!(delivered["sku"], json!(TARGET_WIN));
    assert_eq!(delivered["estimated_value_cents"], json!(20_000));
    assert_eq!(
        result["delivered_actual_intrinsic_value_cents"],
        json!(20_000)
    );
    let delivered_id = delivered["item_id"]
        .as_str()
        .expect("delivered item id")
        .to_string();

    let (revision_after, serial_after, history_after) = {
        let world = state.world.lock().await;
        let stake_lot = world
            .inventory
            .stacks
            .get(&stake_id)
            .expect("stake lot remains");
        assert_eq!(stake_lot.qty, 4);
        assert_eq!(stake_lot.cost_basis_total_cents, 4_000);
        let delivered_stack = world
            .inventory
            .stacks
            .get(&delivered_id)
            .expect("minted target stack");
        assert_eq!(delivered_stack.sku, TARGET_WIN);
        assert_eq!(delivered_stack.qty, 1);
        assert_eq!(delivered_stack.cost_basis_total_cents, 1_000);
        assert_eq!(world.games.next_serial, 2);
        (
            world.revision,
            world.games.next_serial,
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
        )
    };
    assert_eq!(history_after, 1);
    assert_ne!(snapshot_before_first, world_snapshot(&state).await);

    // Same key + decoded canonical body replays identically, including when
    // JSON object field order changes on the wire.
    let replay = request_raw(&app, Method::POST, execute_uri, &headers, Some(&valid_text)).await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(
        replay.bytes, first.bytes,
        "same key replay returns byte-identical body/revision"
    );
    let reordered =
        r#"{"target_sku":"keychain-5_stack","stacks":[{"qty":1,"sku":"sticker-34_stack"}]}"#;
    let replay_reordered =
        request_raw(&app, Method::POST, execute_uri, &headers, Some(reordered)).await;
    assert_eq!(
        replay_reordered.status,
        StatusCode::OK,
        "{:?}",
        replay_reordered.json()
    );
    assert_eq!(
        replay_reordered.bytes, first.bytes,
        "hash uses decoded canonical request, not wire field order"
    );
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, revision_after);
        assert_eq!(world.games.next_serial, serial_after);
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_after,
            "replay must not consume or mint again"
        );
        assert_eq!(world.inventory.stacks.get(&stake_id).expect("stake").qty, 4);
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&delivered_id)
                .expect("delivered")
                .qty,
            1
        );
    }

    // Same key with a different target is 409 without mutation.
    let reused = send_json(
        &app,
        Method::POST,
        execute_uri,
        &headers,
        Some(json!({
            "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
            "target_sku": TARGET_OTHER
        })),
    )
    .await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.json["error"]["code"], "idempotency_key_reused");

    let snapshot_after_first = world_snapshot(&state).await;
    for (label, key, body, expected_code) in [
        (
            "target_invalid",
            "err-target-invalid",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
                "target_sku": "missing_target"
            }),
            "upgrade_target_invalid",
        ),
        (
            "too_cheap",
            "err-too-cheap",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
                "target_sku": TARGET_CHEAP
            }),
            "upgrade_target_too_cheap",
        ),
        (
            "chance_low",
            "err-chance-low",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
                "target_sku": TARGET_LOW
            }),
            "upgrade_chance_too_low",
        ),
        (
            "too_many_items",
            "err-too-many",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 21 }],
                "target_sku": TARGET_WIN
            }),
            "upgrade_too_many_items",
        ),
        (
            "item_unavailable",
            "err-item-unavailable",
            json!({
                "instance_ids": ["inst_missing"],
                "target_sku": TARGET_WIN
            }),
            "upgrade_item_unavailable",
        ),
        (
            "invalid_plan",
            "err-invalid-plan",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }]
            }),
            "invalid_upgrade_plan",
        ),
    ] {
        let response = send_json(
            &app,
            Method::POST,
            execute_uri,
            &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", key)],
            Some(body),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{label}: {:?}",
            response.json
        );
        assert_eq!(
            response.json["error"]["code"], expected_code,
            "{label}: {:?}",
            response.json
        );
        assert_eq!(
            world_snapshot(&state).await,
            snapshot_after_first,
            "{label}: failed execute must not mutate world"
        );
    }

    // Non-tradable stakes/targets return 409 item_not_tradable with the `sku`
    // extra, never cached or mutating.
    for (label, key, body) in [
        (
            "execute_non_tradable_stake",
            "err-nontradable-stake",
            json!({
                "stacks": [{ "sku": KEY, "qty": 1 }],
                "target_sku": TARGET_WIN
            }),
        ),
        (
            "execute_non_tradable_target",
            "err-nontradable-target",
            json!({
                "stacks": [{ "sku": STAKE_STACK, "qty": 1 }],
                "target_sku": KEY
            }),
        ),
    ] {
        let response = send_json(
            &app,
            Method::POST,
            execute_uri,
            &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", key)],
            Some(body),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::CONFLICT,
            "{label}: {:?}",
            response.json
        );
        assert_eq!(
            response.json["error"]["code"], "item_not_tradable",
            "{label}: {:?}",
            response.json
        );
        assert_eq!(response.json["error"]["sku"], KEY, "{label}");
        assert_eq!(
            world_snapshot(&state).await,
            snapshot_after_first,
            "{label}: rejected execute must not mutate world"
        );
    }

    let pre_restart = {
        let world = state.world.lock().await;
        (
            world.games.next_serial,
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            world.inventory.stacks.get(&stake_id).expect("stake").qty,
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
        )
    };
    assert_eq!(pre_restart.0, 2);
    assert_eq!(pre_restart.1, 1);
    assert_eq!(pre_restart.2, 4);

    drop(state);
    drop(app);

    let (restarted_app, restarted_state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let select = send_json(
        &restarted_app,
        Method::POST,
        "/api/session/select",
        &[],
        Some(json!({ "profile_id": profile_id })),
    )
    .await;
    assert_eq!(select.status, StatusCode::OK, "{:?}", select.json);
    let restarted_cookie = session_cookie(&select.headers).expect("session cookie");
    let restarted_headers = [
        ("Cookie", restarted_cookie.as_str()),
        ("X-Idempotency-Key", "upg-exec-1"),
    ];
    let replay_after_restart = request_raw(
        &restarted_app,
        Method::POST,
        execute_uri,
        &restarted_headers,
        Some(&valid_text),
    )
    .await;
    assert_eq!(
        replay_after_restart.status,
        StatusCode::OK,
        "{:?}",
        replay_after_restart.json()
    );
    assert_eq!(
        replay_after_restart.bytes, first.bytes,
        "restart replay returns original body/revision"
    );
    let post_restart = {
        let world = restarted_state.world.lock().await;
        (
            world.games.next_serial,
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            world.inventory.stacks.get(&stake_id).expect("stake").qty,
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
        )
    };
    assert_eq!(
        post_restart, pre_restart,
        "restart replay must not double-consume or mint"
    );

    // Curated world without an artifact fails closed with 503 games_unavailable.
    let (curated, _curated_state) = test_app(305).await;
    let curated_profile = create_profile(&curated, "Curated Execute", "standard").await;
    let (curated_cookie, _) = common::select_profile(&curated, &curated_profile, false).await;
    let unavailable = send_json(
        &curated,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", curated_cookie.as_str()),
            ("X-Idempotency-Key", "curated-execute"),
        ],
        Some(valid_body),
    )
    .await;
    assert_eq!(unavailable.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(unavailable.json["error"]["code"], "games_unavailable");
}

#[test]
fn upgrader_routes_docs_parity() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let docs = fs::read_to_string(root.join("docs/API.md")).expect("read docs/API.md");
    for row in [
        "| `POST` | `/api/games/upgrader/targets` |",
        "| `POST` | `/api/games/upgrader/preview` |",
        "| `POST` | `/api/games/upgrader/execute` |",
    ] {
        assert!(docs.contains(row), "docs/API.md route index missing {row}");
    }
    for phrase in [
        "games.upgrader.execute",
        "/api/games/upgrader/targets",
        "/api/games/upgrader/preview",
        "/api/games/upgrader/execute",
        "stop_on_win",
        "invalid_upgrade_plan",
        "upgrade_target_invalid",
        "upgrade_target_too_cheap",
        "upgrade_chance_too_low",
        "upgrade_too_many_items",
        "upgrade_item_unavailable",
        "games_unavailable",
    ] {
        assert!(
            docs.contains(phrase),
            "docs/API.md missing upgrader contract phrase `{phrase}`"
        );
    }
}
