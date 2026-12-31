use std::sync::Arc;

use axum::http::{Method, StatusCode};
use engine::games::BattleRequest;
use persistence::MemoryWorldStore;
use serde_json::json;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;

use super::support::*;
use crate::common::{self, create_profile, send_json, session_cookie, test_config_with_dir};

#[tokio::test]
async fn fresh_full_world_battle_quote_reports_insufficient_bots_until_bots_initialized() {
    let data_dir = temp_full_data_with_population_disabled();
    let state = bootstrap_with_store(
        test_config_with_dir(5101, data_dir.path().to_path_buf()),
        Arc::new(MemoryWorldStore::new()),
    )
    .await
    .expect("bootstrap full app");
    common::align_fresh_world_clock(&state).await;
    let app = build_router(state.clone());
    let boot = send_json(&app, Method::GET, "/api/bootstrap", &[], None).await;
    assert_eq!(boot.status, StatusCode::OK, "{:?}", boot.json);
    assert_eq!(boot.json["games"]["available"], json!(true));
    assert_eq!(boot.json["games"]["version"], json!("1.0.0"));
    let regime = send_json(&app, Method::GET, "/api/regime", &[], None).await;
    assert_eq!(regime.status, StatusCode::OK, "{:?}", regime.json);
    assert_eq!(regime.json["bots"]["initialized"], json!(false));
    assert_eq!(regime.json["bots"]["active_count"], json!(0));
    {
        let world = state.world.lock().await;
        assert!(!world.bots.initialized);
        assert!(
            world.bots.bots.is_empty(),
            "fresh full world must start with empty bots"
        );
    }

    let profile_id = create_profile(&app, "Fresh Battle", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let snapshot_before = world_snapshot(&state).await;
    let quote = post_json_raw(&app, QUOTE_URI, &[("Cookie", cookie.as_str())], &body).await;
    assert_eq!(quote.status, StatusCode::OK, "{:?}", quote.json());
    assert_eq!(quote.header("etag"), None);
    assert_eq!(quote.header("cache-control"), None);
    let q = quote.json();
    assert_eq!(q["valid"], json!(false));
    assert_eq!(q["can_execute"], json!(false));
    let errors = q["errors"].as_array().expect("errors");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["code"], json!("insufficient_battle_bots"));
    assert_eq!(
        errors[0]["message"],
        json!("insufficient battle bots: requested 1, available 0")
    );
    assert_eq!(errors[0]["field"], json!("opponents"));
    assert_eq!(q["mode"], json!("highest"));
    assert_eq!(q["case_ids"], json!([CHEAP_CASE]));
    assert_eq!(q["entry_fee_cents"], json!(28));
    assert_eq!(q["case_cards"].as_array().map(Vec::len), Some(1));
    assert_eq!(q["case_cards"][0]["id"], json!(CHEAP_CASE));
    assert_eq!(q["eligible_bots"], json!([]));
    assert_eq!(q["selected_bots"], json!([]));
    assert_no_favorite_fields(&q, "battle quote");
    assert_eq!(
        world_snapshot(&state).await,
        snapshot_before,
        "insufficient-bot quote must be read-only"
    );

    let now_ms = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, now_ms).await;

    let quote_after = post_json_raw(&app, QUOTE_URI, &[("Cookie", cookie.as_str())], &body).await;
    assert_eq!(
        quote_after.status,
        StatusCode::OK,
        "{:?}",
        quote_after.json()
    );
    let qa = quote_after.json();
    assert_eq!(qa["valid"], json!(true), "{qa}");
    assert_eq!(qa["can_execute"], json!(true), "{qa}");
    assert_eq!(qa["errors"], json!([]));
    assert!(
        qa["eligible_bots"]
            .as_array()
            .is_some_and(|bots| !bots.is_empty())
    );
    assert_eq!(qa["selected_bots"].as_array().map(Vec::len), Some(1));

    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "fresh-battle-exec"),
    ];
    let executed = post_json_raw(&app, EXECUTE_URI, &headers, &body).await;
    assert_eq!(executed.status, StatusCode::OK, "{:?}", executed.json());
    let result = executed.json();
    assert_eq!(result["record_id"], json!("game_000001"));
    assert_eq!(result["serial"], json!(1));
    assert_eq!(result["mode"], json!("highest"));
    assert_eq!(result["seats"].as_array().map(Vec::len), Some(2));
    assert!(result["winner_seat"].as_u64().is_some_and(|seat| seat < 2));
    let regime_after = send_json(&app, Method::GET, "/api/regime", &[], None).await;
    assert_eq!(regime_after.status, StatusCode::OK);
    assert_eq!(regime_after.json["bots"]["initialized"], json!(true));
    assert!(
        regime_after.json["bots"]["active_count"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
}

#[tokio::test]
async fn battle_quote_read_only_and_execute_requires_idempotency() {
    let store = Arc::new(MemoryWorldStore::new());
    let seed = 5111;
    let (app, state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Battle Caller", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let world_time = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, world_time).await;

    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let body_text = body.to_string();
    let quote_headers = [("Cookie", cookie.as_str())];
    let mut rx = state.events.subscribe();
    let quote_before = world_snapshot(&state).await;
    let (rev_before, world_time_before) = {
        let world = state.world.lock().await;
        (world.revision, world.world_time_ms)
    };

    let quote = request_raw(
        &app,
        Method::POST,
        QUOTE_URI,
        &quote_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(quote.status, StatusCode::OK, "{:?}", quote.json());
    assert!(rx.try_recv().is_err(), "quote must not broadcast SSE");
    assert_eq!(quote.header("etag"), None, "quote must not be cached");
    assert_eq!(quote.header("cache-control"), None);
    let q = quote.json();
    assert_eq!(q["revision"], json!(rev_before));
    assert_eq!(q["world_time_ms"], json!(world_time_before));
    assert_eq!(q["valid"], json!(true), "{q}");
    assert_eq!(q["errors"], json!([]));
    assert_eq!(q["mode"], json!("highest"));
    assert_eq!(q["case_ids"], json!([CHEAP_CASE]));
    assert_eq!(q["opponents"], json!(1));
    let cards = q["case_cards"].as_array().expect("case cards");
    assert_eq!(cards.len(), 1);
    for key in [
        "id",
        "name",
        "price_cents",
        "rarity",
        "pool_type",
        "available",
        "unavailable_reason",
        "theme",
    ] {
        assert!(
            cards[0].get(key).is_some(),
            "battle case card missing `{key}`: {}",
            cards[0]
        );
    }
    assert_eq!(cards[0]["id"], json!(CHEAP_CASE));
    assert_eq!(cards[0]["available"], json!(true));
    let fee = q["entry_fee_cents"].as_i64().expect("entry fee");
    assert_eq!(fee, cards[0]["price_cents"].as_i64().expect("price"));
    assert!(fee > 0);
    let eligible = q["eligible_bots"].as_array().expect("eligible bots");
    assert!(!eligible.is_empty());
    let actor_ids: Vec<&str> = eligible
        .iter()
        .map(|bot| bot["actor_id"].as_str().expect("bot actor id"))
        .collect();
    let mut sorted_actor_ids = actor_ids.clone();
    sorted_actor_ids.sort_unstable();
    assert_eq!(actor_ids, sorted_actor_ids, "eligible bots sorted by actor");
    for bot in eligible {
        for key in [
            "firm_id",
            "actor_id",
            "name",
            "archetype",
            "initials",
            "avatar_color",
            "vault_balance_cents",
            "weekly_budget_remaining_cents",
        ] {
            assert!(
                bot.get(key).is_some(),
                "battle bot view missing `{key}`: {bot}"
            );
        }
        assert!(
            bot["vault_balance_cents"]
                .as_i64()
                .is_some_and(|value| value >= fee)
        );
        assert!(
            bot["weekly_budget_remaining_cents"]
                .as_i64()
                .is_some_and(|value| value >= fee)
        );
    }
    let selected = q["selected_bots"].as_array().expect("selected bots");
    assert_eq!(selected.len(), 1);
    assert_eq!(q["can_execute"], json!(true));
    assert_no_favorite_fields(&q, "battle quote");
    let selected_firm = selected[0]["firm_id"]
        .as_str()
        .expect("selected firm")
        .to_string();
    let selected_actor = selected[0]["actor_id"]
        .as_str()
        .expect("selected actor")
        .to_string();
    assert_eq!(
        world_snapshot(&state).await,
        quote_before,
        "quote must not mutate world state"
    );

    let missing_key = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &quote_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(
        missing_key.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        missing_key.json()
    );
    assert_eq!(
        missing_key.json()["error"]["code"],
        json!("invalid_request")
    );
    assert!(rx.try_recv().is_err(), "missing key must not broadcast");
    assert_eq!(world_snapshot(&state).await, quote_before);

    let bad_key = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "bad key"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(bad_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_key.json()["error"]["code"], json!("invalid_request"));
    assert_eq!(world_snapshot(&state).await, quote_before);

    let pre_exec = battle_tracking(&state, &profile_id, &selected_actor, &selected_firm).await;
    let exec_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "battle-exec-1"),
    ];
    let first = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &exec_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    assert_eq!(first.header("etag"), None);
    assert_eq!(first.header("cache-control"), None);
    let result = first.json();
    assert_eq!(result["record_id"], json!("game_000001"));
    assert_eq!(result["serial"], json!(1));
    assert_eq!(result["mode"], json!("highest"));
    assert_eq!(result["case_ids"], json!([CHEAP_CASE]));
    assert_eq!(result["case_cards"].as_array().map(Vec::len), Some(1));
    assert_eq!(result["entry_fee_cents"], json!(fee));
    let seats = result["seats"].as_array().expect("seats");
    assert_eq!(seats.len(), 2);
    for (index, seat) in seats.iter().enumerate() {
        assert_eq!(seat["seat_index"], json!(index));
        for key in [
            "actor_id",
            "actor_kind",
            "actor_name",
            "is_winner",
            "entry_fee_cents",
            "outcome_value_cents",
            "outcomes",
        ] {
            assert!(seat.get(key).is_some(), "seat missing `{key}`: {seat}");
        }
        assert_eq!(seat["entry_fee_cents"], json!(fee));
        let outcomes = seat["outcomes"].as_array().expect("seat outcomes");
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0]["case_index"], json!(0));
        let outcome = &outcomes[0]["outcome"];
        for key in [
            "kind",
            "item_id",
            "sku",
            "estimated_value_cents",
            "roll_bps",
        ] {
            assert!(
                outcome.get(key).is_some(),
                "battle outcome missing `{key}`: {outcome}"
            );
        }
        for key in ["float_micro", "pattern_tier", "pattern_seed"] {
            if let Some(value) = outcome.get(key) {
                assert!(
                    value.is_i64() || value.is_u64() || value.is_string(),
                    "battle outcome `{key}` has unexpected shape: {outcome}"
                );
            }
        }
    }
    assert_eq!(seats[0]["actor_id"], json!(profile_id));
    assert_eq!(seats[0]["actor_kind"], json!("profile"));
    assert_eq!(seats[1]["actor_id"], json!(selected_actor));
    assert_eq!(seats[1]["actor_kind"], json!("bot"));
    let winner_seat = usize::try_from(result["winner_seat"].as_u64().expect("winner seat"))
        .expect("winner seat fits");
    assert!(winner_seat < 2);
    assert_eq!(
        seats
            .iter()
            .filter(|seat| seat["is_winner"] == json!(true))
            .count(),
        1
    );
    assert_eq!(seats[winner_seat]["is_winner"], json!(true));
    let seat_total: i64 = seats
        .iter()
        .map(|seat| seat["outcome_value_cents"].as_i64().expect("seat value"))
        .sum();
    assert_eq!(result["total_outcome_value_cents"], json!(seat_total));
    if winner_seat == 0 {
        assert_eq!(result["player_outcome_value_cents"], json!(seat_total));
    } else {
        assert_eq!(result["player_outcome_value_cents"], json!(0));
    }
    assert_eq!(
        result["player_net_cents"],
        json!(result["player_outcome_value_cents"].as_i64().unwrap_or(0) - fee)
    );
    assert!(
        result["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
    assert!(result["tie_break"].is_null() || result["tie_break"].is_object());
    assert_no_favorite_fields(&result, "battle result");

    let event = rx.try_recv().expect("battle execute revision broadcast");
    assert_eq!(event["type"], json!("revision"));
    assert_eq!(event["revision"], result["revision"]);
    assert_eq!(event["world_time_ms"], result["world_time_ms"]);
    assert_eq!(event["reason"], json!("games_battle_execute"));
    assert!(rx.try_recv().is_err(), "execute broadcasts exactly once");

    let revision_after = state.world.lock().await.revision;
    assert_eq!(result["revision"], json!(revision_after));
    assert!(revision_after > rev_before);
    let post_exec = battle_tracking(&state, &profile_id, &selected_actor, &selected_firm).await;
    assert_eq!(post_exec.0, 2);
    assert_eq!(post_exec.1, 1);
    assert_eq!(post_exec.2, pre_exec.2 - fee);
    assert_eq!(post_exec.3, pre_exec.3 - fee);
    assert_eq!(post_exec.5 - pre_exec.5 + post_exec.6 - pre_exec.6, 2);
    let winner_actor = seats[winner_seat]["actor_id"]
        .as_str()
        .expect("winner actor")
        .to_string();
    {
        let world = state.world.lock().await;
        for seat in seats {
            for outcome in seat["outcomes"].as_array().expect("outcomes") {
                let item_id = outcome["outcome"]["item_id"]
                    .as_str()
                    .expect("outcome item id");
                let owner = if let Some(stack) = world.inventory.stacks.get(item_id) {
                    stack.owner_id.clone()
                } else if let Some(instance) = world.inventory.instances.get(item_id) {
                    instance.owner_id.clone()
                } else {
                    panic!("minted outcome item `{item_id}` missing from inventory");
                };
                assert_eq!(owner, winner_actor);
            }
        }
        let entry = world
            .idempotency
            .entries
            .values()
            .find(|entry| {
                entry.profile_id == profile_id
                    && entry.scope == "games.battles.execute"
                    && entry.status == 200
            })
            .expect("battle idempotency cache entry");
        let parsed: BattleRequest =
            serde_json::from_value(json!({ "case_ids": [CHEAP_CASE], "opponents": 1 }))
                .expect("battle request parses");
        assert_eq!(
            entry.request_hash,
            server::idempotency::request_hash(&parsed).expect("request hash")
        );
    }

    let after_first = world_snapshot(&state).await;
    let replay = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &exec_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json());
    assert_eq!(replay.bytes, first.bytes, "same key replay is identical");
    assert!(rx.try_recv().is_err(), "replay must not broadcast");
    assert_eq!(world_snapshot(&state).await, after_first);

    let reordered = r#"{"opponents":1,"case_ids":["gcase_0072"],"mode":"highest"}"#;
    let replay_reordered = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &exec_headers,
        Some(reordered),
    )
    .await;
    assert_eq!(
        replay_reordered.status,
        StatusCode::OK,
        "{:?}",
        replay_reordered.json()
    );
    assert_eq!(
        replay_reordered.bytes, first.bytes,
        "canonical decoded request replay is identical"
    );
    assert_eq!(world_snapshot(&state).await, after_first);

    for (label, different) in [
        (
            "mode",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "mode": "underdog" }),
        ),
        (
            "case_ids",
            json!({ "case_ids": [STANDARD_CASE], "opponents": 1 }),
        ),
        (
            "opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 2 }),
        ),
    ] {
        let reused = post_json_raw(&app, EXECUTE_URI, &exec_headers, &different).await;
        assert_eq!(
            reused.status,
            StatusCode::CONFLICT,
            "{label}: {:?}",
            reused.json()
        );
        assert_eq!(
            reused.json()["error"]["code"],
            json!("idempotency_key_reused"),
            "{label}"
        );
        assert!(rx.try_recv().is_err(), "{label}: key reuse no broadcast");
        assert_eq!(
            world_snapshot(&state).await,
            after_first,
            "{label}: key reuse must not mutate"
        );
    }

    let pre_restart = battle_tracking(&state, &profile_id, &selected_actor, &selected_firm).await;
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
        ("X-Idempotency-Key", "battle-exec-1"),
    ];
    assert_eq!(
        battle_tracking(
            &restarted_state,
            &profile_id,
            &selected_actor,
            &selected_firm
        )
        .await,
        pre_restart,
        "restart preserves executed battle state"
    );
    let replay_restart = request_raw(
        &restarted_app,
        Method::POST,
        EXECUTE_URI,
        &restarted_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(
        replay_restart.status,
        StatusCode::OK,
        "{:?}",
        replay_restart.json()
    );
    assert_eq!(
        replay_restart.bytes, first.bytes,
        "restart replay returns original body/revision"
    );
    assert_eq!(
        battle_tracking(
            &restarted_state,
            &profile_id,
            &selected_actor,
            &selected_firm
        )
        .await,
        pre_restart,
        "restart replay must not double debit or mint"
    );
}
