//! Operator profile listing, retire, world summary and reset route tests.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, bearer, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

async fn op_get(app: &Router, uri: &str) -> TestResponse {
    let good = bearer(common::OPERATOR_KEY);
    send_json(
        app,
        Method::GET,
        uri,
        &[("Authorization", good.as_str())],
        None,
    )
    .await
}

async fn op_post(app: &Router, uri: &str, body: Option<Value>) -> TestResponse {
    let good = bearer(common::OPERATOR_KEY);
    send_json(
        app,
        Method::POST,
        uri,
        &[("Authorization", good.as_str())],
        body,
    )
    .await
}

async fn get_with_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

#[tokio::test]
async fn operator_profiles_and_retire_flow() {
    let (app, state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    // Open a resting Market buy order so retirement must cancel/refund escrow.
    let order = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[("Cookie", alice_cookie.as_str())],
        Some(json!({
            "kind": "limit",
            "side": "buy",
            "sku": "sticker-34_stack",
            "price_cents": 100,
            "qty": 1
        })),
    )
    .await;
    assert_eq!(order.status, StatusCode::OK, "{:?}", order.json);
    let order_id = order.json["order"]["id"]
        .as_str()
        .expect("order id")
        .to_string();
    let profiles_missing = send_json(&app, Method::GET, "/api/operator/profiles", &[], None).await;
    assert_eq!(profiles_missing.status, StatusCode::UNAUTHORIZED);

    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.status, StatusCode::OK);
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], alice);
    assert_eq!(profiles.json["items"][0]["retired"], false);
    assert_eq!(profiles.json["items"][0]["is_playing"], true);
    assert_eq!(profiles.json["active_session"]["profile_id"], alice);

    let missing = op_post(&app, "/api/operator/profiles/p_missing/retire", None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "profile_not_found");
    let retired = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        None,
    )
    .await;
    assert_eq!(retired.status, StatusCode::OK);
    assert_eq!(retired.json["session_ended"], true);
    assert_eq!(retired.json["profile"]["id"], alice);
    assert_eq!(retired.json["profile"]["retired"], true);
    assert_eq!(retired.json["profile"]["is_playing"], false);
    assert!(retired.json["profile"]["retired_at_ms"].as_i64().is_some());
    assert_eq!(retired.json["profile"]["escrow"]["market_cents"], 0);
    assert_eq!(retired.json["profile"]["escrow"]["vault_cents"], 0);
    {
        let world = state.world.lock().await;
        let stored = world.market.orders.get(&order_id).expect("order history");
        assert_eq!(stored.status, engine::market::OrderStatus::Cancelled);
    }

    let status = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(status.json["active_session"], Value::Null);
    assert_eq!(status.json["speed"], 1);
    let picker = send_json(&app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(picker.json["total"], 0);
    let stale_me = get_with_cookie(&app, "/api/me", &alice_cookie).await;
    assert_eq!(stale_me.status, StatusCode::CONFLICT);
    assert_eq!(stale_me.json["error"]["code"], "no_active_session");

    let retired_list = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(retired_list.json["total"], 1);
    assert_eq!(retired_list.json["items"][0]["retired"], true);
    assert_eq!(retired_list.json["active_session"], Value::Null);

    let alice2 = create_profile(&app, "Alice", "hardcore").await;
    assert_ne!(alice2, alice);
    let double_retire = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        None,
    )
    .await;
    assert_eq!(double_retire.status, StatusCode::CONFLICT);
    assert_eq!(
        double_retire.json["error"]["code"],
        "profile_already_retired"
    );
    let retire_inactive = op_post(
        &app,
        &format!("/api/operator/profiles/{alice2}/retire"),
        None,
    )
    .await;
    assert_eq!(retire_inactive.status, StatusCode::OK);
    assert_eq!(retire_inactive.json["session_ended"], false);
}

#[tokio::test]
async fn operator_world_summary_and_reset() {
    let (app, _state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let carol = create_profile(&app, "Carol", "standard").await;
    let (_, _) = select_profile(&app, &alice, false).await;

    let world = op_get(&app, "/api/operator/world").await;
    assert_eq!(world.status, StatusCode::OK);
    assert_eq!(world.json["schema_version"], 2);
    assert_eq!(world.json["seed"], 12);
    assert_eq!(world.json["active_profile_count"], 2);
    assert_eq!(world.json["retired_profile_count"], 0);
    assert_eq!(world.json["profile_count"], 2);
    assert_eq!(world.json["code_count"], 0);
    assert_eq!(world.json["active_code_count"], 0);
    assert_eq!(world.json["ledger_entries"], 4);
    assert_eq!(world.json["catalog_version"], "1.0.0");
    assert_eq!(world.json["content_version"], "1.0.0");
    assert_eq!(world.json["active_session"]["profile_id"], alice);
    assert!(world.json["world_time_ms"].as_i64().unwrap_or(0) > 0);
    assert!(world.json["created_at_ms"].as_i64().unwrap_or(0) > 0);
    let reset_missing = send_json(
        &app,
        Method::POST,
        "/api/operator/world/reset",
        &[],
        Some(json!({ "confirm": "RESET", "seed": 999 })),
    )
    .await;
    assert_eq!(reset_missing.status, StatusCode::UNAUTHORIZED);

    let bad_confirm = op_post(
        &app,
        "/api/operator/world/reset",
        Some(json!({ "confirm": "NOPE", "seed": 999 })),
    )
    .await;
    assert_eq!(bad_confirm.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_confirm.json["error"]["code"], "confirmation_required");

    let (carol_cookie, _) = select_profile(&app, &carol, true).await;
    let reset = op_post(
        &app,
        "/api/operator/world/reset",
        Some(json!({ "confirm": "RESET", "seed": 999 })),
    )
    .await;
    assert_eq!(reset.status, StatusCode::OK, "{:?}", reset.json);
    assert_eq!(reset.json["revision"], 1);
    assert_eq!(reset.json["seed"], 999);
    assert!(reset.json["world_time_ms"].as_i64().unwrap_or(0) > 0);

    let status = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(status.json["revision"], 1);
    assert_eq!(status.json["active_session"], Value::Null);
    let picker = send_json(&app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(picker.json["total"], 0);
    let stale_me = get_with_cookie(&app, "/api/me", &carol_cookie).await;
    assert_eq!(stale_me.status, StatusCode::CONFLICT);
    assert_eq!(stale_me.json["error"]["code"], "no_active_session");

    let after_reset = op_get(&app, "/api/operator/world").await;
    assert_eq!(after_reset.json["revision"], 1);
    assert_eq!(after_reset.json["seed"], 999);
    assert_eq!(after_reset.json["profile_count"], 0);
    assert_eq!(after_reset.json["active_profile_count"], 0);
    assert_eq!(after_reset.json["retired_profile_count"], 0);
    assert_eq!(after_reset.json["code_count"], 0);
    assert_eq!(after_reset.json["ledger_entries"], 0);
    let codes = op_get(&app, "/api/operator/codes").await;
    assert_eq!(codes.json["total"], 0);
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn operator_purge_retired_profiles_retention_explicit_ids_and_auth() {
    let (app, _state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let retired = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        None,
    )
    .await;
    assert_eq!(retired.status, StatusCode::OK);
    let retired_at = retired.json["profile"]["retired_at_ms"]
        .as_i64()
        .expect("retired_at_ms");

    // Auth required.
    let unauthorized = send_json(
        &app,
        Method::POST,
        "/api/operator/profiles/purge",
        &[],
        Some(json!({ "before_ms": retired_at })),
    )
    .await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);

    // Cutoff before retirement keeps the profile.
    let early = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({ "before_ms": retired_at - 1 })),
    )
    .await;
    assert_eq!(early.status, StatusCode::OK, "{:?}", early.json);
    assert_eq!(early.json["purged_count"], 0);
    assert_eq!(early.json["purged_profile_ids"], json!([]));
    assert_eq!(early.json["remaining_retired_profile_count"], 1);

    // Default retention window (30 days) keeps a just-retired profile.
    let default_window = op_post(&app, "/api/operator/profiles/purge", Some(json!({}))).await;
    assert_eq!(default_window.status, StatusCode::OK);
    assert_eq!(default_window.json["purged_count"], 0);
    assert_eq!(default_window.json["limit"], 100);
    assert!(default_window.json["before_ms"].as_i64().unwrap_or(0) < retired_at);

    // Explicit ids never remove an active profile.
    let active = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({ "profile_ids": [bob, "p_missing"] })),
    )
    .await;
    assert_eq!(active.status, StatusCode::OK);
    assert_eq!(active.json["purged_count"], 0);
    let picker = send_json(&app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(picker.json["total"], 1);
    assert_eq!(picker.json["items"][0]["id"], bob);

    // Explicit smoke-profile purge removes the retired profile and its state.
    let purged = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({ "profile_ids": [alice] })),
    )
    .await;
    assert_eq!(purged.status, StatusCode::OK, "{:?}", purged.json);
    assert_eq!(purged.json["purged_count"], 1);
    assert_eq!(purged.json["purged_profile_ids"], json!([alice]));
    assert_eq!(purged.json["remaining_retired_profile_count"], 0);
    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], bob);
    let world = op_get(&app, "/api/operator/world").await;
    assert_eq!(world.json["profile_count"], 1);
    assert_eq!(world.json["active_profile_count"], 1);
    assert_eq!(world.json["retired_profile_count"], 0);

    // Explicit ids: active/missing ids before the retired target must not
    // consume `limit` (eligibility filtering happens before counting).
    let carol = create_profile(&app, "Carol", "standard").await;
    let retired = op_post(
        &app,
        &format!("/api/operator/profiles/{carol}/retire"),
        None,
    )
    .await;
    let carol_retired_at = retired.json["profile"]["retired_at_ms"]
        .as_i64()
        .expect("carol retired_at_ms");
    let limited = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({
            "profile_ids": [bob, "p_missing", carol],
            "limit": 1
        })),
    )
    .await;
    assert_eq!(limited.status, StatusCode::OK, "{:?}", limited.json);
    assert_eq!(limited.json["purged_count"], 1);
    assert_eq!(limited.json["purged_profile_ids"], json!([carol]));
    assert_eq!(limited.json["remaining_retired_profile_count"], 0);
    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], bob);

    // Create and retire Dave, then purge by age cutoff; >500 limit is capped.
    let dave = create_profile(&app, "Dave", "standard").await;
    let retired = op_post(&app, &format!("/api/operator/profiles/{dave}/retire"), None).await;
    assert_eq!(retired.status, StatusCode::OK);
    let dave_retired_at = retired.json["profile"]["retired_at_ms"]
        .as_i64()
        .expect("dave retired_at_ms");
    let aged = op_post(
        &app,
        "/api/operator/profiles/purge",
        Some(json!({ "before_ms": dave_retired_at, "limit": 9999 })),
    )
    .await;
    assert_eq!(aged.status, StatusCode::OK, "{:?}", aged.json);
    assert_eq!(aged.json["purged_count"], 1);
    assert_eq!(aged.json["purged_profile_ids"], json!([dave]));
    assert_eq!(aged.json["before_ms"], dave_retired_at);
    assert_eq!(aged.json["limit"], 500);
    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], bob);
    let _ = carol_retired_at;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn operator_delete_profile_auth_confirmation_preserves_history_and_persists() {
    use std::sync::Arc;

    use engine::vault::QuotaUsage;
    use engine::venues::StackLine;
    use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest};
    use persistence::MemoryWorldStore;

    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = common::test_app_with_store(12, store.clone()).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let now = server::state::now_ms();
    let wanted_id = {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&alice, "sticker-34_stack", 3, 300, "test", None, None)
            .expect("alice stack");
        world
            .mint_stack(&bob, "sticker-34_stack", 2, 200, "test", None, None)
            .expect("bob stack");
        let ad = world
            .create_wanted_ad(
                &bob,
                &WantedAdRequest {
                    criteria: WantedCriteria {
                        sku: Some("sticker-34_stack".to_string()),
                        ..WantedCriteria::default()
                    },
                    quantity: 1,
                    price_per_unit_cents: 100,
                    partial_fill: false,
                    duration_ms: None,
                    title: "Bob wanted".to_string(),
                },
                now,
            )
            .expect("bob wanted ad");
        world
            .fulfill_wanted_ad(
                &alice,
                &ad.id,
                &WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![StackLine {
                        sku: "sticker-34_stack".to_string(),
                        qty: 1,
                    }],
                },
                now,
            )
            .expect("alice fills bob ad");
        world.office_ensure(&alice).expect("alice office");
        world.vault.quotas.insert(
            alice.clone(),
            vec![QuotaUsage {
                at_ms: now,
                sku: "sticker-34_stack".to_string(),
                units: 1,
                value_cents: 100,
            }],
        );
        ad.id
    };
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let order = send_json(
        &app,
        Method::POST,
        "/api/market/orders",
        &[("Cookie", alice_cookie.as_str())],
        Some(json!({
            "kind": "limit",
            "side": "buy",
            "sku": "sticker-34_stack",
            "price_cents": 100,
            "qty": 1
        })),
    )
    .await;
    assert_eq!(order.status, StatusCode::OK, "{:?}", order.json);
    assert!(order.json["order"]["id"].as_str().is_some());

    let delete_uri = format!("/api/operator/profiles/{alice}/delete");
    // Auth: missing key 401, wrong key 403.
    let missing = send_json(
        &app,
        Method::POST,
        &delete_uri,
        &[],
        Some(json!({ "confirm_name": "Alice" })),
    )
    .await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    let wrong_key = bearer("wrong-key");
    let wrong = send_json(
        &app,
        Method::POST,
        &delete_uri,
        &[("Authorization", wrong_key.as_str())],
        Some(json!({ "confirm_name": "Alice" })),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);

    // Missing confirmation body and mismatched typed name are rejected
    // without mutating the world.
    let revision_before_reject = state.world.lock().await.revision;
    let missing_field = op_post(&app, &delete_uri, Some(json!({}))).await;
    assert_eq!(missing_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing_field.json["error"]["code"], "invalid_request");
    let mismatch = op_post(&app, &delete_uri, Some(json!({ "confirm_name": "alice" }))).await;
    assert_eq!(mismatch.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        mismatch.json["error"]["code"],
        "profile_confirmation_mismatch"
    );
    assert_eq!(state.world.lock().await.revision, revision_before_reject);
    assert!(state.world.lock().await.profile(&alice).is_some());

    let missing_profile = op_post(
        &app,
        "/api/operator/profiles/p_missing/delete",
        Some(json!({ "confirm_name": "Nobody" })),
    )
    .await;
    assert_eq!(missing_profile.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_profile.json["error"]["code"], "profile_not_found");

    // Trimmed exact match succeeds and ends the active session atomically.
    let deleted = op_post(
        &app,
        &delete_uri,
        Some(json!({ "confirm_name": "  Alice  " })),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK, "{:?}", deleted.json);
    assert_eq!(deleted.json["deleted_profile_id"], alice);
    assert_eq!(deleted.json["deleted_profile_name"], "Alice");
    assert_eq!(deleted.json["session_ended"], true);
    assert_eq!(deleted.json["history_preserved"], true);
    assert!(
        deleted.json["revision"].as_u64().unwrap_or(0) > revision_before_reject,
        "{:?}",
        deleted.json
    );

    let status = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(status.json["active_session"], Value::Null);
    let picker = send_json(&app, Method::GET, "/api/profiles", &[], None).await;
    assert_eq!(picker.json["total"], 1);
    assert_eq!(picker.json["items"][0]["id"], bob);
    let profiles = op_get(&app, "/api/operator/profiles").await;
    assert_eq!(profiles.json["total"], 1);
    assert_eq!(profiles.json["items"][0]["id"], bob);
    let world_summary = op_get(&app, "/api/operator/world").await;
    assert_eq!(world_summary.json["profile_count"], 1);
    assert_eq!(world_summary.json["active_profile_count"], 1);
    assert_eq!(world_summary.json["retired_profile_count"], 0);
    let actors = send_json(&app, Method::GET, "/api/actors", &[], None).await;
    assert!(
        actors.json["items"]
            .as_array()
            .is_some_and(|items| items.iter().all(|item| item["id"] != alice))
    );

    {
        let world = state.world.lock().await;
        assert!(world.profile(&alice).is_none());
        assert!(world.active_session.is_none());
        assert!(!world.profile_has_open_references(&alice));
        assert!(
            !world
                .inventory
                .instances
                .values()
                .any(|item| item.owner_id == alice)
        );
        assert!(
            !world
                .inventory
                .stacks
                .values()
                .any(|item| item.owner_id == alice)
        );
        assert!(!world.progression.players.contains_key(&alice));
        assert!(!world.vault.quotas.contains_key(&alice));
        assert!(!world.office.offices.contains_key(&alice));
        assert!(
            world
                .market
                .orders
                .values()
                .all(|order| order.owner_id != alice)
        );
        // Terminal public history is preserved and readable.
        let ad = world.wanted.ads.get(&wanted_id).expect("wanted history");
        assert_eq!(ad.fills.len(), 1);
        assert_eq!(ad.fills[0].seller_id, alice);
        assert!(
            world
                .tape
                .entries
                .iter()
                .any(|entry| { entry.buyer_id == alice || entry.seller_id == alice })
        );
        assert!(world.ledger.iter().any(|entry| entry.profile_id == alice));
    }

    // Persisted snapshot contains the deletion and retained history; a fresh
    // server boot from the same store serves both without panicking.
    let stored = store.peek().await.expect("persisted snapshot");
    let stored_value = stored.decoded_value().expect("decode persisted snapshot");
    assert!(
        stored_value["profiles"]
            .as_array()
            .is_some_and(|items| items.iter().all(|profile| profile["id"] != alice))
    );
    assert!(
        stored_value["vault"]["quotas"]
            .as_object()
            .is_some_and(|quotas| !quotas.contains_key(&alice))
    );
    let stored_text = stored_value.to_string();
    assert!(stored_text.contains(&format!("\"{alice}\"")));
    let (app2, _state2) = common::test_app_with_store(12, store.clone()).await;
    let profiles2 = op_get(&app2, "/api/operator/profiles").await;
    assert_eq!(profiles2.json["total"], 1);
    assert_eq!(profiles2.json["items"][0]["id"], bob);
    let wanted_view = send_json(
        &app2,
        Method::GET,
        &format!("/api/wanted/{wanted_id}"),
        &[],
        None,
    )
    .await;
    assert_eq!(wanted_view.status, StatusCode::OK, "{:?}", wanted_view.json);
    assert_eq!(wanted_view.json["ad"]["fills"][0]["seller_id"], alice);
    let tape_view = send_json(
        &app2,
        Method::GET,
        &format!("/api/tape?actor_id={alice}"),
        &[],
        None,
    )
    .await;
    assert_eq!(tape_view.status, StatusCode::OK, "{:?}", tape_view.json);
    assert!(tape_view.json["total"].as_u64().unwrap_or(0) > 0);

    // Repeat delete of an already-deleted profile returns a clear not-found.
    let repeat = op_post(&app, &delete_uri, Some(json!({ "confirm_name": "Alice" }))).await;
    assert_eq!(repeat.status, StatusCode::NOT_FOUND);
    assert_eq!(repeat.json["error"]["code"], "profile_not_found");
}

#[tokio::test]
async fn operator_delete_retired_profile_and_blocker_mapping() {
    let (app, state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    // Already-retired profile can be deleted directly without a session.
    let retired = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/retire"),
        None,
    )
    .await;
    assert_eq!(retired.status, StatusCode::OK);
    let deleted = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/delete"),
        Some(json!({ "confirm_name": "Alice" })),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK, "{:?}", deleted.json);
    assert_eq!(deleted.json["session_ended"], false);
    assert_eq!(deleted.json["deleted_profile_id"], alice);
    assert!(state.world.lock().await.profile(&alice).is_none());

    // Inconsistent legacy state: active session references a retired profile.
    // Delete returns a structured blocker conflict and leaves state unchanged.
    let (bob_cookie, _) = select_profile(&app, &bob, false).await;
    assert!(!bob_cookie.is_empty());
    {
        let mut world = state.world.lock().await;
        world.profile_mut(&bob).expect("bob").retired = true;
    }
    let before = state.world.lock().await.clone();
    let blocked = op_post(
        &app,
        &format!("/api/operator/profiles/{bob}/delete"),
        Some(json!({ "confirm_name": "Bob" })),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::CONFLICT);
    assert_eq!(blocked.json["error"]["code"], "profile_delete_blocked");
    assert!(
        blocked.json["error"]["blockers"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item == "active_session")),
        "{:?}",
        blocked.json
    );
    assert_eq!(*state.world.lock().await, before);
}

#[derive(Default)]
struct FailOnceSaveStore {
    inner: persistence::MemoryWorldStore,
    fail_next_save: std::sync::atomic::AtomicBool,
}

impl FailOnceSaveStore {
    fn fail_next_save(&self) {
        self.fail_next_save
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[async_trait::async_trait]
impl persistence::WorldStore for FailOnceSaveStore {
    async fn load(&self) -> Result<Option<persistence::StoredWorld>, persistence::StoreError> {
        self.inner.load().await
    }

    async fn save(
        &self,
        snapshot: persistence::StoredWorld,
    ) -> Result<(), persistence::StoreError> {
        if self
            .fail_next_save
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Err(persistence::StoreError::InvalidSnapshot(
                "injected save failure".to_string(),
            ));
        }
        self.inner.save(snapshot).await
    }

    async fn replace(
        &self,
        snapshot: persistence::StoredWorld,
    ) -> Result<(), persistence::StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), persistence::StoreError> {
        self.inner.clear().await
    }
}

#[tokio::test]
async fn operator_delete_rolls_back_on_persistence_failure() {
    use std::sync::Arc;

    let store = Arc::new(FailOnceSaveStore::default());
    let state = server::bootstrap::bootstrap_with_store(common::test_config(12), store.clone())
        .await
        .expect("bootstrap");
    let app = server::app::build_router(state.clone());
    let alice = create_profile(&app, "Alice", "standard").await;
    let before_world = state.world.lock().await.clone();
    let before_stored = store.inner.peek().await.expect("stored snapshot");
    store.fail_next_save();
    let failed = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/delete"),
        Some(json!({ "confirm_name": "Alice" })),
    )
    .await;
    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json["error"]["code"], "internal_error");
    assert_eq!(*state.world.lock().await, before_world);
    assert_eq!(
        store.inner.peek().await.expect("stored snapshot"),
        before_stored
    );
    // Retry succeeds after the transient store failure clears.
    let success = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/delete"),
        Some(json!({ "confirm_name": "Alice" })),
    )
    .await;
    assert_eq!(success.status, StatusCode::OK, "{:?}", success.json);
    assert!(state.world.lock().await.profile(&alice).is_none());
}

#[tokio::test]
async fn operator_delete_broadcasts_events_and_preserves_other_active_session() {
    use std::time::Duration;

    let (app, state) = test_app(12).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let _ = select_profile(&app, &alice, false).await;
    let mut events = state.events.subscribe();

    // Deleting a non-active profile while another profile holds the session
    // must preserve that session and broadcast a revision event.
    let deleted_bob = op_post(
        &app,
        &format!("/api/operator/profiles/{bob}/delete"),
        Some(json!({ "confirm_name": "Bob" })),
    )
    .await;
    assert_eq!(deleted_bob.status, StatusCode::OK, "{:?}", deleted_bob.json);
    assert_eq!(deleted_bob.json["session_ended"], false);
    assert_eq!(deleted_bob.json["deleted_profile_id"], bob);
    let bob_event = tokio::time::timeout(Duration::from_secs(1), events.recv())
        .await
        .expect("profile_deleted revision event")
        .expect("event channel open");
    assert_eq!(bob_event["type"], "revision");
    assert_eq!(bob_event["reason"], "profile_deleted");
    assert_eq!(bob_event["profile_id"], bob);
    assert_eq!(bob_event["revision"], deleted_bob.json["revision"]);
    assert!(bob_event["world_time_ms"].is_i64());
    {
        let world = state.world.lock().await;
        assert_eq!(
            world
                .active_session
                .as_ref()
                .map(|session| session.profile_id.as_str()),
            Some(alice.as_str())
        );
        assert!(world.profile(&alice).is_some());
        assert!(world.profile(&bob).is_none());
    }
    let status = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(status.json["active_session"]["profile_id"], alice);

    // Deleting the active profile ends its session and broadcasts the session
    // event with reason profile_deleted.
    let deleted_alice = op_post(
        &app,
        &format!("/api/operator/profiles/{alice}/delete"),
        Some(json!({ "confirm_name": "Alice" })),
    )
    .await;
    assert_eq!(
        deleted_alice.status,
        StatusCode::OK,
        "{:?}",
        deleted_alice.json
    );
    assert_eq!(deleted_alice.json["session_ended"], true);
    let alice_event = tokio::time::timeout(Duration::from_secs(1), events.recv())
        .await
        .expect("profile_deleted session event")
        .expect("event channel open");
    assert_eq!(alice_event["type"], "session");
    assert_eq!(alice_event["reason"], "profile_deleted");
    assert_eq!(alice_event["active"], Value::Null);
    assert_eq!(alice_event["speed"], 1);
    assert_eq!(alice_event["ended_profile_id"], alice);
    assert_eq!(alice_event["revision"], deleted_alice.json["revision"]);
    assert!(alice_event["world_time_ms"].is_i64());
    let after = send_json(&app, Method::GET, "/api/world/status", &[], None).await;
    assert_eq!(after.json["active_session"], Value::Null);
    let world = state.world.lock().await;
    assert!(world.active_session.is_none());
    assert!(world.profile(&alice).is_none());
}
