use std::fs;
use std::path::PathBuf;

use axum::http::{Method, StatusCode};
use axum::response::IntoResponse;
use engine::WorldError;
use serde_json::{Value, json};
use server::error::ApiError;

use super::support::*;
use crate::common::{self, create_profile, test_app, test_app_full};

#[tokio::test]
async fn battle_route_validation_and_mode_errors() {
    let (app, state) = test_app_full(5141).await;
    let profile_id = create_profile(&app, "Battle Validation", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let world_time = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, world_time).await;
    let (_aligned_case, off_season_case, event_case) = seasonal_case_ids(&state).await;
    let snapshot = world_snapshot(&state).await;
    let quote_headers = [("Cookie", cookie.as_str())];

    for (label, body, expected_code, expected_field) in [
        (
            "zero cases",
            json!({ "case_ids": [], "opponents": 1 }),
            "invalid_game_request",
            "case_ids",
        ),
        (
            "six cases",
            json!({
                "case_ids": [CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE],
                "opponents": 1
            }),
            "invalid_game_request",
            "case_ids",
        ),
        (
            "zero opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 0 }),
            "invalid_game_request",
            "opponents",
        ),
        (
            "four opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 4 }),
            "invalid_game_request",
            "opponents",
        ),
        (
            "unknown case",
            json!({ "case_ids": ["gcase_9999"], "opponents": 1 }),
            "game_case_not_found",
            "case_ids",
        ),
        (
            "off season",
            json!({ "case_ids": [off_season_case], "opponents": 1 }),
            "game_case_unavailable_season",
            "case_ids",
        ),
    ] {
        let response = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{label}: {:?}",
            response.json()
        );
        let json = response.json();
        assert_eq!(json["valid"], json!(false), "{label}: {json}");
        assert_eq!(json["can_execute"], json!(false), "{label}: {json}");
        let errors = json["errors"].as_array().expect("quote errors");
        assert!(!errors.is_empty(), "{label}");
        assert_eq!(
            errors[0]["code"],
            json!(expected_code),
            "{label}: {errors:?}"
        );
        assert_eq!(errors[0]["field"], json!(expected_field), "{label}");
        if expected_code == "game_case_unavailable_season" {
            let card = &json["case_cards"][0];
            assert_eq!(card["id"], json!(off_season_case));
            assert_eq!(card["available"], json!(false));
            assert_eq!(card["unavailable_reason"], json!("season"));
        }
        assert_no_favorite_fields(&json, label);
    }

    for body in [
        json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "mode": "cheapest" }),
        json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "bogus": true }),
    ] {
        let rejected = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
        assert_eq!(
            rejected.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{:?}",
            rejected.json()
        );
        assert_eq!(rejected.json()["error"]["code"], json!("invalid_request"));
    }
    let malformed_quote =
        request_raw(&app, Method::POST, QUOTE_URI, &quote_headers, Some("{")).await;
    assert_eq!(malformed_quote.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        malformed_quote.json()["error"]["code"],
        json!("invalid_request")
    );
    let anonymous_quote = post_json_raw(
        &app,
        QUOTE_URI,
        &[],
        &json!({ "case_ids": [CHEAP_CASE], "opponents": 1 }),
    )
    .await;
    assert_eq!(anonymous_quote.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        anonymous_quote.json()["error"]["code"],
        json!("unauthorized")
    );
    assert_eq!(
        world_snapshot(&state).await,
        snapshot,
        "quote validation failures must not mutate"
    );

    for (index, (label, body, expected_status, expected_code)) in [
        (
            "zero cases",
            json!({ "case_ids": [], "opponents": 1 }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            "six cases",
            json!({
                "case_ids": [CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE],
                "opponents": 1
            }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            "zero opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 0 }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            "four opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 4 }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            "unknown case",
            json!({ "case_ids": ["gcase_9999"], "opponents": 1 }),
            StatusCode::NOT_FOUND,
            "game_case_not_found",
        ),
        (
            "off season",
            json!({ "case_ids": [off_season_case], "opponents": 1 }),
            StatusCode::CONFLICT,
            "game_case_unavailable_season",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("battle-invalid-{index}");
        let response = post_json_raw(
            &app,
            EXECUTE_URI,
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", key.as_str()),
            ],
            &body,
        )
        .await;
        assert_eq!(
            response.status,
            expected_status,
            "{label}: {:?}",
            response.json()
        );
        assert_eq!(
            response.json()["error"]["code"],
            json!(expected_code),
            "{label}: {:?}",
            response.json()
        );
        assert_eq!(
            world_snapshot(&state).await,
            snapshot,
            "{label}: failed execute must not mutate world"
        );
    }

    for (index, body) in [
        json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "mode": "cheapest" }),
        json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "bogus": true }),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("battle-invalid-json-{index}");
        let response = post_json_raw(
            &app,
            EXECUTE_URI,
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", key.as_str()),
            ],
            &body,
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{:?}",
            response.json()
        );
        assert_eq!(response.json()["error"]["code"], json!("invalid_request"));
    }
    let malformed_execute = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-malformed"),
        ],
        Some("{"),
    )
    .await;
    assert_eq!(malformed_execute.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        malformed_execute.json()["error"]["code"],
        json!("invalid_request")
    );
    let anonymous_execute = post_json_raw(
        &app,
        EXECUTE_URI,
        &[("X-Idempotency-Key", "battle-anon")],
        &json!({ "case_ids": [CHEAP_CASE], "opponents": 1 }),
    )
    .await;
    assert_eq!(anonymous_execute.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        anonymous_execute.json()["error"]["code"],
        json!("unauthorized")
    );
    assert_eq!(world_snapshot(&state).await, snapshot);

    clear_world_events(&state).await;
    let after_clear = world_snapshot(&state).await;
    let event_body = json!({ "case_ids": [event_case], "opponents": 1 });
    let event_quote = post_json_raw(&app, QUOTE_URI, &quote_headers, &event_body).await;
    assert_eq!(
        event_quote.status,
        StatusCode::OK,
        "{:?}",
        event_quote.json()
    );
    let eq = event_quote.json();
    assert_eq!(eq["valid"], json!(false));
    assert_eq!(
        eq["errors"][0]["code"],
        json!("game_case_unavailable_event")
    );
    assert_eq!(eq["case_cards"][0]["id"], json!(event_case));
    assert_eq!(eq["case_cards"][0]["available"], json!(false));
    assert_eq!(eq["case_cards"][0]["unavailable_reason"], json!("event"));
    assert_eq!(world_snapshot(&state).await, after_clear);

    let event_execute = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-event-off"),
        ],
        &event_body,
    )
    .await;
    assert_eq!(
        event_execute.status,
        StatusCode::CONFLICT,
        "{:?}",
        event_execute.json()
    );
    assert_eq!(
        event_execute.json()["error"]["code"],
        json!("game_case_unavailable_event")
    );
    assert_eq!(world_snapshot(&state).await, after_clear);

    let (curated, _curated_state) = test_app(5142).await;
    let curated_profile = create_profile(&curated, "Curated Battle", "standard").await;
    let (curated_cookie, _) = common::select_profile(&curated, &curated_profile, false).await;
    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let curated_quote = post_json_raw(
        &curated,
        QUOTE_URI,
        &[("Cookie", curated_cookie.as_str())],
        &body,
    )
    .await;
    assert_eq!(curated_quote.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        curated_quote.json()["error"]["code"],
        json!("games_unavailable")
    );
    let curated_execute = post_json_raw(
        &curated,
        EXECUTE_URI,
        &[
            ("Cookie", curated_cookie.as_str()),
            ("X-Idempotency-Key", "curated-battle"),
        ],
        &body,
    )
    .await;
    assert_eq!(curated_execute.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        curated_execute.json()["error"]["code"],
        json!("games_unavailable")
    );
}

#[tokio::test]
async fn battle_error_mapping_and_docs_parity() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let docs = fs::read_to_string(root.join("docs/API.md")).expect("read docs/API.md");
    for row in [
        "| `POST` | `/api/games/battles/quote` | session cookie |",
        "| `POST` | `/api/games/battles` | session cookie |",
    ] {
        assert!(docs.contains(row), "docs/API.md route index missing {row}");
    }
    for phrase in [
        "games.battles.execute",
        "/api/games/battles/quote",
        "/api/games/battles",
        "BattleRequest",
        "BattleQuote",
        "BattleResult",
        "insufficient_battle_bots",
        "game_case_unavailable_season",
        "game_case_unavailable_event",
        "game_case_not_found",
        "insufficient_funds",
        "invalid_game_request",
        "games_unavailable",
        "idempotency_key_reused",
        "requested",
        "available",
        "no ETag",
    ] {
        assert!(
            docs.contains(phrase),
            "docs/API.md missing battle contract phrase `{phrase}`"
        );
    }

    for (err, expected_status, expected_code) in [
        (
            WorldError::InsufficientBattleBots {
                requested: 3,
                available: 1,
            },
            StatusCode::CONFLICT,
            "insufficient_battle_bots",
        ),
        (
            WorldError::GameCaseUnavailableSeason("gcase_0030".to_string()),
            StatusCode::CONFLICT,
            "game_case_unavailable_season",
        ),
        (
            WorldError::GameCaseUnavailableEvent("gcase_0032".to_string()),
            StatusCode::CONFLICT,
            "game_case_unavailable_event",
        ),
        (
            WorldError::GameCaseNotFound("gcase_9999".to_string()),
            StatusCode::NOT_FOUND,
            "game_case_not_found",
        ),
        (
            WorldError::InsufficientFunds {
                required_cents: 28,
                available_cents: 0,
            },
            StatusCode::BAD_REQUEST,
            "insufficient_funds",
        ),
        (
            WorldError::InvalidGameRequest("bad battle".to_string()),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            WorldError::GamesUnavailable,
            StatusCode::SERVICE_UNAVAILABLE,
            "games_unavailable",
        ),
    ] {
        let response = ApiError::from(err).into_response();
        assert_eq!(response.status(), expected_status, "{expected_code}");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("error body");
        let json: Value = serde_json::from_slice(&bytes).expect("error json");
        assert_eq!(json["error"]["code"], json!(expected_code));
        if expected_code == "insufficient_battle_bots" {
            assert_eq!(json["error"]["requested"], json!(3));
            assert_eq!(json["error"]["available"], json!(1));
        }
        if expected_code == "insufficient_funds" {
            assert_eq!(json["error"]["required_cents"], json!(28));
            assert_eq!(json["error"]["available_cents"], json!(0));
        }
    }
}
