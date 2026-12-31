//! Battle rules, tie-breaking, fee allocation, budget and revalidation scenarios.

use domain::enums::Wallet;
use domain::games::BattleMode;
use domain::rng::StreamRng;
use engine::WorldError;
use engine::games::BattleRequest;
use engine::progression::time::{DAY_MS, week_index};
use engine::venues::ActorVenueAccount;

use super::support::*;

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
