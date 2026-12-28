//! Phase-B games meta HTTP tests: read-only progression, idempotent cosmetic
//! claims (replay/restart/stale season), public derived leaderboards with
//! ETag/304, exclusions, curated unavailable behavior and docs route parity.
#![allow(clippy::doc_markdown, clippy::similar_names, clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use common::{
    create_profile, send_json, session_cookie, test_app, test_app_full, test_config_full,
};
use domain::games::GAME_SEASON_DAYS;
use engine::games::{
    BotGameStats, ClaimGameProgressionRequest, ProfileGameStats, ProgressionClaimTarget,
    SeasonProgress,
};
use engine::progression::time::{DAY_MS, day_index};
use engine::sim::bots::BotFirm;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::error::ApiError;
use server::state::AppState;
use tower::ServiceExt;

const PROGRESSION_URI: &str = "/api/games/progression";
const CLAIM_URI: &str = "/api/games/progression/claim";
const LEADERBOARDS_URI: &str = "/api/games/leaderboards";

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

async fn seed_progression_fixture(
    state: &AppState,
    profile_id: &str,
    xp: u64,
    cases_opened: u64,
) -> (u32, String) {
    let profile_id = profile_id.to_string();
    let (value, _, _) = state
        .commit_mutation(move |world| {
            let current = world
                .games_catalog
                .current_season(world.world_time_ms)
                .map_err(ApiError::from)?;
            let season_number = day_index(world.world_time_ms) / GAME_SEASON_DAYS;
            let profile = world.games.profile_mut_or_insert(&profile_id);
            profile.season.reset_for(season_number);
            profile.season.xp = xp;
            profile.season.cases_opened = cases_opened;
            profile.season.xp_at_ms = world.world_time_ms;
            Ok((current.season_index, current.id))
        })
        .await
        .expect("seed progression fixture");
    value
}

fn contains_forbidden_key(value: &Value, forbidden: &[&str]) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| {
            forbidden.contains(&key.as_str()) || contains_forbidden_key(child, forbidden)
        }),
        Value::Array(items) => items
            .iter()
            .any(|child| contains_forbidden_key(child, forbidden)),
        _ => false,
    }
}

fn assert_no_private_or_favorite_fields(value: &Value, context: &str) {
    let forbidden = [
        "favorite",
        "favorites",
        "preferences",
        "instant_resolve",
        "auto_sell_threshold_cents",
        "balance",
        "balances",
        "wallet",
        "wallet_vault_cents",
        "vault_cents",
        "watchlist",
        "wanted",
        "email",
        "history",
    ];
    assert!(
        !contains_forbidden_key(value, &forbidden),
        "{context} must not embed private/favorite fields: {value}"
    );
    let text = value.to_string().to_ascii_lowercase();
    for needle in [
        "favorite",
        "preferences",
        "instant_resolve",
        "auto_sell_threshold",
        "balance",
        "wallet",
        "vault_cents",
        "watchlist",
    ] {
        assert!(
            !text.contains(needle),
            "{context} must not contain `{needle}`"
        );
    }
}

fn entry_for<'a>(entries: &'a [Value], actor_id: &str) -> &'a Value {
    entries
        .iter()
        .find(|entry| entry["actor_id"].as_str() == Some(actor_id))
        .unwrap_or_else(|| panic!("missing leaderboard entry for {actor_id}: {entries:?}"))
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn progression_get_is_read_only_and_claim_replays_after_restart() {
    let store = Arc::new(MemoryWorldStore::new());
    let seed = 3001;
    let (app, state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Progression Player", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let (season_index, season_id) = seed_progression_fixture(&state, &profile_id, 25, 25).await;
    let mission_id = format!("game_mission_{season_id}_cases_opened");
    let mission_title = format!("game_mission_title_{season_id}_cases_opened");
    let claim_body = json!({
        "season_index": season_index,
        "target": { "kind": "mission", "mission_id": mission_id }
    });

    // Unauthenticated reads/writes fail with the standard 401 before any work.
    let anon_get = send_json(&app, Method::GET, PROGRESSION_URI, &[], None).await;
    assert_eq!(anon_get.status, StatusCode::UNAUTHORIZED);
    assert_eq!(anon_get.json["error"]["code"], "unauthorized");
    let anon_claim = send_json(
        &app,
        Method::POST,
        CLAIM_URI,
        &[("X-Idempotency-Key", "anon-claim")],
        Some(claim_body.clone()),
    )
    .await;
    assert_eq!(anon_claim.status, StatusCode::UNAUTHORIZED);
    assert_eq!(anon_claim.json["error"]["code"], "unauthorized");

    // GET progression is read-only: no revision/world/state mutation.
    let (revision_before, world_time_before, snapshot_before) = {
        let world = state.world.lock().await;
        (
            world.revision,
            world.world_time_ms,
            serde_json::to_value(&*world).expect("snapshot"),
        )
    };
    let get = send_json(
        &app,
        Method::GET,
        PROGRESSION_URI,
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(get.status, StatusCode::OK, "{:?}", get.json);
    assert_eq!(get.json["revision"], json!(revision_before));
    assert_eq!(get.json["world_time_ms"], json!(world_time_before));
    assert_eq!(get.json["xp"], json!(25));
    assert_eq!(get.json["tiers"].as_array().map(Vec::len), Some(10));
    assert_eq!(get.json["missions"].as_array().map(Vec::len), Some(5));
    assert_eq!(get.json["achievements"].as_array().map(Vec::len), Some(12));
    assert_eq!(get.json["titles"], json!([]));
    let mission = get.json["missions"]
        .as_array()
        .expect("missions")
        .iter()
        .find(|mission| mission["id"] == json!(mission_id))
        .expect("current-season cases mission");
    assert_eq!(mission["progress"], json!(25));
    assert_eq!(mission["complete"], json!(true));
    assert_eq!(mission["claimed"], json!(false));
    assert_no_private_or_favorite_fields(&get.json, "progression GET");
    assert_eq!(
        world_snapshot(&state).await,
        snapshot_before,
        "GET progression must not mutate the world snapshot"
    );
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, revision_before);
        assert_eq!(world.world_time_ms, world_time_before);
    }

    // Missing idempotency key on a valid body is 400 invalid_request.
    let missing_key = send_json(
        &app,
        Method::POST,
        CLAIM_URI,
        &[("Cookie", cookie.as_str())],
        Some(claim_body.clone()),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");
    assert_eq!(world_snapshot(&state).await, snapshot_before);

    // Valid mission claim grants the cosmetic title and XP exactly once.
    let (wallet_before, inventory_before, serial_before, rng_before, games_profiles_before) = {
        let world = state.world.lock().await;
        (
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            (
                world.inventory.stacks.len(),
                world.inventory.instances.len(),
            ),
            world.games.next_serial,
            world.rng,
            world.games.profiles.len(),
        )
    };
    let claim = send_json(
        &app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "meta-claim-1"),
        ],
        Some(claim_body.clone()),
    )
    .await;
    assert_eq!(claim.status, StatusCode::OK, "{:?}", claim.json);
    assert_eq!(claim.json["claimed"], json!(true));
    assert_eq!(claim.json["season_index"], json!(season_index));
    assert_eq!(claim.json["target"], claim_body["target"]);
    assert_eq!(claim.json["title_id"], json!(mission_title));
    assert_eq!(claim.json["xp_awarded"], json!(200));
    assert_eq!(claim.json["xp_total"], json!(225));
    assert_eq!(claim.json["revision"], json!(revision_before + 1));
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, revision_before + 1);
        assert_eq!(
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            wallet_before,
            "claims grant no cash"
        );
        assert_eq!(
            (
                world.inventory.stacks.len(),
                world.inventory.instances.len()
            ),
            inventory_before,
            "claims grant no items"
        );
        assert_eq!(world.games.next_serial, serial_before);
        assert_eq!(world.rng, rng_before);
        let games_profile = world
            .games
            .profile(&profile_id)
            .expect("profile games state");
        assert_eq!(games_profile.season.xp, 225);
        assert_eq!(games_profile.season.claimed_missions_mask, 1);
        assert!(
            games_profile.titles.contains_key(&mission_title),
            "cosmetic title granted"
        );
        assert_eq!(world.games.profiles.len(), games_profiles_before);
    }

    let get_after_claim = send_json(
        &app,
        Method::GET,
        PROGRESSION_URI,
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(
        get_after_claim.status,
        StatusCode::OK,
        "{:?}",
        get_after_claim.json
    );
    assert_eq!(get_after_claim.json["xp"], json!(225));
    let claimed_mission = get_after_claim.json["missions"]
        .as_array()
        .expect("missions")
        .iter()
        .find(|mission| mission["id"] == json!(mission_id))
        .expect("claimed mission");
    assert_eq!(claimed_mission["claimed"], json!(true));

    // Same key/body replays identical body without duplicate XP/title.
    let snapshot_after_claim = world_snapshot(&state).await;
    let replay = send_json(
        &app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "meta-claim-1"),
        ],
        Some(claim_body.clone()),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, claim.json, "same-key replay is byte-identical");
    assert_eq!(world_snapshot(&state).await, snapshot_after_claim);

    // Same key with a different decoded claim body is a conflict.
    let different_body = json!({
        "season_index": season_index,
        "target": { "kind": "pass_tier", "tier": 1 }
    });
    let reused = send_json(
        &app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "meta-claim-1"),
        ],
        Some(different_body),
    )
    .await;
    assert_eq!(reused.status, StatusCode::CONFLICT, "{:?}", reused.json);
    assert_eq!(reused.json["error"]["code"], "idempotency_key_reused");
    assert_eq!(world_snapshot(&state).await, snapshot_after_claim);

    // Already-claimed target with a fresh key rejects 400 without mutation.
    let already_claimed = send_json(
        &app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "meta-claim-2"),
        ],
        Some(claim_body.clone()),
    )
    .await;
    assert_eq!(
        already_claimed.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        already_claimed.json
    );
    assert_eq!(
        already_claimed.json["error"]["code"],
        "invalid_game_request"
    );
    assert_eq!(world_snapshot(&state).await, snapshot_after_claim);

    // Stale expected season rejects 409 stale_season_claim even with a fresh key.
    let stale_index = (season_index + 1) % 4;
    let stale = send_json(
        &app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "meta-claim-stale"),
        ],
        Some(json!({
            "season_index": stale_index,
            "target": { "kind": "pass_tier", "tier": 1 }
        })),
    )
    .await;
    assert_eq!(stale.status, StatusCode::CONFLICT, "{:?}", stale.json);
    assert_eq!(stale.json["error"]["code"], "stale_season_claim");
    assert_eq!(world_snapshot(&state).await, snapshot_after_claim);

    // Restart from the shared store and replay the original key/body.
    let first_body = claim.json.clone();
    let title_earned_at = {
        let world = state.world.lock().await;
        world
            .games
            .profile(&profile_id)
            .expect("profile games state")
            .titles
            .get(&mission_title)
            .copied()
            .expect("title timestamp")
    };
    drop(app);
    drop(state);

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
    let restarted_get = send_json(
        &restarted_app,
        Method::GET,
        PROGRESSION_URI,
        &[("Cookie", restarted_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(
        restarted_get.status,
        StatusCode::OK,
        "{:?}",
        restarted_get.json
    );
    assert_eq!(restarted_get.json["xp"], json!(225));
    let games_before_replay = {
        let world = restarted_state.world.lock().await;
        serde_json::to_value(&world.games).expect("games snapshot")
    };
    let revision_before_replay = {
        let world = restarted_state.world.lock().await;
        world.revision
    };
    let replay_after_restart = send_json(
        &restarted_app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", restarted_cookie.as_str()),
            ("X-Idempotency-Key", "meta-claim-1"),
        ],
        Some(claim_body),
    )
    .await;
    assert_eq!(
        replay_after_restart.status,
        StatusCode::OK,
        "{:?}",
        replay_after_restart.json
    );
    assert_eq!(
        replay_after_restart.json, first_body,
        "restart replay returns the original body/revision without duplicate claim"
    );
    let world = restarted_state.world.lock().await;
    assert_eq!(
        serde_json::to_value(&world.games).expect("games snapshot"),
        games_before_replay,
        "restart replay must not duplicate XP/title/notification"
    );
    assert_eq!(
        world.games.profile(&profile_id).expect("profile").season.xp,
        225
    );
    assert_eq!(
        world
            .games
            .profile(&profile_id)
            .expect("profile")
            .titles
            .get(&mission_title),
        Some(&title_earned_at),
        "restart replay preserves the single cosmetic title grant timestamp"
    );
    assert_eq!(world.revision, revision_before_replay);
    drop(world);

    // Curated world without the games artifact fails closed 503, read-only on error.
    let (curated_app, curated_state) = test_app(seed).await;
    let curated_profile = create_profile(&curated_app, "Curated Player", "standard").await;
    let (curated_cookie, _) = common::select_profile(&curated_app, &curated_profile, false).await;
    let curated_snapshot = world_snapshot(&curated_state).await;
    let curated_get = send_json(
        &curated_app,
        Method::GET,
        PROGRESSION_URI,
        &[("Cookie", curated_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(curated_get.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(curated_get.json["error"]["code"], "games_unavailable");
    let curated_claim = send_json(
        &curated_app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", curated_cookie.as_str()),
            ("X-Idempotency-Key", "curated-claim"),
        ],
        Some(json!({
            "season_index": 0,
            "target": { "kind": "pass_tier", "tier": 1 }
        })),
    )
    .await;
    assert_eq!(curated_claim.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(curated_claim.json["error"]["code"], "games_unavailable");
    assert_eq!(world_snapshot(&curated_state).await, curated_snapshot);
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn claim_progression_has_exact_pinned_body_shape_and_unknown_fields_rejected() {
    // Pinned wire examples round-trip through the exact engine DTOs.
    let pass_json = r#"{"season_index":3,"target":{"kind":"pass_tier","tier":2}}"#;
    let mission_json = r#"{"season_index":3,"target":{"kind":"mission","mission_id":"game_mission_spring_cases_opened"}}"#;
    let pass_request: ClaimGameProgressionRequest =
        serde_json::from_str(pass_json).expect("pinned pass_tier example parses");
    assert_eq!(pass_request.season_index, 3);
    assert_eq!(
        pass_request.target,
        ProgressionClaimTarget::PassTier { tier: 2 }
    );
    assert_eq!(
        serde_json::to_string(&pass_request).expect("serialize"),
        pass_json
    );
    let mission_request: ClaimGameProgressionRequest =
        serde_json::from_str(mission_json).expect("pinned mission example parses");
    assert_eq!(mission_request.season_index, 3);
    assert_eq!(
        mission_request.target,
        ProgressionClaimTarget::Mission {
            mission_id: "game_mission_spring_cases_opened".to_string()
        }
    );
    assert_eq!(
        serde_json::to_string(&mission_request).expect("serialize"),
        mission_json
    );

    let (app, state) = test_app_full(3002).await;
    // Fixed game day 90 => season_number 3, season_index 3 (winter), so the
    // pinned `season_index: 3` bodies reach engine validation.
    state
        .commit_mutation(|world| {
            world.world_time_ms = 90 * DAY_MS;
            Ok(())
        })
        .await
        .expect("set fixture game time");
    let profile_id = create_profile(&app, "Pinned Claim Player", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let (season_index, season_id) = seed_progression_fixture(&state, &profile_id, 250, 0).await;
    assert_eq!(season_index, 3);
    assert_eq!(season_id, "winter");

    // Pinned pass_tier example reaches engine and succeeds at 250 XP.
    let pass_response = request_raw(
        &app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "pinned-pass-1"),
        ],
        Some(pass_json),
    )
    .await;
    assert_eq!(
        pass_response.status,
        StatusCode::OK,
        "{:?}",
        pass_response.json()
    );
    let pass_body = pass_response.json();
    assert_eq!(pass_body["claimed"], json!(true));
    assert_eq!(pass_body["target"]["kind"], json!("pass_tier"));
    assert_eq!(pass_body["target"]["tier"], json!(2));
    assert_eq!(pass_body["title_id"], json!("game_tier_2"));
    assert_eq!(pass_body["xp_awarded"], json!(0));
    assert_eq!(pass_body["xp_total"], json!(250));

    // Pinned mission example reaches engine (400 unknown mission for winter,
    // not a 422 request-shape error).
    let mission_response = request_raw(
        &app,
        Method::POST,
        CLAIM_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "pinned-mission-1"),
        ],
        Some(mission_json),
    )
    .await;
    assert_eq!(
        mission_response.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        mission_response.json()
    );
    let mission_body = mission_response.json();
    assert_eq!(mission_body["error"]["code"], json!("invalid_game_request"));
    assert!(
        mission_body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("unknown mission")),
        "{mission_body}"
    );

    // Unknown/missing/wrong-shape fields reject at JSON extraction with 422.
    let snapshot_before_invalid = world_snapshot(&state).await;
    let invalid_bodies = [
        r#"{"season_index":3,"target":{"kind":"pass_tier","tier":2},"extra":true}"#,
        r#"{"season_index":3,"target":{"kind":"pass_tier","tier":2,"mission_id":"x"}}"#,
        r#"{"season_index":3,"target":{"kind":"mission","mission_id":"x","tier":2}}"#,
        r#"{"season_index":3,"target":{"kind":"mission","mission_id":"x","extra":1}}"#,
        r#"{"season_index":3,"target":{"kind":"unknown"}}"#,
        r#"{"season_index":3,"target":{"kind":"pass_tier"}}"#,
        r#"{"season_index":3,"target":{"kind":"pass_tier","tier":"2"}}"#,
        r#"{"season_index":3,"target":{"kind":"mission"}}"#,
        r#"{"season_index":3,"target":{"kind":"mission","mission_id":2}}"#,
        r#"{"season_index":3}"#,
        r#"{"target":{"kind":"pass_tier","tier":2}}"#,
        r#"{"season_index":-1,"target":{"kind":"pass_tier","tier":2}}"#,
    ];
    for (index, invalid) in invalid_bodies.iter().enumerate() {
        let key = format!("invalid-shape-{index}");
        let response = request_raw(
            &app,
            Method::POST,
            CLAIM_URI,
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", key.as_str()),
            ],
            Some(invalid),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invalid}: {:?}",
            response.json()
        );
        assert_eq!(response.json()["error"]["code"], json!("invalid_request"));
    }

    // Missing idempotency key returns 400 invalid_request without mutation.
    let missing_key = request_raw(
        &app,
        Method::POST,
        CLAIM_URI,
        &[("Cookie", cookie.as_str())],
        Some(pass_json),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        missing_key.json()["error"]["code"],
        json!("invalid_request")
    );
    assert_eq!(
        world_snapshot(&state).await,
        snapshot_before_invalid,
        "rejected claim shapes and missing key must not mutate the world"
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn leaderboards_public_filters_scopes_etag_order_and_exclusions() {
    let (app, state) = test_app_full(3003).await;
    let profile_a = create_profile(&app, "Alpha Leader", "standard").await;
    let profile_b = create_profile(&app, "Beta Leader", "standard").await;
    let retired_profile = create_profile(&app, "Retired Leader", "standard").await;
    let empty_profile = create_profile(&app, "Empty Leader", "standard").await;
    let (season_id, season_index) = {
        let profile_a = profile_a.clone();
        let profile_b = profile_b.clone();
        let retired_profile = retired_profile.clone();
        let ((season_id, season_index), _, _) = state
            .commit_mutation(move |world| {
                let current = world
                    .games_catalog
                    .current_season(world.world_time_ms)
                    .map_err(ApiError::from)?;
                let season_number = day_index(world.world_time_ms) / GAME_SEASON_DAYS;

                let a = world.games.profile_mut_or_insert(&profile_a);
                a.stats = ProfileGameStats {
                    largest_single_pull_value_cents: 50_000,
                    largest_single_pull_at_ms: 100,
                    largest_upgrade_value_cents: 70_000,
                    largest_upgrade_value_at_ms: 200,
                    best_upgrade_multiplier_bps: 25_000,
                    best_upgrade_multiplier_at_ms: 300,
                    upgrade_staked_value_cents: 10_000,
                    battles_won_highest: 2,
                    battles_won_underdog: 1,
                    last_battle_win_at_ms: 400,
                    last_underdog_win_at_ms: 350,
                    ..ProfileGameStats::default()
                };
                a.season = SeasonProgress {
                    season_number,
                    season_index: SeasonProgress::season_index_for(season_number),
                    xp: 123,
                    xp_at_ms: 500,
                    largest_pull_value_cents: 55_000,
                    largest_pull_at_ms: 110,
                    largest_upgrade_value_cents: 75_000,
                    largest_upgrade_multiplier_bps: 26_000,
                    largest_upgrade_at_ms: 210,
                    battle_wins: 3,
                    underdog_wins: 1,
                    last_battle_win_at_ms: 410,
                    last_underdog_win_at_ms: 360,
                    ..SeasonProgress::default()
                };

                let b = world.games.profile_mut_or_insert(&profile_b);
                b.stats = ProfileGameStats {
                    largest_single_pull_value_cents: 40_000,
                    largest_single_pull_at_ms: 150,
                    largest_upgrade_value_cents: 60_000,
                    largest_upgrade_value_at_ms: 250,
                    best_upgrade_multiplier_bps: 20_000,
                    best_upgrade_multiplier_at_ms: 350,
                    upgrade_staked_value_cents: 1_000,
                    battles_won_highest: 1,
                    last_battle_win_at_ms: 450,
                    ..ProfileGameStats::default()
                };
                b.season = SeasonProgress {
                    season_number,
                    season_index: SeasonProgress::season_index_for(season_number),
                    xp: 77,
                    xp_at_ms: 450,
                    largest_pull_value_cents: 45_000,
                    largest_pull_at_ms: 160,
                    largest_upgrade_value_cents: 65_000,
                    largest_upgrade_multiplier_bps: 22_000,
                    largest_upgrade_at_ms: 260,
                    battle_wins: 2,
                    last_battle_win_at_ms: 420,
                    ..SeasonProgress::default()
                };

                world
                    .profile_mut(&retired_profile)
                    .expect("retired profile")
                    .retired = true;
                let retired = world.games.profile_mut_or_insert(&retired_profile);
                retired.stats.largest_single_pull_value_cents = 999_999;
                retired.stats.largest_single_pull_at_ms = 1;
                retired.season = SeasonProgress {
                    season_number,
                    season_index: SeasonProgress::season_index_for(season_number),
                    xp: 9_999,
                    xp_at_ms: 1,
                    largest_pull_value_cents: 999_999,
                    largest_pull_at_ms: 1,
                    battle_wins: 99,
                    ..SeasonProgress::default()
                };

                let firm =
                    |id: &str, actor_id: &str, name: &str, status: &str, analyst: bool| BotFirm {
                        id: id.to_string(),
                        actor_id: actor_id.to_string(),
                        name: name.to_string(),
                        status: status.to_string(),
                        is_analyst: analyst,
                        initials: "AB".to_string(),
                        avatar_color: "#123456".to_string(),
                        ..BotFirm::default()
                    };
                world.bots.bots.insert(
                    "firm_active".to_string(),
                    firm(
                        "firm_active",
                        "bot_active_actor",
                        "Active Bot",
                        "active",
                        false,
                    ),
                );
                world.bots.bots.insert(
                    "firm_former".to_string(),
                    firm(
                        "firm_former",
                        "bot_former_actor",
                        "Former Bot",
                        "former",
                        false,
                    ),
                );
                world.bots.bots.insert(
                    "firm_bankrupt".to_string(),
                    firm(
                        "firm_bankrupt",
                        "bot_bankrupt_actor",
                        "Bankrupt Bot",
                        "bankrupt",
                        false,
                    ),
                );
                world.bots.bots.insert(
                    "firm_analyst".to_string(),
                    firm(
                        "firm_analyst",
                        "bot_analyst_actor",
                        "Analyst Bot",
                        "active",
                        true,
                    ),
                );
                world.games.bot_stats.insert(
                    "firm_active".to_string(),
                    BotGameStats {
                        bot_id: "firm_active".to_string(),
                        battles_played: 10,
                        battle_wins: 4,
                        underdog_wins: 2,
                        last_battle_win_at_ms: 111,
                        last_underdog_win_at_ms: 222,
                        season_number,
                        season_battles_played: 5,
                        season_battle_wins: 3,
                        season_underdog_wins: 1,
                        season_last_battle_win_at_ms: 333,
                        season_last_underdog_win_at_ms: 444,
                    },
                );
                for (firm_id, wins) in [
                    ("firm_former", 900),
                    ("firm_bankrupt", 800),
                    ("firm_analyst", 700),
                ] {
                    world.games.bot_stats.insert(
                        firm_id.to_string(),
                        BotGameStats {
                            bot_id: firm_id.to_string(),
                            battles_played: 1_000,
                            battle_wins: wins,
                            underdog_wins: wins,
                            last_battle_win_at_ms: 1,
                            last_underdog_win_at_ms: 1,
                            season_number,
                            season_battles_played: 1_000,
                            season_battle_wins: wins,
                            season_underdog_wins: wins,
                            season_last_battle_win_at_ms: 1,
                            season_last_underdog_win_at_ms: 1,
                        },
                    );
                }
                Ok((current.id, current.season_index))
            })
            .await
            .expect("seed leaderboard fixture");
        (season_id, season_index)
    };

    let snapshot_after_fixture = world_snapshot(&state).await;
    let expected_entry_keys: BTreeSet<&str> = [
        "achieved_at_world_time_ms",
        "actor_id",
        "actor_kind",
        "avatar_color",
        "avatar_initials",
        "display_name",
        "rank",
        "season_index",
        "value",
        "value_unit",
    ]
    .into_iter()
    .collect();
    let expected_envelope_keys: BTreeSet<&str> = [
        "board",
        "entries",
        "limit",
        "revision",
        "scope",
        "season",
        "world_time_ms",
    ]
    .into_iter()
    .collect();
    let boards = [
        ("largest_pull", "cents"),
        ("upgrader_value", "cents"),
        ("upgrader_multiplier", "bps"),
        ("battle_wins", "wins"),
        ("underdog_wins", "wins"),
        ("season_xp", "xp"),
    ];
    let scopes = ["lifetime", "season"];
    for scope in scopes {
        for (board, unit) in boards {
            let uri = format!("{LEADERBOARDS_URI}?scope={scope}&board={board}&limit=20");
            let response = send_json(&app, Method::GET, &uri, &[], None).await;
            assert_eq!(
                response.status,
                StatusCode::OK,
                "{scope}/{board}: {:?}",
                response.json
            );
            assert_eq!(response.json["scope"], json!(scope));
            assert_eq!(response.json["board"], json!(board));
            assert_eq!(response.json["limit"], json!(20));
            assert!(response.json["revision"].is_u64());
            assert!(response.json["world_time_ms"].is_i64());
            assert_eq!(response.json["season"]["id"], json!(season_id));
            assert_eq!(response.json["season"]["season_index"], json!(season_index));
            assert_no_private_or_favorite_fields(&response.json, &format!("{scope}/{board}"));
            let envelope_keys: BTreeSet<&str> = response
                .json
                .as_object()
                .expect("envelope object")
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(
                envelope_keys, expected_envelope_keys,
                "{scope}/{board} public envelope fields"
            );
            let entries = response.json["entries"].as_array().expect("entries");
            assert!(entries.len() <= 20);
            for (index, entry) in entries.iter().enumerate() {
                let entry_keys: BTreeSet<&str> = entry
                    .as_object()
                    .expect("entry object")
                    .keys()
                    .map(String::as_str)
                    .collect();
                assert_eq!(
                    entry_keys,
                    expected_entry_keys,
                    "{scope}/{board} entry fields at rank {}",
                    index + 1
                );
                assert_eq!(entry["rank"], json!(index + 1));
                assert_eq!(entry["value_unit"], json!(unit));
                if !entries.is_empty() {
                    assert!(
                        entry["value"].as_i64().is_some_and(|value| value > 0),
                        "{scope}/{board} values are positive"
                    );
                }
                if scope == "lifetime" {
                    assert!(entry["season_index"].is_null());
                } else {
                    assert_eq!(entry["season_index"], json!(season_index));
                }
                let actor_id = entry["actor_id"].as_str().expect("actor id");
                assert_ne!(actor_id, retired_profile);
                assert_ne!(actor_id, empty_profile);
                for excluded in [
                    "bot_former_actor",
                    "bot_bankrupt_actor",
                    "bot_analyst_actor",
                ] {
                    assert_ne!(actor_id, excluded);
                }
                if index > 0 {
                    let previous = entries[index - 1]["value"].as_i64().expect("value");
                    let current = entry["value"].as_i64().expect("value");
                    assert!(previous >= current, "{scope}/{board} value descending");
                }
            }
        }
    }

    let fetch = |scope: &'static str, board: &'static str| {
        let app = app.clone();
        async move {
            let uri = format!("{LEADERBOARDS_URI}?scope={scope}&board={board}");
            let response = send_json(&app, Method::GET, &uri, &[], None).await;
            assert_eq!(
                response.status,
                StatusCode::OK,
                "{scope}/{board}: {:?}",
                response.json
            );
            response.json
        }
    };

    // Documented values, units, ranks, ties and public display fields.
    let lifetime_pull = fetch("lifetime", "largest_pull").await;
    let entries = lifetime_pull["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    let a = entry_for(entries, &profile_a);
    assert_eq!(a["rank"], json!(1));
    assert_eq!(a["value"], json!(50_000));
    assert_eq!(a["value_unit"], json!("cents"));
    assert_eq!(a["actor_kind"], json!("profile"));
    assert_eq!(a["display_name"], json!("Alpha Leader"));
    assert!(a["avatar_initials"].is_string());
    assert!(a["avatar_color"].is_string());
    assert_eq!(a["achieved_at_world_time_ms"], json!(100));
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(40_000));

    let season_pull = fetch("season", "largest_pull").await;
    let entries = season_pull["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(55_000));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(110)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(45_000));

    let lifetime_upgrade = fetch("lifetime", "upgrader_value").await;
    let entries = lifetime_upgrade["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(70_000));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(200)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(60_000));

    let season_upgrade = fetch("season", "upgrader_value").await;
    let entries = season_upgrade["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(75_000));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(210)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(65_000));

    let lifetime_multiplier = fetch("lifetime", "upgrader_multiplier").await;
    let entries = lifetime_multiplier["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(25_000));
    assert_eq!(entry_for(entries, &profile_a)["value_unit"], json!("bps"));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(300)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(20_000));

    let season_multiplier = fetch("season", "upgrader_multiplier").await;
    let entries = season_multiplier["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(26_000));
    assert_eq!(entry_for(entries, &profile_a)["value_unit"], json!("bps"));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(210)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(22_000));

    let lifetime_battle = fetch("lifetime", "battle_wins").await;
    let entries = lifetime_battle["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 3);
    let bot = entry_for(entries, "bot_active_actor");
    assert_eq!(bot["rank"], json!(1));
    assert_eq!(bot["value"], json!(4));
    assert_eq!(bot["value_unit"], json!("wins"));
    assert_eq!(bot["actor_kind"], json!("bot"));
    assert_eq!(bot["display_name"], json!("Active Bot"));
    assert_eq!(bot["avatar_initials"], json!("AB"));
    assert_eq!(bot["avatar_color"], json!("#123456"));
    assert_eq!(bot["achieved_at_world_time_ms"], json!(111));
    assert_eq!(entry_for(entries, &profile_a)["rank"], json!(2));
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(3));
    assert_eq!(
        entry_for(entries, &profile_a)["actor_kind"],
        json!("profile")
    );
    assert_eq!(entry_for(entries, &profile_b)["rank"], json!(3));
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(1));

    let season_battle = fetch("season", "battle_wins").await;
    let entries = season_battle["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 3);
    // Tie at value 3: earliest achievement world time then actor id.
    assert_eq!(entries[0]["actor_id"], json!("bot_active_actor"));
    assert_eq!(entries[0]["value"], json!(3));
    assert_eq!(entries[0]["achieved_at_world_time_ms"], json!(333));
    assert_eq!(entries[1]["actor_id"], json!(profile_a));
    assert_eq!(entries[1]["value"], json!(3));
    assert_eq!(entries[1]["achieved_at_world_time_ms"], json!(410));
    assert_eq!(entries[2]["actor_id"], json!(profile_b));
    assert_eq!(entries[2]["value"], json!(2));
    assert_eq!(entries[2]["achieved_at_world_time_ms"], json!(420));

    let lifetime_underdog = fetch("lifetime", "underdog_wins").await;
    let entries = lifetime_underdog["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entry_for(entries, "bot_active_actor")["rank"], json!(1));
    assert_eq!(entry_for(entries, "bot_active_actor")["value"], json!(2));
    assert_eq!(entry_for(entries, &profile_a)["rank"], json!(2));
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(1));

    let season_underdog = fetch("season", "underdog_wins").await;
    let entries = season_underdog["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["actor_id"], json!(profile_a));
    assert_eq!(entries[0]["rank"], json!(1));
    assert_eq!(entries[0]["achieved_at_world_time_ms"], json!(360));
    assert_eq!(entries[1]["actor_id"], json!("bot_active_actor"));
    assert_eq!(entries[1]["rank"], json!(2));
    assert_eq!(entries[1]["achieved_at_world_time_ms"], json!(444));

    let lifetime_xp = fetch("lifetime", "season_xp").await;
    assert_eq!(lifetime_xp["entries"], json!([]));
    let season_xp = fetch("season", "season_xp").await;
    let entries = season_xp["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(123));
    assert_eq!(entry_for(entries, &profile_a)["value_unit"], json!("xp"));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(500)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(77));

    // Limit bounds and defaults.
    let limited = send_json(
        &app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=1"),
        &[],
        None,
    )
    .await;
    assert_eq!(limited.status, StatusCode::OK, "{:?}", limited.json);
    assert_eq!(limited.json["limit"], json!(1));
    let entries = limited.json["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["actor_id"], json!(profile_a));
    assert_eq!(entries[0]["rank"], json!(1));
    let default_limit = fetch("lifetime", "largest_pull").await;
    assert_eq!(default_limit["limit"], json!(20));
    assert_eq!(default_limit["entries"].as_array().map(Vec::len), Some(2));

    // Invalid/missing/unknown/duplicate query parameters → 400 invalid_request.
    for uri in [
        LEADERBOARDS_URI.to_string(),
        format!("{LEADERBOARDS_URI}?scope=lifetime"),
        format!("{LEADERBOARDS_URI}?board=largest_pull"),
        format!("{LEADERBOARDS_URI}?scope=weekly&board=largest_pull"),
        format!("{LEADERBOARDS_URI}?scope=Lifetime&board=largest_pull"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=unknown"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=0"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=21"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=abc"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=-1"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit="),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&extra=1"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&scope=season&board=largest_pull"),
    ] {
        let response = send_json(&app, Method::GET, &uri, &[], None).await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{uri}: {:?}",
            response.json
        );
        assert_eq!(
            response.json["error"]["code"], "invalid_request",
            "{uri}: {:?}",
            response.json
        );
    }

    // Strong public ETag, normalized query, 304 revalidation and empty body.
    let base_uri = format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull");
    let raw = request_raw(&app, Method::GET, &base_uri, &[], None).await;
    assert_eq!(raw.status, StatusCode::OK);
    let etag = raw.header("etag").expect("strong etag").to_string();
    assert!(
        etag.starts_with('"') && etag.ends_with('"') && !etag.starts_with("W/"),
        "{etag}"
    );
    assert_eq!(etag.len(), 66);
    assert_eq!(
        raw.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    let reordered = request_raw(
        &app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?limit=20&board=largest_pull&scope=lifetime"),
        &[],
        None,
    )
    .await;
    assert_eq!(
        reordered.header("etag"),
        Some(etag.as_str()),
        "normalized query/effective limit produces the same ETag"
    );
    let conditional = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(conditional.status, StatusCode::NOT_MODIFIED);
    assert!(conditional.bytes.is_empty());
    assert_eq!(conditional.header("etag"), Some(etag.as_str()));
    assert_eq!(
        conditional.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    let weak = format!("W/{etag}");
    let weak_match = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", weak.as_str())],
        None,
    )
    .await;
    assert_eq!(weak_match.status, StatusCode::NOT_MODIFIED);
    let wildcard = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(wildcard.status, StatusCode::NOT_MODIFIED);
    let different_limit =
        request_raw(&app, Method::GET, &format!("{base_uri}&limit=1"), &[], None).await;
    assert_ne!(different_limit.header("etag"), Some(etag.as_str()));
    let different_scope = request_raw(
        &app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=season&board=largest_pull"),
        &[],
        None,
    )
    .await;
    assert_ne!(different_scope.header("etag"), Some(etag.as_str()));

    // All public reads/conditionals above left the world untouched.
    assert_eq!(
        world_snapshot(&state).await,
        snapshot_after_fixture,
        "public leaderboard reads must be read-only"
    );

    // World revision/world-time changes invalidate the ETag.
    let etag_before_revision = etag.clone();
    state
        .commit_mutation(|world| {
            world.revision = world.revision.saturating_add(1);
            Ok(())
        })
        .await
        .expect("bump revision");
    let after_revision = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", etag_before_revision.as_str())],
        None,
    )
    .await;
    assert_eq!(after_revision.status, StatusCode::OK);
    assert!(!after_revision.bytes.is_empty());
    let etag_after_revision = after_revision
        .header("etag")
        .expect("strong etag")
        .to_string();
    assert_ne!(etag_after_revision, etag_before_revision);
    state
        .commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(1);
            Ok(())
        })
        .await
        .expect("advance world time");
    let after_time = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", etag_after_revision.as_str())],
        None,
    )
    .await;
    assert_eq!(after_time.status, StatusCode::OK);
    assert_ne!(
        after_time.header("etag"),
        Some(etag_after_revision.as_str()),
        "world time affects the public ETag"
    );

    // Curated world without a games artifact returns 503 for valid queries.
    let (curated_app, _curated_state) = test_app(3004).await;
    let curated = send_json(
        &curated_app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull"),
        &[],
        None,
    )
    .await;
    assert_eq!(curated.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(curated.json["error"]["code"], "games_unavailable");
    let curated_season = send_json(
        &curated_app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=season&board=season_xp"),
        &[],
        None,
    )
    .await;
    assert_eq!(curated_season.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(curated_season.json["error"]["code"], "games_unavailable");
    let curated_invalid = send_json(
        &curated_app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=lifetime"),
        &[],
        None,
    )
    .await;
    assert_eq!(curated_invalid.status, StatusCode::BAD_REQUEST);
    assert_eq!(curated_invalid.json["error"]["code"], "invalid_request");
}
