//! T25/T26 profile preference API: bounded, versioned, idempotent bulk
//! presets and basket templates with catalog SKU validation.
#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> common::TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

#[tokio::test]
async fn profile_preferences_get_patch_roundtrip_idempotency_and_bounds() {
    let (app, _state) = test_app(109).await;
    let profile_id = create_profile(&app, "Prefs Holder", "casual").await;
    let (cookie, _) = select_profile(&app, &profile_id, false).await;

    let defaults = get_cookie(&app, "/api/me/preferences", &cookie).await;
    assert_eq!(defaults.status, StatusCode::OK, "{:?}", defaults.json);
    assert_eq!(defaults.json["schema_version"], json!(1));
    assert_eq!(defaults.json["bulk_presets"], json!([]));
    assert_eq!(defaults.json["basket_templates"], json!([]));
    let revision_before = defaults.json["revision"].as_u64().expect("revision");

    let unauthorized = send_json(&app, Method::GET, "/api/me/preferences", &[], None).await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);

    let missing_key = send_json(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &[("Cookie", cookie.as_str())],
        Some(json!({ "schema_version": 1 })),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");

    let preset = json!({
        "id": "preset_1",
        "name": "Quick cases",
        "kind": "listing",
        "price_offset_bps": -250,
        "sku_filters": ["crate-4669_stack"],
        "group_qty_cap": 25,
        "sort_by": "value",
        "sort_dir": "desc"
    });
    let template = json!({
        "id": "template_1",
        "name": "Case run",
        "legs": [{ "sku": "crate-4669_stack", "qty": 2, "price_cents": 150 }]
    });
    let body = json!({
        "schema_version": 1,
        "bulk_presets": [preset.clone()],
        "basket_templates": [template.clone()]
    });
    let updated = send_json(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(body.clone()),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json);
    assert_eq!(updated.json["schema_version"], json!(1));
    assert_eq!(
        updated.json["bulk_presets"][0]["name"],
        json!("Quick cases")
    );
    assert_eq!(
        updated.json["bulk_presets"][0]["price_offset_bps"],
        json!(-250)
    );
    assert_eq!(
        updated.json["basket_templates"][0]["legs"][0]["price_cents"],
        json!(150)
    );
    assert!(updated.json["revision"].as_u64().expect("revision") > revision_before);

    let replay = send_json(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(body),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, updated.json, "preferences replay identical");

    let reused = send_json(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(json!({ "schema_version": 1, "bulk_presets": [] })),
    )
    .await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.json["error"]["code"], "idempotency_key_reused");

    for invalid in [
        json!({ "schema_version": 2 }),
        json!({ "bulk_presets": [{
            "id": "bad id!",
            "name": "Bad",
            "kind": "listing",
            "price_offset_bps": 0,
            "sku_filters": [],
            "group_qty_cap": 10,
            "sort_by": "value",
            "sort_dir": "desc"
        }] }),
        json!({ "bulk_presets": [{
            "id": "p2",
            "name": "Offset",
            "kind": "listing",
            "price_offset_bps": 5001,
            "sku_filters": [],
            "group_qty_cap": 10,
            "sort_by": "value",
            "sort_dir": "desc"
        }] }),
        json!({ "bulk_presets": [{
            "id": "p3",
            "name": "Unknown sku",
            "kind": "vault_sell",
            "price_offset_bps": 0,
            "sku_filters": ["skin-does-not-exist_ft_normal"],
            "group_qty_cap": 10,
            "sort_by": "value",
            "sort_dir": "desc"
        }] }),
        json!({ "basket_templates": [{
            "id": "t_bad",
            "name": "Bad price",
            "legs": [{ "sku": "crate-4669_stack", "qty": 1, "price_cents": 0 }]
        }] }),
        json!({ "basket_templates": [{
            "id": "t_bad_sku",
            "name": "Bad sku",
            "legs": [{ "sku": "skin-does-not-exist_ft_normal", "qty": 1, "price_cents": 10 }]
        }] }),
        json!({ "unknown_field": true }),
    ] {
        let response = send_json(
            &app,
            Method::PATCH,
            "/api/me/preferences",
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", "prefs-invalid"),
            ],
            Some(invalid.clone()),
        )
        .await;
        assert!(
            response.status == StatusCode::BAD_REQUEST
                || response.status == StatusCode::UNPROCESSABLE_ENTITY,
            "expected rejection for {invalid}, got {} {:?}",
            response.status,
            response.json
        );
        if response.status == StatusCode::BAD_REQUEST {
            assert_eq!(
                response.json["error"]["code"], "invalid_profile_preferences",
                "{invalid}"
            );
        }
    }

    let fetched = get_cookie(&app, "/api/me/preferences", &cookie).await;
    assert_eq!(fetched.status, StatusCode::OK);
    assert_eq!(
        fetched.json["bulk_presets"][0]["name"],
        json!("Quick cases")
    );
    assert_eq!(
        fetched.json["basket_templates"].as_array().map(Vec::len),
        Some(1)
    );

    let cleared = send_json(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-clear"),
        ],
        Some(json!({ "bulk_presets": [] })),
    )
    .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json);
    assert_eq!(cleared.json["bulk_presets"], json!([]));
    assert_eq!(
        cleared.json["basket_templates"].as_array().map(Vec::len),
        Some(1)
    );

    // Explicit JSON null is documented as unchanged (same as absent); only []
    // clears an array.
    let null_patch = send_json(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-null"),
        ],
        Some(json!({
            "schema_version": null,
            "bulk_presets": null,
            "basket_templates": null
        })),
    )
    .await;
    assert_eq!(null_patch.status, StatusCode::OK, "{:?}", null_patch.json);
    assert_eq!(null_patch.json["bulk_presets"], json!([]));
    assert_eq!(
        null_patch.json["basket_templates"].as_array().map(Vec::len),
        Some(1)
    );

    // Cross-profile/session isolation: another profile sees defaults, writes
    // only its own document, and Alice's stored preferences remain untouched.
    let leave = send_json(
        &app,
        Method::POST,
        "/api/session/leave",
        &[("Cookie", cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(leave.status, StatusCode::OK, "{:?}", leave.json);
    let bob = create_profile(&app, "Second Prefs Holder", "casual").await;
    let (bob_cookie, _) = select_profile(&app, &bob, false).await;
    let bob_defaults = get_cookie(&app, "/api/me/preferences", &bob_cookie).await;
    assert_eq!(
        bob_defaults.status,
        StatusCode::OK,
        "{:?}",
        bob_defaults.json
    );
    assert_eq!(bob_defaults.json["bulk_presets"], json!([]));
    assert_eq!(bob_defaults.json["basket_templates"], json!([]));
    let bob_patch = send_json(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &[
            ("Cookie", bob_cookie.as_str()),
            ("X-Idempotency-Key", "bob-prefs"),
        ],
        Some(json!({
            "bulk_presets": [{
                "id": "bob_preset",
                "name": "Bob only",
                "kind": "vault_sell",
                "price_offset_bps": 100,
                "sku_filters": ["crate-4669_stack"],
                "group_qty_cap": 3,
                "sort_by": "value",
                "sort_dir": "asc"
            }]
        })),
    )
    .await;
    assert_eq!(bob_patch.status, StatusCode::OK, "{:?}", bob_patch.json);
    assert_eq!(bob_patch.json["bulk_presets"][0]["name"], json!("Bob only"));
    assert_eq!(bob_patch.json["basket_templates"], json!([]));
    let (alice_cookie_again, _) = select_profile(&app, &profile_id, true).await;
    let alice_fetched = get_cookie(&app, "/api/me/preferences", &alice_cookie_again).await;
    assert_eq!(
        alice_fetched.status,
        StatusCode::OK,
        "{:?}",
        alice_fetched.json
    );
    assert_eq!(alice_fetched.json["bulk_presets"], json!([]));
    assert_eq!(
        alice_fetched.json["basket_templates"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    let stale_bob = get_cookie(&app, "/api/me/preferences", &bob_cookie).await;
    assert_eq!(stale_bob.status, StatusCode::CONFLICT);
    assert_eq!(stale_bob.json["error"]["code"], "session_mismatch");

    let too_many: Vec<Value> = (0..=20)
        .map(|index| {
            json!({
                "id": format!("preset_{index}"),
                "name": format!("Preset {index}"),
                "kind": "listing",
                "price_offset_bps": 0,
                "sku_filters": [],
                "group_qty_cap": 10,
                "sort_by": "value",
                "sort_dir": "desc"
            })
        })
        .collect();
    let capped = send_json(
        &app,
        Method::PATCH,
        "/api/me/preferences",
        &[
            ("Cookie", alice_cookie_again.as_str()),
            ("X-Idempotency-Key", "prefs-cap"),
        ],
        Some(json!({ "bulk_presets": too_many })),
    )
    .await;
    assert_eq!(capped.status, StatusCode::BAD_REQUEST);
    assert_eq!(capped.json["error"]["code"], "invalid_profile_preferences");
}
