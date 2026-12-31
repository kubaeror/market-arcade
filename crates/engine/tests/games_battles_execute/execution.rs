//! Battle execution, basis allocation, bot-safe minting, stats/history and
//! opt-in auto-sell scenarios.

use domain::enums::Wallet;
use domain::games::{BattleMode, GAME_HISTORY_RECORD_MAX_BYTES};
use engine::games::{BattleRequest, GameRecord};
use engine::ledger::LedgerKind;
use engine::progression::time::{DAY_MS, day_index, week_index};

use super::support::*;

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
