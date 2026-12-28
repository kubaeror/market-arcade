//! Engine Case Battle quote, bot eligibility and deterministic selection tests.
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use domain::games::{BattleMode, GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::games::{BattleQuote, BattleRequest};
use engine::progression::time::{DAY_MS, week_index};
use engine::sim::bots::BotFirm;
use engine::venues::ActorVenueAccount;
use engine::world::World;
use serde_json::json;

const T0: i64 = 10 * DAY_MS;
const CHEAP_CASE: &str = "gcase_0072";
const STANDARD_CASE: &str = "gcase_0015";
const SUMMER_CASE: &str = "gcase_0030";
const EVENT_CASE: &str = "gcase_0029";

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

fn full_world_at_with_population(now_ms: i64, population_enabled: bool) -> (World, String) {
    let (catalog, content, book, artifact) = full_data();
    let sha = "a".repeat(64);
    let mut content = content.clone();
    content.config.simulation.population.enabled = population_enabled;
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
        .create_profile("Battle Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

fn full_world_at(now_ms: i64) -> (World, String) {
    full_world_at_with_population(now_ms, false)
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

/// Explicit bot-ecosystem bootstrap for full-data tests: fresh worlds start
/// with an empty `BotsState` (`initialized == false`).
fn ensure_test_bots(world: &mut World, now_ms: i64) {
    world.ensure_bots_initialized(now_ms);
    assert!(world.bots.initialized);
    assert!(
        world
            .bots
            .bots
            .values()
            .any(|bot| bot.is_active() && !bot.is_analyst),
        "seeded bot ecosystem must include active non-analyst firms"
    );
}

fn case_price(world: &World, case_id: &str) -> i64 {
    world
        .games_catalog
        .case(case_id)
        .unwrap_or_else(|| panic!("case {case_id} exists"))
        .price_cents
}

#[allow(clippy::too_many_arguments)]
fn insert_bot(
    world: &mut World,
    firm_id: &str,
    actor_id: &str,
    status: &str,
    is_analyst: bool,
    vault_cents: i64,
    weekly_budget_cents: i64,
    weekly_spent_cents: i64,
    week_index_value: u64,
    with_account: bool,
) {
    world.bots.bots.insert(
        firm_id.to_string(),
        BotFirm {
            id: firm_id.to_string(),
            actor_id: actor_id.to_string(),
            name: format!("Firm {firm_id}"),
            archetype: if is_analyst {
                "analyst".to_string()
            } else {
                "flipper".to_string()
            },
            initials: "FB".to_string(),
            avatar_color: "#123456".to_string(),
            status: status.to_string(),
            weekly_budget_cents,
            weekly_budget_overridden: true,
            weekly_spent_cents,
            week_index: week_index_value,
            is_analyst,
            ..BotFirm::default()
        },
    );
    if with_account {
        world.venue_accounts.accounts.insert(
            actor_id.to_string(),
            ActorVenueAccount {
                market_cents: 0,
                vault_cents,
            },
        );
    }
}

fn snapshot_bytes(world: &World) -> Vec<u8> {
    serde_json::to_vec(world).expect("world snapshot serializes")
}

fn error_codes(quote: &BattleQuote) -> Vec<&str> {
    quote
        .errors
        .iter()
        .map(|issue| issue.code.as_str())
        .collect()
}

#[test]
fn fresh_world_battle_quote_requires_initialized_bots() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    assert!(!world.bots.initialized);
    assert!(world.bots.bots.is_empty());
    let fee = case_price(&world, CHEAP_CASE);
    let request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 3,
        mode: BattleMode::Highest,
    };
    let before = snapshot_bytes(&world);
    let quote = world
        .battle_quote(&profile, &request)
        .expect("quote succeeds with empty bots");
    assert!(!quote.valid);
    assert!(!quote.can_execute);
    assert_eq!(quote.errors.len(), 1);
    assert_eq!(quote.errors[0].code, "insufficient_battle_bots");
    assert_eq!(
        quote.errors[0].message,
        "insufficient battle bots: requested 3, available 0"
    );
    assert_eq!(quote.entry_fee_cents, Some(fee));
    assert!(quote.eligible_bots.is_empty());
    assert!(quote.selected_bots.is_empty());
    assert_eq!(quote.mode, BattleMode::Highest);
    assert_eq!(quote.case_ids, vec![CHEAP_CASE.to_string()]);
    assert_eq!(snapshot_bytes(&world), before);
    assert_eq!(world.games.next_serial, 1);

    let bot_now = world.world_time_ms;
    ensure_test_bots(&mut world, bot_now);
    let quote = world
        .battle_quote(&profile, &request)
        .expect("quote succeeds after bot initialization");
    assert!(quote.valid, "unexpected quote errors: {:?}", quote.errors);
    assert!(quote.can_execute);
    assert!(quote.errors.is_empty());
    assert_eq!(quote.entry_fee_cents, Some(fee));
    assert!(quote.eligible_bots.len() >= 3);
    assert_eq!(quote.selected_bots.len(), 3);
    assert_eq!(
        quote
            .eligible_bots
            .iter()
            .map(|bot| bot.actor_id.as_str())
            .collect::<Vec<_>>(),
        {
            let mut ids: Vec<&str> = quote
                .eligible_bots
                .iter()
                .map(|bot| bot.actor_id.as_str())
                .collect();
            ids.sort_unstable();
            ids
        }
    );
    for bot in &quote.eligible_bots {
        let firm = world
            .bots
            .bots
            .get(&bot.firm_id)
            .expect("eligible bot firm exists");
        assert!(firm.is_active() && !firm.is_analyst);
        assert_eq!(firm.actor_id, bot.actor_id);
        assert_eq!(firm.name, bot.name);
        assert_eq!(firm.archetype, bot.archetype);
        assert_eq!(firm.initials, bot.initials);
        assert_eq!(firm.avatar_color, bot.avatar_color);
        assert_eq!(
            bot.vault_balance_cents,
            world.venue_balance(&bot.actor_id, Wallet::Vault)
        );
        assert!(bot.vault_balance_cents >= fee);
        assert!(bot.weekly_budget_remaining_cents >= fee);
    }
}

#[test]
fn bot_eligibility_requires_active_non_analyst_funds_and_budget() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    let bot_now = world.world_time_ms;
    ensure_test_bots(&mut world, bot_now);
    world.bots.bots.clear();
    world.venue_accounts.accounts.clear();
    let fee = case_price(&world, CHEAP_CASE);
    let current_week = week_index(world.world_time_ms);

    // Excluded firms/accounts.
    insert_bot(
        &mut world,
        "firm_analyst",
        "bot_analyst",
        "active",
        true,
        fee * 10,
        fee * 10,
        0,
        current_week,
        true,
    );
    insert_bot(
        &mut world,
        "firm_former",
        "bot_former",
        "former",
        false,
        fee * 10,
        fee * 10,
        0,
        current_week,
        true,
    );
    insert_bot(
        &mut world,
        "firm_bankrupt",
        "bot_bankrupt",
        "bankrupt",
        false,
        fee * 10,
        fee * 10,
        0,
        current_week,
        true,
    );
    insert_bot(
        &mut world,
        "firm_inactive",
        "bot_inactive",
        "inactive",
        false,
        fee * 10,
        fee * 10,
        0,
        current_week,
        true,
    );
    insert_bot(
        &mut world,
        "firm_missing_actor",
        "bot_missing_actor",
        "active",
        false,
        fee * 10,
        fee * 10,
        0,
        current_week,
        false,
    );
    insert_bot(
        &mut world,
        "firm_low_vault",
        "bot_low_vault",
        "active",
        false,
        fee - 1,
        fee * 10,
        0,
        current_week,
        true,
    );
    insert_bot(
        &mut world,
        "firm_low_budget",
        "bot_low_budget",
        "active",
        false,
        fee * 10,
        fee - 1,
        0,
        current_week,
        true,
    );
    // Empty actor id excluded even when otherwise valid.
    insert_bot(
        &mut world,
        "firm_blank_actor",
        "   ",
        "active",
        false,
        fee * 10,
        fee * 10,
        0,
        current_week,
        true,
    );
    // Eligible boundary cases.
    insert_bot(
        &mut world,
        "firm_exact",
        "bot_exact",
        "active",
        false,
        fee,
        fee,
        0,
        current_week,
        true,
    );
    insert_bot(
        &mut world,
        "firm_spent_exact",
        "bot_spent_exact",
        "active",
        false,
        fee * 2,
        fee * 2,
        fee,
        current_week,
        true,
    );

    let request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let before = snapshot_bytes(&world);
    let quote = world
        .battle_quote(&profile, &request)
        .expect("quote succeeds");
    assert!(quote.valid, "unexpected quote errors: {:?}", quote.errors);
    assert!(quote.can_execute);
    assert_eq!(quote.selected_bots.len(), 1);
    assert_eq!(
        quote
            .eligible_bots
            .iter()
            .map(|bot| (bot.firm_id.as_str(), bot.actor_id.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("firm_exact", "bot_exact"),
            ("firm_spent_exact", "bot_spent_exact")
        ]
    );
    assert_eq!(quote.eligible_bots[0].vault_balance_cents, fee);
    assert_eq!(quote.eligible_bots[0].weekly_budget_remaining_cents, fee);
    assert_eq!(quote.eligible_bots[1].vault_balance_cents, fee * 2);
    assert_eq!(quote.eligible_bots[1].weekly_budget_remaining_cents, fee);
    assert!(
        quote
            .eligible_bots
            .iter()
            .all(|bot| bot.actor_id != "bot_analyst"
                && bot.actor_id != "bot_former"
                && bot.actor_id != "bot_bankrupt"
                && bot.actor_id != "bot_inactive"
                && bot.actor_id != "bot_missing_actor"
                && bot.actor_id != "bot_low_vault"
                && bot.actor_id != "bot_low_budget")
    );
    assert_eq!(snapshot_bytes(&world), before);
}

#[test]
fn quote_uses_world_time_week_and_is_strictly_read_only() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    let bot_now = world.world_time_ms;
    ensure_test_bots(&mut world, bot_now);
    world.bots.bots.clear();
    world.venue_accounts.accounts.clear();
    let fee = case_price(&world, CHEAP_CASE);

    // Move game time into the next game week while real timestamps stay T0.
    let next_week_time = T0 + 7 * DAY_MS;
    world.world_time_ms = next_week_time;
    let old_week = week_index(T0);
    let current_week = week_index(next_week_time);
    assert_ne!(old_week, current_week);

    // Stale week with spent > budget must use the effective new-week budget
    // (read-only, no bot_roll_week mutation).
    insert_bot(
        &mut world,
        "firm_stale",
        "bot_stale",
        "active",
        false,
        fee,
        fee,
        fee * 5,
        old_week,
        true,
    );
    // Same current week but over-budget remaining must be excluded.
    insert_bot(
        &mut world,
        "firm_current_empty",
        "bot_current_empty",
        "active",
        false,
        fee * 10,
        fee,
        fee,
        current_week,
        true,
    );
    // Same current week with exact remaining budget is eligible.
    insert_bot(
        &mut world,
        "firm_current_ok",
        "bot_current_ok",
        "active",
        false,
        fee * 10,
        fee * 2,
        fee,
        current_week,
        true,
    );

    let stale_before = world
        .bots
        .bots
        .get("firm_stale")
        .cloned()
        .expect("stale bot");
    assert_eq!(stale_before.week_index, old_week);
    assert!(stale_before.weekly_spent_cents > stale_before.weekly_budget_cents);

    let request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let before = snapshot_bytes(&world);
    let serial_before = world.games.next_serial;
    let quote = world
        .battle_quote(&profile, &request)
        .expect("quote succeeds");

    assert!(quote.valid, "unexpected quote errors: {:?}", quote.errors);
    assert!(quote.can_execute);
    assert_eq!(quote.selected_bots.len(), 1);
    let eligible_ids: Vec<&str> = quote
        .eligible_bots
        .iter()
        .map(|bot| bot.firm_id.as_str())
        .collect();
    assert_eq!(eligible_ids, vec!["firm_current_ok", "firm_stale"]);
    let stale_view = quote
        .eligible_bots
        .iter()
        .find(|bot| bot.firm_id == "firm_stale")
        .expect("stale bot is eligible via new-week budget");
    assert_eq!(stale_view.weekly_budget_remaining_cents, fee);

    assert_eq!(snapshot_bytes(&world), before);
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.world_time_ms, next_week_time);
    let stale_after = world
        .bots
        .bots
        .get("firm_stale")
        .expect("stale bot still exists");
    assert_eq!(stale_after.week_index, old_week);
    assert_eq!(stale_after.weekly_spent_cents, fee * 5);
    assert_eq!(stale_after, &stale_before);
}

#[test]
fn bot_selection_deterministic_hash_tiebreak_and_non_binding() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    let bot_now = world.world_time_ms;
    ensure_test_bots(&mut world, bot_now);
    let fee = case_price(&world, CHEAP_CASE);
    assert!(
        world.venue_balance(
            &world.bots.bots.values().next().expect("bot").actor_id,
            Wallet::Vault
        ) >= fee
    );
    let request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 2,
        mode: BattleMode::Highest,
    };
    let serial = world.games.next_serial;
    let before = snapshot_bytes(&world);
    let first = world
        .battle_quote(&profile, &request)
        .expect("quote succeeds");
    assert!(first.valid, "unexpected quote errors: {:?}", first.errors);
    assert_eq!(first.selected_bots.len(), 2);
    let second = world
        .battle_quote(&profile, &request)
        .expect("quote succeeds");
    assert_eq!(
        first
            .selected_bots
            .iter()
            .map(|bot| bot.firm_id.as_str())
            .collect::<Vec<_>>(),
        second
            .selected_bots
            .iter()
            .map(|bot| bot.firm_id.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        first
            .eligible_bots
            .iter()
            .map(|bot| bot.actor_id.as_str())
            .collect::<Vec<_>>(),
        second
            .eligible_bots
            .iter()
            .map(|bot| bot.actor_id.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(snapshot_bytes(&world), before);
    assert_eq!(world.games.next_serial, serial);

    // Changing the planned serial changes the deterministic rank order for
    // at least one serial, and repeating that exact serial is stable.
    let baseline: Vec<String> = first
        .selected_bots
        .iter()
        .map(|bot| bot.firm_id.clone())
        .collect();
    let mut changed = false;
    for offset in 1..=64_u64 {
        world.games.next_serial = serial + offset;
        let quote = world
            .battle_quote(&profile, &request)
            .expect("quote succeeds");
        let order: Vec<String> = quote
            .selected_bots
            .iter()
            .map(|bot| bot.firm_id.clone())
            .collect();
        let repeat = world
            .battle_quote(&profile, &request)
            .expect("quote succeeds");
        let repeat_order: Vec<String> = repeat
            .selected_bots
            .iter()
            .map(|bot| bot.firm_id.clone())
            .collect();
        assert_eq!(order, repeat_order);
        if order != baseline {
            changed = true;
            break;
        }
    }
    assert!(
        changed,
        "planning serial must affect deterministic selection"
    );
    world.games.next_serial = serial;

    // Fewer eligible bots than requested: invalid, error issue, never a
    // partial executable table, no mutation.
    world.bots.bots.clear();
    world.venue_accounts.accounts.clear();
    let current_week = week_index(world.world_time_ms);
    insert_bot(
        &mut world,
        "firm_a",
        "bot_a",
        "active",
        false,
        fee * 10,
        fee * 10,
        0,
        current_week,
        true,
    );
    insert_bot(
        &mut world,
        "firm_b",
        "bot_b",
        "active",
        false,
        fee * 10,
        fee * 10,
        0,
        current_week,
        true,
    );
    let request_three = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 3,
        mode: BattleMode::Highest,
    };
    let before = snapshot_bytes(&world);
    let quote = world
        .battle_quote(&profile, &request_three)
        .expect("quote succeeds");
    assert!(!quote.valid);
    assert!(!quote.can_execute);
    assert_eq!(quote.selected_bots.len(), 2);
    assert_eq!(quote.eligible_bots.len(), 2);
    assert_eq!(error_codes(&quote), vec!["insufficient_battle_bots"]);
    assert_eq!(
        quote.errors[0].message,
        "insufficient battle bots: requested 3, available 2"
    );
    assert_eq!(snapshot_bytes(&world), before);
    assert_eq!(world.games.next_serial, serial);
}

#[test]
fn battle_quote_builds_entry_fee_case_cards_mode_and_bounds() {
    let (mut world, profile) = full_world_at(T0);
    clear_events(&mut world);
    let bot_now = world.world_time_ms;
    ensure_test_bots(&mut world, bot_now);
    let before = snapshot_bytes(&world);
    let serial = world.games.next_serial;

    let repeated = vec![
        CHEAP_CASE.to_string(),
        CHEAP_CASE.to_string(),
        STANDARD_CASE.to_string(),
    ];
    let request: BattleRequest = serde_json::from_value(json!({
        "case_ids": repeated,
        "opponents": 2
    }))
    .expect("request defaults mode");
    assert_eq!(request.mode, BattleMode::Highest);
    let quote = world
        .battle_quote(&profile, &request)
        .expect("quote succeeds");
    assert!(quote.valid, "unexpected quote errors: {:?}", quote.errors);
    assert!(quote.can_execute);
    assert_eq!(quote.mode, BattleMode::Highest);
    assert_eq!(quote.case_ids, repeated);
    assert_eq!(
        quote.entry_fee_cents,
        Some(case_price(&world, CHEAP_CASE) * 2 + case_price(&world, STANDARD_CASE))
    );
    assert_eq!(quote.case_cards.len(), 3);
    for (card, case_id) in quote.case_cards.iter().zip(&repeated) {
        let def = world.games_catalog.case(case_id).expect("case exists");
        assert_eq!(card.id, def.id);
        assert_eq!(card.name, def.name);
        assert_eq!(card.price_cents, def.price_cents);
        assert_eq!(card.rarity, def.rarity);
        assert_eq!(card.pool_type, def.pool_type);
        assert_eq!(card.theme, def.theme);
        assert!(card.available);
        assert_eq!(card.unavailable_reason, None);
    }

    let max_request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string(); 5],
        opponents: 3,
        mode: BattleMode::Underdog,
    };
    let quote = world
        .battle_quote(&profile, &max_request)
        .expect("quote succeeds");
    assert!(quote.valid, "unexpected quote errors: {:?}", quote.errors);
    assert!(quote.can_execute);
    assert_eq!(quote.mode, BattleMode::Underdog);
    assert_eq!(quote.case_ids.len(), 5);
    assert_eq!(quote.case_cards.len(), 5);
    assert_eq!(
        quote.entry_fee_cents,
        Some(case_price(&world, CHEAP_CASE) * 5)
    );

    let invalid_requests = [
        (
            BattleRequest {
                case_ids: Vec::new(),
                opponents: 1,
                mode: BattleMode::Highest,
            },
            "invalid_game_request",
        ),
        (
            BattleRequest {
                case_ids: vec![CHEAP_CASE.to_string(); 6],
                opponents: 1,
                mode: BattleMode::Highest,
            },
            "invalid_game_request",
        ),
        (
            BattleRequest {
                case_ids: vec![CHEAP_CASE.to_string()],
                opponents: 0,
                mode: BattleMode::Highest,
            },
            "invalid_game_request",
        ),
        (
            BattleRequest {
                case_ids: vec![CHEAP_CASE.to_string()],
                opponents: 4,
                mode: BattleMode::Highest,
            },
            "invalid_game_request",
        ),
        (
            BattleRequest {
                case_ids: vec!["gcase_9999".to_string()],
                opponents: 1,
                mode: BattleMode::Highest,
            },
            "game_case_not_found",
        ),
        (
            BattleRequest {
                case_ids: vec![SUMMER_CASE.to_string()],
                opponents: 1,
                mode: BattleMode::Highest,
            },
            "game_case_unavailable_season",
        ),
        (
            BattleRequest {
                case_ids: vec![EVENT_CASE.to_string()],
                opponents: 1,
                mode: BattleMode::Highest,
            },
            "game_case_unavailable_event",
        ),
    ];
    for (request, expected_code) in invalid_requests {
        let quote = world
            .battle_quote(&profile, &request)
            .expect("quote succeeds");
        assert!(!quote.valid, "expected invalid quote for {request:?}");
        assert!(!quote.can_execute);
        assert!(
            error_codes(&quote).contains(&expected_code),
            "expected {expected_code} in {:?}",
            quote.errors
        );
        if expected_code == "game_case_unavailable_season" {
            let card = quote
                .case_cards
                .iter()
                .find(|card| card.id == SUMMER_CASE)
                .expect("unavailable case card present");
            assert!(!card.available);
            assert_eq!(
                card.unavailable_reason,
                Some(engine::games::CaseUnavailableReason::Season)
            );
        }
    }

    let unknown_field = serde_json::from_value::<BattleRequest>(json!({
        "case_ids": [CHEAP_CASE],
        "opponents": 1,
        "difficulty": "hard"
    }));
    assert!(unknown_field.is_err(), "unknown fields must be rejected");
    let bad_mode = serde_json::from_value::<BattleRequest>(json!({
        "case_ids": [CHEAP_CASE],
        "opponents": 1,
        "mode": "best_of_3"
    }));
    assert!(
        bad_mode.is_err(),
        "unsupported battle modes must be rejected"
    );

    assert_eq!(snapshot_bytes(&world), before);
    assert_eq!(world.games.next_serial, serial);
}
