use std::sync::Arc;

use axum::http::{Method, StatusCode};
use domain::games::GAME_SEASON_DAYS;
use engine::games::{ClaimGameProgressionRequest, ProgressionClaimTarget};
use engine::progression::time::{DAY_MS, day_index};
use persistence::MemoryWorldStore;
use serde_json::json;
use server::error::ApiError;
use server::state::AppState;

use super::support::*;
use crate::common::{self, create_profile, send_json, session_cookie, test_app, test_app_full};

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
