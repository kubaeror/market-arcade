//! Full-catalog integration tests for sticker taxonomy filters/facets and the
//! collection album endpoints.

mod common;

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_config};
use persistence::{MemoryWorldStore, WorldStore};
use serde_json::Value;
use server::app::build_router;
use server::bootstrap::{bootstrap_with_store, default_data_dir};
use server::state::AppState;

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

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await,
        None => send_json(app, Method::GET, uri, &[], None).await,
    }
}

fn header<'a>(response: &'a TestResponse, name: &str) -> Option<&'a str> {
    response
        .headers
        .get(name)
        .and_then(|value| value.to_str().ok())
}

fn pick_sku(state: &AppState, collection_id: &str) -> (String, String) {
    let base = state
        .catalog
        .base_items
        .iter()
        .find(|base| base.collection.as_deref() == Some(collection_id))
        .expect("collection base item");
    let sku = state
        .catalog
        .skus
        .iter()
        .find(|sku| sku.base_id == base.id)
        .expect("base sku");
    (base.id.clone(), sku.id.clone())
}

fn items_have_tag(items: &[Value], tag: &str) {
    assert!(!items.is_empty());
    for item in items {
        assert!(
            item["tags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|value| value == tag)),
            "item {} missing tag {tag}: {:?}",
            item["sku"],
            item["tags"]
        );
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn taxonomy_filters_facets_and_collection_album_public_and_session() {
    let (app, state) = full_app(71).await;

    // --- Sticker taxonomy facets and filters -----------------------------
    let facets = get(&app, "/api/market/facets", None).await;
    assert_eq!(facets.status, StatusCode::OK);
    let sticker_types = facets.json["sticker_types"].as_array().expect("types");
    let sticker_effects = facets.json["sticker_effects"].as_array().expect("effects");
    let tournaments = facets.json["tournaments"].as_array().expect("tournaments");
    let teams = facets.json["teams"].as_array().expect("teams");
    assert_eq!(sticker_types.len(), 4);
    assert_eq!(sticker_effects.len(), 7);
    assert_eq!(tournaments.len(), 25);
    assert_eq!(teams.len(), 128);
    assert_eq!(sticker_types[0]["id"], "autograph");
    assert_eq!(sticker_types[0]["count"], 8_235);
    assert_eq!(sticker_types[0]["name"], "Autograph");
    let team_type = sticker_types
        .iter()
        .find(|row| row["id"] == "team")
        .expect("team type facet");
    assert_eq!(team_type["count"], 1_742);
    let gold = sticker_effects
        .iter()
        .find(|row| row["id"] == "gold")
        .expect("gold effect facet");
    assert_eq!(gold["count"], 2_419);
    assert_eq!(gold["name"], "Gold");
    let rio = tournaments
        .iter()
        .find(|row| row["id"] == "iem_rio_2022")
        .expect("rio tournament facet");
    assert_eq!(rio["count"], 600);
    assert_eq!(rio["name"], "Iem Rio 2022");
    let nation = teams
        .iter()
        .find(|row| row["id"] == "00_nation")
        .expect("00 nation team facet");
    assert_eq!(nation["count"], 24);
    assert_eq!(nation["name"], "00 Nation");

    let team_items = get(
        &app,
        "/api/market/items?sticker_type=team&per_page=5&sort=price_asc",
        None,
    )
    .await;
    assert_eq!(team_items.status, StatusCode::OK);
    assert_eq!(team_items.json["total"], 1_742);
    assert_eq!(team_items.json["total_pages"], 349);
    assert_eq!(team_items.json["items"].as_array().map(Vec::len), Some(5));
    items_have_tag(
        team_items.json["items"].as_array().expect("items"),
        "sticker_type:team",
    );

    let gold_items = get(&app, "/api/market/items?sticker_effect=gold", None).await;
    assert_eq!(gold_items.status, StatusCode::OK);
    assert_eq!(gold_items.json["total"], 2_419);
    items_have_tag(
        gold_items.json["items"].as_array().expect("items"),
        "effect:gold",
    );

    let combo = get(
        &app,
        "/api/market/items?sticker_type=team&sticker_effect=gold&per_page=10",
        None,
    )
    .await;
    assert_eq!(combo.status, StatusCode::OK);
    assert_eq!(combo.json["total"], 328);
    assert_eq!(combo.json["total_pages"], 33);
    assert_eq!(combo.json["items"].as_array().map(Vec::len), Some(10));
    for item in combo.json["items"].as_array().expect("items") {
        let tags = item["tags"].as_array().expect("tags");
        assert!(tags.iter().any(|tag| tag == "sticker_type:team"));
        assert!(tags.iter().any(|tag| tag == "effect:gold"));
    }
    let page_two = get(
        &app,
        "/api/market/items?sticker_type=team&sticker_effect=gold&per_page=10&page=2",
        None,
    )
    .await;
    assert_eq!(page_two.status, StatusCode::OK);
    assert_eq!(page_two.json["page"], 2);
    assert_eq!(page_two.json["total"], 328);
    assert_eq!(page_two.json["items"].as_array().map(Vec::len), Some(10));
    let past_end = get(
        &app,
        "/api/market/items?sticker_type=team&sticker_effect=gold&per_page=10&page=999",
        None,
    )
    .await;
    assert_eq!(past_end.status, StatusCode::OK);
    assert_eq!(past_end.json["total"], 328);
    assert_eq!(past_end.json["items"].as_array().map(Vec::len), Some(0));

    let full_combo = get(
        &app,
        "/api/market/items?sticker_type=team&sticker_effect=gold&tournament=iem_rio_2022&team=00_nation",
        None,
    )
    .await;
    assert_eq!(full_combo.status, StatusCode::OK);
    assert_eq!(full_combo.json["total"], 1);
    assert_eq!(full_combo.json["total_pages"], 1);
    assert_eq!(full_combo.json["items"][0]["sku"], "sticker-6028_stack");
    let tags = full_combo.json["items"][0]["tags"]
        .as_array()
        .expect("tags");
    for expected in [
        "sticker_type:team",
        "effect:gold",
        "tournament:iem_rio_2022",
        "team:00_nation",
    ] {
        assert!(tags.iter().any(|tag| tag == expected), "missing {expected}");
    }
    let normalized_combo = get(
        &app,
        "/api/market/items?sticker_type=TEAM&sticker_effect=Gold&tournament=IEM-Rio-2022&team=00%20Nation",
        None,
    )
    .await;
    assert_eq!(normalized_combo.status, StatusCode::OK);
    assert_eq!(normalized_combo.json["total"], 1);
    assert_eq!(
        normalized_combo.json["items"][0]["sku"],
        "sticker-6028_stack"
    );
    assert_eq!(
        header(&full_combo, "etag"),
        header(&normalized_combo, "etag"),
        "normalized taxonomy filters share the same ETag"
    );
    let effect_alias = get(
        &app,
        "/api/market/items?sticker_type=team&effect=gold&per_page=10",
        None,
    )
    .await;
    assert_eq!(effect_alias.status, StatusCode::OK);
    assert_eq!(effect_alias.json["total"], 328);
    assert_eq!(header(&effect_alias, "etag"), header(&combo, "etag"));

    let etag = header(&full_combo, "etag").expect("etag").to_string();
    let not_modified = send_json(
        &app,
        Method::GET,
        "/api/market/items?sticker_type=team&sticker_effect=gold&tournament=iem_rio_2022&team=00_nation",
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(not_modified.status, StatusCode::NOT_MODIFIED);
    let different = send_json(
        &app,
        Method::GET,
        "/api/market/items?sticker_type=autograph&sticker_effect=gold&tournament=iem_rio_2022&team=00_nation",
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(different.status, StatusCode::OK);
    assert_ne!(header(&different, "etag"), Some(etag.as_str()));

    let unknown_tag = get(&app, "/api/market/items?sticker_type=does_not_exist", None).await;
    assert_eq!(unknown_tag.status, StatusCode::OK);
    assert_eq!(unknown_tag.json["total"], 0);
    assert_eq!(unknown_tag.json["items"].as_array().map(Vec::len), Some(0));

    // Present-but-blank taxonomy params are filters (never "absent"): they
    // normalize to an empty tag value that matches no SKU and changes the ETag.
    let baseline = get(&app, "/api/market/items?per_page=5", None).await;
    let baseline_etag = header(&baseline, "etag")
        .expect("baseline etag")
        .to_string();
    for query in [
        "sticker_type=",
        "sticker_type=%20%20",
        "sticker_type=---",
        "sticker_effect=",
        "sticker_effect=%20&effect=gold",
        "tournament=",
        "team=",
    ] {
        let blank = get(&app, &format!("/api/market/items?per_page=5&{query}"), None).await;
        assert_eq!(blank.status, StatusCode::OK, "blank query {query}");
        assert_eq!(blank.json["total"], 0, "blank query {query}");
        assert_eq!(
            blank.json["items"].as_array().map(Vec::len),
            Some(0),
            "blank query {query}"
        );
        assert_ne!(
            header(&blank, "etag"),
            Some(baseline_etag.as_str()),
            "blank query {query} must change the ETag"
        );
    }
    let blank_canonical = get(&app, "/api/market/items?per_page=5&sticker_type=", None).await;
    let blank_separators = get(&app, "/api/market/items?per_page=5&sticker_type=---", None).await;
    assert_eq!(
        header(&blank_canonical, "etag"),
        header(&blank_separators, "etag")
    );
    let blank_miss = send_json(
        &app,
        Method::GET,
        "/api/market/items?per_page=5&sticker_type=",
        &[("If-None-Match", baseline_etag.as_str())],
        None,
    )
    .await;
    assert_eq!(blank_miss.status, StatusCode::OK);
    assert_eq!(blank_miss.json["total"], 0);
    assert_eq!(blank_miss.json["items"].as_array().map(Vec::len), Some(0));

    // --- Collections album: anonymous ------------------------------------
    let public_list = get(&app, "/api/collections", None).await;
    assert_eq!(public_list.status, StatusCode::OK);
    assert_eq!(public_list.json["total"], 110);
    assert_eq!(
        public_list.json["items"].as_array().map(Vec::len),
        Some(110)
    );
    assert!(public_list.json["viewer_progress"].is_null());
    let public_items = public_list.json["items"].as_array().expect("collections");
    assert!(public_items.iter().all(|item| item["progress"].is_null()));
    assert!(
        public_items
            .iter()
            .all(|item| item["item_count"].as_u64().is_some_and(|count| count > 0)),
        "all 110 source collections have full membership"
    );
    let graffiti = public_items
        .iter()
        .find(|item| item["id"] == "collection-4617")
        .expect("graffiti collection");
    assert_eq!(graffiti["item_count"], 304);
    assert_eq!(graffiti["release_date"], "2017-02-15");
    assert_eq!(
        graffiti["categories"],
        serde_json::json!([{"category": "graffiti", "category_name": "Graffiti", "count": 304}])
    );
    assert_eq!(
        graffiti["preview_items"].as_array().map(Vec::len),
        Some(4),
        "graffiti collection now exposes preview items"
    );
    let spy_public = public_items
        .iter()
        .find(|item| item["id"] == "collection-set-spy-tech")
        .expect("spy tech collection");
    assert_eq!(spy_public["name"], "The Spy Tech Collection");
    assert_eq!(spy_public["item_count"], 17);
    let previews = spy_public["preview_items"].as_array().expect("previews");
    assert_eq!(previews.len(), 4);
    for preview in previews {
        assert!(preview["base_id"].as_str().is_some());
        assert!(
            preview["name"]
                .as_str()
                .is_some_and(|name| !name.is_empty())
        );
        assert!(preview["image"].as_str().is_some_and(|image| {
            std::path::Path::new(image)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("webp"))
        }));
        assert!(preview["rarity"].as_str().is_some());
        assert!(preview["rarity_name"].as_str().is_some());
        assert!(preview["rarity_color"].as_str().is_some());
    }
    let category_sum: u64 = spy_public["categories"]
        .as_array()
        .expect("categories")
        .iter()
        .map(|row| row["count"].as_u64().unwrap_or(0))
        .sum();
    assert_eq!(category_sum, 17);

    let public_etag = header(&public_list, "etag")
        .expect("public etag")
        .to_string();
    assert_eq!(
        header(&public_list, "cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    assert_eq!(header(&public_list, "vary"), Some("Cookie"));
    let cached_public = send_json(
        &app,
        Method::GET,
        "/api/collections",
        &[("If-None-Match", public_etag.as_str())],
        None,
    )
    .await;
    assert_eq!(cached_public.status, StatusCode::NOT_MODIFIED);

    let detail = get(&app, "/api/collections/collection-set-spy-tech", None).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["id"], "collection-set-spy-tech");
    assert_eq!(detail.json["item_count"], 17);
    assert!(detail.json["progress"].is_null());
    let detail_items = detail.json["items"].as_array().expect("detail items");
    assert_eq!(detail_items.len(), 17);
    assert!(detail_items.iter().all(|item| item["owned"] == false
        && item["owned_units"] == 0
        && item["category_name"].as_str().is_some()
        && item["name"].as_str().is_some()));
    let detail_etag = header(&detail, "etag").expect("detail etag").to_string();
    let cached_detail = send_json(
        &app,
        Method::GET,
        "/api/collections/collection-set-spy-tech",
        &[("If-None-Match", detail_etag.as_str())],
        None,
    )
    .await;
    assert_eq!(cached_detail.status, StatusCode::NOT_MODIFIED);
    let missing_detail = send_json(
        &app,
        Method::GET,
        "/api/collections/not-a-collection",
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(missing_detail.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_detail.json["error"]["code"], "collection_not_found");

    // --- Session-owned progress: stacks, bot/house exclusion -------------
    let alice = create_profile(&app, "Alice", "standard").await;
    let bob = create_profile(&app, "Bob", "standard").await;
    let (_blacksite_base, blacksite_sku) = pick_sku(&state, "collection-set-blacksite");
    let (spy_base, spy_sku) = pick_sku(&state, "collection-set-spy-tech");
    let (fruit_base, fruit_sku) = pick_sku(&state, "collection-set-fruits-veggies");
    {
        let mut world = state.world.lock().await;
        world
            .mint_instance(
                &alice,
                &blacksite_sku,
                0,
                Some("fn".to_string()),
                Some("normal".to_string()),
                100,
                "test",
                None,
                None,
            )
            .expect("mint blacksite instance");
        world
            .mint_instance(
                &alice,
                &spy_sku,
                0,
                Some("fn".to_string()),
                Some("normal".to_string()),
                100,
                "test",
                None,
                None,
            )
            .expect("mint spy instance");
        world
            .mint_stack(&alice, &fruit_sku, 3, 300, "test", None, None)
            .expect("mint fruit stack");
        // Souvenir package shared by seven collections counts in each.
        let shared_crate_sku = state
            .catalog
            .skus
            .iter()
            .find(|sku| sku.base_id == "crate-4006")
            .expect("shared crate sku")
            .id
            .clone();
        world
            .mint_stack(&alice, &shared_crate_sku, 2, 200, "test", None, None)
            .expect("mint shared crate stack");
        // Bot/house holdings must never contribute to a profile's album.
        world
            .mint_instance(
                "bot_market",
                &spy_sku,
                0,
                Some("fn".to_string()),
                Some("normal".to_string()),
                100,
                "test",
                None,
                None,
            )
            .expect("mint bot instance");
        world
            .mint_stack("vault_house", &fruit_sku, 5, 500, "test", None, None)
            .expect("mint house stack");
    }
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    let auth_list = get(&app, "/api/collections", Some(&alice_cookie)).await;
    assert_eq!(auth_list.status, StatusCode::OK);
    assert_eq!(
        header(&auth_list, "cache-control"),
        Some("private, no-cache")
    );
    assert_eq!(header(&auth_list, "vary"), Some("Cookie"));
    let auth_etag = header(&auth_list, "etag").expect("auth etag").to_string();
    assert_ne!(auth_etag, public_etag);
    let cached_auth = send_json(
        &app,
        Method::GET,
        "/api/collections",
        &[
            ("Cookie", alice_cookie.as_str()),
            ("If-None-Match", auth_etag.as_str()),
        ],
        None,
    )
    .await;
    assert_eq!(cached_auth.status, StatusCode::NOT_MODIFIED);
    assert_eq!(
        header(&cached_auth, "cache-control"),
        Some("private, no-cache")
    );

    let viewer_progress = &auth_list.json["viewer_progress"];
    assert_eq!(viewer_progress["started_count"], 10);
    assert_eq!(viewer_progress["completed_count"], 1);
    assert_eq!(
        viewer_progress["owned_distinct"], 10,
        "multi-collection crate counts once in each of its seven collections"
    );
    assert_eq!(viewer_progress["total_distinct"], 2_918);
    assert_eq!(
        viewer_progress["owned_units"], 19,
        "shared crate units also count in each of its seven collections"
    );
    assert_eq!(viewer_progress["completion_bps"], 34);
    let auth_items = auth_list.json["items"].as_array().expect("items");
    let blacksite = auth_items
        .iter()
        .find(|item| item["id"] == "collection-set-blacksite")
        .expect("blacksite");
    assert_eq!(
        blacksite["progress"],
        serde_json::json!({
            "owned_distinct": 1,
            "total_distinct": 1,
            "owned_units": 1,
            "completion_bps": 10_000,
            "completed": true
        })
    );
    let spy = auth_items
        .iter()
        .find(|item| item["id"] == "collection-set-spy-tech")
        .expect("spy");
    assert_eq!(
        spy["progress"],
        serde_json::json!({
            "owned_distinct": 1,
            "total_distinct": 17,
            "owned_units": 1,
            "completion_bps": 588,
            "completed": false
        })
    );
    let fruits = auth_items
        .iter()
        .find(|item| item["id"] == "collection-set-fruits-veggies")
        .expect("fruits");
    assert_eq!(
        fruits["progress"],
        serde_json::json!({
            "owned_distinct": 1,
            "total_distinct": 27,
            "owned_units": 3,
            "completion_bps": 370,
            "completed": false
        })
    );
    let auth_graffiti = auth_items
        .iter()
        .find(|item| item["id"] == "collection-4617")
        .expect("graffiti collection");
    assert_eq!(
        auth_graffiti["progress"],
        serde_json::json!({
            "owned_distinct": 0,
            "total_distinct": 304,
            "owned_units": 0,
            "completion_bps": 0,
            "completed": false
        })
    );
    let bank = auth_items
        .iter()
        .find(|item| item["id"] == "collection-set-bank")
        .expect("bank collection");
    assert_eq!(
        bank["progress"],
        serde_json::json!({
            "owned_distinct": 1,
            "total_distinct": 17,
            "owned_units": 2,
            "completion_bps": 588,
            "completed": false
        })
    );
    let dust2 = auth_items
        .iter()
        .find(|item| item["id"] == "collection-set-dust-2")
        .expect("dust2 collection");
    assert_eq!(dust2["progress"]["owned_distinct"], 1);
    assert_eq!(dust2["progress"]["total_distinct"], 29);
    assert_eq!(dust2["progress"]["owned_units"], 2);

    let spy_detail = get(
        &app,
        "/api/collections/collection-set-spy-tech",
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(spy_detail.status, StatusCode::OK);
    assert_eq!(spy_detail.json["progress"]["owned_distinct"], 1);
    assert_eq!(spy_detail.json["progress"]["owned_units"], 1);
    let spy_items = spy_detail.json["items"].as_array().expect("items");
    let owned_spy = spy_items
        .iter()
        .find(|item| item["base_id"] == spy_base.as_str())
        .expect("owned spy item");
    assert_eq!(owned_spy["owned"], serde_json::json!(true));
    assert_eq!(owned_spy["owned_units"], 1);
    assert_eq!(
        spy_items
            .iter()
            .filter(|item| item["owned"] == serde_json::json!(true))
            .count(),
        1
    );
    assert!(
        spy_items
            .iter()
            .filter(|item| item["base_id"] != spy_base.as_str())
            .all(|item| item["owned"] == serde_json::json!(false) && item["owned_units"] == 0)
    );

    let fruit_detail = get(
        &app,
        "/api/collections/collection-set-fruits-veggies",
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(fruit_detail.status, StatusCode::OK);
    let owned_fruit = fruit_detail.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["base_id"] == fruit_base.as_str())
        .expect("owned fruit item");
    assert_eq!(owned_fruit["owned"], serde_json::json!(true));
    assert_eq!(owned_fruit["owned_units"], 3);

    let bank_detail = get(
        &app,
        "/api/collections/collection-set-bank",
        Some(&alice_cookie),
    )
    .await;
    assert_eq!(bank_detail.status, StatusCode::OK);
    let bank_crate = bank_detail.json["items"]
        .as_array()
        .expect("bank items")
        .iter()
        .find(|item| item["base_id"] == "crate-4006")
        .expect("shared crate in bank collection");
    assert_eq!(bank_crate["owned"], serde_json::json!(true));
    assert_eq!(bank_crate["owned_units"], 2);

    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let bob_list = get(&app, "/api/collections", Some(&bob_cookie)).await;
    assert_eq!(bob_list.status, StatusCode::OK);
    let bob_progress = &bob_list.json["viewer_progress"];
    assert_eq!(bob_progress["started_count"], 0);
    assert_eq!(bob_progress["completed_count"], 0);
    assert_eq!(bob_progress["owned_distinct"], 0);
    assert_eq!(bob_progress["owned_units"], 0);
    assert_eq!(bob_progress["completion_bps"], 0);
    assert!(
        bob_list.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["progress"]["owned_distinct"] == 0)
    );
}
