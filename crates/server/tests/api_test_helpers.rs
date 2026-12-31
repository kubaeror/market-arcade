//! Task 17 test-helper route coverage: campaign/quest-state helpers are absent
//! by default and behave deterministically when `TEST_HELPERS=1`.

mod common;

use axum::http::{Method, StatusCode};
use common::{
    create_profile, select_profile, send_json, send_raw, test_app, test_app_with_helpers,
};
use serde_json::json;

#[tokio::test]
async fn campaign_and_quest_helpers_are_disabled_by_default() {
    let (app, _state) = test_app(915).await;
    for (path, body) in [
        (
            "/api/test/campaign",
            json!({ "profile_id": "p_0001", "chapter": 7 }),
        ),
        (
            "/api/test/quests",
            json!({ "profile_id": "p_0001", "quest_id": "camp_1_1", "status": "completed" }),
        ),
    ] {
        let response = send_json(&app, Method::POST, path, &[], Some(body)).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(response.json["error"]["code"], "not_found");
    }
}

#[tokio::test]
async fn campaign_and_quest_helpers_advance_progress_for_e2e_setup() {
    let (app, _state) = test_app_with_helpers(916).await;
    let alice = create_profile(&app, "Helper Alice", "standard").await;

    let invalid_chapter = send_json(
        &app,
        Method::POST,
        "/api/test/campaign",
        &[],
        Some(json!({ "profile_id": alice, "chapter": 17 })),
    )
    .await;
    assert_eq!(invalid_chapter.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_chapter.json["error"]["code"], "invalid_chapter");

    let campaign = send_json(
        &app,
        Method::POST,
        "/api/test/campaign",
        &[],
        Some(json!({ "profile_id": alice, "chapter": 7 })),
    )
    .await;
    assert_eq!(campaign.status, StatusCode::OK, "{:?}", campaign.json);
    assert_eq!(campaign.json["current_chapter"], 8);
    assert_eq!(campaign.json["paths_unlocked"], true);
    assert_eq!(
        campaign.json["completed_chapters"].as_array().map(Vec::len),
        Some(7)
    );

    let unknown = send_json(
        &app,
        Method::POST,
        "/api/test/quests",
        &[],
        Some(json!({ "profile_id": alice, "quest_id": "missing_quest", "status": "completed" })),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "quest_not_found");

    let invalid_status = send_json(
        &app,
        Method::POST,
        "/api/test/quests",
        &[],
        Some(json!({ "profile_id": alice, "quest_id": "camp_8_1", "status": "claimed" })),
    )
    .await;
    assert_eq!(invalid_status.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_status.json["error"]["code"], "invalid_quest_status");

    let quest = send_json(
        &app,
        Method::POST,
        "/api/test/quests",
        &[],
        Some(json!({ "profile_id": alice, "quest_id": "camp_8_1", "status": "completed" })),
    )
    .await;
    assert_eq!(quest.status, StatusCode::OK, "{:?}", quest.json);
    assert_eq!(quest.json["status"], "completed");

    let (cookie, _) = select_profile(&app, &alice, false).await;
    let list = send_json(
        &app,
        Method::GET,
        "/api/quests",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(list.status, StatusCode::OK);
    let items = list.json["items"].as_array().expect("quest items");
    let camp_8_1 = items
        .iter()
        .find(|item| item["id"] == "camp_8_1")
        .expect("camp_8_1 present");
    assert_eq!(camp_8_1["status"], "completed");
    assert_eq!(list.json["campaign"]["paths_unlocked"], true);

    let paths = send_json(
        &app,
        Method::GET,
        "/api/paths",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(paths.status, StatusCode::OK);
    assert_eq!(paths.json["campaign"]["paths_unlocked"], true);
}

#[tokio::test]
async fn test_helper_routes_share_api_body_limit() {
    let (app, _state) = test_app_with_helpers(917).await;
    let huge = format!("{{\"padding\":\"{}\"}}", "a".repeat(70 * 1024));
    let too_large = send_raw(
        &app,
        Method::POST,
        "/api/test/funds",
        Some("application/json"),
        huge,
    )
    .await;
    assert_eq!(too_large.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(too_large.json["error"]["code"], "payload_too_large");
}
