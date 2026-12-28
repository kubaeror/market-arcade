//! Engine game watchlist/Wanted alert aggregation, no-mutation and cap tests.
#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;
use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{BattleMode, GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use domain::rng::StreamRng;
use engine::games::{BattleRequest, OpenGameCasesRequest, UpgradeRequest, UpgradeStackInput};
use engine::profile::MAX_NOTIFICATIONS;
use engine::progression::time::{DAY_MS, week_index};
use engine::sim::bots::BotFirm;
use engine::venues::ActorVenueAccount;
use engine::wanted::{WantedAd, WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::World;

const T0: i64 = 10 * DAY_MS;
const CHEAP_STACK_CASE: &str = "gcase_0087";
const STACK_SKU_A: &str = "sticker-5446_stack";
const STACK_SKU_B: &str = "sticker-9363_stack";
const UNIQUE_CASE: &str = "gcase_0001";
const BATTLE_CASE: &str = "gcase_0072";
const STAKE_STACK: &str = "sticker-34_stack";
const TARGET_STACK: &str = "keychain-5_stack";

type FullData = (Catalog, ContentBundle, PriceBook, GamesArtifact);

fn full_data() -> &'static FullData {
    static FULL: OnceLock<FullData> = OnceLock::new();
    FULL.get_or_init(|| {
        let dir = common::repository_data_dir();
        let catalog_text =
            std::fs::read_to_string(dir.join("catalog.json")).expect("read full catalog.json");
        let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
        let (_, content) = common::load_catalog_and_content(&dir);
        let pricebook_text =
            std::fs::read_to_string(dir.join("pricebook.json")).expect("read full pricebook.json");
        let book = parse_pricebook(&pricebook_text).expect("full pricebook parses");
        let games_text =
            std::fs::read_to_string(dir.join("games.json")).expect("read full games.json");
        let artifact = parse_games_artifact(&games_text).expect("games artifact parses");
        (catalog, content, book, artifact)
    })
}

fn full_world_at(now_ms: i64) -> (World, String) {
    let (catalog, content, book, artifact) = full_data();
    let sha = "a".repeat(64);
    let mut content = content.clone();
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        &content,
        &config,
        730,
        now_ms,
        Some((book, &sha)),
    )
    .expect("full world initializes");
    world
        .attach_games_catalog(artifact.clone())
        .expect("games catalog attaches");
    let profile = world
        .create_profile("Alerts Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

fn clear_events(world: &mut World) {
    let now = world.world_time_ms;
    world.world_events.active_booms.clear();
    for event in &mut world.world_events.events {
        if event.end_at_ms > now {
            event.end_at_ms = now;
        }
    }
    world.world_events.boom_history.clear();
}

fn open_cases(
    world: &mut World,
    profile: &str,
    case_id: &str,
    qty: u32,
    now_ms: i64,
) -> Vec<(String, String)> {
    world
        .open_game_cases(
            profile,
            case_id,
            &OpenGameCasesRequest { qty: Some(qty) },
            now_ms,
        )
        .expect("cases open")
        .outcomes
        .into_iter()
        .map(|outcome| (outcome.item_id, outcome.sku))
        .collect()
}

fn create_poster(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, world.world_time_ms)
        .expect("poster profile")
        .id;
    world.profile_mut(&id).expect("poster").balances.vault_cents = 100_000_000;
    id
}

fn create_ad(world: &mut World, poster: &str, criteria: WantedCriteria, title: &str) -> WantedAd {
    world
        .create_wanted_ad(
            poster,
            &WantedAdRequest {
                criteria,
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(30 * 86_400_000),
                title: title.to_string(),
            },
            world.world_time_ms,
        )
        .expect("wanted ad")
}

fn alert_kinds(world: &World, profile: &str) -> Vec<String> {
    world
        .profile(profile)
        .expect("profile")
        .notifications
        .iter()
        .filter(|notification| {
            notification.kind == "game_watchlist_match" || notification.kind == "game_wanted_match"
        })
        .map(|notification| notification.kind.clone())
        .collect()
}

fn clear_notifications(world: &mut World, profile: &str) {
    world
        .profile_mut(profile)
        .expect("profile")
        .notifications
        .clear();
}

fn set_watchlist(world: &mut World, profile: &str, skus: &[&str]) {
    world.profile_mut(profile).expect("profile").watchlist = skus
        .iter()
        .map(|sku| (*sku).to_string())
        .collect::<BTreeSet<_>>();
}

#[test]
fn watchlist_exact_sku_match_emits_one_aggregated_notification_per_mutation() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    set_watchlist(&mut world, &profile, &[STACK_SKU_A, STACK_SKU_B]);

    let now_ms = T0 + 1_234;
    let outcomes = open_cases(&mut world, &profile, CHEAP_STACK_CASE, 100, now_ms);
    assert_eq!(outcomes.len(), 100);
    let matches: Vec<_> = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .iter()
        .filter(|notification| notification.kind == "game_watchlist_match")
        .collect();
    assert_eq!(matches.len(), 1, "bulk 100 emits one watchlist summary");
    let notification = matches[0];
    assert_eq!(notification.title, "Watchlist match");
    assert_eq!(notification.at_ms, now_ms);
    assert_eq!(notification.world_time_ms, world.world_time_ms);
    assert!(
        notification.message.chars().count() <= 256,
        "message must be bounded: {} chars",
        notification.message.chars().count()
    );
    assert!(!notification.message.contains("sticker-"));
    assert!(!notification.message.to_ascii_lowercase().contains("cents"));
    let mut watched_names = BTreeSet::new();
    for (_, sku) in &outcomes {
        watched_names.insert(world.player_item_name(sku));
    }
    // Repeated drops of the same SKU merge into one canonical stack id and
    // quantity; the summary lists each unique canonical outcome once.
    let unique_ids: BTreeSet<&str> = outcomes
        .iter()
        .map(|(item_id, _)| item_id.as_str())
        .collect();
    assert!(!unique_ids.is_empty());
    assert!(
        unique_ids.len() <= 5,
        "cheap case should have at most five distinct canonical stacks"
    );
    assert!(!notification.message.contains("more)"));
    for name in &watched_names {
        assert!(
            notification.message.contains(name),
            "watchlist summary lists catalog name {name}: {}",
            notification.message
        );
    }
    for item_id in &unique_ids {
        let minted_units = outcomes
            .iter()
            .filter(|(outcome_id, _)| outcome_id == item_id)
            .count() as u64;
        let stack = world
            .inventory
            .stacks
            .get(*item_id)
            .expect("canonical stack exists");
        assert_eq!(
            stack.qty, minted_units,
            "canonical stack quantity matches drop count"
        );
    }

    // Exact unique SKU matching also works for delivered instances.
    clear_notifications(&mut world, &profile);
    let unique_skus: Vec<String> = world
        .games_catalog
        .case(UNIQUE_CASE)
        .expect("unique case")
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    let watch_refs: Vec<&str> = unique_skus.iter().map(String::as_str).collect();
    set_watchlist(&mut world, &profile, &watch_refs);
    let unique_outcomes = open_cases(&mut world, &profile, UNIQUE_CASE, 1, now_ms + 10);
    let unique_matches: Vec<_> = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .iter()
        .filter(|notification| notification.kind == "game_watchlist_match")
        .collect();
    assert_eq!(unique_matches.len(), 1);
    assert_eq!(unique_matches[0].title, "Watchlist match");
    let unique_name = world.player_item_name(&unique_outcomes[0].1);
    assert!(unique_matches[0].message.contains(&unique_name));
    assert!(!unique_matches[0].message.contains(&unique_outcomes[0].1));
    assert!(!unique_matches[0].message.contains(&unique_outcomes[0].0));
    assert!(!unique_matches[0].message.contains("more)"));

    // Un-watched SKU produces no watchlist notification.
    clear_notifications(&mut world, &profile);
    set_watchlist(&mut world, &profile, &["key-1385_stack"]);
    open_cases(&mut world, &profile, CHEAP_STACK_CASE, 1, now_ms + 20);
    assert!(
        world
            .profile(&profile)
            .expect("profile")
            .notifications
            .iter()
            .all(|notification| notification.kind != "game_watchlist_match")
    );
}

#[test]
fn wanted_active_unexpired_match_emits_one_summary_and_no_mutation() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    let poster = create_poster(&mut world, "Wanted Poster");

    // Stack SKU criteria: every outcome of this case matches one of the two
    // active ads, so a bulk 100 yields exactly one aggregated notification.
    let _active_a = create_ad(
        &mut world,
        &poster,
        WantedCriteria {
            sku: Some(STACK_SKU_A.to_string()),
            ..WantedCriteria::default()
        },
        "Need A",
    );
    let _active_b = create_ad(
        &mut world,
        &poster,
        WantedCriteria {
            sku: Some(STACK_SKU_B.to_string()),
            ..WantedCriteria::default()
        },
        "Need B",
    );
    let cancelled = create_ad(
        &mut world,
        &poster,
        WantedCriteria {
            sku: Some(STACK_SKU_A.to_string()),
            ..WantedCriteria::default()
        },
        "Cancelled ad",
    );
    world
        .cancel_wanted_ad(&poster, &cancelled.id, T0)
        .expect("cancel ad");
    let expired = create_ad(
        &mut world,
        &poster,
        WantedCriteria {
            sku: Some(STACK_SKU_A.to_string()),
            ..WantedCriteria::default()
        },
        "Expired ad",
    );
    world
        .wanted
        .ads
        .get_mut(&expired.id)
        .expect("expired ad")
        .expires_at_ms = world.world_time_ms;

    let wanted_before = serde_json::to_vec(&world.wanted.ads).expect("wanted snapshot");
    let watchlist_before = world.profile(&profile).expect("profile").watchlist.clone();
    let orders_before = serde_json::to_vec(&world.market.orders).expect("orders snapshot");
    let now_ms = T0 + 2_345;
    let outcomes = open_cases(&mut world, &profile, CHEAP_STACK_CASE, 100, now_ms);
    assert_eq!(outcomes.len(), 100);

    let matches: Vec<_> = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .iter()
        .filter(|notification| notification.kind == "game_wanted_match")
        .collect();
    assert_eq!(matches.len(), 1, "one wanted summary per mutation");
    let notification = matches[0];
    assert_eq!(notification.title, "Wanted match");
    assert_eq!(notification.at_ms, now_ms);
    assert_eq!(notification.world_time_ms, world.world_time_ms);
    assert!(notification.message.chars().count() <= 256);
    let message = &notification.message;
    assert!(message.contains("Need A") || message.contains("Need B"));
    assert!(!message.contains("sticker-"));
    assert!(!message.contains("cents"));
    let unique_ids: BTreeSet<&str> = outcomes
        .iter()
        .map(|(item_id, _)| item_id.as_str())
        .collect();
    let unique_skus: BTreeSet<&str> = outcomes.iter().map(|(_, sku)| sku.as_str()).collect();
    let unique_names: BTreeSet<String> = unique_skus
        .iter()
        .map(|sku| world.player_item_name(sku))
        .collect();
    for name in &unique_names {
        assert!(
            message.contains(name),
            "wanted summary lists catalog name {name}: {message}"
        );
    }
    assert!(
        outcomes
            .iter()
            .all(|(item_id, _)| !message.contains(item_id)),
        "wanted summary omits raw item ids: {message}"
    );
    let expected_matches = unique_ids.len();
    let matched_ads = [STACK_SKU_A, STACK_SKU_B]
        .iter()
        .filter(|sku| unique_skus.contains(*sku))
        .count();
    let expected_prefix = format!(
        "{expected_matches} match{} across {matched_ads} ad{}: ",
        if expected_matches == 1 { "" } else { "es" },
        if matched_ads == 1 { "" } else { "s" }
    );
    assert!(
        message.starts_with(&expected_prefix),
        "aggregated wanted prefix {expected_prefix:?} in message: {message}"
    );
    assert!(
        expected_matches <= 5,
        "cheap case has at most five distinct canonical stacks"
    );
    assert!(!message.contains("more)"));
    for item_id in &unique_ids {
        let minted_units = outcomes
            .iter()
            .filter(|(outcome_id, _)| outcome_id == item_id)
            .count() as u64;
        let stack = world
            .inventory
            .stacks
            .get(*item_id)
            .expect("canonical stack exists");
        assert_eq!(
            stack.qty, minted_units,
            "canonical stack quantity matches drop count"
        );
    }
    assert!(!message.contains(&cancelled.id));
    assert!(!message.contains(&expired.id));
    assert_eq!(
        serde_json::to_vec(&world.wanted.ads).expect("wanted after"),
        wanted_before
    );
    assert_eq!(
        world.profile(&profile).expect("profile").watchlist,
        watchlist_before
    );
    assert_eq!(
        serde_json::to_vec(&world.market.orders).expect("orders after"),
        orders_before
    );

    // Unique float criteria: every knife drop matches its broad float range ad.
    let unique_skus: Vec<String> = world
        .games_catalog
        .case(UNIQUE_CASE)
        .expect("unique case")
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    let mut unique_ad_ids = Vec::new();
    for (index, sku) in unique_skus.iter().enumerate() {
        let ad = create_ad(
            &mut world,
            &poster,
            WantedCriteria {
                sku: Some(sku.clone()),
                float_min_micro: Some(0),
                float_max_micro: Some(1_000_000),
                ..WantedCriteria::default()
            },
            &format!("Knife {index}"),
        );
        unique_ad_ids.push(ad.id);
    }
    clear_notifications(&mut world, &profile);
    let unique_outcomes = open_cases(&mut world, &profile, UNIQUE_CASE, 1, now_ms + 100);
    let unique_matches: Vec<_> = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .iter()
        .filter(|notification| notification.kind == "game_wanted_match")
        .collect();
    assert_eq!(unique_matches.len(), 1);
    let unique_message = &unique_matches[0].message;
    assert!(unique_message.chars().count() <= 256);
    let unique_name = world.player_item_name(&unique_outcomes[0].1);
    assert!(unique_message.contains(&unique_name));
    assert!(!unique_message.contains(&unique_outcomes[0].1));
    assert!(!unique_message.contains(&unique_outcomes[0].0));
    assert!(!unique_ad_ids.iter().any(|id| unique_message.contains(id)));
    assert!(unique_message.contains('1'));
}

#[test]
fn no_alerts_for_non_matching_bot_winner_or_traded_items_and_cap_respected() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);

    // Non-matching SKU + non-matching wanted ad: no alerts.
    let poster = create_poster(&mut world, "No Match Poster");
    create_ad(
        &mut world,
        &poster,
        WantedCriteria {
            sku: Some("skin-d4d2d91dc87b_fn_normal".to_string()),
            ..WantedCriteria::default()
        },
        "Unrelated",
    );
    set_watchlist(&mut world, &profile, &["key-1385_stack"]);
    open_cases(&mut world, &profile, CHEAP_STACK_CASE, 1, T0 + 1);
    assert!(alert_kinds(&world, &profile).is_empty());

    // Fresh outcomes only: adding a previously dropped SKU to the watchlist
    // does not alert for old inventory; a later mutation lists only the new item.
    set_watchlist(&mut world, &profile, &[]);
    clear_notifications(&mut world, &profile);
    let old = open_cases(&mut world, &profile, CHEAP_STACK_CASE, 1, T0 + 2);
    let canonical_stack_id = old[0].0.clone();
    let canonical_qty_before = world
        .inventory
        .stacks
        .get(&canonical_stack_id)
        .expect("old canonical stack")
        .qty;
    set_watchlist(&mut world, &profile, &[STACK_SKU_A, STACK_SKU_B]);
    clear_notifications(&mut world, &profile);
    assert!(alert_kinds(&world, &profile).is_empty());
    let fresh = open_cases(&mut world, &profile, CHEAP_STACK_CASE, 1, T0 + 3);
    let matches: Vec<_> = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .iter()
        .filter(|notification| notification.kind == "game_watchlist_match")
        .collect();
    assert_eq!(matches.len(), 1);
    // A fresh drop of the same SKU merges into the canonical stack id shared
    // with `old`; only the fresh mutation emits an alert and adds one unit.
    assert_eq!(
        fresh[0].0, canonical_stack_id,
        "fresh drop merges into the existing canonical stack"
    );
    let canonical_after = world
        .inventory
        .stacks
        .get(&canonical_stack_id)
        .expect("canonical stack remains");
    assert_eq!(
        canonical_after.qty,
        canonical_qty_before.saturating_add(1),
        "only the fresh unit was added"
    );
    let fresh_name = world.player_item_name(&fresh[0].1);
    assert!(
        matches[0].message.contains(&fresh_name),
        "notification lists catalog name: {}",
        matches[0].message
    );
    assert!(!matches[0].message.contains(&fresh[0].1));
    assert!(!matches[0].message.contains(&canonical_stack_id));

    // Bot winner: player drops/opens items but all minted outcomes are
    // bot-owned, so the player gets no watchlist/wanted alert.
    world.bots.bots.clear();
    let firm_id = "firm_alerts";
    let actor_id = "bot_alerts";
    world.bots.bots.insert(
        firm_id.to_string(),
        BotFirm {
            id: firm_id.to_string(),
            actor_id: actor_id.to_string(),
            name: "Alerts Bot".to_string(),
            archetype: "flipper".to_string(),
            initials: "AB".to_string(),
            avatar_color: "#123456".to_string(),
            status: "active".to_string(),
            weekly_budget_cents: 10_000_000,
            weekly_budget_overridden: true,
            weekly_spent_cents: 0,
            week_index: week_index(world.world_time_ms),
            is_analyst: false,
            ..BotFirm::default()
        },
    );
    world.venue_accounts.accounts.insert(
        actor_id.to_string(),
        ActorVenueAccount {
            market_cents: 0,
            vault_cents: 10_000_000,
        },
    );
    let battle_skus: Vec<String> = world
        .games_catalog
        .case(BATTLE_CASE)
        .expect("battle case")
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    let watch_refs: Vec<&str> = battle_skus.iter().map(String::as_str).collect();
    set_watchlist(&mut world, &profile, &watch_refs);
    clear_notifications(&mut world, &profile);
    let request = BattleRequest {
        case_ids: vec![BATTLE_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let mut executed = false;
    for seed in 0..2_000_u64 {
        let mut trial = world.clone();
        trial.seed = seed;
        if let Ok(result) = trial.execute_case_battle(&profile, &request, T0 + 4)
            && result.winner_seat != 0
        {
            world = trial;
            executed = true;
            break;
        }
    }
    assert!(executed, "found bot-winning battle seed");
    assert!(alert_kinds(&world, &profile).is_empty());
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .notifications
            .iter()
            .filter(|notification| notification.kind == "game_battle_loss")
            .count(),
        1
    );

    // Losing upgrade mints nothing, so watched target SKU yields no alert.
    clear_notifications(&mut world, &profile);
    set_watchlist(&mut world, &profile, &[TARGET_STACK]);
    world
        .market
        .pricebook_references
        .insert(STAKE_STACK.to_string(), 10_000);
    world
        .market
        .pricebook_references
        .insert(TARGET_STACK.to_string(), 20_000);
    world
        .mint_stack(&profile, STAKE_STACK, 1, 1_000, "test", None, None)
        .expect("stake stack");
    let serial = world.games.next_serial;
    let mut loss_seed = None;
    for seed in 0..2_000_u64 {
        let mut rng = StreamRng::derive(seed, "games_upgrade", serial);
        let roll = i64::try_from(rng.below(10_000)).expect("roll");
        if roll >= 4_750 {
            loss_seed = Some(seed);
            break;
        }
    }
    world.seed = loss_seed.expect("loss seed");
    let upgrade = world
        .execute_upgrade(
            &profile,
            &UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some(TARGET_STACK.to_string()),
                steps: None,
            },
            T0 + 5,
        )
        .expect("upgrade loss executes");
    assert!(!upgrade.won);
    assert!(alert_kinds(&world, &profile).is_empty());

    // Bulk 100 matching both watchlist and active Wanted ads emits at most
    // one of each, and notification history remains bounded at 100.
    let poster2 = create_poster(&mut world, "Cap Poster");
    create_ad(
        &mut world,
        &poster2,
        WantedCriteria {
            sku: Some(STACK_SKU_A.to_string()),
            ..WantedCriteria::default()
        },
        "Cap A",
    );
    create_ad(
        &mut world,
        &poster2,
        WantedCriteria {
            sku: Some(STACK_SKU_B.to_string()),
            ..WantedCriteria::default()
        },
        "Cap B",
    );
    set_watchlist(&mut world, &profile, &[STACK_SKU_A, STACK_SKU_B]);
    clear_notifications(&mut world, &profile);
    let current_world_time = world.world_time_ms;
    for index in 0..MAX_NOTIFICATIONS {
        world
            .profile_mut(&profile)
            .expect("profile")
            .push_notification(
                T0,
                current_world_time,
                "preexisting",
                "Old",
                &format!("old {index}"),
            );
    }
    open_cases(&mut world, &profile, CHEAP_STACK_CASE, 100, T0 + 6);
    let profile_data = world.profile(&profile).expect("profile");
    assert_eq!(profile_data.notifications.len(), MAX_NOTIFICATIONS);
    let watchlist_count = profile_data
        .notifications
        .iter()
        .filter(|notification| notification.kind == "game_watchlist_match")
        .count();
    let wanted_count = profile_data
        .notifications
        .iter()
        .filter(|notification| notification.kind == "game_wanted_match")
        .count();
    assert_eq!(watchlist_count, 1);
    assert_eq!(wanted_count, 1);
}

#[test]
fn alerts_do_not_mutate_wanted_watchlist_orders() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    let poster = create_poster(&mut world, "Mutation Poster");
    let ad = create_ad(
        &mut world,
        &poster,
        WantedCriteria {
            sku: Some(STACK_SKU_A.to_string()),
            ..WantedCriteria::default()
        },
        "Mutation ad",
    );
    world
        .profile_mut(&profile)
        .expect("profile")
        .watchlist
        .insert(STACK_SKU_A.to_string());

    let wanted_before = serde_json::to_vec(&world.wanted.ads).expect("wanted");
    let account_before = world.profile(&poster).expect("poster").balances.vault_cents;
    let escrow_before = world.profile(&poster).expect("poster").escrow.vault_cents;
    let orders_before = serde_json::to_vec(&world.market.orders).expect("orders");
    let watchlist_before = world.profile(&profile).expect("profile").watchlist.clone();
    open_cases(&mut world, &profile, CHEAP_STACK_CASE, 100, T0 + 7);
    assert_eq!(
        serde_json::to_vec(&world.wanted.ads).expect("wanted after"),
        wanted_before
    );
    assert_eq!(
        world.profile(&poster).expect("poster").balances.vault_cents,
        account_before
    );
    assert_eq!(
        world.profile(&poster).expect("poster").escrow.vault_cents,
        escrow_before
    );
    assert_eq!(
        serde_json::to_vec(&world.market.orders).expect("orders after"),
        orders_before
    );
    assert_eq!(
        world.profile(&profile).expect("profile").watchlist,
        watchlist_before
    );
    assert_eq!(world.wanted.ads[&ad.id].status, WantedStatus::Open);
    assert_eq!(
        world.wanted.ads[&ad.id].escrow_remaining_cents,
        ad.escrow_remaining_cents
    );
    // Alerts never add journal entries.
    assert!(
        world
            .profile(&profile)
            .expect("profile")
            .journal
            .iter()
            .all(|entry| entry.kind != "game_watchlist_match" && entry.kind != "game_wanted_match")
    );
}
