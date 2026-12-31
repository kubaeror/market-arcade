//! NPC game-demand simulation ticks, caps, snapshots and container metrics.

use engine::games::GameCaseQuery;
use engine::items::containers::ContainerOpenRequest;
use engine::progression::time::day_index;
use engine::vault::sku_quote;
use engine::world::World;
use engine::world_events::BoomRuntime;

use super::support::*;

#[test]
fn npc_game_demand_fresh_sim_runs_real_economy_paths_with_caps_and_conservation() {
    let (mut world, profile) = full_world_at(T0);
    let agents = [
        (
            "firm_sim_unboxer_1",
            "bot_sim_unboxer_1",
            "unboxer_alchemist",
        ),
        (
            "firm_sim_unboxer_2",
            "bot_sim_unboxer_2",
            "unboxer_alchemist",
        ),
        (
            "firm_sim_unboxer_3",
            "bot_sim_unboxer_3",
            "unboxer_alchemist",
        ),
        ("firm_sim_casual", "bot_sim_casual", "casual_cohort"),
        ("firm_sim_whale", "bot_sim_whale", "whale"),
    ];
    for (firm_id, actor_id, archetype) in agents {
        add_agent(
            &mut world, firm_id, actor_id, archetype, 80_000_000, "active",
        );
        seed_craft_inventory(&mut world, actor_id);
    }
    configure_enabled_demand(&mut world);
    let before_profile = world.profile(&profile).cloned().expect("profile");
    let before_games_profile = world.games.profile(&profile).cloned();
    let before_feed = world.games.feed.clone();
    let before_bot_stats = world.games.bot_stats.clone();
    let before_leaderboards = leaderboard_snapshot(&world);
    let before_case = world
        .games_catalog
        .case("gcase_0001")
        .cloned()
        .expect("case exists");
    let before_upgrader_rules = world
        .games_overview(&GameCaseQuery::default())
        .expect("overview")
        .upgrader_rules;
    let before_minted_units = world.supply_ledger.total_minted_units();
    let before_burned_units = world.supply_ledger.total_burned_units();
    let armory_passes_before = world.progression.armory.total_passes_bought;

    run_sim_ticks(&mut world, 864);
    let metrics = world.game_demand_metrics().clone();
    assert!(
        metrics.attempted > 0,
        "demand actions attempted: {metrics:?}"
    );
    assert!(
        metrics.succeeded > 0,
        "demand actions succeeded: {metrics:?}"
    );
    assert!(metrics.case_open_requests > 0, "case opens: {metrics:?}");
    assert!(metrics.cases_opened >= metrics.case_open_requests);
    assert!(metrics.battles_played > 0, "battles: {metrics:?}");
    assert!(metrics.upgrades_attempted > 0, "upgrades: {metrics:?}");
    assert!(metrics.container_opens > 0, "container opens: {metrics:?}");
    assert!(metrics.trade_ups > 0, "trade-ups: {metrics:?}");
    assert!(metrics.sticker_crafts > 0, "sticker crafts: {metrics:?}");
    assert!(metrics.sticker_scrapes > 0, "sticker scrapes: {metrics:?}");
    assert!(
        metrics.armory_passes_bought > 0,
        "armory passes: {metrics:?}"
    );
    assert!(
        metrics.armory_redemptions > 0,
        "armory redemptions: {metrics:?}"
    );
    assert!(metrics.prizes_minted > 0, "prizes minted: {metrics:?}");
    assert!(metrics.spend_cents > 0);
    assert!(
        metrics.inventory_spend_cents > 0,
        "inventory/credit consumption must be tracked: {metrics:?}"
    );
    assert!(
        metrics.prizes_minted >= metrics.container_opens,
        "container outcomes must count in prizes_minted: {metrics:?}"
    );

    // Explicit consumption deltas and supply/fundamentals ledger evidence.
    assert!(
        world.supply_ledger.total_burned_units() > before_burned_units,
        "NPC demand must burn consumed supply units"
    );
    assert!(
        world.supply_ledger.total_minted_units() > before_minted_units,
        "NPC demand must mint real outcome items"
    );
    let container_burned: u64 = world
        .catalog
        .container_sku_ids()
        .iter()
        .filter_map(|sku| world.fundamental_flow(sku))
        .map(|flow| flow.burned_units)
        .sum();
    assert!(
        container_burned >= metrics.container_opens,
        "container consumption delta {container_burned} vs opens {}",
        metrics.container_opens
    );
    // Category-level lower bound is valid: sticker crafts are the only path
    // that burns sticker supply units (`record_burn(..., "sticker_craft")`),
    // scrapes record demand/notional flow without a second burn (the sticker
    // was already burned at craft time), and a craft may apply multiple
    // stickers per action so burned units >= successful crafts.
    let sticker_burned: u64 = world
        .catalog
        .skus_in_category("stickers")
        .iter()
        .filter_map(|sku| world.fundamental_flow(sku))
        .map(|flow| flow.burned_units)
        .sum();
    assert!(
        sticker_burned >= metrics.sticker_crafts,
        "sticker consumption delta {sticker_burned} vs crafts {}",
        metrics.sticker_crafts
    );
    assert!(
        world
            .fundamentals
            .skus
            .values()
            .any(|flow| flow.burned_units > 0),
        "supply-chain burn flows must be recorded"
    );
    assert!(
        world
            .fundamentals
            .skus
            .values()
            .any(|flow| flow.minted_units > 0),
        "minted supply-chain flows must be recorded"
    );
    let armory_redemptions: u64 = world
        .progression
        .actor_armory
        .values()
        .map(|state| u64::try_from(state.redemptions.len()).unwrap_or(0))
        .sum();
    assert!(
        world.progression.armory.total_passes_bought > armory_passes_before,
        "Armory pass consumption delta missing"
    );
    assert!(
        armory_redemptions > 0,
        "Armory redemption consumption delta missing"
    );
    assert_eq!(world.games_catalog.upgrader_demand_pool_builds(), 1);
    assert!(world.games_catalog.upgrader_demand_pool_len() <= 512);
    assert_eq!(world.games_catalog.upgrader_demand_catalog_scans(), 1);
    assert!(world.games_catalog.upgrader_demand_candidate_checks() > 0);

    // Ledger/conservation/no negative balances/no player mutation.
    let money = world.money_supply_snapshot();
    assert_eq!(
        money.conservation_residual_cents, 0,
        "money supply must stay conserved under NPC demand"
    );
    world
        .validate_supply_ledger()
        .expect("supply ledger stays valid under NPC demand");
    for (actor_id, account) in &world.venue_accounts.accounts {
        assert!(
            account.market_cents >= 0 && account.vault_cents >= 0,
            "negative venue balance for {actor_id}: {account:?}"
        );
    }
    for p in &world.profiles {
        assert!(p.balances.market_cents >= 0 && p.balances.vault_cents >= 0);
    }
    for bot in world.bots.bots.values() {
        assert!(bot.weekly_spent_cents >= 0);
    }
    assert_player_untouched(
        &world,
        &profile,
        &before_profile,
        &before_games_profile,
        &before_feed,
        &before_bot_stats,
        &before_leaderboards,
    );
    let after_case = world
        .games_catalog
        .case("gcase_0001")
        .cloned()
        .expect("case exists");
    assert_eq!(
        after_case, before_case,
        "case odds/price/EV/RTP rules unchanged"
    );
    let after_upgrader_rules = world
        .games_overview(&GameCaseQuery::default())
        .expect("overview")
        .upgrader_rules;
    assert_eq!(
        after_upgrader_rules, before_upgrader_rules,
        "upgrader house edge/rules unchanged"
    );

    // Caps: per-tick and per-actor/day budgets respected in persisted state.
    let cfg = world.rules.simulation.game_demand.clone();
    assert!(world.bots.game_demand.tick_actions <= cfg.max_npc_actions_per_tick);
    let last_day = day_index(world.world_time_ms);
    for (actor_id, budget) in &world.bots.game_demand.actor_days {
        assert!(
            budget.day <= last_day,
            "actor budget day for {actor_id} is in the future"
        );
        assert!(budget.actions <= u32::from(cfg.max_actions_per_agent_per_day));
        assert!(budget.spent_cents <= cfg.max_daily_spend_cents);
    }
}

#[test]
fn npc_game_demand_caps_actions_and_replays_deterministically() {
    let (mut world, profile) = full_world_at(T0);
    let actor = "bot_npc_capped";
    add_agent(
        &mut world,
        "firm_npc_capped",
        actor,
        "casual_cohort",
        50_000_000,
        "active",
    );
    configure_enabled_demand(&mut world);
    world.rules.armory.pass_price_cents = 100_000_000;
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.cases_enabled = true;
    cfg.battles_enabled = false;
    cfg.upgrader_enabled = false;
    cfg.max_npc_actions_per_tick = 1;
    cfg.max_actions_per_agent_per_day = 1;
    let mut replay = world.clone();
    run_sim_ticks(&mut world, 240);
    run_sim_ticks(&mut replay, 240);
    assert_eq!(
        serde_json::to_value(&world).expect("world json"),
        serde_json::to_value(&replay).expect("replay json"),
        "enabled NPC game demand must replay deterministically"
    );
    let metrics = world.game_demand_metrics().clone();
    assert!(
        metrics.case_open_requests >= 1,
        "one capped case action should run: {metrics:?}"
    );
    assert!(
        metrics.case_open_requests <= 1,
        "daily actor cap exceeded: {metrics:?}"
    );
    assert!(metrics.cap_skips >= 1, "cap skips recorded: {metrics:?}");
    assert!(world.bots.game_demand.tick_actions <= 1);
    assert_eq!(
        world
            .bots
            .game_demand
            .actor_days
            .get(actor)
            .map(|budget| budget.actions),
        Some(1)
    );
    let _ = &profile;

    // Snapshot/serde/hydration round-trip with non-empty NPC actor state and
    // non-empty bots.game_demand budgets/metrics.
    assert!(!world.games.npc_actors.is_empty());
    assert!(!world.bots.game_demand.is_empty());
    let value = world.to_snapshot_value().expect("world snapshot value");
    let decoded = World::from_snapshot_value(value.clone()).expect("snapshot decodes+validates");
    assert_eq!(decoded.games.npc_actors, world.games.npc_actors);
    assert_eq!(decoded.games.feed, world.games.feed);
    assert_eq!(decoded.bots.game_demand, world.bots.game_demand);
    assert_eq!(decoded.games.next_serial, world.games.next_serial);
    let reencoded = decoded
        .to_snapshot_value()
        .expect("reserialize decoded world");
    assert_eq!(reencoded, value, "NPC/demand snapshot round-trip stable");
}

#[test]
fn npc_game_demand_container_metrics_count_bulk_qty_and_prizes() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_container_metrics";
    add_agent(
        &mut world,
        "firm_container_metrics",
        actor,
        "unboxer_alchemist",
        80_000_000,
        "active",
    );
    let container_sku = world
        .catalog
        .container_sku_ids()
        .iter()
        .filter(|sku| {
            world
                .catalog
                .container_by_sku(sku)
                .is_some_and(|container| container.key_sku.is_some())
        })
        .find(|sku| {
            let preview = world
                .preview_container_open(
                    actor,
                    &ContainerOpenRequest {
                        sku: (*sku).clone(),
                        qty: None,
                        all_possible: Some(true),
                    },
                )
                .ok();
            preview.is_some()
        })
        .cloned()
        .expect("key-requiring container SKU");
    let key_sku = world
        .catalog
        .container_by_sku(&container_sku)
        .and_then(|container| container.key_sku.clone());
    // Materially favorable drop prices keep the EV guard satisfied for the
    // focused key container so real container/key consumption is exercised.
    let drop_skus: Vec<String> = world
        .catalog
        .container_by_sku(&container_sku)
        .expect("container meta")
        .drop_table
        .iter()
        .flat_map(|row| std::iter::once(row.target_sku.clone()).chain(row.stat_trak_sku.clone()))
        .collect();
    for sku in drop_skus {
        let current = world
            .market
            .pricebook_references
            .get(&sku)
            .copied()
            .or_else(|| {
                world
                    .market
                    .seeds
                    .get(&sku)
                    .map(|seed| seed.seed_price_cents)
            })
            .or_else(|| world.catalog.sku(&sku).map(|meta| meta.seed_price_cents))
            .unwrap_or(100)
            .max(1);
        let boosted = current.saturating_mul(10);
        world
            .market
            .pricebook_references
            .insert(sku.clone(), boosted);
        if let Some(seed) = world.market.seeds.get_mut(&sku) {
            seed.seed_price_cents = boosted;
        }
        if let Some(state) = world.market.skus.get_mut(&sku) {
            state.seed_price_cents = boosted;
            state.reference_price_cents = boosted;
            state.reference_anchor_cents = boosted;
            state.fvm_cents = boosted;
            state.fvm_tick_start_cents = boosted;
        }
    }
    let _ = sku_quote(&world, &container_sku, None);
    world
        .mint_stack(actor, &container_sku, 20, 20_000, "test", None, None)
        .expect("mint containers");
    let key_sku = key_sku.expect("key container key SKU");
    world
        .mint_stack(actor, &key_sku, 20, 20_000, "test", None, None)
        .expect("mint keys");
    if let Some(firm) = world.bots.bots.get_mut("firm_container_metrics") {
        firm.focus_skus = vec![container_sku.clone()];
    }
    configure_enabled_demand(&mut world);
    world.rules.armory.pass_price_cents = 100_000_000;
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.cases_enabled = false;
    cfg.battles_enabled = false;
    cfg.upgrader_enabled = false;
    world.world_events.active_booms.push(BoomRuntime {
        id: "boom_container_test".to_string(),
        kind: "case_opening_frenzy".to_string(),
        targets: vec![container_sku.clone()],
        started_at_ms: world.world_time_ms.saturating_sub(1_000),
        ends_at_ms: world.world_time_ms.saturating_add(5_000_000),
        is_bust: false,
        ..BoomRuntime::default()
    });
    run_sim_ticks(&mut world, 240);
    let metrics = world.game_demand_metrics().clone();
    assert!(
        metrics.container_opens >= 2,
        "bulk container opens expected: {metrics:?}"
    );
    let container_burned: u64 = world
        .catalog
        .container_sku_ids()
        .iter()
        .filter_map(|sku| world.fundamental_flow(sku))
        .map(|flow| flow.burned_units)
        .sum();
    assert_eq!(
        container_burned, metrics.container_opens,
        "container_opens must count opened qty, not actions"
    );
    let key_flow = world.fundamental_flow(&key_sku).expect("key flow");
    assert_eq!(
        key_flow.burned_units, metrics.container_opens,
        "key consumption delta must match opened container qty"
    );
    assert!(
        metrics.prizes_minted >= metrics.container_opens,
        "container outcome prizes must be included in prizes_minted: {metrics:?}"
    );
    assert!(metrics.container_spend_cents >= 0);
    world
        .validate_supply_ledger()
        .expect("supply ledger valid after bulk container metrics");
}

#[test]
fn npc_game_demand_inventory_value_caps_block_consumed_inventory_actions() {
    let (mut world, _profile) = full_world_at(T0);
    let actor = "bot_inventory_cap";
    add_agent(
        &mut world,
        "firm_inventory_cap",
        actor,
        "unboxer_alchemist",
        50_000_000,
        "active",
    );
    if let Some(meta) = world.catalog.sku("skin-24736fc09703_fn_normal").cloned() {
        for index in 0..10_i64 {
            world
                .mint_instance(
                    actor,
                    "skin-24736fc09703_fn_normal",
                    100_000 + index * 100,
                    meta.wear.clone(),
                    meta.edition.clone(),
                    100,
                    "test",
                    None,
                    None,
                )
                .expect("mint trade-up skins");
        }
    }
    world
        .mint_stack(actor, "sticker-34_stack", 5, 500, "test", None, None)
        .expect("mint sticker stack");
    let sticker_instance = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor)
        .min_by(|a, b| a.id.cmp(&b.id))
        .map(|instance| instance.id.clone())
        .expect("eligible sticker target");
    configure_enabled_demand(&mut world);
    world.rules.armory.pass_price_cents = 100_000_000;
    let cfg = &mut world.rules.simulation.game_demand;
    cfg.cases_enabled = false;
    cfg.battles_enabled = false;
    cfg.upgrader_enabled = false;
    cfg.max_spend_per_action_cents = 1;
    cfg.max_daily_spend_cents = 1_000_000;
    let cfg_check = world.rules.simulation.game_demand.clone();
    assert_eq!(cfg_check.max_spend_per_action_cents, 1);

    run_sim_ticks(&mut world, 160);
    let metrics = world.game_demand_metrics().clone();
    assert!(
        metrics.cap_skips > 0,
        "inventory caps must skip actions: {metrics:?}"
    );
    assert_eq!(
        metrics.trade_ups, 0,
        "capped trade-up must not run: {metrics:?}"
    );
    assert_eq!(
        metrics.sticker_crafts, 0,
        "capped sticker craft must not run: {metrics:?}"
    );
    assert_eq!(metrics.sticker_scrapes, 0);
    assert_eq!(metrics.container_opens, 0);
    assert_eq!(metrics.inventory_spend_cents, 0);
    assert!(
        world.inventory.instances.contains_key(&sticker_instance),
        "capped inventory target must remain intact"
    );
    assert!(
        world
            .fundamental_flow("sticker-34_stack")
            .is_none_or(|flow| flow.burned_units == 0),
        "capped sticker craft/scrape must not burn sticker supply"
    );
    assert!(
        world
            .fundamental_flow("skin-24736fc09703_fn_normal")
            .is_none_or(|flow| flow.burned_units == 0),
        "capped trade-up must not burn input skins"
    );
}
