use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::*;
use crate::common::{self, OPERATOR_KEY, bearer, create_profile, send_json, test_app_full};

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn preferences_get_patch_idempotency_and_bounds() {
    let (app, _state) = test_app_full(106).await;
    let profile_id = create_profile(&app, "Prefs Tester", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let defaults = get_cookie(&app, "/api/games/preferences", &cookie).await;
    assert_eq!(defaults.status, StatusCode::OK, "{:?}", defaults.json);
    assert_eq!(defaults.json["favorite_case_ids"], json!([]));
    assert_eq!(defaults.json["favorite_target_skus"], json!([]));
    assert_eq!(defaults.json["instant_resolve"], json!(false));
    assert_eq!(defaults.json["default_battle_mode"], json!("highest"));
    assert_eq!(defaults.json["auto_sell_threshold_cents"], Value::Null);
    assert!(defaults.json["revision"].is_u64());
    assert!(defaults.json["world_time_ms"].is_i64());
    let revision_before = defaults.json["revision"].as_u64().expect("revision");

    let missing_key = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[("Cookie", cookie.as_str())],
        Some(json!({ "instant_resolve": true })),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");
    let unchanged = get_cookie(&app, "/api/games/preferences", &cookie).await;
    assert_eq!(
        unchanged.json["revision"].as_u64(),
        Some(revision_before),
        "missing key request did not mutate"
    );

    let valid_body = json!({
        "favorite_case_ids": ["gcase_0001", "gcase_0002"],
        "instant_resolve": true,
        "default_battle_mode": "underdog",
        "auto_sell_threshold_cents": 500
    });
    let updated = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(valid_body.clone()),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json);
    assert_eq!(
        updated.json["favorite_case_ids"],
        json!(["gcase_0001", "gcase_0002"])
    );
    assert_eq!(updated.json["favorite_target_skus"], json!([]));
    assert_eq!(updated.json["instant_resolve"], json!(true));
    assert_eq!(updated.json["default_battle_mode"], json!("underdog"));
    assert_eq!(updated.json["auto_sell_threshold_cents"], json!(500));
    assert!(updated.json["revision"].as_u64().expect("revision") > revision_before);
    let updated_revision = updated.json["revision"].as_u64().expect("revision");

    let replay = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(valid_body),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, updated.json, "preferences replay identical");

    let same_key_other_body = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(json!({ "instant_resolve": false })),
    )
    .await;
    assert_eq!(same_key_other_body.status, StatusCode::CONFLICT);
    assert_eq!(
        same_key_other_body.json["error"]["code"],
        "idempotency_key_reused"
    );

    // Absent patch and explicit null serialize differently and therefore
    // cannot reuse the same key.
    let empty_patch = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-empty"),
        ],
        Some(json!({})),
    )
    .await;
    assert_eq!(empty_patch.status, StatusCode::OK, "{:?}", empty_patch.json);
    assert_eq!(empty_patch.json["auto_sell_threshold_cents"], json!(500));
    let reused_null = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-empty"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(reused_null.status, StatusCode::CONFLICT);
    assert_eq!(reused_null.json["error"]["code"], "idempotency_key_reused");

    // Explicit null on first use clears only the threshold.
    let cleared = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json);
    assert_eq!(cleared.json["auto_sell_threshold_cents"], Value::Null);
    assert_eq!(
        cleared.json["favorite_case_ids"],
        json!(["gcase_0001", "gcase_0002"])
    );
    assert_eq!(cleared.json["instant_resolve"], json!(true));
    assert_eq!(cleared.json["default_battle_mode"], json!("underdog"));
    assert!(cleared.json["revision"].as_u64().expect("revision") > updated_revision);

    let fetched = get_cookie(&app, "/api/games/preferences", &cookie).await;
    assert_eq!(fetched.status, StatusCode::OK);
    assert_eq!(fetched.json["auto_sell_threshold_cents"], Value::Null);
    assert_eq!(
        fetched.json["favorite_case_ids"],
        json!(["gcase_0001", "gcase_0002"])
    );
    assert_eq!(fetched.json["instant_resolve"], json!(true));

    let invalid_favorite = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-bad"),
        ],
        Some(json!({ "favorite_case_ids": ["gcase_9999"] })),
    )
    .await;
    assert_eq!(invalid_favorite.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        invalid_favorite.json["error"]["code"],
        "invalid_game_preferences"
    );
    let valid_after_error = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-bad"),
        ],
        Some(json!({ "instant_resolve": false })),
    )
    .await;
    assert_eq!(
        valid_after_error.status,
        StatusCode::OK,
        "{:?}",
        valid_after_error.json
    );
    assert_eq!(valid_after_error.json["instant_resolve"], json!(false));

    for body in [
        json!({ "favorite_case_ids": [], "favorite_target_skus": [], "auto_sell_threshold_cents": 0 }),
        json!({ "favorite_case_ids": ["gcase_0001", "gcase_0001"] }),
    ] {
        let response = send_json(
            &app,
            Method::PATCH,
            "/api/games/preferences",
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", "prefs-invalid-bound"),
            ],
            Some(body),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{:?}",
            response.json
        );
        assert_eq!(response.json["error"]["code"], "invalid_game_preferences");
    }

    let unknown_field = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-unknown"),
        ],
        Some(json!({ "stop_on_win": true })),
    )
    .await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown_field.json["error"]["code"], "invalid_request");
    let invalid_mode = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-mode"),
        ],
        Some(json!({ "default_battle_mode": "best_of_3" })),
    )
    .await;
    assert_eq!(invalid_mode.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid_mode.json["error"]["code"], "invalid_request");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn history_stats_feed_session_and_public_reads() {
    let (app, state) = test_app_full(107).await;
    let profile_id = create_profile(&app, "History Tester", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    for uri in [
        "/api/games/history",
        "/api/games/stats",
        "/api/games/preferences",
    ] {
        let response = get(&app, uri).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(response.json["error"]["code"], "unauthorized");
    }

    let open_one = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "hist-open-1"),
        ],
        Some(json!({ "qty": 3 })),
    )
    .await;
    assert_eq!(open_one.status, StatusCode::OK, "{:?}", open_one.json);
    let first_world_time = open_one.json["world_time_ms"].as_i64().expect("world time");
    let first_qualifying = open_one.json["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .filter(|outcome| outcome["estimated_value_cents"].as_i64().unwrap_or(0) >= 500)
        .count();

    let open_two = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0002/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "hist-open-2"),
        ],
        Some(json!({ "qty": 2 })),
    )
    .await;
    assert_eq!(open_two.status, StatusCode::OK, "{:?}", open_two.json);
    let second_qualifying = open_two.json["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .filter(|outcome| outcome["estimated_value_cents"].as_i64().unwrap_or(0) >= 500)
        .count();

    let history = get_cookie(&app, "/api/games/history", &cookie).await;
    assert_eq!(history.status, StatusCode::OK, "{:?}", history.json);
    assert_eq!(history.json["total"], json!(2));
    let items = history.json["items"].as_array().expect("items");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], json!("game_000002"));
    assert_eq!(items[1]["id"], json!("game_000001"));
    assert_eq!(items[0]["kind"], json!("case_open"));
    assert!(history.json["revision"].is_u64());
    assert!(history.json["world_time_ms"].is_i64());

    let page_one = get_cookie(&app, "/api/games/history?limit=1", &cookie).await;
    assert_eq!(page_one.status, StatusCode::OK, "{:?}", page_one.json);
    assert_eq!(page_one.json["total"], json!(2));
    assert_eq!(page_one.json["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(page_one.json["items"][0]["id"], json!("game_000002"));
    let cursor = page_one.json["next_cursor"]
        .as_str()
        .expect("next cursor")
        .to_string();
    assert_eq!(cursor, "o:1");
    let page_two = get_cookie(
        &app,
        &format!("/api/games/history?limit=1&cursor={cursor}"),
        &cookie,
    )
    .await;
    assert_eq!(page_two.status, StatusCode::OK, "{:?}", page_two.json);
    assert_eq!(page_two.json["items"][0]["id"], json!("game_000001"));
    assert_eq!(page_two.json["next_cursor"], Value::Null);

    for bad in [
        "/api/games/history?limit=0",
        "/api/games/history?limit=51",
        "/api/games/history?limit=abc",
        "/api/games/history?limit=1&limit=2",
        "/api/games/history?cursor=bad",
        "/api/games/history?cursor=o:",
        "/api/games/history?unknown=1",
    ] {
        let response = get_cookie(&app, bad, &cookie).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(
            response.json["error"]["code"], "invalid_request",
            "{bad}: {:?}",
            response.json
        );
    }

    let stats = get_cookie(&app, "/api/games/stats", &cookie).await;
    assert_eq!(stats.status, StatusCode::OK, "{:?}", stats.json);
    assert_eq!(stats.json["lifetime"]["cases_opened"], json!(5));
    assert_eq!(stats.json["lifetime"]["case_open_requests"], json!(2));
    assert_eq!(stats.json["history_limit"], json!(50));
    assert!(stats.json["season"]["season_index"].is_number());
    assert!(stats.json["revision"].is_u64());
    assert!(stats.json["world_time_ms"].is_i64());

    let feed = get(&app, "/api/games/feed").await;
    assert_eq!(feed.status, StatusCode::OK, "{:?}", feed.json);
    assert!(feed.json["revision"].is_u64());
    assert!(feed.json["world_time_ms"].is_i64());
    let feed_items = feed.json["items"].as_array().expect("feed items");
    let expected_feed_total = first_qualifying + second_qualifying;
    assert_eq!(feed.json["total"], json!(expected_feed_total));
    assert_eq!(feed_items.len(), expected_feed_total);
    assert!(
        expected_feed_total > 0,
        "open outcomes produced feed entries"
    );
    for item in feed_items {
        assert!(item["id"].is_string());
        assert!(item["kind"].is_string());
        assert!(item["actor_name"].is_string());
        assert!(item["value_cents"].as_i64().unwrap_or(0) >= 500);
        for forbidden in [
            "balance",
            "wallet",
            "password",
            "secret",
            "email",
            "vault_cents",
            "market_cents",
        ] {
            assert!(item.get(forbidden).is_none(), "feed leaks {forbidden}");
        }
    }
    // The second request's entries were inserted newest-first in front of the
    // first request's entries.
    let second_feed = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0002/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "hist-open-3"),
        ],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(second_feed.status, StatusCode::OK, "{:?}", second_feed.json);
    let feed_after = get(&app, "/api/games/feed?limit=50").await;
    assert_eq!(feed_after.status, StatusCode::OK);
    let feed_after_items = feed_after.json["items"].as_array().expect("feed");
    assert!(feed_after_items.len() >= feed_items.len());
    let added = second_feed.json["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .filter(|outcome| outcome["estimated_value_cents"].as_i64().unwrap_or(0) >= 500)
        .count();
    if added > 0 {
        assert_eq!(feed_after_items.len(), feed_items.len() + added);
        let newest = &feed_after_items[0];
        assert!(newest["value_cents"].as_i64().unwrap_or(0) >= 500);
        let second_skus: Vec<&str> = second_feed.json["outcomes"]
            .as_array()
            .expect("outcomes")
            .iter()
            .filter(|outcome| outcome["estimated_value_cents"].as_i64().unwrap_or(0) >= 500)
            .filter_map(|outcome| outcome["sku"].as_str())
            .collect();
        assert!(
            second_skus.contains(&newest["sku"].as_str().unwrap_or_default()),
            "newest feed entry comes from the latest open"
        );
    }
    for bad in [
        "/api/games/feed?limit=0",
        "/api/games/feed?limit=51",
        "/api/games/feed?limit=abc",
        "/api/games/feed?limit=1&limit=2",
        "/api/games/feed?unknown=1",
    ] {
        let response = get(&app, bad).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(response.json["error"]["code"], "invalid_request");
    }
    let _ = first_world_time;
}

#[tokio::test]
async fn retired_profile_and_session_auth_errors() {
    let (app, state) = test_app_full(108).await;
    let alice = create_profile(&app, "Retired Games", "standard").await;
    let (alice_cookie, _) = common::select_profile(&app, &alice, false).await;

    // No session / missing cookie: 401 unauthorized.
    for uri in [
        "/api/games/history",
        "/api/games/stats",
        "/api/games/preferences",
    ] {
        let response = get(&app, uri).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(response.json["error"]["code"], "unauthorized");
    }
    let patch_no_session = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[("X-Idempotency-Key", "no-session")],
        Some(json!({ "instant_resolve": true })),
    )
    .await;
    assert_eq!(patch_no_session.status, StatusCode::UNAUTHORIZED);
    let open_no_session = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("X-Idempotency-Key", "no-session-open")],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(open_no_session.status, StatusCode::UNAUTHORIZED);

    // Tampered cookie: 401 unauthorized.
    let tampered = get_cookie(&app, "/api/games/stats", "vault_session=bad.value").await;
    assert_eq!(tampered.status, StatusCode::UNAUTHORIZED);

    // Retired profile with the session still bound -> 409 profile_retired.
    {
        let mut world = state.world.lock().await;
        let profile = world.profile_mut(&alice).expect("profile exists");
        profile.retired = true;
    }
    for uri in [
        "/api/games/history",
        "/api/games/stats",
        "/api/games/preferences",
    ] {
        let response = get_cookie(&app, uri, &alice_cookie).await;
        assert_eq!(response.status, StatusCode::CONFLICT, "{uri}");
        assert_eq!(response.json["error"]["code"], "profile_retired", "{uri}");
    }
    let preview_retired = send_json(
        &app,
        Method::POST,
        "/api/games/result-actions/sell-to-vault/preview",
        &[("Cookie", alice_cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": "stk_missing" }],
            "threshold_cents": 1000
        })),
    )
    .await;
    assert_eq!(preview_retired.status, StatusCode::CONFLICT);
    assert_eq!(preview_retired.json["error"]["code"], "profile_retired");
    let patch_retired = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", alice_cookie.as_str()),
            ("X-Idempotency-Key", "retired-patch"),
        ],
        Some(json!({ "instant_resolve": true })),
    )
    .await;
    assert_eq!(patch_retired.status, StatusCode::CONFLICT);
    assert_eq!(patch_retired.json["error"]["code"], "profile_retired");

    // Operator retirement ends the session; a stale cookie reports
    // no_active_session and a different profile's session reports mismatch.
    {
        let mut world = state.world.lock().await;
        world.active_session = None;
    }
    let bob = create_profile(&app, "Bob Games", "standard").await;
    let (bob_cookie, _) = common::select_profile(&app, &bob, true).await;
    let alice_stale = get_cookie(&app, "/api/games/stats", &alice_cookie).await;
    assert_eq!(alice_stale.status, StatusCode::CONFLICT);
    assert_eq!(
        alice_stale.json["error"]["code"], "session_mismatch",
        "{:?}",
        alice_stale.json
    );

    let leave = send_json(
        &app,
        Method::POST,
        "/api/session/leave",
        &[("Cookie", bob_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(leave.status, StatusCode::OK, "{:?}", leave.json);
    let after_leave = get_cookie(&app, "/api/games/stats", &bob_cookie).await;
    assert_eq!(after_leave.status, StatusCode::CONFLICT);
    assert_eq!(after_leave.json["error"]["code"], "no_active_session");

    // Operator retire on an active profile cleans the active session.
    let carol = create_profile(&app, "Carol Games", "standard").await;
    let (carol_cookie, _) = common::select_profile(&app, &carol, false).await;
    let retire = send_json(
        &app,
        Method::POST,
        &format!("/api/operator/profiles/{carol}/retire"),
        &[("Authorization", bearer(OPERATOR_KEY).as_str())],
        None,
    )
    .await;
    assert_eq!(retire.status, StatusCode::OK, "{:?}", retire.json);
    let carol_stale = get_cookie(&app, "/api/games/stats", &carol_cookie).await;
    assert_eq!(carol_stale.status, StatusCode::CONFLICT);
    assert_eq!(carol_stale.json["error"]["code"], "no_active_session");
}
