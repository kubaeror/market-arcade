//! Task 16 route integration tests: profile-scoped trade journal annotations.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    let headers: Vec<(&str, &str)> = cookie.map(|c| vec![("Cookie", c)]).unwrap_or_default();
    send_json(app, method, uri, &headers, body).await
}

#[tokio::test]
async fn trade_journal_notes_persist_and_are_profile_scoped() {
    let (app, _state) = test_app(16).await;
    let alice = create_profile(&app, "Journal Alice", "standard").await;
    let bob = create_profile(&app, "Journal Bob", "standard").await;

    // Auth required for every route.
    let anon = call(&app, Method::GET, "/api/trade-journal", None, None).await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED);
    let anon_put = call(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-1",
        None,
        Some(json!({ "note": "x" })),
    )
    .await;
    assert_eq!(anon_put.status, StatusCode::UNAUTHORIZED);

    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let empty = call(
        &app,
        Method::GET,
        "/api/trade-journal",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json["items"], json!([]));
    assert_eq!(empty.json["total"], 0);
    assert_eq!(empty.json["profile_id"], alice);

    let created = call(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-42",
        Some(&alice_cookie),
        Some(json!({
            "tags": ["Flip", " Event play ", "flip"],
            "note": "  Bought the dip after a whale print.  ",
            "thesis": "Float is thin; catalyst next week."
        })),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.json);
    assert_eq!(created.json["note"]["entry_id"], "tape-42");
    assert_eq!(created.json["note"]["tags"], json!(["Flip", "Event play"]));
    assert_eq!(
        created.json["note"]["note"],
        "Bought the dip after a whale print."
    );
    assert_eq!(
        created.json["note"]["thesis"],
        "Float is thin; catalyst next week."
    );
    assert!(created.json["revision"].as_u64().unwrap_or(0) > 0);

    // Partial updates keep omitted fields.
    let patched = call(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-42",
        Some(&alice_cookie),
        Some(json!({ "note": "Updated note" })),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK);
    assert_eq!(patched.json["note"]["note"], "Updated note");
    assert_eq!(patched.json["note"]["tags"], json!(["Flip", "Event play"]));
    assert_eq!(
        patched.json["note"]["thesis"],
        "Float is thin; catalyst next week."
    );

    // No-op updates (identical validated values) return the stored annotation
    // unchanged, keep updated_at_ms and do not bump revision or persist.
    let noop = call(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-42",
        Some(&alice_cookie),
        Some(json!({ "note": "Updated note" })),
    )
    .await;
    assert_eq!(noop.status, StatusCode::OK, "{:?}", noop.json);
    assert_eq!(noop.json["note"], patched.json["note"]);
    assert_eq!(noop.json["revision"], patched.json["revision"]);

    // A real change still bumps revision and updates the timestamp.
    let touched = call(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-42",
        Some(&alice_cookie),
        Some(json!({ "thesis": "Float is thin; catalyst moved up a week." })),
    )
    .await;
    assert_eq!(touched.status, StatusCode::OK);
    assert!(
        touched.json["revision"].as_u64().unwrap_or(0)
            > noop.json["revision"].as_u64().unwrap_or(0)
    );
    assert_eq!(touched.json["note"]["note"], "Updated note");
    assert_eq!(touched.json["note"]["tags"], json!(["Flip", "Event play"]));

    let second = call(
        &app,
        Method::PUT,
        "/api/trade-journal/quiet-qled_000001",
        Some(&alice_cookie),
        Some(json!({ "tags": ["Quiet exit"] })),
    )
    .await;
    assert_eq!(second.status, StatusCode::OK);

    let listed = call(
        &app,
        Method::GET,
        "/api/trade-journal",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json["total"], 2);
    assert_eq!(listed.json["items"][0]["entry_id"], "quiet-qled_000001");
    assert_eq!(listed.json["items"][1]["entry_id"], "tape-42");

    // Another profile sees none of Alice's annotations.
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let bob_list = call(
        &app,
        Method::GET,
        "/api/trade-journal",
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(bob_list.status, StatusCode::OK);
    assert_eq!(bob_list.json["items"], json!([]));
    assert_eq!(bob_list.json["total"], 0);

    // Validation errors are structured 400s.
    let bad_id = call(
        &app,
        Method::PUT,
        "/api/trade-journal/bad%20id",
        Some(&bob_cookie),
        Some(json!({ "note": "x" })),
    )
    .await;
    assert_eq!(bad_id.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_id.json["error"]["code"], "invalid_trade_journal");
    let bad_tags = call(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-1",
        Some(&bob_cookie),
        Some(json!({ "tags": ["a", "b", "c", "d", "e", "f", "g", "h", "i"] })),
    )
    .await;
    assert_eq!(bad_tags.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_tags.json["error"]["code"], "invalid_trade_journal");
    let bad_note = call(
        &app,
        Method::PUT,
        "/api/trade-journal/tape-1",
        Some(&bob_cookie),
        Some(json!({ "note": "x".repeat(2_001) })),
    )
    .await;
    assert_eq!(bad_note.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_note.json["error"]["code"], "invalid_trade_journal");

    // Delete (idempotent) and switch back to Alice to confirm persistence.
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let deleted = call(
        &app,
        Method::DELETE,
        "/api/trade-journal/tape-42",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK);
    assert_eq!(deleted.json["removed"], true);
    let deleted_again = call(
        &app,
        Method::DELETE,
        "/api/trade-journal/tape-42",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(deleted_again.status, StatusCode::OK);
    assert_eq!(deleted_again.json["removed"], false);
    let after = call(
        &app,
        Method::GET,
        "/api/trade-journal",
        Some(&alice_cookie),
        None,
    )
    .await;
    assert_eq!(after.json["total"], 1);
    assert_eq!(after.json["items"][0]["entry_id"], "quiet-qled_000001");
}
