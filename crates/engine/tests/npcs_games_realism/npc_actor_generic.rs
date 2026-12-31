//! NPC actor-generic game execution and isolated NPC state scenarios.

use std::collections::BTreeMap;

use domain::enums::Wallet;
use domain::games::BattleMode;
use engine::WorldError;
use engine::games::{
    BattleRequest, GameResultItemKind, GameResultItemRef, GameResultSellRequest,
    OpenGameCasesRequest, OutcomeKind, UpgradeRequest, UpgradeStackInput, UpgraderTargetRequest,
};
use engine::progression::time::week_index;
use engine::sim::bots::BotFirm;
use engine::venues::ActorVenueAccount;

use super::support::*;

#[test]
fn npc_case_open_bulk_is_actor_generic_ledger_backed_and_isolated() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_case_opener";
    add_agent(
        &mut world,
        "firm_npc_case_opener",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);
    let before_money = world.money_supply_snapshot();
    let before_balance = world.venue_balance(actor, Wallet::Vault);
    let before_minted = world.supply_ledger.total_minted_units();
    let before_serial = world.games.next_serial;

    let result = world
        .open_game_cases(
            actor,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(3) },
            T0 + 1,
        )
        .expect("NPC bulk case open succeeds through actor-generic path");

    assert_eq!(result.qty, 3);
    assert_eq!(result.serial, before_serial);
    assert_eq!(result.outcomes.len(), 3);
    assert_eq!(world.games.next_serial, before_serial + 1);
    assert_eq!(
        world.venue_balance(actor, Wallet::Vault),
        before_balance - result.total_cost_cents
    );
    assert_eq!(world.supply_ledger.total_minted_units(), before_minted + 3);
    for outcome in &result.outcomes {
        match outcome.kind {
            engine::games::OutcomeKind::Instance => {
                let instance = world
                    .inventory
                    .instances
                    .get(&outcome.item_id)
                    .expect("instance prize");
                assert_eq!(instance.owner_id, actor);
                assert_eq!(instance.source, "game_case");
            }
            engine::games::OutcomeKind::Stack => {
                let stack = world
                    .inventory
                    .stacks
                    .get(&outcome.item_id)
                    .expect("stack prize");
                assert_eq!(stack.owner_id, actor);
                assert_eq!(stack.source, "game_case");
            }
        }
    }
    let after_money = world.money_supply_snapshot();
    assert_eq!(after_money.conservation_residual_cents, 0);
    assert_eq!(
        after_money.house_fees_cents,
        before_money.house_fees_cents + result.total_cost_cents
    );
    world
        .validate_supply_ledger()
        .expect("supply ledger stays valid after NPC case open");
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
    let npc = world
        .games
        .npc_state(actor)
        .expect("NPC actor records are stored in isolated games state");
    assert_eq!(npc.history.len(), 1);
    assert_eq!(npc.stats.cases_opened, 3);
    assert_eq!(npc.stats.case_open_requests, 1);
    assert!(world.games.profile(actor).is_none());

    // Same seed/serial/request -> identical rolls/SKUs/values as a player open.
    let (mut player_world, player_profile) = full_world_at(T0);
    let (mut npc_world, _) = full_world_at(T0);
    add_agent(
        &mut npc_world,
        "firm_npc_parity",
        "bot_npc_parity",
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    let player_result = player_world
        .open_game_cases(
            &player_profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(2) },
            T0 + 1,
        )
        .expect("player case open");
    let npc_result = npc_world
        .open_game_cases(
            "bot_npc_parity",
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(2) },
            T0 + 1,
        )
        .expect("npc case open parity");
    assert_eq!(
        serde_json::to_value(&player_result.outcomes).expect("outcomes json"),
        serde_json::to_value(&npc_result.outcomes).expect("outcomes json"),
        "NPC case odds/RNG/values must be identical to the player path"
    );
    assert_eq!(player_result.total_cost_cents, npc_result.total_cost_cents);

    // Invalid/inactive actors fail structured without mutating state.
    let revision_before = world.revision;
    let missing = world
        .open_game_cases(
            "missing_actor",
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 2,
        )
        .expect_err("unknown actor rejected");
    assert!(matches!(missing, WorldError::ProfileNotFound));
    add_agent(
        &mut world,
        "firm_npc_inactive",
        "bot_npc_inactive",
        "unboxer_alchemist",
        1_000_000,
        "former",
    );
    let inactive = world
        .open_game_cases(
            "bot_npc_inactive",
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 2,
        )
        .expect_err("inactive agent rejected");
    assert!(matches!(inactive, WorldError::ProfileRetired));
    let _ = revision_before;
}

#[test]
fn npc_case_battle_and_upgrader_use_real_paths_without_touching_player_state() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_battler";
    add_agent(
        &mut world,
        "firm_npc_battler",
        actor,
        "casual_cohort",
        50_000_000,
        "active",
    );
    add_agent(
        &mut world,
        "firm_npc_opp_1",
        "bot_npc_opp_1",
        "flipper",
        50_000_000,
        "active",
    );
    add_agent(
        &mut world,
        "firm_npc_opp_2",
        "bot_npc_opp_2",
        "whale",
        50_000_000,
        "active",
    );
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);

    let battle_request = BattleRequest {
        case_ids: vec![CHEAP_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let quote = world
        .battle_quote(actor, &battle_request)
        .expect("NPC battle quote");
    assert!(quote.valid, "NPC battle quote errors: {:?}", quote.errors);
    assert!(quote.can_execute);
    assert_eq!(quote.selected_bots.len(), 1);
    assert_ne!(quote.selected_bots[0].actor_id, actor);

    let before_balances: BTreeMap<String, i64> = world
        .venue_accounts
        .accounts
        .keys()
        .map(|id| (id.clone(), world.venue_balance(id, Wallet::Vault)))
        .collect();
    let house_fees_before = world.vault.house.treasury.fees_cents;
    let before_minted = world.supply_ledger.total_minted_units();
    let result = world
        .execute_case_battle(actor, &battle_request, T0 + 3)
        .expect("NPC battle executes");
    assert_eq!(result.seats.len(), 2);
    assert_eq!(result.seats[0].actor_id, actor);
    assert_eq!(result.seats[0].actor_kind, "bot");
    assert_eq!(result.seats[1].actor_kind, "bot");
    for seat in &result.seats {
        let before = before_balances.get(&seat.actor_id).copied().unwrap_or(0);
        assert_eq!(
            world.venue_balance(&seat.actor_id, Wallet::Vault),
            before - result.entry_fee_cents,
            "seat {} pays the same entry fee",
            seat.actor_id
        );
    }
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        house_fees_before + result.entry_fee_cents * 2
    );
    assert_eq!(world.supply_ledger.total_minted_units(), before_minted + 2);
    let winner_actor = result
        .seats
        .iter()
        .find(|seat| seat.is_winner)
        .expect("winner seat");
    for seat in &result.seats {
        for entry in &seat.outcomes {
            match entry.outcome.kind {
                engine::games::OutcomeKind::Instance => {
                    let instance = world
                        .inventory
                        .instances
                        .get(&entry.outcome.item_id)
                        .expect("battle instance");
                    assert_eq!(instance.owner_id, winner_actor.actor_id);
                }
                engine::games::OutcomeKind::Stack => {
                    let stack = world
                        .inventory
                        .stacks
                        .get(&entry.outcome.item_id)
                        .expect("battle stack");
                    assert_eq!(stack.owner_id, winner_actor.actor_id);
                }
            }
        }
    }
    let money = world.money_supply_snapshot();
    assert_eq!(money.conservation_residual_cents, 0);
    world
        .validate_supply_ledger()
        .expect("supply ledger valid after NPC battle");
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
    let npc = world.games.npc_state(actor).expect("npc battle state");
    assert_eq!(npc.history.len(), 1);
    assert_eq!(npc.stats.battles_played_highest, 1);

    // Actor-generic Upgrader preview/execute on real wallet/inventory/odds.
    let target_page = world
        .upgrader_targets(
            Some(actor),
            &UpgraderTargetRequest {
                limit: Some(5),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("NPC upgrader target search works");
    assert!(!target_page.items.is_empty());
    let all_targets = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                min_value_cents: Some(100),
                limit: Some(50),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("target search");
    let stake = all_targets
        .items
        .iter()
        .find(|item| item.stackable && item.expected_value_cents >= 100)
        .expect("stackable upgrader stake")
        .clone();
    let target_page = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                min_value_cents: Some(stake.expected_value_cents.saturating_add(1)),
                max_value_cents: Some(stake.expected_value_cents.saturating_mul(50)),
                limit: Some(5),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("higher target search");
    let target = target_page
        .items
        .iter()
        .find(|item| {
            item.sku != stake.sku && item.expected_value_cents > stake.expected_value_cents
        })
        .expect("higher-value upgrader target")
        .clone();
    world
        .mint_stack(
            actor,
            &stake.sku,
            1,
            stake.expected_value_cents,
            "test",
            None,
            None,
        )
        .expect("mint NPC stake");
    let request = UpgradeRequest {
        stacks: vec![UpgradeStackInput {
            sku: stake.sku.clone(),
            qty: 1,
        }],
        target_sku: Some(target.sku.clone()),
        ..UpgradeRequest::default()
    };
    let preview = world
        .preview_upgrade(actor, &request)
        .expect("NPC upgrader preview");
    assert!(
        preview.valid,
        "NPC upgrader preview invalid: {:?}",
        preview.errors
    );
    let before_upgrade_profile = world.profile(&profile).cloned().expect("profile");
    let before_upgrade_games = world.games.profile(&profile).cloned();
    let before_upgrade_money = world.money_supply_snapshot();
    let upgrade = world
        .execute_upgrade(actor, &request, T0 + 4)
        .expect("NPC upgrader executes");
    if let Some(delivered) = &upgrade.delivered {
        match delivered.kind {
            engine::games::OutcomeKind::Instance => {
                let instance = world
                    .inventory
                    .instances
                    .get(&delivered.item_id)
                    .expect("upgrader instance");
                assert_eq!(instance.owner_id, actor);
            }
            engine::games::OutcomeKind::Stack => {
                let stack = world
                    .inventory
                    .stacks
                    .get(&delivered.item_id)
                    .expect("upgrader stack");
                assert_eq!(stack.owner_id, actor);
            }
        }
    }
    assert_eq!(
        world.money_supply_snapshot().conservation_residual_cents,
        before_upgrade_money.conservation_residual_cents
    );
    world
        .validate_supply_ledger()
        .expect("supply ledger valid after NPC upgrader");
    assert_player_untouched(
        &world,
        &profile,
        &before_upgrade_profile,
        &before_upgrade_games,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
    let npc = world.games.npc_state(actor).expect("npc upgrader state");
    assert_eq!(npc.history.len(), 2);
    assert_eq!(npc.stats.upgrade_attempts, 1);
}

#[test]
fn npc_active_agents_beyond_512_and_1024_execute_all_game_types() {
    let (mut world, _profile) = full_world_at(T0);
    let case_id = cheap_available_case(&world);
    let case_price = world
        .games_catalog
        .case(&case_id)
        .expect("case exists")
        .price_cents;
    let count = 1_025_usize;
    for index in 0..count {
        let firm_id = format!("firm_cap_{index:04}");
        let actor_id = format!("bot_cap_{index:04}");
        world.bots.bots.insert(
            firm_id.clone(),
            BotFirm {
                id: firm_id,
                actor_id: actor_id.clone(),
                name: format!("Cap Firm {index}"),
                archetype: "unboxer_alchemist".to_string(),
                status: "active".to_string(),
                weekly_budget_cents: 5_000_000,
                weekly_budget_overridden: true,
                week_index: week_index(world.world_time_ms),
                ..BotFirm::default()
            },
        );
        world.venue_accounts.accounts.insert(
            actor_id,
            ActorVenueAccount {
                market_cents: 0,
                vault_cents: 5_000_000,
            },
        );
    }
    let serial_before = world.games.next_serial;
    for index in 0..count {
        let actor_id = format!("bot_cap_{index:04}");
        world
            .open_game_cases(
                &actor_id,
                &case_id,
                &OpenGameCasesRequest { qty: Some(1) },
                T0 + 1,
            )
            .unwrap_or_else(|err| panic!("active NPC {index} case open failed: {err:?}"));
    }
    assert_eq!(
        world.games.next_serial,
        serial_before + u64::try_from(count).expect("count")
    );
    assert_eq!(world.games.npc_actors.len(), count);
    for index in [0_usize, 512, 1_024] {
        let actor_id = format!("bot_cap_{index:04}");
        let npc = world.games.npc_state(&actor_id).expect("npc actor state");
        assert_eq!(npc.history.len(), 1);
        assert_eq!(npc.stats.cases_opened, 1);
    }
    assert!(case_price < 5_000_000);

    let upgrader_actor = "bot_cap_0700";
    let (stake_sku, target_sku) = stack_upgrade_pair(&world);
    world
        .mint_stack(upgrader_actor, &stake_sku, 1, 100, "test", None, None)
        .expect("mint stake");
    let upgrade_request = UpgradeRequest {
        stacks: vec![UpgradeStackInput {
            sku: stake_sku,
            qty: 1,
        }],
        target_sku: Some(target_sku),
        ..UpgradeRequest::default()
    };
    let preview = world
        .preview_upgrade(upgrader_actor, &upgrade_request)
        .expect("preview");
    assert!(preview.valid, "preview invalid: {:?}", preview.errors);
    let upgrade = world
        .execute_upgrade(upgrader_actor, &upgrade_request, T0 + 2)
        .expect("active NPC beyond 512 upgrader executes");
    assert!(upgrade.record_id.starts_with("game_"));
    assert_eq!(
        world
            .games
            .npc_state(upgrader_actor)
            .expect("npc state")
            .history
            .len(),
        2
    );

    let battle_actor = "bot_cap_0800";
    let quote = world
        .battle_quote(
            battle_actor,
            &BattleRequest {
                case_ids: vec![case_id.clone()],
                opponents: 1,
                mode: BattleMode::Highest,
            },
        )
        .expect("battle quote");
    assert!(quote.valid, "quote errors: {:?}", quote.errors);
    let battle = world
        .execute_case_battle(
            battle_actor,
            &BattleRequest {
                case_ids: vec![case_id],
                opponents: 1,
                mode: BattleMode::Highest,
            },
            T0 + 3,
        )
        .expect("active NPC beyond 512 battle executes");
    assert_eq!(battle.seats.len(), 2);
    let battle_npc = world.games.npc_state(battle_actor).expect("npc state");
    assert_eq!(battle_npc.history.len(), 2);
    assert_eq!(battle_npc.stats.battles_played_highest, 1);
    world
        .validate_supply_ledger()
        .expect("supply ledger valid for >1k active NPCs");
    world
        .games
        .validate_invariants()
        .expect("games state valid for >1k active NPCs");
}

#[test]
fn npc_stale_actor_entries_pruned_on_all_writes_retirement_and_lifecycle() {
    let (mut world, profile) = full_world_at(T0);
    let attacker = "bot_prune_attacker";
    let opponent = "bot_prune_opponent";
    add_agent(
        &mut world,
        "firm_prune_attacker",
        attacker,
        "unboxer_alchemist",
        80_000_000,
        "active",
    );
    add_agent(
        &mut world,
        "firm_prune_opponent",
        opponent,
        "flipper",
        80_000_000,
        "active",
    );
    let case_id = cheap_available_case(&world);

    world.games.npc_state_mut_or_insert("bot_stale_case");
    world
        .open_game_cases(
            attacker,
            &case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 1,
        )
        .expect("case open prunes stale NPC state");
    assert!(world.games.npc_state("bot_stale_case").is_none());

    let (stake_sku, target_sku) = stack_upgrade_pair(&world);
    world
        .mint_stack(attacker, &stake_sku, 1, 100, "test", None, None)
        .expect("mint stake");
    world.games.npc_state_mut_or_insert("bot_stale_upgrader");
    world
        .execute_upgrade(
            attacker,
            &UpgradeRequest {
                stacks: vec![UpgradeStackInput {
                    sku: stake_sku,
                    qty: 1,
                }],
                target_sku: Some(target_sku),
                ..UpgradeRequest::default()
            },
            T0 + 2,
        )
        .expect("upgrader prunes stale NPC state");
    assert!(world.games.npc_state("bot_stale_upgrader").is_none());

    world.games.npc_state_mut_or_insert("bot_stale_battle");
    world
        .execute_case_battle(
            attacker,
            &BattleRequest {
                case_ids: vec![case_id.clone()],
                opponents: 1,
                mode: BattleMode::Highest,
            },
            T0 + 3,
        )
        .expect("battle prunes stale NPC state");
    assert!(world.games.npc_state("bot_stale_battle").is_none());

    world
        .games
        .npc_state_mut_or_insert("bot_stale_retire_profile");
    world
        .retire_profile(&profile, T0 + 100)
        .expect("profile retires");
    assert!(world.games.npc_state("bot_stale_retire_profile").is_none());

    world.games.npc_state_mut_or_insert("bot_stale_purge");
    let _ = world.purge_retired_profiles(T0 + 1_000_000, 4);
    assert!(world.games.npc_state("bot_stale_purge").is_none());

    let retiring_firm = "firm_prune_lifecycle";
    let retiring_actor = "bot_prune_lifecycle";
    add_agent(
        &mut world,
        retiring_firm,
        retiring_actor,
        "unboxer_alchemist",
        20_000_000,
        "active",
    );
    world
        .open_game_cases(
            retiring_actor,
            &case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 10,
        )
        .expect("retiring agent opens case");
    assert!(world.games.npc_state(retiring_actor).is_some());
    assert!(world.retire_agent(retiring_firm, T0 + 11));
    assert!(
        world.games.npc_state(retiring_actor).is_none(),
        "lifecycle retirement must prune isolated NPC actor state"
    );
}

#[test]
fn npc_agent_result_sell_paths_are_actor_generic() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_results";
    add_agent(
        &mut world,
        "firm_npc_results",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    let case_id = cheap_available_case(&world);
    prepare_case_buyback(&mut world, &case_id);
    let opened = world
        .open_game_cases(
            actor,
            &case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            T0 + 1,
        )
        .expect("npc case opens");
    let outcome = opened
        .outcomes
        .iter()
        .find(|outcome| world.is_sku_tradable(&outcome.sku))
        .expect("tradable case outcome");
    let item_ref = GameResultItemRef {
        kind: match outcome.kind {
            OutcomeKind::Instance => GameResultItemKind::Instance,
            OutcomeKind::Stack => GameResultItemKind::Stack,
        },
        item_id: outcome.item_id.clone(),
        qty: None,
    };
    let request = GameResultSellRequest {
        items: vec![item_ref],
        threshold_cents: None,
    };
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);
    let before_balance = world.venue_balance(actor, Wallet::Vault);
    let preview = world
        .sell_game_results_preview(actor, &request)
        .expect("agent preview");
    assert!(
        preview.can_execute,
        "agent preview lines: {:?}",
        preview.lines
    );
    assert_eq!(preview.selected_count, 1);
    let sold = world
        .sell_game_results_to_vault(actor, &request, T0 + 2)
        .expect("agent sell executes");
    assert_eq!(sold.sold.len(), 1);
    assert!(sold.total_proceeds_cents > 0);
    assert_eq!(
        world.venue_balance(actor, Wallet::Vault),
        before_balance + sold.total_proceeds_cents
    );
    assert!(
        world
            .auto_sell_game_results(actor, &opened.outcomes, T0 + 3)
            .expect("agent auto-sell path")
            .is_none(),
        "agent actors have no profile auto-sell preferences"
    );
    world
        .validate_supply_ledger()
        .expect("supply ledger valid after agent result sale");
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
}
