use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::*;
use crate::common::{self, create_profile, send_json, test_app, test_app_full};

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn public_overview_filters_sorts_cases_without_favorite_fields_and_etag() {
    let (app, _state) = test_app_full(101).await;

    let raw = request_raw(&app, Method::GET, "/api/games/overview", &[], None).await;
    assert_eq!(raw.status, StatusCode::OK);
    let body = raw.json();
    assert_eq!(body["available"], json!(true));
    assert_eq!(body["games_version"], json!("1.0.0"));
    assert_eq!(body["case_count"], json!(100));
    assert!(body["revision"].is_u64());
    assert!(body["world_time_ms"].is_i64());
    assert!(body["current_season"]["id"].is_string());
    assert!(body["case_of_day"].is_string());
    let cases = body["cases"].as_array().expect("cases array");
    assert_eq!(cases.len(), 100);
    for card in cases {
        for key in [
            "id",
            "name",
            "description",
            "family",
            "rarity",
            "pool_type",
            "season_id",
            "event_tag",
            "price_cents",
            "top_chance_bps",
            "theme",
            "tags",
            "available",
            "unavailable_reason",
            "reference_ev_cents",
            "reference_rtp_bps",
            "live_ev_cents",
            "live_rtp_bps",
            "drop_count",
            "pricing_source",
        ] {
            assert!(card.get(key).is_some(), "case card missing `{key}`: {card}");
        }
        assert!(card["live_ev_cents"].as_i64().unwrap_or(0) > 0);
        assert!(card["live_rtp_bps"].as_i64().unwrap_or(0) > 0);
    }
    assert_no_favorite_fields(&body, "overview");

    for (family, expected_count) in [
        ("standard", 24usize),
        ("seasonal", 20),
        ("chance_1", 14),
        ("chance_5", 12),
        ("chance_10", 12),
        ("coinflip_50_50", 8),
        ("ultra_0_1", 10),
    ] {
        let response = get(&app, &format!("/api/games/overview?family={family}")).await;
        assert_eq!(response.status, StatusCode::OK, "{family}");
        let filtered = response.json["cases"].as_array().expect("cases");
        assert_eq!(filtered.len(), expected_count, "{family}");
        assert!(
            filtered
                .iter()
                .all(|card| card["family"].as_str() == Some(family)),
            "{family} filter mismatch"
        );
        assert_no_favorite_fields(&response.json, family);
    }

    let rarity = get(&app, "/api/games/overview?rarity=mythic").await;
    assert_eq!(rarity.status, StatusCode::OK);
    let rarity_cases = rarity.json["cases"].as_array().expect("cases");
    assert_eq!(rarity_cases.len(), 15);
    assert!(
        rarity_cases
            .iter()
            .all(|card| card["rarity"].as_str() == Some("mythic"))
    );

    let pool = get(&app, "/api/games/overview?pool_type=knife_only").await;
    assert_eq!(pool.status, StatusCode::OK);
    let pool_cases = pool.json["cases"].as_array().expect("cases");
    assert_eq!(pool_cases.len(), 13);
    assert!(
        pool_cases
            .iter()
            .all(|card| card["pool_type"].as_str() == Some("knife_only"))
    );

    let available = get(&app, "/api/games/overview?available=true").await;
    assert_eq!(available.status, StatusCode::OK);
    let available_cases = available.json["cases"].as_array().expect("cases");
    assert!(
        available_cases.len() >= 80,
        "at least 80 always purchasable"
    );
    assert!(
        available_cases
            .iter()
            .all(|card| card["available"] == json!(true))
    );
    let unavailable = get(&app, "/api/games/overview?available=false").await;
    assert_eq!(unavailable.status, StatusCode::OK);
    assert!(
        unavailable.json["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .all(|card| card["available"] == json!(false))
    );

    let spring = get(&app, "/api/games/overview?season=spring").await;
    assert_eq!(spring.status, StatusCode::OK);
    let spring_cases = spring.json["cases"].as_array().expect("cases");
    assert_eq!(spring_cases.len(), 5);
    assert!(
        spring_cases
            .iter()
            .all(|card| card["season_id"].as_str() == Some("spring"))
    );

    let event_tag = cases
        .iter()
        .find_map(|card| card["event_tag"].as_str())
        .expect("artifact has an event-tagged case")
        .to_string();
    let tagged = get(&app, &format!("/api/games/overview?event_tag={event_tag}")).await;
    assert_eq!(tagged.status, StatusCode::OK);
    let tagged_cases = tagged.json["cases"].as_array().expect("cases");
    assert!(!tagged_cases.is_empty());
    assert!(
        tagged_cases
            .iter()
            .all(|card| card["event_tag"].as_str() == Some(event_tag.as_str()))
    );

    let price_desc = get(
        &app,
        "/api/games/overview?rarity=mythic&sort=price&order=desc",
    )
    .await;
    assert_eq!(price_desc.status, StatusCode::OK);
    let ordered = price_desc.json["cases"].as_array().expect("cases");
    assert!(
        ordered
            .iter()
            .all(|card| card["rarity"].as_str() == Some("mythic"))
    );
    for pair in ordered.windows(2) {
        let left = pair[0]["price_cents"].as_i64().expect("price");
        let right = pair[1]["price_cents"].as_i64().expect("price");
        assert!(left >= right, "price desc violated: {left} < {right}");
    }

    let name_asc = get(&app, "/api/games/overview?sort=name&order=asc").await;
    assert_eq!(name_asc.status, StatusCode::OK);
    let names: Vec<&str> = name_asc.json["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|card| card["name"].as_str().expect("name"))
        .collect();
    let mut sorted_names = names.clone();
    sorted_names.sort_unstable();
    assert_eq!(names, sorted_names, "name asc ordering");

    for bad in [
        "/api/games/overview?family=standard_1",
        "/api/games/overview?family=chance",
        "/api/games/overview?rarity=legend",
        "/api/games/overview?pool_type=knife",
        "/api/games/overview?sort=drop",
        "/api/games/overview?order=ascending",
        "/api/games/overview?available=1",
        "/api/games/overview?event_tag=flash",
        "/api/games/overview?event_tag=world_event:",
        "/api/games/overview?season=",
        "/api/games/overview?season=unknown",
        "/api/games/overview?bogus=1",
        "/api/games/overview?family=standard&family=seasonal",
        "/api/games/overview?sort=rarity&sort=price",
        "/api/games/overview?family=standard&unknown=1",
    ] {
        let response = get(&app, bad).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(
            response.json["error"]["code"], "invalid_request",
            "{bad}: {:?}",
            response.json
        );
    }

    let etag = raw.header("etag").expect("strong etag").to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"') && !etag.starts_with("W/"));
    assert_eq!(etag.len(), 66);
    assert_eq!(
        raw.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    assert_eq!(raw.header("vary"), None);

    let repeat = request_raw(&app, Method::GET, "/api/games/overview", &[], None).await;
    assert_eq!(repeat.status, StatusCode::OK);
    assert_eq!(repeat.header("etag"), Some(etag.as_str()));
    assert_eq!(
        repeat.bytes, raw.bytes,
        "repeated anonymous GET is identical"
    );

    let other = request_raw(
        &app,
        Method::GET,
        "/api/games/overview?family=standard",
        &[],
        None,
    )
    .await;
    assert_eq!(other.status, StatusCode::OK);
    assert_ne!(other.header("etag"), Some(etag.as_str()));

    let not_modified = request_raw(
        &app,
        Method::GET,
        "/api/games/overview",
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(not_modified.status, StatusCode::NOT_MODIFIED);
    assert!(not_modified.bytes.is_empty());
    assert_eq!(not_modified.header("etag"), Some(etag.as_str()));
    assert_eq!(
        not_modified.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );

    let wildcard = request_raw(
        &app,
        Method::GET,
        "/api/games/overview",
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(wildcard.status, StatusCode::NOT_MODIFIED);

    let invalid_with_conditional = request_raw(
        &app,
        Method::GET,
        "/api/games/overview?family=bad",
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(invalid_with_conditional.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn case_detail_odds_and_missing_artifact_behavior() {
    let (app, _state) = test_app_full(102).await;

    let raw = request_raw(&app, Method::GET, "/api/games/cases/gcase_0001", &[], None).await;
    assert_eq!(raw.status, StatusCode::OK);
    let body = raw.json();
    let card = &body["card"];
    assert_eq!(card["id"], json!("gcase_0001"));
    assert_eq!(card["family"], json!("standard"));
    assert_eq!(card["rarity"], json!("common"));
    assert!(matches!(
        card["pool_type"].as_str(),
        Some(
            "knife_only"
                | "glove_only"
                | "sticker_only"
                | "agent_only"
                | "charm_only"
                | "weapon_only"
                | "mixed"
        )
    ));
    assert_eq!(card["available"], json!(true));
    assert!(card["price_cents"].as_i64().unwrap_or(0) > 0);
    assert!(body["revision"].is_u64());
    assert!(body["world_time_ms"].is_i64());
    assert_no_favorite_fields(&body, "case detail");
    let drops = body["drop_table"].as_array().expect("drop table");
    assert!(!drops.is_empty());
    let mut probability_sum = 0i64;
    let mut top_sum = 0i64;
    for drop in drops {
        for key in [
            "sku",
            "name",
            "image",
            "category",
            "rarity",
            "stackable",
            "probability_bps",
            "is_top_tier",
            "expected_intrinsic_value_cents",
            "live_intrinsic_value_cents",
        ] {
            assert!(drop.get(key).is_some(), "drop missing `{key}`: {drop}");
        }
        let probability = drop["probability_bps"].as_i64().expect("probability");
        assert!(probability > 0);
        probability_sum += probability;
        if drop["is_top_tier"] == json!(true) {
            top_sum += probability;
        }
    }
    assert_eq!(probability_sum, 10_000);
    assert!(top_sum > 0);
    assert_eq!(
        top_sum,
        card["top_chance_bps"].as_i64().expect("top chance")
    );

    let etag = raw.header("etag").expect("detail etag").to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"'));
    assert_eq!(
        raw.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    let conditional = request_raw(
        &app,
        Method::GET,
        "/api/games/cases/gcase_0001",
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(conditional.status, StatusCode::NOT_MODIFIED);
    assert!(conditional.bytes.is_empty());
    assert_eq!(conditional.header("etag"), Some(etag.as_str()));

    let unknown = get(&app, "/api/games/cases/gcase_9999").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "game_case_not_found");
    let unknown_conditional = request_raw(
        &app,
        Method::GET,
        "/api/games/cases/gcase_9999",
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(unknown_conditional.status, StatusCode::NOT_FOUND);

    // Curated world without data/games.json: reads report unavailable, detail
    // and open fail closed with games_unavailable.
    let (curated, curated_state) = test_app(103).await;
    let overview = get(&curated, "/api/games/overview").await;
    assert_eq!(overview.status, StatusCode::OK);
    assert_eq!(overview.json["available"], json!(false));
    assert_eq!(overview.json["games_version"], Value::Null);
    assert_eq!(overview.json["case_count"], json!(0));
    assert_eq!(overview.json["cases"], json!([]));
    assert!(overview.json["revision"].is_u64());
    assert!(overview.json["world_time_ms"].is_i64());
    assert_no_favorite_fields(&overview.json, "unavailable overview");

    let detail = get(&curated, "/api/games/cases/gcase_0001").await;
    assert_eq!(detail.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(detail.json["error"]["code"], "games_unavailable");
    let detail_unknown = get(&curated, "/api/games/cases/gcase_9999").await;
    assert_eq!(detail_unknown.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(detail_unknown.json["error"]["code"], "games_unavailable");

    let profile_id = create_profile(&curated, "Curated Opener", "standard").await;
    let _ = curated_state;
    let (cookie, _) = common::select_profile(&curated, &profile_id, false).await;
    let open = send_json(
        &curated,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "curated-open"),
        ],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(open.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(open.json["error"]["code"], "games_unavailable");
}
