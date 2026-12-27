//! Integration tests for the public Hall of Fame / Float Museum read API.

mod common;

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    TestResponse, create_profile, select_profile, send_json, test_app, test_config,
    test_config_with_dir,
};
use engine::inventory::{AppliedSticker, InventoryState};
use persistence::{MemoryWorldStore, WorldStore};
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::{bootstrap_with_store, default_data_dir};
use server::state::AppState;

const SKU_A: &str = "skin-67b936c9cb52_mw_normal";
const SKU_B: &str = "skin-09205674e246_fn_normal";
const SKU_COLLECTION: &str = "skin-c1a20624eb22_fn_normal";
const SKU_BAYONET: &str = "skin-41061f8a5cc4_fn_normal";
const STICKER_CHEAP: &str = "sticker-14_stack";
const STICKER_HOLO: &str = "sticker-15_stack";
const STICKER_KATOWICE: &str = "sticker-49_stack";

fn header<'a>(response: &'a TestResponse, name: &str) -> Option<&'a str> {
    response
        .headers
        .get(name)
        .and_then(|value| value.to_str().ok())
}

async fn get(app: &Router, uri: &str, headers: &[(&str, &str)]) -> TestResponse {
    send_json(app, Method::GET, uri, headers, None).await
}

fn attach_stickers(world: &mut engine::world::World, instance_id: &str, skus: &[&str]) {
    let instance = world
        .inventory
        .instances
        .get_mut(instance_id)
        .expect("instance for stickers");
    for (slot, sku) in skus.iter().enumerate() {
        instance.stickers.push(AppliedSticker {
            slot: u8::try_from(slot).expect("slot fits u8"),
            sticker_sku: (*sku).to_string(),
            applied_at_ms: 0,
            cost_basis_cents: 12_345,
        });
    }
}

fn assert_float_order(items: &[Value]) {
    for pair in items.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        let a_float = a["float_micro"].as_i64().expect("a float");
        let b_float = b["float_micro"].as_i64().expect("b float");
        let a_tier = a["rarity_tier"].as_i64().expect("a tier");
        let b_tier = b["rarity_tier"].as_i64().expect("b tier");
        let a_value = a["display_value_cents"].as_i64().expect("a value");
        let b_value = b["display_value_cents"].as_i64().expect("b value");
        let a_id = a["instance_id"].as_str().expect("a id");
        let b_id = b["instance_id"].as_str().expect("b id");
        let ordered = a_float < b_float
            || (a_float == b_float
                && (a_tier > b_tier
                    || (a_tier == b_tier
                        && (a_value > b_value || (a_value == b_value && a_id < b_id)))));
        assert!(ordered, "float entries out of order: {a} before {b}");
    }
}

fn assert_craft_order(items: &[Value]) {
    for pair in items.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        let a_uplift = a["sticker_uplift_cents"].as_i64().expect("a uplift");
        let b_uplift = b["sticker_uplift_cents"].as_i64().expect("b uplift");
        let a_total = a["sticker_total_value_cents"].as_i64().expect("a total");
        let b_total = b["sticker_total_value_cents"].as_i64().expect("b total");
        let a_count = a["sticker_count"].as_i64().expect("a count");
        let b_count = b["sticker_count"].as_i64().expect("b count");
        let a_value = a["display_value_cents"].as_i64().expect("a value");
        let b_value = b["display_value_cents"].as_i64().expect("b value");
        let a_id = a["instance_id"].as_str().expect("a id");
        let b_id = b["instance_id"].as_str().expect("b id");
        let ordered = a_uplift > b_uplift
            || (a_uplift == b_uplift
                && (a_total > b_total
                    || (a_total == b_total
                        && (a_count > b_count
                            || (a_count == b_count
                                && (a_value > b_value || (a_value == b_value && a_id < b_id)))))));
        assert!(ordered, "craft entries out of order: {a} before {b}");
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn hall_of_fame_public_boards_privacy_ordering_cache_and_viewer() {
    let (app, state) = test_app(81).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let retired = create_profile(&app, "Retired Legend", "hardcore").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    let (alice_a, alice_b, bob_a, bob_collection, retired_inst, secret_inst, title_id, title_name) = {
        let mut world = state.world.lock().await;
        let title = world
            .progression
            .content
            .titles
            .first()
            .map(|title| (title.id.clone(), title.name.clone()));
        let title_id = title.as_ref().map(|(id, _)| id.clone());
        let title_name = title
            .as_ref()
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        world
            .retire_profile(&retired, server::state::now_ms())
            .expect("retire profile");
        // Start from a clean concrete inventory so seeded venue stock cannot
        // affect the deterministic assertions.
        world.inventory = InventoryState::default().into();
        let alice_a = world
            .mint_instance(
                &alice,
                SKU_A,
                100_000,
                Some("mw".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint alice a");
        let alice_b = world
            .mint_instance(
                &alice,
                SKU_B,
                55_000,
                Some("fn".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint alice b");
        let bob_a = world
            .mint_instance(
                &bob,
                SKU_A,
                100_000,
                Some("mw".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint bob a");
        let bob_collection = world
            .mint_instance(
                &bob,
                SKU_COLLECTION,
                60_000,
                Some("fn".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint bob collection");
        world
            .mint_stack(&alice, STICKER_CHEAP, 5, 500, "market", None, None)
            .expect("mint alice sticker stack");
        attach_stickers(
            &mut world,
            &alice_b,
            &[
                STICKER_HOLO,
                STICKER_HOLO,
                STICKER_HOLO,
                STICKER_HOLO,
                STICKER_HOLO,
            ],
        );
        attach_stickers(
            &mut world,
            &bob_collection,
            &[STICKER_KATOWICE, STICKER_CHEAP],
        );
        let retired_inst = world
            .mint_instance(
                &retired,
                SKU_A,
                100_000,
                Some("mw".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint retired");
        attach_stickers(&mut world, &retired_inst, &[STICKER_KATOWICE]);
        let secret_inst = world
            .mint_instance(
                "secret_actor",
                SKU_A,
                100_000,
                Some("mw".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint secret");
        attach_stickers(&mut world, &secret_inst, &[STICKER_KATOWICE]);
        if let Some((id, _)) = &title
            && let Some(profile) = world
                .profiles
                .iter_mut()
                .find(|profile| profile.id == alice)
        {
            profile.titles.push(id.clone());
        }
        (
            alice_a,
            alice_b,
            bob_a,
            bob_collection,
            retired_inst,
            secret_inst,
            title_id,
            title_name,
        )
    };

    let anonymous = get(&app, "/api/hall-of-fame?limit=10", &[]).await;
    assert_eq!(anonymous.status, StatusCode::OK);
    assert_eq!(
        header(&anonymous, "cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    assert_eq!(header(&anonymous, "vary"), Some("Cookie"));
    let anonymous_etag = header(&anonymous, "etag")
        .expect("anonymous etag")
        .to_string();
    assert!(anonymous.json["viewer"].is_null());

    let body = &anonymous.json;
    assert_eq!(
        body["revision"].as_u64(),
        Some(state_revision(&state).await)
    );
    let floats = body["float_museum"].as_array().expect("float_museum");
    let crafts = body["top_crafts"].as_array().expect("top_crafts");
    let collectors = body["top_collectors"].as_array().expect("top_collectors");
    assert_eq!(floats.len(), 4);
    assert_eq!(crafts.len(), 2);
    assert_eq!(collectors.len(), 2);
    assert_float_order(floats);
    assert_craft_order(crafts);

    let serialized = serde_json::to_string(body).expect("serialize hall of fame");
    for private in [
        "Retired Legend",
        retired.as_str(),
        "secret_actor",
        retired_inst.as_str(),
        secret_inst.as_str(),
        "net_worth_cents",
        "balances",
        "cost_basis_cents",
        "\"retired\"",
    ] {
        assert!(
            !serialized.contains(private),
            "public payload leaked private marker {private}: {serialized}"
        );
    }
    assert_eq!(body["stats"]["public_instances"], 4);
    assert_eq!(body["stats"]["public_stacks"], 1);
    assert_eq!(body["stats"]["public_owners"], 2);
    assert_eq!(body["stats"]["public_profiles"], 2);
    assert_eq!(body["stats"]["public_collectors"], 2);
    assert_eq!(body["stats"]["sticker_instances"], 2);
    assert_eq!(
        body["stats"]["best_float_percentile_bps"], 77,
        "selected instance keeps its own variant-range percentile"
    );
    assert_eq!(
        body["stats"]["best_float_micro"], 55_000,
        "raw float decides the best float even when its variant percentile is worse"
    );
    assert!(body["stats"]["top_value_cents"].as_i64().unwrap_or(0) > 0);

    // Global raw-float order: 0.0550 (Alice SKU_B), 0.0600 (Bob collection,
    // variant minimum / percentile 0), then the 0.1000 duplicates ordered by
    // instance id (Alice minted before Bob).
    let float_ids = floats
        .iter()
        .map(|row| row["instance_id"].as_str().expect("float instance id"))
        .collect::<Vec<_>>();
    assert_eq!(
        float_ids,
        vec![
            alice_b.as_str(),
            bob_collection.as_str(),
            alice_a.as_str(),
            bob_a.as_str(),
        ]
    );
    assert_eq!(
        floats
            .iter()
            .map(|row| row["rank"].as_u64())
            .collect::<Vec<_>>(),
        vec![Some(1), Some(2), Some(3), Some(4)],
        "ranks are 1-based and contiguous"
    );
    let alice_a_pos = floats
        .iter()
        .position(|row| row["instance_id"] == alice_a.as_str())
        .expect("alice_a in float museum");
    let bob_a_pos = floats
        .iter()
        .position(|row| row["instance_id"] == bob_a.as_str())
        .expect("bob_a in float museum");
    assert!(alice_a_pos < bob_a_pos);
    let first_float_row = &floats[alice_a_pos];
    assert_eq!(first_float_row["float_percentile_bps"], 0);
    assert_eq!(first_float_row["min_float_micro"], 100_000);
    assert_eq!(first_float_row["max_float_micro"], 200_000);
    assert_eq!(first_float_row["owner"]["kind"], "profile");
    assert_eq!(first_float_row["owner"]["handle"], "Alice");
    assert_eq!(first_float_row["owner"]["profile_id"], alice.as_str());
    assert!(
        first_float_row["badges"]
            .as_array()
            .is_some_and(|badges| badges.iter().any(|b| b == "min_float")
                && badges.iter().any(|b| b == "top_0_01_pct"))
    );
    assert_eq!(first_float_row["float_tier"], "min_float");
    let alice_b_float = floats
        .iter()
        .find(|row| row["instance_id"] == alice_b.as_str())
        .expect("alice_b in float museum");
    assert_eq!(alice_b_float["float_percentile_bps"], 77);
    assert_eq!(alice_b_float["float_tier"], "top_1_pct");
    assert_eq!(alice_b_float["badges"], json!(["top_1_pct"]));
    assert_eq!(alice_b_float["sticker_count"], 5);
    assert_eq!(alice_b_float["stickers"].as_array().map(Vec::len), Some(5));

    // Top crafts: Alice has a 5-sticker full set; Bob has a mixed 2-sticker combo.
    let alice_craft = crafts
        .iter()
        .find(|row| row["instance_id"] == alice_b.as_str())
        .expect("alice craft entry");
    assert_eq!(alice_craft["sticker_count"], 5);
    assert_eq!(alice_craft["sticker_slots_total"], 5);
    assert_eq!(alice_craft["four_sticker_combo"], true);
    assert_eq!(alice_craft["full_set_bonus"], true);
    assert!(alice_craft["sticker_uplift_cents"].as_i64().unwrap_or(0) > 0);
    assert!(
        alice_craft["sticker_total_value_cents"]
            .as_i64()
            .unwrap_or(0)
            > 0
    );
    assert!(alice_craft["stickers"].as_array().is_some_and(|stickers| {
        stickers.iter().all(|sticker| {
            sticker["name"]
                .as_str()
                .is_some_and(|name| !name.is_empty())
                && sticker["value_cents"].as_i64().unwrap_or(0) > 0
        })
    }));
    let bob_craft = crafts
        .iter()
        .find(|row| row["instance_id"] == bob_collection.as_str())
        .expect("bob craft entry");
    assert_eq!(bob_craft["sticker_count"], 2);
    assert_eq!(bob_craft["four_sticker_combo"], false);
    assert_eq!(bob_craft["full_set_bonus"], false);
    assert_eq!(
        bob_craft["stickers"].as_array().map(|stickers| {
            stickers
                .iter()
                .filter_map(|sticker| sticker["name"].as_str())
                .collect::<Vec<_>>()
        }),
        Some(vec![
            "Sticker | 3DMAX (Holo) | Katowice 2014",
            "Sticker | Aces High"
        ])
    );

    // Top collectors: Bob completed a one-item collection (+10) and Alice owns
    // a stack; neither exposes net worth or balances.
    assert_eq!(collectors[0]["profile_id"], bob.as_str());
    assert_eq!(collectors[0]["rank"], 1);
    assert_eq!(collectors[0]["collector_score"], 14);
    assert_eq!(collectors[0]["owned_instances"], 2);
    assert_eq!(collectors[0]["distinct_skus"], 2);
    assert_eq!(collectors[0]["started_collections"], 2);
    assert_eq!(collectors[0]["completed_collections"], 1);
    assert_eq!(collectors[0]["name"], "Bob");
    assert_eq!(collectors[1]["profile_id"], alice.as_str());
    assert_eq!(collectors[1]["rank"], 2);
    assert_eq!(collectors[1]["collector_score"], 5);
    assert_eq!(collectors[1]["owned_instances"], 2);
    assert_eq!(collectors[1]["distinct_skus"], 3);
    assert_eq!(collectors[1]["stack_units"], 5);
    assert_eq!(collectors[1]["started_collections"], 2);
    assert_eq!(collectors[1]["completed_collections"], 0);
    if let Some(title_id) = title_id {
        assert_eq!(collectors[1]["titles"][0]["id"], title_id.as_str());
        assert_eq!(collectors[1]["titles"][0]["name"], title_name.as_str());
    }

    // Limit bounds both the board sizes and ETag; invalid limits are 400.
    let limited = get(&app, "/api/hall-of-fame?limit=2", &[]).await;
    assert_eq!(limited.status, StatusCode::OK);
    assert_eq!(
        limited.json["float_museum"].as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(limited.json["top_crafts"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        limited.json["top_collectors"].as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(limited.json["stats"]["public_instances"], 4);
    assert_ne!(
        header(&limited, "etag"),
        Some(anonymous_etag.as_str()),
        "limit changes the ETag"
    );
    let repeated = get(&app, "/api/hall-of-fame?limit=10", &[]).await;
    assert_eq!(header(&repeated, "etag"), Some(anonymous_etag.as_str()));
    assert_eq!(&repeated.json, body, "repeated reads are deterministic");
    for bad in ["0", "26", "abc", "-1", "1.5"] {
        let response = get(&app, &format!("/api/hall-of-fame?limit={bad}"), &[]).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "limit={bad}");
        assert_eq!(response.json["error"]["code"], "invalid_request");
    }

    // Conditional GET returns 304 before rebuilding.
    let not_modified = get(
        &app,
        "/api/hall-of-fame?limit=10",
        &[("If-None-Match", anonymous_etag.as_str())],
    )
    .await;
    assert_eq!(not_modified.status, StatusCode::NOT_MODIFIED);
    assert_eq!(header(&not_modified, "etag"), Some(anonymous_etag.as_str()));
    assert!(not_modified.json.is_null());

    // Optional active-session viewer adds a public standing and private cache.
    let with_viewer = get(
        &app,
        "/api/hall-of-fame?limit=10",
        &[("Cookie", cookie.as_str())],
    )
    .await;
    assert_eq!(with_viewer.status, StatusCode::OK);
    let viewer_etag = header(&with_viewer, "etag")
        .expect("viewer etag")
        .to_string();
    assert_ne!(viewer_etag, anonymous_etag);
    assert_eq!(
        header(&with_viewer, "cache-control"),
        Some("private, no-cache")
    );
    assert_eq!(header(&with_viewer, "vary"), Some("Cookie"));
    assert_eq!(with_viewer.json["viewer"]["profile_id"], alice.as_str());
    assert_eq!(with_viewer.json["viewer"]["name"], "Alice");
    assert_eq!(with_viewer.json["viewer"]["collector_score"], 5);
    assert_eq!(with_viewer.json["viewer"]["rank"], 2);
    assert_eq!(with_viewer.json["viewer"]["listed"], true);
    assert_eq!(with_viewer.json["viewer"]["completed_collections"], 0);
    assert!(with_viewer.json["viewer"].get("net_worth_cents").is_none());

    let viewer_not_modified = get(
        &app,
        "/api/hall-of-fame?limit=10",
        &[
            ("Cookie", cookie.as_str()),
            ("If-None-Match", viewer_etag.as_str()),
        ],
    )
    .await;
    assert_eq!(viewer_not_modified.status, StatusCode::NOT_MODIFIED);
    let cross_cache = get(
        &app,
        "/api/hall-of-fame?limit=10",
        &[
            ("Cookie", cookie.as_str()),
            ("If-None-Match", anonymous_etag.as_str()),
        ],
    )
    .await;
    assert_eq!(cross_cache.status, StatusCode::OK);
}

#[tokio::test]
async fn hall_of_fame_ranks_raw_float_first_and_keeps_duplicate_float_instances() {
    let (app, state) = test_app(85).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let (low_float, higher_raw_min, dup_a, dup_b) = {
        let mut world = state.world.lock().await;
        world.inventory = InventoryState::default().into();
        let low_float = world
            .mint_instance(
                &alice,
                SKU_BAYONET,
                43,
                Some("fn".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint 0.000043 bayonet");
        let higher_raw_min = world
            .mint_instance(
                &alice,
                SKU_A,
                60_009,
                Some("mw".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint 0.060009 at variant minimum");
        let dup_a = world
            .mint_instance(
                &alice,
                SKU_A,
                100_000,
                Some("mw".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint duplicate float a");
        let dup_b = world
            .mint_instance(
                &bob,
                SKU_A,
                100_000,
                Some("mw".to_string()),
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint duplicate float b");
        (low_float, higher_raw_min, dup_a, dup_b)
    };

    let response = get(&app, "/api/hall-of-fame?limit=25", &[]).await;
    assert_eq!(response.status, StatusCode::OK);
    let floats = response.json["float_museum"].as_array().expect("floats");
    assert_eq!(floats.len(), 4, "floats: {floats:?}");
    assert_float_order(floats);
    assert_eq!(floats[0]["instance_id"], low_float.as_str());
    assert_eq!(floats[0]["float_micro"], 43);
    assert_eq!(floats[1]["instance_id"], higher_raw_min.as_str());
    assert_eq!(floats[1]["float_micro"], 60_009);
    assert_eq!(
        floats[1]["float_percentile_bps"], 0,
        "higher raw float is clamped to its variant minimum (percentile 0)"
    );
    assert_eq!(
        floats[1]["float_tier"], "min_float",
        "higher raw float still carries min_float for its own variant"
    );

    // Duplicate floats stay listed as distinct concrete instances, ordered by
    // instance id rather than collapsed.
    let duplicates = floats
        .iter()
        .filter(|row| row["float_micro"] == 100_000)
        .collect::<Vec<_>>();
    assert_eq!(duplicates.len(), 2);
    assert_eq!(duplicates[0]["instance_id"], dup_a.as_str());
    assert_eq!(duplicates[1]["instance_id"], dup_b.as_str());

    // Stats pick raw 43 and retain that instance's own percentile unchanged.
    let low_percentile = floats[0]["float_percentile_bps"].as_i64().expect("pct");
    assert!(low_percentile > 0);
    assert_eq!(response.json["stats"]["best_float_micro"], 43);
    assert_eq!(
        response.json["stats"]["best_float_percentile_bps"],
        low_percentile
    );
}

#[allow(clippy::too_many_lines)]
#[tokio::test]
async fn hall_of_fame_best_float_tie_break_matches_board_comparator() {
    let (app, state) = test_app(86).await;
    let alice = create_profile(&app, "Tie Alice", "standard").await;
    let (low_sku, low_min, high_sku) = {
        let catalog = &state.catalog;
        let tier_of = |rarity: &str| {
            catalog
                .rarities
                .iter()
                .find(|row| row.id == rarity)
                .map_or(0, |row| row.tier)
        };
        let mut uniques: Vec<(i64, String, i64)> = catalog
            .skus
            .iter()
            .filter(|sku| {
                !sku.stackable && sku.min_float_micro.is_some() && sku.max_float_micro.is_some()
            })
            .map(|sku| {
                (
                    tier_of(&sku.rarity),
                    sku.id.clone(),
                    sku.min_float_micro.unwrap_or(0),
                )
            })
            .collect();
        uniques.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
        let low = uniques.first().expect("low-rarity unique").clone();
        let high = uniques
            .iter()
            .rev()
            .find(|candidate| candidate.0 > low.0)
            .expect("higher-rarity unique")
            .clone();
        (low.1, low.2, high.1)
    };
    let raw_float = low_min;
    let (low_id, high_a, high_b) = {
        let mut world = state.world.lock().await;
        world.inventory = InventoryState::default().into();
        let low_id = world
            .mint_instance(
                &alice,
                &low_sku,
                raw_float,
                None,
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint low rarity");
        let high_a = world
            .mint_instance(
                &alice,
                &high_sku,
                raw_float,
                None,
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint high rarity a");
        let high_b = world
            .mint_instance(
                &alice,
                &high_sku,
                raw_float,
                None,
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint high rarity b");
        (low_id, high_a, high_b)
    };

    let response = get(&app, "/api/hall-of-fame?limit=25", &[]).await;
    assert_eq!(response.status, StatusCode::OK);
    let floats = response.json["float_museum"].as_array().expect("floats");
    assert_eq!(floats.len(), 3, "floats: {floats:?}");
    assert_float_order(floats);
    assert!(
        floats.iter().all(|row| row["float_micro"] == raw_float),
        "tie fixture must share one raw float"
    );
    let ids: Vec<&str> = floats
        .iter()
        .map(|row| row["instance_id"].as_str().expect("id"))
        .collect();
    assert_eq!(
        ids,
        vec![high_a.as_str(), high_b.as_str(), low_id.as_str()],
        "equal raw floats rank by rarity tier desc then value/id asc"
    );
    let top = &floats[0];
    assert_eq!(response.json["stats"]["best_float_micro"], raw_float);
    assert_eq!(
        response.json["stats"]["best_float_percentile_bps"], top["float_percentile_bps"],
        "best_float stats must keep the selected board-leading instance percentile"
    );
}

#[tokio::test]
async fn hall_of_fame_excludes_absent_bound_non_floatless_instance() {
    let repo_data = common::curated_data_dir();
    let catalog_text =
        std::fs::read_to_string(repo_data.join("catalog.json")).expect("read curated catalog");
    let mut catalog: domain::catalog::Catalog =
        serde_json::from_str(&catalog_text).expect("parse curated catalog");
    let sku = catalog
        .skus
        .iter_mut()
        .find(|sku| {
            !sku.stackable && sku.min_float_micro.is_some() && sku.max_float_micro.is_some()
        })
        .expect("bounded unique sku");
    sku.max_float_micro = None;
    let absent_bound_sku = sku.id.clone();
    assert!(catalog.skus.iter().any(|row| row.id == absent_bound_sku
        && row.min_float_micro.is_some()
        && row.max_float_micro.is_none()));

    let temp = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        temp.path().join("catalog.json"),
        serde_json::to_vec(&catalog).expect("serialize catalog"),
    )
    .expect("write catalog");
    std::os::unix::fs::symlink(repo_data.join("content"), temp.path().join("content"))
        .expect("link content");
    let state = bootstrap_with_store(
        test_config_with_dir(87, temp.path().to_path_buf()),
        Arc::new(MemoryWorldStore::new()),
    )
    .await
    .expect("bootstrap temp catalog");
    let app = build_router(state.clone());
    let minted_id = {
        let mut world = state.world.lock().await;
        world.inventory = InventoryState::default().into();
        world
            .mint_instance(
                engine::vault::HOUSE_TRADE_DESK_ACTOR,
                &absent_bound_sku,
                50_000,
                None,
                Some("normal".to_string()),
                10_000,
                "market",
                None,
                None,
            )
            .expect("mint absent-bound instance")
    };
    let response = get(&app, "/api/hall-of-fame?limit=25", &[]).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    assert_eq!(
        response.json["float_museum"].as_array().map(Vec::len),
        Some(0),
        "missing one float bound excludes the instance from float ranking"
    );
    assert!(response.json["stats"]["best_float_micro"].is_null());
    assert!(response.json["stats"]["best_float_percentile_bps"].is_null());
    assert_eq!(response.json["stats"]["public_instances"], 1);
    assert!(
        !response
            .json
            .as_object()
            .expect("response object")
            .values()
            .any(|value| value.to_string().contains(&minted_id)),
        "absent-bound instance must not leak into boards"
    );
}

async fn state_revision(state: &AppState) -> u64 {
    state.world.lock().await.revision
}

#[tokio::test]
async fn hall_of_fame_empty_world_has_empty_boards_and_null_stats() {
    let (app, state) = test_app(82).await;
    state.world.lock().await.inventory = InventoryState::default().into();
    let response = get(&app, "/api/hall-of-fame", &[]).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(
        response.json["float_museum"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(
        response.json["top_crafts"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(
        response.json["top_collectors"].as_array().map(Vec::len),
        Some(0)
    );
    assert!(response.json["viewer"].is_null());
    assert_eq!(response.json["stats"]["public_instances"], 0);
    assert_eq!(response.json["stats"]["public_stacks"], 0);
    assert_eq!(response.json["stats"]["public_owners"], 0);
    assert_eq!(response.json["stats"]["public_profiles"], 0);
    assert_eq!(response.json["stats"]["public_collectors"], 0);
    assert_eq!(response.json["stats"]["sticker_instances"], 0);
    assert!(response.json["stats"]["best_float_percentile_bps"].is_null());
    assert!(response.json["stats"]["best_float_micro"].is_null());
    assert!(response.json["stats"]["top_value_cents"].is_null());
    assert_eq!(
        header(&response, "cache-control"),
        Some("public, no-cache, must-revalidate")
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn hall_of_fame_large_inventory_stays_bounded_and_304_skips_rebuild() {
    let (app, state) = test_app(84).await;
    let collector = create_profile(&app, "Bulk Collector", "standard").await;
    let total_instances = 1_000usize;
    {
        let mut world = state.world.lock().await;
        world.inventory = InventoryState::default().into();
        for i in 0..total_instances {
            let (sku, min_float, max_float) = if i % 3 == 0 {
                (SKU_B, 50_000_i64, 700_000_i64)
            } else {
                (SKU_A, 100_000_i64, 200_000_i64)
            };
            let span = max_float - min_float;
            let float = min_float + i64::try_from(i).expect("i fits") * span / 1_007;
            let id = world
                .mint_instance(
                    &collector,
                    sku,
                    float.clamp(min_float, max_float),
                    Some("mw".to_string()),
                    Some("normal".to_string()),
                    10_000,
                    "market",
                    None,
                    None,
                )
                .expect("mint bulk instance");
            if i % 20 == 0 {
                attach_stickers(&mut world, &id, &[STICKER_CHEAP, STICKER_HOLO]);
            }
        }
        world
            .mint_stack(&collector, STICKER_KATOWICE, 3, 300, "market", None, None)
            .expect("mint bulk stack");
    }

    let builds_before = state
        .read_model_builds
        .load(std::sync::atomic::Ordering::Relaxed);
    let one = get(&app, "/api/hall-of-fame?limit=1", &[]).await;
    assert_eq!(one.status, StatusCode::OK);
    assert_eq!(one.json["float_museum"].as_array().map(Vec::len), Some(1));
    assert_eq!(one.json["top_crafts"].as_array().map(Vec::len), Some(1));
    assert_eq!(one.json["top_collectors"].as_array().map(Vec::len), Some(1));
    assert_eq!(one.json["stats"]["public_instances"], total_instances);
    assert_eq!(one.json["stats"]["public_stacks"], 1);
    assert_eq!(one.json["stats"]["public_collectors"], 1);
    assert_eq!(one.json["stats"]["sticker_instances"], 50);
    assert!(one.json["stats"]["top_value_cents"].as_i64().unwrap_or(0) > 0);
    assert_eq!(
        state
            .read_model_builds
            .load(std::sync::atomic::Ordering::Relaxed),
        builds_before + 1,
        "one read-model build per miss"
    );
    let one_etag = header(&one, "etag").expect("etag").to_string();
    let not_modified = get(
        &app,
        "/api/hall-of-fame?limit=1",
        &[("If-None-Match", one_etag.as_str())],
    )
    .await;
    assert_eq!(not_modified.status, StatusCode::NOT_MODIFIED);
    assert_eq!(
        state
            .read_model_builds
            .load(std::sync::atomic::Ordering::Relaxed),
        builds_before + 1,
        "304 revalidation must not rebuild the large inventory model"
    );

    let ten = get(&app, "/api/hall-of-fame?limit=10", &[]).await;
    assert_eq!(ten.status, StatusCode::OK);
    assert_eq!(ten.json["float_museum"].as_array().map(Vec::len), Some(10));
    assert_eq!(ten.json["top_crafts"].as_array().map(Vec::len), Some(10));
    assert_eq!(ten.json["stats"]["public_instances"], total_instances);
    assert_eq!(
        state
            .read_model_builds
            .load(std::sync::atomic::Ordering::Relaxed),
        builds_before + 2
    );
    assert_eq!(ten.json["stats"], one.json["stats"]);
    assert_float_order(ten.json["float_museum"].as_array().expect("floats"));
    assert_craft_order(ten.json["top_crafts"].as_array().expect("crafts"));
    let repeated = get(&app, "/api/hall-of-fame?limit=10", &[]).await;
    assert_eq!(repeated.json, ten.json, "large board remains deterministic");
    if let Some(instance_id) = ten.json["float_museum"][0]["instance_id"].as_str() {
        let world = state.world.lock().await;
        let instance = world
            .inventory
            .instances
            .get(instance_id)
            .expect("selected float instance");
        assert_eq!(
            ten.json["float_museum"][0]["display_value_cents"].as_i64(),
            Some(engine::vault::instance_value_cents(&world, instance)),
            "display value matches the engine valuation helper"
        );
    }
    if let Some(instance_id) = ten.json["top_crafts"][0]["instance_id"].as_str() {
        let world = state.world.lock().await;
        let instance = world
            .inventory
            .instances
            .get(instance_id)
            .expect("selected craft instance");
        assert_eq!(
            ten.json["top_crafts"][0]["display_value_cents"].as_i64(),
            Some(engine::vault::instance_value_cents(&world, instance)),
            "craft display value matches the engine valuation helper"
        );
    }
}

async fn full_app(seed: u64) -> (Router, AppState) {
    let mut config = test_config(seed);
    config.data_dir = default_data_dir();
    let store = Arc::new(MemoryWorldStore::new());
    let store_dyn: Arc<dyn WorldStore> = Arc::clone(&store) as Arc<dyn WorldStore>;
    let state = bootstrap_with_store(config, store_dyn)
        .await
        .expect("full-catalog bootstrap");
    {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms.max(1);
        let now = server::state::now_ms();
        let half = tick_ms / 2;
        let mut aligned = now - now.rem_euclid(tick_ms) + half;
        if aligned < now {
            aligned = aligned.saturating_add(tick_ms);
        }
        world.world_time_ms = aligned;
        world.last_clock_real_ms = now;
    }
    let app = build_router(state.clone());
    (app, state)
}

#[tokio::test]
async fn hall_of_fame_full_catalog_smoke_uses_concrete_public_inventory() {
    let (app, state) = full_app(83).await;
    let response = get(&app, "/api/hall-of-fame", &[]).await;
    assert_eq!(response.status, StatusCode::OK);
    let body = &response.json;
    assert!(body["stats"]["public_instances"].as_u64().unwrap_or(0) > 0);
    assert!(!body["float_museum"].as_array().expect("floats").is_empty());
    assert!(body["float_museum"].as_array().map_or(0, Vec::len) <= 10);
    assert!(body["top_crafts"].as_array().map_or(0, Vec::len) <= 10);
    assert!(body["top_collectors"].as_array().map_or(0, Vec::len) <= 10);
    assert_float_order(body["float_museum"].as_array().expect("floats"));
    assert_craft_order(body["top_crafts"].as_array().expect("crafts"));
    let serialized = serde_json::to_string(body).expect("serialize");
    assert!(!serialized.contains("vault_retail"));
    assert!(!serialized.contains("vault_treasury"));
    let world = state.world.lock().await;
    assert!(
        world.inventory.instances.len() >= 4,
        "full catalog seeds concrete venue instances"
    );
}
