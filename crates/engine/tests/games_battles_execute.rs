//! Engine Case Battle atomic execution, winner/tie rules, basis allocation,
//! bot-safe minting, stats/history and revalidation tests.
#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;
use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use domain::games::{
    BattleMode, GAME_HISTORY_RECORD_MAX_BYTES, GamesArtifact, parse_games_artifact,
};
use domain::pricebook::{PriceBook, parse_pricebook};
use domain::rng::StreamRng;
use engine::WorldError;
use engine::games::{BattleRequest, BattleResult, GamePreferencesPatch, GameRecord};
use engine::ledger::LedgerKind;
use engine::progression::time::{DAY_MS, day_index, week_index};
use engine::sim::bots::BotFirm;
use engine::vault::IntakeState;
use engine::venues::ActorVenueAccount;
use engine::world::World;
use serde_json::json;

const T0: i64 = 10 * DAY_MS;
const CHEAP_CASE: &str = "gcase_0072";
const STANDARD_CASE: &str = "gcase_0015";
const COINFLIP_STACK_CASE: &str = "gcase_0087";
const SPRING_CASE: &str = "gcase_0025";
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
        .create_profile("Battle Exec Tester", Difficulty::Standard, None, now_ms)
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

fn battle_world(now_ms: i64) -> (World, String) {
    let (mut world, profile) = full_world_at(now_ms);
    clear_events(&mut world);
    ensure_test_bots(&mut world, now_ms);
    (world, profile)
}

fn case_fee(world: &World, case_ids: &[&str]) -> i64 {
    case_ids
        .iter()
        .map(|case_id| {
            world
                .games_catalog
                .case(case_id)
                .unwrap_or_else(|| panic!("case {case_id} exists"))
                .price_cents
        })
        .sum()
}

fn prepare_case_buyback(world: &mut World, case_id: &str) {
    let skus: Vec<String> = world
        .games_catalog
        .case(case_id)
        .expect("case exists")
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    for sku in &skus {
        world.vault.stock_units.insert(sku.clone(), 0);
        if let Some(state) = world.vault.skus.get_mut(sku) {
            state.intake_state = IntakeState::Open;
            state.state_since_ms = world.world_time_ms;
        }
        let category = world
            .catalog
            .sku(sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let _ = world.refresh_vault_category_state(&category);
    }
    world.vault.house.treasury.reserve_cents =
        world.vault.house.treasury.reserve_cents.max(20_000_000);
}

fn set_auto_sell_threshold(world: &mut World, profile: &str, threshold: Option<i64>) {
    world
        .update_game_preferences(
            profile,
            &GamePreferencesPatch {
                auto_sell_threshold_cents: Some(threshold),
                ..GamePreferencesPatch::default()
            },
        )
        .expect("preference updates");
}

fn profile_owns_outcome(
    world: &World,
    profile: &str,
    outcome: &engine::games::BattleOutcomeWire,
) -> bool {
    match outcome.outcome.kind {
        engine::games::OutcomeKind::Instance => world
            .inventory
            .instances
            .get(&outcome.outcome.item_id)
            .is_some_and(|instance| instance.owner_id == profile),
        engine::games::OutcomeKind::Stack => world
            .inventory
            .stacks
            .get(&outcome.outcome.item_id)
            .is_some_and(|stack| stack.owner_id == profile),
    }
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
    world.venue_accounts.accounts.insert(
        actor_id.to_string(),
        ActorVenueAccount {
            market_cents: 0,
            vault_cents,
        },
    );
}

fn install_single_bot(
    world: &mut World,
    vault_cents: i64,
    weekly_budget_cents: i64,
) -> (String, String) {
    world.bots.bots.clear();
    let firm_id = "firm_exec_solo".to_string();
    let actor_id = "bot_exec_solo".to_string();
    let current_week = week_index(world.world_time_ms);
    insert_bot(
        world,
        &firm_id,
        &actor_id,
        "active",
        false,
        vault_cents,
        weekly_budget_cents,
        0,
        current_week,
    );
    (firm_id, actor_id)
}

fn install_manual_bots(
    world: &mut World,
    count: usize,
    vault_cents: i64,
    weekly_budget_cents: i64,
) -> Vec<(String, String)> {
    world.bots.bots.clear();
    let current_week = week_index(world.world_time_ms);
    let mut bots = Vec::with_capacity(count);
    for index in 0..count {
        let firm_id = format!("firm_exec_{index}");
        let actor_id = format!("bot_exec_{index}");
        insert_bot(
            world,
            &firm_id,
            &actor_id,
            "active",
            false,
            vault_cents,
            weekly_budget_cents,
            0,
            current_week,
        );
        bots.push((firm_id, actor_id));
    }
    bots
}

fn snapshot_bytes(world: &World) -> Vec<u8> {
    serde_json::to_vec(world).expect("world snapshot serializes")
}

fn owned_item_ids(world: &World, actor_id: &str) -> BTreeSet<String> {
    world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor_id)
        .map(|instance| instance.id.clone())
        .chain(
            world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == actor_id)
                .map(|stack| stack.id.clone()),
        )
        .collect()
}

fn game_battle_item_bases(world: &World, actor_id: &str) -> Vec<(String, i64)> {
    let mut items: Vec<(String, i64)> = Vec::new();
    for instance in world.inventory.instances.values() {
        if instance.owner_id == actor_id && instance.source == "game_battle" {
            items.push((instance.id.clone(), instance.cost_basis_cents));
        }
    }
    for stack in world.inventory.stacks.values() {
        if stack.owner_id == actor_id && stack.source == "game_battle" {
            items.push((stack.id.clone(), stack.cost_basis_total_cents));
        }
    }
    items.sort_by(|left, right| left.0.cmp(&right.0));
    items
}

fn item_basis(world: &World, item_id: &str) -> i64 {
    if let Some(instance) = world.inventory.instances.get(item_id) {
        return instance.cost_basis_cents;
    }
    if let Some(stack) = world.inventory.stacks.get(item_id) {
        return stack.cost_basis_total_cents;
    }
    panic!("minted item {item_id} exists");
}

fn expected_battle_basis(entry_fee_cents: i64, outcome_values: &[i64]) -> Vec<i64> {
    let count = outcome_values.len();
    if count == 0 {
        return Vec::new();
    }
    let fee = i128::from(entry_fee_cents.max(0));
    let values: Vec<i128> = outcome_values
        .iter()
        .map(|value| i128::from((*value).max(0)))
        .collect();
    let total: i128 = values.iter().copied().sum();
    if total <= 0 {
        let mut bases = vec![0_i64; count];
        bases[0] = entry_fee_cents;
        return bases;
    }
    if fee == 0 {
        return vec![0_i64; count];
    }
    let mut bases = Vec::with_capacity(count);
    let mut remainders = Vec::with_capacity(count);
    let mut assigned = 0_i128;
    for (index, value) in values.into_iter().enumerate() {
        let product = fee * value;
        let base = product / total;
        let remainder = product % total;
        bases.push(base);
        remainders.push((remainder, index));
        assigned += base;
    }
    let leftover = fee - assigned;
    remainders.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    for (_, index) in remainders
        .into_iter()
        .take(usize::try_from(leftover.max(0)).unwrap_or(0))
    {
        bases[index] += 1;
    }
    bases
        .into_iter()
        .map(|base| i64::try_from(base).expect("basis fits i64"))
        .collect()
}

fn find_seed_until<F>(
    base: &World,
    profile_id: &str,
    request: &BattleRequest,
    now_ms: i64,
    mut predicate: F,
) -> (World, BattleResult)
where
    F: FnMut(&BattleResult) -> bool,
{
    for attempt in 0..=256_u64 {
        let mut candidate = base.clone();
        candidate.seed = base.seed.wrapping_add(attempt);
        let result = candidate
            .execute_case_battle(profile_id, request, now_ms)
            .expect("battle executes");
        if predicate(&result) {
            return (candidate, result);
        }
    }
    panic!("no seed found for battle outcome predicate");
}

fn event_world_event(
    kind: &str,
    start_at_ms: i64,
    end_at_ms: i64,
) -> engine::world_events::WorldEvent {
    serde_json::from_value(json!({
        "id": format!("evt_battle_{kind}"),
        "template_id": format!("tmpl_{kind}"),
        "kind": kind,
        "name": "Battle Event",
        "tier": "world",
        "source": "manual",
        "start_at_ms": start_at_ms,
        "end_at_ms": end_at_ms,
        "announced_at_ms": start_at_ms,
    }))
    .expect("world event decodes")
}

fn assert_minted_winner_items(
    world: &World,
    winner_actor_id: &str,
    result: &BattleResult,
) -> Vec<i64> {
    let mut values = Vec::new();
    let mut basis_sum = 0_i64;
    for seat in &result.seats {
        for battle_outcome in &seat.outcomes {
            let outcome = &battle_outcome.outcome;
            values.push(outcome.estimated_value_cents);
            if let Some(instance) = world.inventory.instances.get(&outcome.item_id) {
                assert_eq!(instance.owner_id, winner_actor_id);
                assert_eq!(instance.sku, outcome.sku);
                assert_eq!(instance.source, "game_battle");
                assert!(
                    instance
                        .unlock_at_ms
                        .is_none_or(|until| until <= world.world_time_ms),
                    "minted instance must be unlocked"
                );
                assert!(instance.lock_kind.is_none());
                assert!(!instance.promo_purchase);
                assert!(instance.stickers.is_empty());
                for entry in &instance.provenance.entries {
                    assert_eq!(entry.kind, "game_battle");
                    assert!(entry.note.contains(winner_actor_id));
                    assert!(entry.note.contains(result.mode.as_str()));
                }
                basis_sum = basis_sum.saturating_add(instance.cost_basis_cents);
            } else if let Some(stack) = world.inventory.stacks.get(&outcome.item_id) {
                assert_eq!(stack.owner_id, winner_actor_id);
                assert_eq!(stack.sku, outcome.sku);
                assert_eq!(stack.source, "game_battle");
                assert_eq!(stack.qty, 1);
                assert!(
                    stack
                        .unlock_at_ms
                        .is_none_or(|until| until <= world.world_time_ms),
                    "minted stack must be unlocked"
                );
                assert!(stack.lock_kind.is_none());
                assert!(!stack.promo_purchase);
                basis_sum = basis_sum.saturating_add(stack.cost_basis_total_cents);
            } else {
                panic!("outcome item {} exists in inventory", outcome.item_id);
            }
        }
    }
    assert_eq!(basis_sum, result.entry_fee_cents);
    values
}

fn selected_actor_id(result: &BattleResult, seat_index: u8) -> &str {
    &result.seats[usize::from(seat_index)].actor_id
}

#[test]
fn execute_debits_all_seats_books_house_and_mints_all_to_winner() {
    let (mut world, profile) = battle_world(T0);
    let case_ids = [CHEAP_CASE, STANDARD_CASE];
    let fee = case_fee(&world, &case_ids);
    let request = BattleRequest {
        case_ids: case_ids.iter().map(|id| (*id).to_string()).collect(),
        opponents: 2,
        mode: BattleMode::Highest,
    };
    let quote = world
        .battle_quote(&profile, &request)
        .expect("quote succeeds");
    assert!(quote.valid && quote.can_execute, "{:?}", quote.errors);
    let selected_bots = quote.selected_bots.clone();
    assert_eq!(selected_bots.len(), 2);
    let now_ms = T0 + 7 * DAY_MS;
    let player_before = world.venue_balance(&profile, Wallet::Vault);
    let bot_balances_before: Vec<i64> = selected_bots
        .iter()
        .map(|bot| world.venue_balance(&bot.actor_id, Wallet::Vault))
        .collect();
    let bot_spent_before: Vec<(u64, i64)> = selected_bots
        .iter()
        .map(|bot| {
            let firm = world.bots.bots.get(&bot.firm_id).expect("firm exists");
            (firm.week_index, firm.weekly_spent_cents)
        })
        .collect();
    let house_fees_before = world.vault.house.treasury.fees_cents;
    let revision_before = world.revision;
    let serial_before = world.games.next_serial;
    let feed_before = world.games.feed.len();
    let notifications_before = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .len();
    let journal_before = world.profile(&profile).expect("profile").journal.len();

    let result = world
        .execute_case_battle(&profile, &request, now_ms)
        .expect("battle executes");
    assert_eq!(result.serial, serial_before);
    assert_eq!(result.record_id, format!("game_{serial_before:06}"));
    assert_eq!(result.mode, BattleMode::Highest);
    assert_eq!(result.case_ids.len(), 2);
    assert_eq!(result.case_cards.len(), 2);
    assert_eq!(result.entry_fee_cents, fee);
    assert_eq!(result.seats.len(), 3);
    for (seat_index, seat) in result.seats.iter().enumerate() {
        assert_eq!(usize::from(seat.seat_index), seat_index);
        assert_eq!(seat.entry_fee_cents, fee);
        assert_eq!(seat.outcomes.len(), 2);
        assert_eq!(
            seat.is_winner,
            u8::try_from(seat_index).unwrap() == result.winner_seat
        );
        let sum: i64 = seat
            .outcomes
            .iter()
            .map(|outcome| outcome.outcome.estimated_value_cents)
            .sum();
        assert_eq!(seat.outcome_value_cents, sum);
    }
    assert_eq!(result.seats.len(), 3);
    assert_eq!(selected_actor_id(&result, 0), profile);
    for (offset, bot) in selected_bots.iter().enumerate() {
        assert_eq!(result.seats[offset + 1].actor_id, bot.actor_id);
        assert_eq!(result.seats[offset + 1].actor_kind, "bot");
    }
    let winner_seat = usize::from(result.winner_seat);
    let winner = &result.seats[winner_seat];
    assert!(winner.is_winner);
    assert_eq!(result.seats.iter().filter(|seat| seat.is_winner).count(), 1);
    for seat in &result.seats {
        assert!(winner.outcome_value_cents >= seat.outcome_value_cents);
    }
    let total_outcome_value: i64 = result
        .seats
        .iter()
        .map(|seat| seat.outcome_value_cents)
        .sum();
    assert_eq!(result.total_outcome_value_cents, total_outcome_value);
    let expected_player_value = if winner_seat == 0 {
        total_outcome_value
    } else {
        0
    };
    assert_eq!(result.player_outcome_value_cents, expected_player_value);
    assert_eq!(result.player_net_cents, expected_player_value - fee);

    // Wallet debits and house intake.
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        player_before - fee
    );
    for (bot, before) in selected_bots.iter().zip(&bot_balances_before) {
        assert_eq!(
            world.venue_balance(&bot.actor_id, Wallet::Vault),
            before - fee
        );
    }
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        house_fees_before + fee * 3
    );
    assert_eq!(
        world
            .ledger
            .iter()
            .filter(|entry| {
                entry.profile_id == profile
                    && entry.kind == engine::ledger::LedgerKind::GameBattleEntry
            })
            .count(),
        1
    );

    // Bot game-time week rollover uses world_time_ms, never real now_ms; the
    // budget is charged exactly once per selected bot.
    let game_week = week_index(world.world_time_ms);
    assert_ne!(week_index(now_ms), game_week);
    for (bot, (week_before, spent_before)) in selected_bots.iter().zip(&bot_spent_before) {
        let firm = world.bots.bots.get(&bot.firm_id).expect("firm exists");
        assert_eq!(firm.week_index, *week_before);
        assert_eq!(firm.week_index, game_week);
        assert_eq!(firm.weekly_spent_cents, spent_before + fee);
    }

    // All outcomes minted to winner with winner-fee basis allocation.
    let winner_actor = match winner_seat {
        0 => profile.clone(),
        index => selected_bots[index - 1].actor_id.clone(),
    };
    let values = assert_minted_winner_items(&world, &winner_actor, &result);
    assert_eq!(values.len(), 6);
    let expected_bases = expected_battle_basis(fee, &values);
    let mut basis_total = 0_i64;
    let mut index = 0usize;
    for seat in &result.seats {
        for battle_outcome in &seat.outcomes {
            let basis = item_basis(&world, &battle_outcome.outcome.item_id);
            assert_eq!(basis, expected_bases[index]);
            basis_total += basis;
            index += 1;
        }
    }
    assert_eq!(basis_total, fee);
    assert_eq!(game_battle_item_bases(&world, &winner_actor).len(), 6);
    for (seat_index, seat) in result.seats.iter().enumerate() {
        if seat_index != winner_seat {
            assert!(game_battle_item_bases(&world, &seat.actor_id).is_empty());
        }
    }

    // History, feed, stats and notifications.
    assert_eq!(world.games.next_serial, serial_before + 1);
    let profile_games = world.games.profile(&profile).expect("profile games state");
    assert_eq!(profile_games.history.len(), 1);
    match &profile_games.history[0] {
        GameRecord::Battle {
            id,
            serial,
            at_ms,
            world_time_ms,
            mode,
            case_ids: record_case_ids,
            entry_fee_cents,
            seats,
            winner_seat: record_winner,
            tie_break: _,
            player_net_cents,
            player_outcome_value_cents,
        } => {
            assert_eq!(id, &result.record_id);
            assert_eq!(*serial, serial_before);
            assert_eq!(*at_ms, now_ms);
            assert_eq!(*world_time_ms, world.world_time_ms);
            assert_eq!(*mode, BattleMode::Highest);
            assert_eq!(record_case_ids.len(), 2);
            assert_eq!(*entry_fee_cents, fee);
            assert_eq!(seats.len(), 3);
            assert_eq!(*record_winner, result.winner_seat);
            assert_eq!(*player_net_cents, result.player_net_cents);
            assert_eq!(*player_outcome_value_cents, expected_player_value);
        }
        other => panic!("expected battle record, got {other:?}"),
    }
    assert!(profile_games.history[0].serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
    assert_eq!(world.games.feed.len(), feed_before + 1);
    let feed = world.games.feed.first().expect("feed entry");
    assert_eq!(feed.kind, "battle_win");
    assert_eq!(feed.actor_id, winner_actor);
    assert_eq!(feed.actor_kind, winner.actor_kind);
    assert_eq!(feed.actor_name, winner.actor_name);
    assert_eq!(feed.value_cents, total_outcome_value);
    assert_eq!(feed.mode, Some(BattleMode::Highest));
    assert_eq!(feed.case_id.as_deref(), Some(CHEAP_CASE));
    assert_eq!(
        feed.case_rarity,
        world.games_catalog.case(CHEAP_CASE).map(|case| case.rarity)
    );
    assert_eq!(
        feed.pool_type,
        world
            .games_catalog
            .case(CHEAP_CASE)
            .map(|case| case.pool_type)
    );
    assert_eq!(feed.at_ms, now_ms);
    assert_eq!(feed.world_time_ms, world.world_time_ms);

    let stats = &profile_games.stats;
    assert_eq!(stats.battles_played_highest, 1);
    assert_eq!(stats.battles_played_underdog, 0);
    assert_eq!(stats.battle_entry_spend_cents, fee);
    if winner_seat == 0 {
        assert_eq!(stats.battles_won_highest, 1);
        assert_eq!(stats.battle_prize_value_cents, total_outcome_value);
    } else {
        assert_eq!(stats.battles_won_highest, 0);
        assert_eq!(stats.battle_prize_value_cents, 0);
    }
    for (offset, bot) in selected_bots.iter().enumerate() {
        let bot_won = winner_seat == offset + 1;
        let bot_stats = world
            .games
            .bot_stats
            .get(&bot.firm_id)
            .expect("participating bot stats exist");
        assert_eq!(bot_stats.bot_id, bot.firm_id);
        assert_eq!(bot_stats.battles_played, 1);
        assert_eq!(bot_stats.battle_wins, u64::from(bot_won));
        assert_eq!(bot_stats.underdog_wins, 0);
        assert_eq!(
            bot_stats.last_battle_win_at_ms,
            if bot_won { world.world_time_ms } else { 0 }
        );
        assert_eq!(bot_stats.season_battles_played, 1);
        assert_eq!(bot_stats.season_battle_wins, u64::from(bot_won));
    }
    let profile_after = world.profile(&profile).expect("profile");
    assert_eq!(profile_after.notifications.len(), notifications_before + 1);
    let notification = profile_after.notifications.last().expect("notification");
    let expected_kind = if winner_seat == 0 {
        "game_battle_win"
    } else {
        "game_battle_loss"
    };
    assert_eq!(notification.kind, expected_kind);
    assert!(notification.message.contains(BattleMode::Highest.as_str()));
    assert!(notification.message.contains(&fee.to_string()));
    assert_eq!(profile_after.journal.len(), journal_before + 1);
    assert_eq!(
        profile_after.journal.last().expect("journal").kind,
        expected_kind
    );
    assert_eq!(world.revision, revision_before + 1);
}

#[test]
fn repeated_battles_consume_bot_weekly_budget_then_reject_without_mutation() {
    let (mut world, profile) = battle_world(T0);
    let fee = case_fee(&world, &[CHEAP_CASE]);
    world.bots.bots.clear();
    let firm_id = "firm_budget";
    let actor_id = "bot_budget";
    let budget = fee * 2;
    let current_week = week_index(world.world_time_ms);
    insert_bot(
        &mut world,
        firm_id,
        actor_id,
        "active",
        false,
        1_000,
        budget,
        0,
        current_week,
    );
    let request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let player_start = world.venue_balance(&profile, Wallet::Vault);
    let house_start = world.vault.house.treasury.fees_cents;
    let now_ms = T0 + 1_234;

    for entry in 1..=2_i64 {
        let result = world
            .execute_case_battle(&profile, &request, now_ms)
            .expect("battle succeeds within budget");
        assert_eq!(result.entry_fee_cents, fee);
        let firm = world.bots.bots.get(firm_id).expect("firm");
        assert_eq!(firm.weekly_spent_cents, fee * entry);
        assert_eq!(firm.week_index, week_index(world.world_time_ms));
        assert_eq!(
            world.venue_balance(actor_id, Wallet::Vault),
            1_000 - fee * entry
        );
        assert_eq!(
            world.venue_balance(&profile, Wallet::Vault),
            player_start - fee * entry
        );
        assert_eq!(
            world.vault.house.treasury.fees_cents,
            house_start + fee * 2 * entry
        );
    }
    assert_eq!(world.games.next_serial, 3);
    assert_eq!(
        world
            .games
            .profile(&profile)
            .expect("profile state")
            .history
            .len(),
        2
    );

    let before = snapshot_bytes(&world);
    let serial_before = world.games.next_serial;
    let player_before = world.venue_balance(&profile, Wallet::Vault);
    let bot_before = world.venue_balance(actor_id, Wallet::Vault);
    let items_before = owned_item_ids(&world, &profile);
    let history_before = world
        .games
        .profile(&profile)
        .expect("profile state")
        .history
        .len();
    let house_before = world.vault.house.treasury.fees_cents;
    let error = world
        .execute_case_battle(&profile, &request, now_ms)
        .expect_err("over-budget bot must reject");
    assert!(matches!(
        error,
        WorldError::InsufficientBattleBots {
            requested: 1,
            available: 0
        }
    ));
    assert_eq!(snapshot_bytes(&world), before);
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.venue_balance(&profile, Wallet::Vault), player_before);
    assert_eq!(world.venue_balance(actor_id, Wallet::Vault), bot_before);
    assert_eq!(owned_item_ids(&world, &profile), items_before);
    assert_eq!(
        world
            .games
            .profile(&profile)
            .expect("profile state")
            .history
            .len(),
        history_before
    );
    assert_eq!(world.vault.house.treasury.fees_cents, house_before);

    // Advancing game time into the next week permits a new budget after the
    // trial bot_roll_week reset; the real timestamp stays in the old week.
    let old_week = week_index(world.world_time_ms);
    world.world_time_ms = T0 + 7 * DAY_MS;
    let new_week = week_index(world.world_time_ms);
    assert_ne!(old_week, new_week);
    assert_eq!(week_index(now_ms), old_week);
    let result = world
        .execute_case_battle(&profile, &request, now_ms)
        .expect("new game week resets bot budget");
    assert_eq!(result.entry_fee_cents, fee);
    let firm = world.bots.bots.get(firm_id).expect("firm");
    assert_eq!(firm.week_index, new_week);
    assert_eq!(firm.weekly_spent_cents, fee);
    assert_eq!(
        world.venue_balance(actor_id, Wallet::Vault),
        bot_before - fee
    );
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        player_before - fee
    );
}

#[test]
fn highest_wins_max_and_underdog_wins_min_with_same_rolls_across_modes() {
    let (base, profile) = battle_world(T0);
    let request_highest = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string(), STANDARD_CASE.to_string()],
        opponents: 2,
        mode: BattleMode::Highest,
    };
    let request_underdog = BattleRequest {
        mode: BattleMode::Underdog,
        ..request_highest.clone()
    };
    let quote = base
        .battle_quote(&profile, &request_highest)
        .expect("quote succeeds");
    assert!(quote.valid && quote.can_execute, "{:?}", quote.errors);
    let now_ms = T0 + 100;

    // Choose a deterministic seed whose three seat totals are not all tied so
    // Highest and Underdog pick opposite extremes.
    let mut chosen_seed = None;
    for attempt in 0..=256_u64 {
        let seed = base.seed.wrapping_add(attempt);
        let mut probe = base.clone();
        probe.seed = seed;
        let probe_result = probe
            .execute_case_battle(&profile, &request_highest, now_ms)
            .expect("probe executes");
        let values: Vec<i64> = probe_result
            .seats
            .iter()
            .map(|seat| seat.outcome_value_cents)
            .collect();
        let max_value = *values.iter().max().expect("max");
        let min_value = *values.iter().min().expect("min");
        if max_value != min_value {
            chosen_seed = Some(seed);
            break;
        }
    }
    let chosen_seed = chosen_seed.expect("seed with distinct seat totals exists");
    let mut base = base;
    base.seed = chosen_seed;
    let mut highest_world = base.clone();
    let mut underdog_world = base.clone();
    let highest = highest_world
        .execute_case_battle(&profile, &request_highest, now_ms)
        .expect("highest battle executes");
    let underdog = underdog_world
        .execute_case_battle(&profile, &request_underdog, now_ms)
        .expect("underdog battle executes");

    assert_eq!(highest.mode, BattleMode::Highest);
    assert_eq!(underdog.mode, BattleMode::Underdog);
    assert_eq!(highest.serial, underdog.serial);
    assert_eq!(highest.case_cards, underdog.case_cards);
    assert_eq!(highest.seats.len(), underdog.seats.len());
    assert_eq!(
        highest.total_outcome_value_cents,
        underdog.total_outcome_value_cents
    );
    for (left, right) in highest.seats.iter().zip(&underdog.seats) {
        assert_eq!(left.seat_index, right.seat_index);
        assert_eq!(left.actor_id, right.actor_id);
        assert_eq!(left.actor_kind, right.actor_kind);
        assert_eq!(left.actor_name, right.actor_name);
        assert_eq!(left.outcome_value_cents, right.outcome_value_cents);
        assert_eq!(left.outcomes.len(), right.outcomes.len());
        for (left_outcome, right_outcome) in left.outcomes.iter().zip(&right.outcomes) {
            assert_eq!(left_outcome.case_index, right_outcome.case_index);
            assert_eq!(
                left_outcome.outcome.roll_bps,
                right_outcome.outcome.roll_bps
            );
            assert_eq!(left_outcome.outcome.sku, right_outcome.outcome.sku);
            assert_eq!(
                left_outcome.outcome.estimated_value_cents,
                right_outcome.outcome.estimated_value_cents
            );
            assert_eq!(
                left_outcome.outcome.float_micro,
                right_outcome.outcome.float_micro
            );
            assert_eq!(
                left_outcome.outcome.pattern_tier,
                right_outcome.outcome.pattern_tier
            );
            assert_eq!(
                left_outcome.outcome.pattern_seed,
                right_outcome.outcome.pattern_seed
            );
        }
    }
    let highest_winner = &highest.seats[usize::from(highest.winner_seat)];
    let underdog_winner = &underdog.seats[usize::from(underdog.winner_seat)];
    for seat in &highest.seats {
        assert!(highest_winner.outcome_value_cents >= seat.outcome_value_cents);
    }
    for seat in &underdog.seats {
        assert!(underdog_winner.outcome_value_cents <= seat.outcome_value_cents);
    }
    let values: Vec<i64> = highest
        .seats
        .iter()
        .map(|seat| seat.outcome_value_cents)
        .collect();
    let max_value = *values.iter().max().expect("max");
    let min_value = *values.iter().min().expect("min");
    assert_ne!(max_value, min_value, "test seed should not tie totals");
    assert_eq!(highest_winner.outcome_value_cents, max_value);
    assert_eq!(underdog_winner.outcome_value_cents, min_value);
    assert_ne!(highest.winner_seat, underdog.winner_seat);
    assert_eq!(highest_world.games.next_serial, 2);
    assert_eq!(underdog_world.games.next_serial, 2);
}

#[test]
fn tie_is_uniform_over_tied_seats_with_ascending_order_and_no_further_rolls() {
    let (base, profile) = battle_world(T0);
    // Coinflip sticker case: 2 entries 50/50, all drop SKUs stackable, so one
    // below(10_000) draw per opening and no unique attribute draws.
    let case = base
        .games_catalog
        .case(COINFLIP_STACK_CASE)
        .cloned()
        .expect("coinflip case exists");
    for entry in &case.drop_table {
        assert!(
            base.catalog
                .sku(&entry.sku)
                .is_some_and(|meta| meta.stackable),
            "tie reconstruction expects a stackable-only case"
        );
    }
    base_check_case_available(&base, COINFLIP_STACK_CASE);
    let fee = case.price_cents;
    let mut typed_base = base;
    install_manual_bots(&mut typed_base, 3, 10_000_000, 10_000_000);
    let request = BattleRequest {
        case_ids: vec![COINFLIP_STACK_CASE.to_string()],
        opponents: 3,
        mode: BattleMode::Highest,
    };
    let (tie_world, result) =
        find_seed_until(&typed_base, &profile, &request, T0 + 100, |result| {
            result.tie_break.is_some()
                && result
                    .seats
                    .windows(2)
                    .all(|pair| pair[0].outcomes[0].outcome.sku == pair[1].outcomes[0].outcome.sku)
        });
    let tie_break = result.tie_break.as_ref().expect("tie break present");
    assert_eq!(tie_break.tied_seats, vec![0, 1, 2, 3]);
    assert!((0..4).contains(&tie_break.roll_bps));
    assert_eq!(
        result.winner_seat,
        tie_break.tied_seats[usize::try_from(tie_break.roll_bps).expect("roll index")]
    );
    assert_eq!(result.seats.len(), 4);
    let first_value = result.seats[0].outcome_value_cents;
    let first_sku = &result.seats[0].outcomes[0].outcome.sku;
    for seat in &result.seats {
        assert_eq!(seat.outcomes.len(), 1);
        assert_eq!(seat.outcome_value_cents, first_value);
        assert_eq!(&seat.outcomes[0].outcome.sku, first_sku);
    }

    // Reconstruct the battle stream: exactly four below(10_000) opening rolls
    // followed by one below(4) uniform tie draw, with no further draw.
    let mut rng = StreamRng::derive(tie_world.seed, "games_battle", result.serial);
    let drawn_rolls: Vec<i64> = (0..4)
        .map(|_| i64::try_from(rng.below(10_000)).expect("roll"))
        .collect();
    let actual_rolls: Vec<i64> = result
        .seats
        .iter()
        .map(|seat| seat.outcomes[0].outcome.roll_bps)
        .collect();
    assert_eq!(actual_rolls, drawn_rolls);
    let expected_tie_roll = i64::try_from(rng.below(4)).expect("tie roll");
    assert_eq!(tie_break.roll_bps, expected_tie_roll);
    assert_eq!(result.seats[0].entry_fee_cents, fee);

    // Deterministic replay with the same seed/serial yields byte-identical
    // state and result (no persisted stream position or extra rolls).
    let mut replay = typed_base.clone();
    replay.seed = tie_world.seed;
    let replay_result = replay
        .execute_case_battle(&profile, &request, T0 + 100)
        .expect("replay executes");
    assert_eq!(replay_result, result);
    assert_eq!(snapshot_bytes(&replay), snapshot_bytes(&tie_world));
}

fn base_check_case_available(world: &World, case_id: &str) {
    let case = world.games_catalog.case(case_id).expect("case exists");
    let availability = world.games_catalog.case_availability(world, case);
    assert!(availability.available, "case {case_id} should be available");
}

#[test]
fn winner_entry_fee_basis_allocation_proportional_half_up_remainder_exact() {
    let (mut world, profile) = battle_world(T0);
    install_manual_bots(&mut world, 2, 10_000_000, 10_000_000);
    let case_ids = [CHEAP_CASE, STANDARD_CASE];
    let fee = case_fee(&world, &case_ids);
    let request = BattleRequest {
        case_ids: case_ids.iter().map(|id| (*id).to_string()).collect(),
        opponents: 2,
        mode: BattleMode::Highest,
    };
    let result = world
        .execute_case_battle(&profile, &request, T0 + 100)
        .expect("battle executes");
    let mut values = Vec::new();
    for seat in &result.seats {
        for outcome in &seat.outcomes {
            values.push(outcome.outcome.estimated_value_cents);
        }
    }
    assert_eq!(values.len(), 6);
    let expected = expected_battle_basis(fee, &values);
    let mut index = 0usize;
    let mut basis_sum = 0_i64;
    let winner_actor = result.seats[usize::from(result.winner_seat)]
        .actor_id
        .clone();
    for seat in &result.seats {
        for outcome in &seat.outcomes {
            let basis = item_basis(&world, &outcome.outcome.item_id);
            assert_eq!(basis, expected[index]);
            assert!(basis >= 0);
            basis_sum += basis;
            index += 1;
        }
    }
    assert_eq!(basis_sum, fee);
    assert_eq!(
        game_battle_item_bases(&world, &winner_actor)
            .iter()
            .map(|(_, basis)| *basis)
            .sum::<i64>(),
        fee
    );
}

#[test]
fn bot_winner_gets_bot_safe_mint_and_no_profile_side_effects() {
    let (mut base, profile) = battle_world(T0);
    let (firm_id, bot_actor) = install_single_bot(&mut base, 5_000, 5_000);
    let fee = case_fee(&base, &[CHEAP_CASE]);
    let journal_before = base.profile(&profile).expect("profile").journal.len();
    let request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let (world, result) = find_seed_until(&base, &profile, &request, T0 + 500, |result| {
        result.winner_seat == 1
    });
    assert_eq!(result.seats[1].actor_id, bot_actor);
    assert_eq!(result.winner_seat, 1);
    assert_eq!(result.player_outcome_value_cents, 0);
    assert_eq!(result.player_net_cents, -fee);
    let total_value: i64 = result
        .seats
        .iter()
        .map(|seat| seat.outcome_value_cents)
        .sum();
    assert_eq!(result.total_outcome_value_cents, total_value);

    // Player debit + no player inventory/auto-file/win notification.
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        100_000_000 - fee
    );
    assert!(game_battle_item_bases(&world, &profile).is_empty());
    assert!(owned_item_ids(&world, &profile).is_empty());
    let profile_after = world.profile(&profile).expect("profile");
    assert_eq!(profile_after.notifications.len(), 1);
    assert_eq!(profile_after.notifications[0].kind, "game_battle_loss");
    assert_eq!(profile_after.journal.len(), journal_before + 1);
    assert_eq!(
        profile_after.journal.last().expect("journal").kind,
        "game_battle_loss"
    );
    assert!(
        !profile_after
            .notifications
            .iter()
            .any(|n| n.kind == "game_battle_win")
    );

    // Winner bot owns every minted unlocked item with the winner-fee basis.
    let values = assert_minted_winner_items(&world, &bot_actor, &result);
    assert_eq!(values.len(), 2);
    assert_eq!(game_battle_item_bases(&world, &bot_actor).len(), 2);
    assert!(world.profile(&bot_actor).is_none());
    assert_eq!(world.venue_balance(&bot_actor, Wallet::Vault), 5_000 - fee);
    let firm = world.bots.bots.get(&firm_id).expect("firm");
    assert_eq!(firm.weekly_spent_cents, fee);

    // Bot stats and feed include the bot winner and mode.
    let bot_stats = world.games.bot_stats.get(&firm_id).expect("bot stats");
    assert_eq!(bot_stats.bot_id, firm_id);
    assert_eq!(bot_stats.battles_played, 1);
    assert_eq!(bot_stats.battle_wins, 1);
    assert_eq!(bot_stats.underdog_wins, 0);
    assert_eq!(bot_stats.last_battle_win_at_ms, world.world_time_ms);
    assert_eq!(bot_stats.last_underdog_win_at_ms, 0);
    assert_eq!(bot_stats.season_number, day_index(world.world_time_ms) / 30);
    assert_eq!(bot_stats.season_battles_played, 1);
    assert_eq!(bot_stats.season_battle_wins, 1);
    assert_eq!(bot_stats.season_underdog_wins, 0);
    assert_eq!(bot_stats.season_last_battle_win_at_ms, world.world_time_ms);
    assert_eq!(bot_stats.season_last_underdog_win_at_ms, 0);
    let feed = world.games.feed.first().expect("feed");
    assert_eq!(feed.kind, "battle_win");
    assert_eq!(feed.actor_id, bot_actor);
    assert_eq!(feed.actor_kind, "bot");
    assert_eq!(feed.actor_name, result.seats[1].actor_name);
    assert_eq!(feed.value_cents, total_value);
    assert_eq!(feed.mode, Some(BattleMode::Highest));
    assert_eq!(feed.case_id.as_deref(), Some(CHEAP_CASE));

    // Player lifetime stats update for the loss without season XP/win fields.
    let profile_games = world.games.profile(&profile).expect("profile games");
    assert_eq!(profile_games.stats.battles_played_highest, 1);
    assert_eq!(profile_games.stats.battles_won_highest, 0);
    assert_eq!(profile_games.stats.battle_entry_spend_cents, fee);
    assert_eq!(profile_games.stats.battle_prize_value_cents, 0);
    assert_eq!(profile_games.season.xp, 0);
    assert_eq!(profile_games.season.battle_wins, 0);
    assert_eq!(profile_games.season.last_battle_win_at_ms, 0);
    assert_eq!(profile_games.season.largest_pull_value_cents, 0);
}

#[test]
fn quote_is_non_binding_and_execute_revalidates_funds_bots_and_availability_atomically() {
    let (mut base, profile) = battle_world(T0);
    install_single_bot(&mut base, 100_000_000, 100_000_000);
    let cheap_fee = case_fee(&base, &[CHEAP_CASE]);
    let cheap_request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let now_ms = T0 + 321;

    // Normal quote then execute.
    let quote = base
        .battle_quote(&profile, &cheap_request)
        .expect("quote succeeds");
    assert!(quote.valid && quote.can_execute, "{:?}", quote.errors);
    let mut normal = base.clone();
    let result = normal
        .execute_case_battle(&profile, &cheap_request, now_ms)
        .expect("quoted battle executes");
    assert_eq!(result.entry_fee_cents, cheap_fee);
    assert_eq!(normal.games.next_serial, 2);

    // Bot mutated after quote: low Vault balance.
    let mut world = base.clone();
    world.venue_accounts.accounts.insert(
        "bot_exec_solo".to_string(),
        ActorVenueAccount {
            market_cents: 0,
            vault_cents: cheap_fee - 1,
        },
    );
    let before = snapshot_bytes(&world);
    let error = world
        .execute_case_battle(&profile, &cheap_request, now_ms)
        .expect_err("low bot balance must reject");
    assert!(matches!(
        error,
        WorldError::InsufficientBattleBots {
            requested: 1,
            available: 0
        }
    ));
    assert_eq!(snapshot_bytes(&world), before);

    // Bot mutated after quote: analyst / former / over-budget.
    for mutation in ["analyst", "former", "budget"] {
        let mut world = base.clone();
        let firm = world
            .bots
            .bots
            .get_mut("firm_exec_solo")
            .expect("firm exists");
        match mutation {
            "analyst" => firm.is_analyst = true,
            "former" => firm.status = "former".to_string(),
            "budget" => firm.weekly_spent_cents = firm.weekly_budget_cents,
            _ => unreachable!(),
        }
        let before = snapshot_bytes(&world);
        let error = world
            .execute_case_battle(&profile, &cheap_request, now_ms)
            .expect_err("mutated bot must reject");
        assert!(
            matches!(
                error,
                WorldError::InsufficientBattleBots {
                    requested: 1,
                    available: 0
                }
            ),
            "unexpected error for {mutation}: {error:?}"
        );
        assert_eq!(snapshot_bytes(&world), before);
    }

    // Player funds mutated after quote.
    let mut world = base.clone();
    world
        .profile_mut(&profile)
        .expect("profile")
        .balances
        .vault_cents = cheap_fee - 1;
    let before = snapshot_bytes(&world);
    let error = world
        .execute_case_battle(&profile, &cheap_request, now_ms)
        .expect_err("insufficient funds must reject");
    assert!(matches!(
        error,
        WorldError::InsufficientFunds {
            required_cents,
            available_cents
        } if required_cents == cheap_fee && available_cents == cheap_fee - 1
    ));
    assert_eq!(snapshot_bytes(&world), before);

    // Missing usable reference price for a drop SKU fails closed before debit.
    let mut world = base.clone();
    let price_sku = world
        .games_catalog
        .case(CHEAP_CASE)
        .expect("case")
        .drop_table[0]
        .sku
        .clone();
    world
        .market
        .pricebook_references
        .remove(&price_sku)
        .expect("reference existed");
    let before = snapshot_bytes(&world);
    let serial_before = world.games.next_serial;
    let error = world
        .execute_case_battle(&profile, &cheap_request, now_ms)
        .expect_err("missing usable price must reject");
    assert!(matches!(error, WorldError::GamesUnavailable));
    assert_eq!(snapshot_bytes(&world), before);
    assert_eq!(world.games.next_serial, serial_before);
    assert!(owned_item_ids(&world, &profile).is_empty());
    assert!(game_battle_item_bases(&world, "bot_exec_solo").is_empty());

    // No eligible bots at execute time: no partial debit.
    let mut world = base.clone();
    world.bots.bots.clear();
    let before = snapshot_bytes(&world);
    let error = world
        .execute_case_battle(&profile, &cheap_request, now_ms)
        .expect_err("no bots must reject");
    assert!(matches!(
        error,
        WorldError::InsufficientBattleBots {
            requested: 1,
            available: 0
        }
    ));
    assert_eq!(snapshot_bytes(&world), before);

    // Seasonal case revalidation: quoted in spring, executed off-season.
    let spring_request = BattleRequest {
        case_ids: vec![SPRING_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let quote = base
        .battle_quote(&profile, &spring_request)
        .expect("spring quote succeeds");
    assert!(quote.valid && quote.can_execute, "{:?}", quote.errors);
    let mut world = base.clone();
    world.world_time_ms = 30 * DAY_MS;
    let before = snapshot_bytes(&world);
    let error = world
        .execute_case_battle(&profile, &spring_request, now_ms)
        .expect_err("off-season case must reject");
    assert!(matches!(
        error,
        WorldError::GameCaseUnavailableSeason(ref case_id) if case_id == SPRING_CASE
    ));
    assert_eq!(snapshot_bytes(&world), before);

    // Event case revalidation: quoted while active, executed after event ends.
    let mut event_base = base.clone();
    event_base
        .world_events
        .events
        .push(event_world_event("content_update", 0, 100 * DAY_MS));
    let event_request = BattleRequest {
        case_ids: vec![EVENT_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let quote = event_base
        .battle_quote(&profile, &event_request)
        .expect("event quote succeeds");
    assert!(quote.valid && quote.can_execute, "{:?}", quote.errors);
    let mut world = event_base.clone();
    clear_events(&mut world);
    let before = snapshot_bytes(&world);
    let error = world
        .execute_case_battle(&profile, &event_request, now_ms)
        .expect_err("expired event case must reject");
    assert!(matches!(
        error,
        WorldError::GameCaseUnavailableEvent(ref case_id) if case_id == EVENT_CASE
    ));
    assert_eq!(snapshot_bytes(&world), before);
}

#[test]
fn battle_failed_validation_leaves_world_byte_identical() {
    let (mut world, profile) = battle_world(T0);
    install_single_bot(&mut world, 100_000_000, 100_000_000);
    let before = snapshot_bytes(&world);
    let cases = [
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
    for (request, expected_code) in cases {
        let error = world
            .execute_case_battle(&profile, &request, T0 + 777)
            .expect_err("invalid battle must reject");
        assert_eq!(error.code(), expected_code);
        assert_eq!(snapshot_bytes(&world), before);
    }
}

#[test]
fn battle_history_record_bounded_and_rematch_fresh_after_success() {
    let (mut world, profile) = battle_world(T0);
    install_manual_bots(&mut world, 3, 100_000_000, 100_000_000);
    let request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string(); 5],
        opponents: 3,
        mode: BattleMode::Highest,
    };
    let fee = case_fee(&world, &[CHEAP_CASE; 5]);
    let now_ms = T0 + 888;
    let first = world
        .execute_case_battle(&profile, &request, now_ms)
        .expect("first battle executes");
    assert_eq!(first.serial, 1);
    assert_eq!(first.record_id, "game_000001");
    assert_eq!(first.seats.len(), 4);
    assert_eq!(first.entry_fee_cents, fee);
    for seat in &first.seats {
        assert_eq!(seat.outcomes.len(), 5);
    }
    let first_record = world
        .games
        .profile(&profile)
        .expect("profile games")
        .history[0]
        .clone();
    assert!(first_record.serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
    assert_eq!(
        serde_json::to_vec(&first_record)
            .expect("record serializes")
            .len(),
        first_record.serialized_len()
    );
    assert!(first_record.serialized_len() <= 12_288);
    let winner_actor = first.seats[usize::from(first.winner_seat)].actor_id.clone();
    assert_eq!(game_battle_item_bases(&world, &winner_actor).len(), 20);
    assert_eq!(
        game_battle_item_bases(&world, &winner_actor)
            .iter()
            .map(|(_, basis)| *basis)
            .sum::<i64>(),
        fee
    );

    let second = world
        .execute_case_battle(&profile, &request, now_ms + 1)
        .expect("rematch executes");
    assert_eq!(second.serial, 2);
    assert_eq!(second.record_id, "game_000002");
    let profile_games = world.games.profile(&profile).expect("profile games");
    assert_eq!(profile_games.history.len(), 2);
    assert_eq!(profile_games.history[0].id(), "game_000002");
    assert_eq!(profile_games.history[1].id(), "game_000001");
    assert!(
        profile_games
            .history
            .iter()
            .all(|record| record.serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES)
    );
    assert_eq!(profile_games.history[0].serial(), 2);
    let second_winner = second.seats[usize::from(second.winner_seat)]
        .actor_id
        .clone();
    assert!(game_battle_item_bases(&world, &second_winner).len() >= 20);
    for bot in world.bots.bots.values() {
        assert_eq!(bot.weekly_spent_cents, fee * 2);
    }
}

#[test]
fn battle_season_and_lifetime_stats_update_on_win_and_loss() {
    let game_time = T0 + 2 * DAY_MS;
    let now_ms = T0 + 50;
    let fee = {
        let (world, _) = battle_world(game_time);
        case_fee(&world, &[CHEAP_CASE])
    };

    // Player win in Highest.
    let (mut base, profile) = full_world_at(now_ms);
    clear_events(&mut base);
    base.world_time_ms = game_time;
    ensure_test_bots(&mut base, game_time);
    install_single_bot(&mut base, 100_000_000, 100_000_000);
    let season_number = day_index(game_time) / 30;
    base.games
        .profile_mut_or_insert(&profile)
        .season
        .reset_for(season_number + 1);
    base.games.profile_mut_or_insert(&profile).season.xp = 999;
    let highest_request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let (world, result) = find_seed_until(&base, &profile, &highest_request, now_ms, |result| {
        result.winner_seat == 0
    });
    let outcome_values: Vec<i64> = result
        .seats
        .iter()
        .flat_map(|seat| {
            seat.outcomes
                .iter()
                .map(|outcome| outcome.outcome.estimated_value_cents)
        })
        .collect();
    let max_pull = *outcome_values.iter().max().expect("outcome max");
    let total_value: i64 = outcome_values.iter().sum();
    let profile_games = world.games.profile(&profile).expect("profile games");
    assert_eq!(profile_games.season.season_number, season_number);
    assert_eq!(profile_games.season.xp, 10);
    assert_eq!(profile_games.season.xp_at_ms, game_time);
    assert_eq!(profile_games.season.battle_wins, 1);
    assert_eq!(profile_games.season.underdog_wins, 0);
    assert_eq!(profile_games.season.last_battle_win_at_ms, game_time);
    assert_eq!(profile_games.season.last_underdog_win_at_ms, 0);
    assert_eq!(profile_games.season.largest_pull_value_cents, max_pull);
    assert_eq!(profile_games.season.largest_pull_at_ms, game_time);
    let stats = &profile_games.stats;
    assert_eq!(stats.battles_played_highest, 1);
    assert_eq!(stats.battles_played_underdog, 0);
    assert_eq!(stats.battles_won_highest, 1);
    assert_eq!(stats.battle_entry_spend_cents, fee);
    assert_eq!(stats.battle_prize_value_cents, total_value);
    assert_eq!(stats.last_battle_win_at_ms, game_time);
    assert_eq!(stats.last_underdog_win_at_ms, 0);
    assert_eq!(stats.largest_single_pull_value_cents, max_pull);
    assert_eq!(stats.largest_single_pull_at_ms, game_time);
    match &profile_games.history[0] {
        GameRecord::Battle {
            at_ms,
            world_time_ms,
            ..
        } => {
            assert_eq!(*at_ms, now_ms);
            assert_eq!(*world_time_ms, game_time);
        }
        other => panic!("expected battle record, got {other:?}"),
    }

    // Player win in Underdog.
    let (mut base, profile) = full_world_at(now_ms);
    clear_events(&mut base);
    base.world_time_ms = game_time;
    ensure_test_bots(&mut base, game_time);
    install_single_bot(&mut base, 100_000_000, 100_000_000);
    base.games
        .profile_mut_or_insert(&profile)
        .season
        .reset_for(season_number + 1);
    base.games.profile_mut_or_insert(&profile).season.xp = 999;
    let underdog_request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Underdog,
    };
    let (world, result) = find_seed_until(&base, &profile, &underdog_request, now_ms, |result| {
        result.winner_seat == 0
    });
    let max_pull = result
        .seats
        .iter()
        .flat_map(|seat| seat.outcomes.iter())
        .map(|outcome| outcome.outcome.estimated_value_cents)
        .max()
        .expect("outcome max");
    let total_value: i64 = result.total_outcome_value_cents;
    let profile_games = world.games.profile(&profile).expect("profile games");
    assert_eq!(profile_games.season.season_number, season_number);
    assert_eq!(profile_games.season.xp, 10);
    assert_eq!(profile_games.season.xp_at_ms, game_time);
    assert_eq!(profile_games.season.battle_wins, 1);
    assert_eq!(profile_games.season.underdog_wins, 1);
    assert_eq!(profile_games.season.last_battle_win_at_ms, game_time);
    assert_eq!(profile_games.season.last_underdog_win_at_ms, game_time);
    assert_eq!(profile_games.season.largest_pull_value_cents, max_pull);
    assert_eq!(profile_games.season.largest_pull_at_ms, game_time);
    let stats = &profile_games.stats;
    assert_eq!(stats.battles_played_underdog, 1);
    assert_eq!(stats.battles_played_highest, 0);
    assert_eq!(stats.battles_won_underdog, 1);
    assert_eq!(stats.battles_won_highest, 0);
    assert_eq!(stats.battle_entry_spend_cents, fee);
    assert_eq!(stats.battle_prize_value_cents, total_value);
    assert_eq!(stats.last_battle_win_at_ms, game_time);
    assert_eq!(stats.last_underdog_win_at_ms, game_time);
    assert_eq!(stats.largest_single_pull_value_cents, max_pull);
    assert_eq!(stats.largest_single_pull_at_ms, game_time);

    // Player loss in Underdog: bot winner stats/feed underdog; player season
    // rollover happens on write but XP/win/largest fields stay unchanged.
    let (mut base, profile) = full_world_at(now_ms);
    clear_events(&mut base);
    base.world_time_ms = game_time;
    ensure_test_bots(&mut base, game_time);
    install_single_bot(&mut base, 100_000_000, 100_000_000);
    base.games
        .profile_mut_or_insert(&profile)
        .season
        .reset_for(season_number + 1);
    base.games.profile_mut_or_insert(&profile).season.xp = 777;
    base.games
        .profile_mut_or_insert(&profile)
        .season
        .battle_wins = 5;
    let (world, result) = find_seed_until(&base, &profile, &underdog_request, now_ms, |result| {
        result.winner_seat == 1
    });
    let total_value = result.total_outcome_value_cents;
    let profile_games = world.games.profile(&profile).expect("profile games");
    assert_eq!(profile_games.season.season_number, season_number);
    assert_eq!(profile_games.season.xp, 0);
    assert_eq!(profile_games.season.xp_at_ms, 0);
    assert_eq!(profile_games.season.battle_wins, 0);
    assert_eq!(profile_games.season.underdog_wins, 0);
    assert_eq!(profile_games.season.last_battle_win_at_ms, 0);
    assert_eq!(profile_games.season.last_underdog_win_at_ms, 0);
    assert_eq!(profile_games.season.largest_pull_value_cents, 0);
    assert_eq!(profile_games.season.largest_pull_at_ms, 0);
    let stats = &profile_games.stats;
    assert_eq!(stats.battles_played_underdog, 1);
    assert_eq!(stats.battles_won_underdog, 0);
    assert_eq!(stats.battle_entry_spend_cents, fee);
    assert_eq!(stats.battle_prize_value_cents, 0);
    assert_eq!(stats.last_battle_win_at_ms, 0);
    assert_eq!(stats.last_underdog_win_at_ms, 0);
    assert_eq!(stats.largest_single_pull_value_cents, 0);
    assert_eq!(stats.largest_single_pull_at_ms, 0);
    let bot_stats = world
        .games
        .bot_stats
        .get("firm_exec_solo")
        .expect("bot stats");
    assert_eq!(bot_stats.battles_played, 1);
    assert_eq!(bot_stats.battle_wins, 1);
    assert_eq!(bot_stats.underdog_wins, 1);
    assert_eq!(bot_stats.last_battle_win_at_ms, game_time);
    assert_eq!(bot_stats.last_underdog_win_at_ms, game_time);
    assert_eq!(bot_stats.season_battles_played, 1);
    assert_eq!(bot_stats.season_battle_wins, 1);
    assert_eq!(bot_stats.season_underdog_wins, 1);
    assert_eq!(bot_stats.season_last_battle_win_at_ms, game_time);
    assert_eq!(bot_stats.season_last_underdog_win_at_ms, game_time);
    let feed = world.games.feed.first().expect("feed");
    assert_eq!(feed.mode, Some(BattleMode::Underdog));
    assert_eq!(feed.actor_kind, "bot");
    assert_eq!(feed.value_cents, total_value);
    assert_eq!(result.winner_seat, 1);
}

#[test]
fn battle_opt_in_auto_sell_sells_player_win_credits_and_respects_guard_default_off_and_loss() {
    let request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let setup_base = || {
        let (mut world, profile) = battle_world(T0);
        install_manual_bots(&mut world, 1, 100_000_000, 100_000_000);
        base_check_case_available(&world, CHEAP_CASE);
        prepare_case_buyback(&mut world, CHEAP_CASE);
        (world, profile)
    };

    // Default off: player win keeps all outcomes and returns no auto_sell.
    {
        let (base, profile) = setup_base();
        let balance_before = base.venue_balance(&profile, Wallet::Vault);
        let (world, result) = find_seed_until(&base, &profile, &request, T0 + 3001, |result| {
            result.winner_seat == 0
        });
        assert!(result.auto_sell.is_none());
        let outcomes: Vec<_> = result
            .seats
            .iter()
            .flat_map(|seat| seat.outcomes.iter())
            .collect();
        assert!(!outcomes.is_empty());
        for outcome in &outcomes {
            assert!(
                profile_owns_outcome(&world, &profile, outcome),
                "default-off battle outcome stays owned"
            );
        }
        assert_eq!(
            world.venue_balance(&profile, Wallet::Vault),
            balance_before - result.entry_fee_cents
        );
    }

    // Opt-in under threshold: all player-won outcomes sell in grouped summary
    // and proceeds credit the Vault balance immediately.
    {
        let (mut base, profile) = setup_base();
        set_auto_sell_threshold(&mut base, &profile, Some(1_000_000_000));
        let balance_before = base.venue_balance(&profile, Wallet::Vault);
        let ledger_before = base.ledger.len();
        let (world, result) = find_seed_until(&base, &profile, &request, T0 + 3002, |result| {
            result.winner_seat == 0
        });
        let outcomes: Vec<_> = result
            .seats
            .iter()
            .flat_map(|seat| seat.outcomes.iter())
            .collect();
        let auto_sell = result.auto_sell.as_ref().expect("auto-sell summary");
        assert_eq!(auto_sell.threshold_cents, 1_000_000_000);
        assert!(!auto_sell.sold_groups.is_empty());
        assert!(auto_sell.skipped_groups.is_empty());
        assert_eq!(
            auto_sell
                .sold_groups
                .iter()
                .map(|group| u64::from(group.qty))
                .sum::<u64>(),
            u64::try_from(outcomes.len()).expect("outcome count")
        );
        assert_eq!(
            auto_sell.total_proceeds_cents,
            auto_sell
                .sold_groups
                .iter()
                .map(|group| group.proceeds_cents)
                .sum::<i64>()
        );
        assert_eq!(
            auto_sell.wallet_vault_after_cents,
            balance_before - result.entry_fee_cents + auto_sell.total_proceeds_cents
        );
        assert_eq!(
            world.venue_balance(&profile, Wallet::Vault),
            auto_sell.wallet_vault_after_cents
        );
        for outcome in &outcomes {
            assert!(
                !profile_owns_outcome(&world, &profile, outcome),
                "auto-sold battle outcome leaves the profile"
            );
        }
        let buyback_total: i64 = world.ledger[ledger_before..]
            .iter()
            .filter(|entry| entry.kind == LedgerKind::VaultBuyback)
            .map(|entry| entry.amount_cents)
            .sum();
        assert_eq!(buyback_total, auto_sell.total_proceeds_cents);
        assert_eq!(
            world
                .games
                .profile(&profile)
                .expect("games profile")
                .history
                .len(),
            1
        );
    }

    // Threshold guard: player win with low threshold skips outcomes with
    // threshold_not_met, keeps items and credits nothing.
    {
        let (mut base, profile) = setup_base();
        set_auto_sell_threshold(&mut base, &profile, Some(1));
        let balance_before = base.venue_balance(&profile, Wallet::Vault);
        let (world, result) = find_seed_until(&base, &profile, &request, T0 + 3003, |result| {
            result.winner_seat == 0
        });
        let auto_sell = result.auto_sell.as_ref().expect("auto-sell summary");
        assert!(auto_sell.sold_groups.is_empty());
        assert!(!auto_sell.skipped_groups.is_empty());
        assert!(
            auto_sell
                .skipped_groups
                .iter()
                .all(|group| group.reason == "threshold_not_met")
        );
        assert_eq!(auto_sell.total_proceeds_cents, 0);
        assert_eq!(
            world.venue_balance(&profile, Wallet::Vault),
            balance_before - result.entry_fee_cents
        );
        for seat in &result.seats {
            for outcome in &seat.outcomes {
                assert!(profile_owns_outcome(&world, &profile, outcome));
            }
        }
    }

    // Player loss with opt-in preference set: no player outcomes, no summary,
    // only the entry fee leaves the Vault wallet.
    {
        let (mut base, profile) = setup_base();
        set_auto_sell_threshold(&mut base, &profile, Some(1_000_000_000));
        let balance_before = base.venue_balance(&profile, Wallet::Vault);
        let (world, result) = find_seed_until(&base, &profile, &request, T0 + 3004, |result| {
            result.winner_seat != 0
        });
        assert_eq!(result.player_outcome_value_cents, 0);
        assert!(result.auto_sell.is_none());
        assert_eq!(
            world.venue_balance(&profile, Wallet::Vault),
            balance_before - result.entry_fee_cents
        );
        for seat in &result.seats {
            for outcome in &seat.outcomes {
                assert!(!profile_owns_outcome(&world, &profile, outcome));
            }
        }
    }
}
