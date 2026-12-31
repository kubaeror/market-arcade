use std::collections::BTreeSet;

use axum::http::{Method, StatusCode};
use domain::games::GAME_SEASON_DAYS;
use engine::games::{BotGameStats, ProfileGameStats, SeasonProgress};
use engine::progression::time::day_index;
use engine::sim::bots::BotFirm;
use serde_json::{Value, json};
use server::error::ApiError;

use super::support::*;
use crate::common::{create_profile, send_json, test_app, test_app_full};

fn entry_for<'a>(entries: &'a [Value], actor_id: &str) -> &'a Value {
    entries
        .iter()
        .find(|entry| entry["actor_id"].as_str() == Some(actor_id))
        .unwrap_or_else(|| panic!("missing leaderboard entry for {actor_id}: {entries:?}"))
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn leaderboards_public_filters_scopes_etag_order_and_exclusions() {
    let (app, state) = test_app_full(3003).await;
    let profile_a = create_profile(&app, "Alpha Leader", "standard").await;
    let profile_b = create_profile(&app, "Beta Leader", "standard").await;
    let retired_profile = create_profile(&app, "Retired Leader", "standard").await;
    let empty_profile = create_profile(&app, "Empty Leader", "standard").await;
    let (season_id, season_index) = {
        let profile_a = profile_a.clone();
        let profile_b = profile_b.clone();
        let retired_profile = retired_profile.clone();
        let ((season_id, season_index), _, _) = state
            .commit_mutation(move |world| {
                let current = world
                    .games_catalog
                    .current_season(world.world_time_ms)
                    .map_err(ApiError::from)?;
                let season_number = day_index(world.world_time_ms) / GAME_SEASON_DAYS;

                let a = world.games.profile_mut_or_insert(&profile_a);
                a.stats = ProfileGameStats {
                    largest_single_pull_value_cents: 50_000,
                    largest_single_pull_at_ms: 100,
                    largest_upgrade_value_cents: 70_000,
                    largest_upgrade_value_at_ms: 200,
                    best_upgrade_multiplier_bps: 25_000,
                    best_upgrade_multiplier_at_ms: 300,
                    upgrade_staked_value_cents: 10_000,
                    battles_won_highest: 2,
                    battles_won_underdog: 1,
                    last_battle_win_at_ms: 400,
                    last_underdog_win_at_ms: 350,
                    ..ProfileGameStats::default()
                };
                a.season = SeasonProgress {
                    season_number,
                    season_index: SeasonProgress::season_index_for(season_number),
                    xp: 123,
                    xp_at_ms: 500,
                    largest_pull_value_cents: 55_000,
                    largest_pull_at_ms: 110,
                    largest_upgrade_value_cents: 75_000,
                    largest_upgrade_multiplier_bps: 26_000,
                    largest_upgrade_at_ms: 210,
                    battle_wins: 3,
                    underdog_wins: 1,
                    last_battle_win_at_ms: 410,
                    last_underdog_win_at_ms: 360,
                    ..SeasonProgress::default()
                };

                let b = world.games.profile_mut_or_insert(&profile_b);
                b.stats = ProfileGameStats {
                    largest_single_pull_value_cents: 40_000,
                    largest_single_pull_at_ms: 150,
                    largest_upgrade_value_cents: 60_000,
                    largest_upgrade_value_at_ms: 250,
                    best_upgrade_multiplier_bps: 20_000,
                    best_upgrade_multiplier_at_ms: 350,
                    upgrade_staked_value_cents: 1_000,
                    battles_won_highest: 1,
                    last_battle_win_at_ms: 450,
                    ..ProfileGameStats::default()
                };
                b.season = SeasonProgress {
                    season_number,
                    season_index: SeasonProgress::season_index_for(season_number),
                    xp: 77,
                    xp_at_ms: 450,
                    largest_pull_value_cents: 45_000,
                    largest_pull_at_ms: 160,
                    largest_upgrade_value_cents: 65_000,
                    largest_upgrade_multiplier_bps: 22_000,
                    largest_upgrade_at_ms: 260,
                    battle_wins: 2,
                    last_battle_win_at_ms: 420,
                    ..SeasonProgress::default()
                };

                world
                    .profile_mut(&retired_profile)
                    .expect("retired profile")
                    .retired = true;
                let retired = world.games.profile_mut_or_insert(&retired_profile);
                retired.stats.largest_single_pull_value_cents = 999_999;
                retired.stats.largest_single_pull_at_ms = 1;
                retired.season = SeasonProgress {
                    season_number,
                    season_index: SeasonProgress::season_index_for(season_number),
                    xp: 9_999,
                    xp_at_ms: 1,
                    largest_pull_value_cents: 999_999,
                    largest_pull_at_ms: 1,
                    battle_wins: 99,
                    ..SeasonProgress::default()
                };

                let firm =
                    |id: &str, actor_id: &str, name: &str, status: &str, analyst: bool| BotFirm {
                        id: id.to_string(),
                        actor_id: actor_id.to_string(),
                        name: name.to_string(),
                        status: status.to_string(),
                        is_analyst: analyst,
                        initials: "AB".to_string(),
                        avatar_color: "#123456".to_string(),
                        ..BotFirm::default()
                    };
                world.bots.bots.insert(
                    "firm_active".to_string(),
                    firm(
                        "firm_active",
                        "bot_active_actor",
                        "Active Bot",
                        "active",
                        false,
                    ),
                );
                world.bots.bots.insert(
                    "firm_former".to_string(),
                    firm(
                        "firm_former",
                        "bot_former_actor",
                        "Former Bot",
                        "former",
                        false,
                    ),
                );
                world.bots.bots.insert(
                    "firm_bankrupt".to_string(),
                    firm(
                        "firm_bankrupt",
                        "bot_bankrupt_actor",
                        "Bankrupt Bot",
                        "bankrupt",
                        false,
                    ),
                );
                world.bots.bots.insert(
                    "firm_analyst".to_string(),
                    firm(
                        "firm_analyst",
                        "bot_analyst_actor",
                        "Analyst Bot",
                        "active",
                        true,
                    ),
                );
                world.games.bot_stats.insert(
                    "firm_active".to_string(),
                    BotGameStats {
                        bot_id: "firm_active".to_string(),
                        battles_played: 10,
                        battle_wins: 4,
                        underdog_wins: 2,
                        last_battle_win_at_ms: 111,
                        last_underdog_win_at_ms: 222,
                        season_number,
                        season_battles_played: 5,
                        season_battle_wins: 3,
                        season_underdog_wins: 1,
                        season_last_battle_win_at_ms: 333,
                        season_last_underdog_win_at_ms: 444,
                    },
                );
                for (firm_id, wins) in [
                    ("firm_former", 900),
                    ("firm_bankrupt", 800),
                    ("firm_analyst", 700),
                ] {
                    world.games.bot_stats.insert(
                        firm_id.to_string(),
                        BotGameStats {
                            bot_id: firm_id.to_string(),
                            battles_played: 1_000,
                            battle_wins: wins,
                            underdog_wins: wins,
                            last_battle_win_at_ms: 1,
                            last_underdog_win_at_ms: 1,
                            season_number,
                            season_battles_played: 1_000,
                            season_battle_wins: wins,
                            season_underdog_wins: wins,
                            season_last_battle_win_at_ms: 1,
                            season_last_underdog_win_at_ms: 1,
                        },
                    );
                }
                Ok((current.id, current.season_index))
            })
            .await
            .expect("seed leaderboard fixture");
        (season_id, season_index)
    };

    let snapshot_after_fixture = world_snapshot(&state).await;
    let expected_entry_keys: BTreeSet<&str> = [
        "achieved_at_world_time_ms",
        "actor_id",
        "actor_kind",
        "avatar_color",
        "avatar_initials",
        "display_name",
        "rank",
        "season_index",
        "value",
        "value_unit",
    ]
    .into_iter()
    .collect();
    let expected_envelope_keys: BTreeSet<&str> = [
        "board",
        "entries",
        "limit",
        "revision",
        "scope",
        "season",
        "world_time_ms",
    ]
    .into_iter()
    .collect();
    let boards = [
        ("largest_pull", "cents"),
        ("upgrader_value", "cents"),
        ("upgrader_multiplier", "bps"),
        ("battle_wins", "wins"),
        ("underdog_wins", "wins"),
        ("season_xp", "xp"),
    ];
    let scopes = ["lifetime", "season"];
    for scope in scopes {
        for (board, unit) in boards {
            let uri = format!("{LEADERBOARDS_URI}?scope={scope}&board={board}&limit=20");
            let response = send_json(&app, Method::GET, &uri, &[], None).await;
            assert_eq!(
                response.status,
                StatusCode::OK,
                "{scope}/{board}: {:?}",
                response.json
            );
            assert_eq!(response.json["scope"], json!(scope));
            assert_eq!(response.json["board"], json!(board));
            assert_eq!(response.json["limit"], json!(20));
            assert!(response.json["revision"].is_u64());
            assert!(response.json["world_time_ms"].is_i64());
            assert_eq!(response.json["season"]["id"], json!(season_id));
            assert_eq!(response.json["season"]["season_index"], json!(season_index));
            assert_no_private_or_favorite_fields(&response.json, &format!("{scope}/{board}"));
            let envelope_keys: BTreeSet<&str> = response
                .json
                .as_object()
                .expect("envelope object")
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(
                envelope_keys, expected_envelope_keys,
                "{scope}/{board} public envelope fields"
            );
            let entries = response.json["entries"].as_array().expect("entries");
            assert!(entries.len() <= 20);
            for (index, entry) in entries.iter().enumerate() {
                let entry_keys: BTreeSet<&str> = entry
                    .as_object()
                    .expect("entry object")
                    .keys()
                    .map(String::as_str)
                    .collect();
                assert_eq!(
                    entry_keys,
                    expected_entry_keys,
                    "{scope}/{board} entry fields at rank {}",
                    index + 1
                );
                assert_eq!(entry["rank"], json!(index + 1));
                assert_eq!(entry["value_unit"], json!(unit));
                if !entries.is_empty() {
                    assert!(
                        entry["value"].as_i64().is_some_and(|value| value > 0),
                        "{scope}/{board} values are positive"
                    );
                }
                if scope == "lifetime" {
                    assert!(entry["season_index"].is_null());
                } else {
                    assert_eq!(entry["season_index"], json!(season_index));
                }
                let actor_id = entry["actor_id"].as_str().expect("actor id");
                assert_ne!(actor_id, retired_profile);
                assert_ne!(actor_id, empty_profile);
                for excluded in [
                    "bot_former_actor",
                    "bot_bankrupt_actor",
                    "bot_analyst_actor",
                ] {
                    assert_ne!(actor_id, excluded);
                }
                if index > 0 {
                    let previous = entries[index - 1]["value"].as_i64().expect("value");
                    let current = entry["value"].as_i64().expect("value");
                    assert!(previous >= current, "{scope}/{board} value descending");
                }
            }
        }
    }

    let fetch = |scope: &'static str, board: &'static str| {
        let app = app.clone();
        async move {
            let uri = format!("{LEADERBOARDS_URI}?scope={scope}&board={board}");
            let response = send_json(&app, Method::GET, &uri, &[], None).await;
            assert_eq!(
                response.status,
                StatusCode::OK,
                "{scope}/{board}: {:?}",
                response.json
            );
            response.json
        }
    };

    // Documented values, units, ranks, ties and public display fields.
    let lifetime_pull = fetch("lifetime", "largest_pull").await;
    let entries = lifetime_pull["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    let a = entry_for(entries, &profile_a);
    assert_eq!(a["rank"], json!(1));
    assert_eq!(a["value"], json!(50_000));
    assert_eq!(a["value_unit"], json!("cents"));
    assert_eq!(a["actor_kind"], json!("profile"));
    assert_eq!(a["display_name"], json!("Alpha Leader"));
    assert!(a["avatar_initials"].is_string());
    assert!(a["avatar_color"].is_string());
    assert_eq!(a["achieved_at_world_time_ms"], json!(100));
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(40_000));

    let season_pull = fetch("season", "largest_pull").await;
    let entries = season_pull["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(55_000));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(110)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(45_000));

    let lifetime_upgrade = fetch("lifetime", "upgrader_value").await;
    let entries = lifetime_upgrade["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(70_000));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(200)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(60_000));

    let season_upgrade = fetch("season", "upgrader_value").await;
    let entries = season_upgrade["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(75_000));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(210)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(65_000));

    let lifetime_multiplier = fetch("lifetime", "upgrader_multiplier").await;
    let entries = lifetime_multiplier["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(25_000));
    assert_eq!(entry_for(entries, &profile_a)["value_unit"], json!("bps"));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(300)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(20_000));

    let season_multiplier = fetch("season", "upgrader_multiplier").await;
    let entries = season_multiplier["entries"].as_array().expect("entries");
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(26_000));
    assert_eq!(entry_for(entries, &profile_a)["value_unit"], json!("bps"));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(210)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(22_000));

    let lifetime_battle = fetch("lifetime", "battle_wins").await;
    let entries = lifetime_battle["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 3);
    let bot = entry_for(entries, "bot_active_actor");
    assert_eq!(bot["rank"], json!(1));
    assert_eq!(bot["value"], json!(4));
    assert_eq!(bot["value_unit"], json!("wins"));
    assert_eq!(bot["actor_kind"], json!("bot"));
    assert_eq!(bot["display_name"], json!("Active Bot"));
    assert_eq!(bot["avatar_initials"], json!("AB"));
    assert_eq!(bot["avatar_color"], json!("#123456"));
    assert_eq!(bot["achieved_at_world_time_ms"], json!(111));
    assert_eq!(entry_for(entries, &profile_a)["rank"], json!(2));
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(3));
    assert_eq!(
        entry_for(entries, &profile_a)["actor_kind"],
        json!("profile")
    );
    assert_eq!(entry_for(entries, &profile_b)["rank"], json!(3));
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(1));

    let season_battle = fetch("season", "battle_wins").await;
    let entries = season_battle["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 3);
    // Tie at value 3: earliest achievement world time then actor id.
    assert_eq!(entries[0]["actor_id"], json!("bot_active_actor"));
    assert_eq!(entries[0]["value"], json!(3));
    assert_eq!(entries[0]["achieved_at_world_time_ms"], json!(333));
    assert_eq!(entries[1]["actor_id"], json!(profile_a));
    assert_eq!(entries[1]["value"], json!(3));
    assert_eq!(entries[1]["achieved_at_world_time_ms"], json!(410));
    assert_eq!(entries[2]["actor_id"], json!(profile_b));
    assert_eq!(entries[2]["value"], json!(2));
    assert_eq!(entries[2]["achieved_at_world_time_ms"], json!(420));

    let lifetime_underdog = fetch("lifetime", "underdog_wins").await;
    let entries = lifetime_underdog["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entry_for(entries, "bot_active_actor")["rank"], json!(1));
    assert_eq!(entry_for(entries, "bot_active_actor")["value"], json!(2));
    assert_eq!(entry_for(entries, &profile_a)["rank"], json!(2));
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(1));

    let season_underdog = fetch("season", "underdog_wins").await;
    let entries = season_underdog["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["actor_id"], json!(profile_a));
    assert_eq!(entries[0]["rank"], json!(1));
    assert_eq!(entries[0]["achieved_at_world_time_ms"], json!(360));
    assert_eq!(entries[1]["actor_id"], json!("bot_active_actor"));
    assert_eq!(entries[1]["rank"], json!(2));
    assert_eq!(entries[1]["achieved_at_world_time_ms"], json!(444));

    let lifetime_xp = fetch("lifetime", "season_xp").await;
    assert_eq!(lifetime_xp["entries"], json!([]));
    let season_xp = fetch("season", "season_xp").await;
    let entries = season_xp["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 2);
    assert_eq!(entry_for(entries, &profile_a)["value"], json!(123));
    assert_eq!(entry_for(entries, &profile_a)["value_unit"], json!("xp"));
    assert_eq!(
        entry_for(entries, &profile_a)["achieved_at_world_time_ms"],
        json!(500)
    );
    assert_eq!(entry_for(entries, &profile_b)["value"], json!(77));

    // Limit bounds and defaults.
    let limited = send_json(
        &app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=1"),
        &[],
        None,
    )
    .await;
    assert_eq!(limited.status, StatusCode::OK, "{:?}", limited.json);
    assert_eq!(limited.json["limit"], json!(1));
    let entries = limited.json["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["actor_id"], json!(profile_a));
    assert_eq!(entries[0]["rank"], json!(1));
    let default_limit = fetch("lifetime", "largest_pull").await;
    assert_eq!(default_limit["limit"], json!(20));
    assert_eq!(default_limit["entries"].as_array().map(Vec::len), Some(2));

    // Invalid/missing/unknown/duplicate query parameters → 400 invalid_request.
    for uri in [
        LEADERBOARDS_URI.to_string(),
        format!("{LEADERBOARDS_URI}?scope=lifetime"),
        format!("{LEADERBOARDS_URI}?board=largest_pull"),
        format!("{LEADERBOARDS_URI}?scope=weekly&board=largest_pull"),
        format!("{LEADERBOARDS_URI}?scope=Lifetime&board=largest_pull"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=unknown"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=0"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=21"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=abc"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit=-1"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&limit="),
        format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull&extra=1"),
        format!("{LEADERBOARDS_URI}?scope=lifetime&scope=season&board=largest_pull"),
    ] {
        let response = send_json(&app, Method::GET, &uri, &[], None).await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{uri}: {:?}",
            response.json
        );
        assert_eq!(
            response.json["error"]["code"], "invalid_request",
            "{uri}: {:?}",
            response.json
        );
    }

    // Strong public ETag, normalized query, 304 revalidation and empty body.
    let base_uri = format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull");
    let raw = request_raw(&app, Method::GET, &base_uri, &[], None).await;
    assert_eq!(raw.status, StatusCode::OK);
    let etag = raw.header("etag").expect("strong etag").to_string();
    assert!(
        etag.starts_with('"') && etag.ends_with('"') && !etag.starts_with("W/"),
        "{etag}"
    );
    assert_eq!(etag.len(), 66);
    assert_eq!(
        raw.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    let reordered = request_raw(
        &app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?limit=20&board=largest_pull&scope=lifetime"),
        &[],
        None,
    )
    .await;
    assert_eq!(
        reordered.header("etag"),
        Some(etag.as_str()),
        "normalized query/effective limit produces the same ETag"
    );
    let conditional = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(conditional.status, StatusCode::NOT_MODIFIED);
    assert!(conditional.bytes.is_empty());
    assert_eq!(conditional.header("etag"), Some(etag.as_str()));
    assert_eq!(
        conditional.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    let weak = format!("W/{etag}");
    let weak_match = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", weak.as_str())],
        None,
    )
    .await;
    assert_eq!(weak_match.status, StatusCode::NOT_MODIFIED);
    let wildcard = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(wildcard.status, StatusCode::NOT_MODIFIED);
    let different_limit =
        request_raw(&app, Method::GET, &format!("{base_uri}&limit=1"), &[], None).await;
    assert_ne!(different_limit.header("etag"), Some(etag.as_str()));
    let different_scope = request_raw(
        &app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=season&board=largest_pull"),
        &[],
        None,
    )
    .await;
    assert_ne!(different_scope.header("etag"), Some(etag.as_str()));

    // All public reads/conditionals above left the world untouched.
    assert_eq!(
        world_snapshot(&state).await,
        snapshot_after_fixture,
        "public leaderboard reads must be read-only"
    );

    // World revision/world-time changes invalidate the ETag.
    let etag_before_revision = etag.clone();
    state
        .commit_mutation(|world| {
            world.revision = world.revision.saturating_add(1);
            Ok(())
        })
        .await
        .expect("bump revision");
    let after_revision = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", etag_before_revision.as_str())],
        None,
    )
    .await;
    assert_eq!(after_revision.status, StatusCode::OK);
    assert!(!after_revision.bytes.is_empty());
    let etag_after_revision = after_revision
        .header("etag")
        .expect("strong etag")
        .to_string();
    assert_ne!(etag_after_revision, etag_before_revision);
    state
        .commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(1);
            Ok(())
        })
        .await
        .expect("advance world time");
    let after_time = request_raw(
        &app,
        Method::GET,
        &base_uri,
        &[("If-None-Match", etag_after_revision.as_str())],
        None,
    )
    .await;
    assert_eq!(after_time.status, StatusCode::OK);
    assert_ne!(
        after_time.header("etag"),
        Some(etag_after_revision.as_str()),
        "world time affects the public ETag"
    );

    // Curated world without a games artifact returns 503 for valid queries.
    let (curated_app, _curated_state) = test_app(3004).await;
    let curated = send_json(
        &curated_app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=lifetime&board=largest_pull"),
        &[],
        None,
    )
    .await;
    assert_eq!(curated.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(curated.json["error"]["code"], "games_unavailable");
    let curated_season = send_json(
        &curated_app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=season&board=season_xp"),
        &[],
        None,
    )
    .await;
    assert_eq!(curated_season.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(curated_season.json["error"]["code"], "games_unavailable");
    let curated_invalid = send_json(
        &curated_app,
        Method::GET,
        &format!("{LEADERBOARDS_URI}?scope=lifetime"),
        &[],
        None,
    )
    .await;
    assert_eq!(curated_invalid.status, StatusCode::BAD_REQUEST);
    assert_eq!(curated_invalid.json["error"]["code"], "invalid_request");
}
