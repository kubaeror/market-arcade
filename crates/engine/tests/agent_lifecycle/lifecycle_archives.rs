//! Scheduled lifecycle, archive caps/pruning, directory aggregation and replenish bounds.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use engine::WorldError;
use engine::market::requests::OrderRequest;
use engine::sim::bots::{AgentDirectoryQuery, AgentPublicProfileView, AgentStatus};
use engine::world::World;

use super::support::{
    T0, assert_conserved, configured_world, enabled_world, small_enabled_config,
    stackable_tradable_sku, tape_print,
};

#[test]
fn scheduled_lifecycle_births_retires_replenishes_deterministically_and_conserves() {
    let (mut first, _catalog, _content) = enabled_world(730, small_enabled_config);
    let (mut second, _catalog2, _content2) = enabled_world(730, small_enabled_config);
    let tick_ms = first.rules.tick_ms.max(1);
    let initial_active = first.active_agent_count();
    let initial_serial = first.bots.next_agent_serial;
    assert!(initial_active >= 34, "founders + generated seeded");
    assert_eq!(first.former_agent_count(), 0);

    for tick in 1..=40_u64 {
        let tick_end_ms = i64::try_from(tick).unwrap_or(0).saturating_mul(tick_ms);
        first.on_sim_bots_maintenance(tick_end_ms);
        second.on_sim_bots_maintenance(tick_end_ms);
    }

    assert!(
        first.former_agent_count() > 0,
        "scheduled retirement must archive former agents"
    );
    assert!(
        first.bots.next_agent_serial > initial_serial,
        "replenishment must birth replacement agents"
    );
    let active = first.active_agent_count();
    assert!(active > 0, "population remains active");
    assert!(
        active <= usize::try_from(first.rules.simulation.population.max_active).unwrap_or(0),
        "active count respects max_active"
    );
    assert!(
        first.former_agent_count()
            <= usize::try_from(first.rules.simulation.population.max_archived).unwrap_or(0),
        "archive respects max_archived"
    );
    // Replenishment keeps every configured archetype represented.
    let bands = first.active_agent_band_counts();
    for archetype in [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ] {
        assert!(
            bands.get(archetype).copied().unwrap_or(0) > 0,
            "archetype {archetype} must stay populated"
        );
    }

    let active_ids: Vec<String> = first.bots.bots.keys().cloned().collect();
    assert_eq!(
        active_ids,
        second.bots.bots.keys().cloned().collect::<Vec<_>>(),
        "lifecycle determinism: active ids identical"
    );
    let former_ids: Vec<String> = first.bots.former_agents.keys().cloned().collect();
    assert_eq!(
        former_ids,
        second
            .bots
            .former_agents
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        "lifecycle determinism: archive ids identical"
    );
    for (firm_id, bot) in &first.bots.bots {
        let other = second.bots.bots.get(firm_id).expect("same active bot");
        assert_eq!(bot.actor_id, other.actor_id);
        assert_eq!(bot.status, other.status);
    }
    assert_eq!(
        first.bots.former_agents, second.bots.former_agents,
        "lifecycle determinism: archive records identical"
    );

    let mut seen_actors = BTreeSet::new();
    for bot in first.bots.bots.values() {
        assert!(seen_actors.insert(bot.actor_id.clone()));
        assert!(first.venue_accounts.accounts.contains_key(&bot.actor_id));
    }
    for former in first.bots.former_agents.values() {
        assert!(first.venue_accounts.accounts.contains_key(&former.actor_id));
        assert!(!former.actor_id.trim().is_empty());
    }
    assert_conserved(&mut first, "scheduled lifecycle");
}

#[test]
fn archive_cap_prunes_deterministically_and_snapshot_roundtrips() {
    let (mut world, catalog, content) = enabled_world(730, |config| {
        config.simulation.population.max_archived = 2;
    });
    let generated: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .collect();
    assert!(generated.len() >= 4);
    for (index, firm_id) in generated.iter().take(4).enumerate() {
        let now = T0 + i64::try_from(index).unwrap_or(0) * 1_000;
        assert!(world.retire_agent(firm_id, now));
    }
    assert_eq!(world.former_agent_count(), 2);
    let archived: Vec<String> = world.bots.former_agents.keys().cloned().collect();
    assert_eq!(
        archived,
        generated[2..4].to_vec(),
        "deterministic oldest-first archive pruning"
    );
    assert!(!world.bots.bots.contains_key(&generated[0]));
    assert!(!world.bots.bots.contains_key(&generated[1]));
    assert!(
        world.active_agent_count() > 0,
        "active generation data preserved"
    );

    // Snapshot roundtrip preserves archives, aliases and inactive resolution.
    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(decoded.former_agent_count(), 2);
    assert_eq!(decoded.bots.former_agents, world.bots.former_agents);
    for firm_id in &archived {
        let former = decoded.former_agent(firm_id).expect("former restored");
        assert_eq!(
            decoded.firm_actor_id(firm_id),
            Some(former.actor_id.clone())
        );
        assert!(decoded.firm_actor_is_inactive(&former.actor_id));
        let profile: AgentPublicProfileView = decoded
            .agent_public_profile(firm_id, T0 + 9_000)
            .expect("former profile after hydration");
        assert!(profile.is_former);
    }
    let mut unique = BTreeMap::new();
    for bot in decoded.bots.bots.values() {
        assert!(
            unique
                .insert(bot.id.clone(), bot.actor_id.clone())
                .is_none()
        );
    }
    for former in decoded.bots.former_agents.values() {
        assert!(
            unique
                .insert(former.id.clone(), former.actor_id.clone())
                .is_none()
        );
    }
    assert_conserved(&mut decoded, "snapshot archive");
}

#[test]
fn archive_prune_keeps_frozen_guard_sweeps_accounts_and_bounds_state() {
    let (mut world, catalog, content) = enabled_world(730, |config| {
        config.simulation.population.max_archived = 2;
    });
    let generated: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .collect();
    assert!(generated.len() >= 8, "generated population for prune test");
    let founder = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && !bot.id.starts_with("firm_"))
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .expect("content founder");
    let mut retired_actors = Vec::new();
    for (index, firm_id) in generated.iter().take(4).enumerate() {
        let actor = world
            .bots
            .bots
            .get(firm_id)
            .expect("active generated")
            .actor_id
            .clone();
        let before_house = world.venue_balance(
            engine::vault::HOUSE_TREASURY_ACTOR,
            domain::enums::Wallet::Market,
        );
        assert!(world.retire_agent(firm_id, T0 + i64::try_from(index).unwrap_or(0) * 1_000));
        assert!(
            world.venue_balance(
                engine::vault::HOUSE_TREASURY_ACTOR,
                domain::enums::Wallet::Market
            ) >= before_house
        );
        retired_actors.push((firm_id.clone(), actor));
    }
    // Retire a content founder too so it is pruned and cannot fall back Active.
    assert!(world.retire_agent(&founder.0, T0 + 10_000));
    retired_actors.push(founder.clone());
    // Bankruptcy ids must also stay bounded (no forever-growing set).
    for (index, firm_id) in generated.iter().skip(4).take(4).enumerate() {
        let actor = world
            .bots
            .bots
            .get(firm_id)
            .expect("active generated")
            .actor_id
            .clone();
        assert!(world.bankrupt_agent(
            firm_id,
            T0 + 20_000 + i64::try_from(index).unwrap_or(0) * 1_000
        ));
        retired_actors.push((firm_id.clone(), actor));
    }
    assert_eq!(world.former_agent_count(), 2);
    assert!(
        world.bots.frozen_agents.len()
            <= engine::sim::bots::frozen_agent_cap(
                usize::try_from(world.rules.simulation.population.max_archived)
                    .unwrap_or(usize::MAX)
            ),
        "frozen markers bounded"
    );
    assert!(
        world.leagues.bankrupt_firms.len()
            <= usize::try_from(world.rules.simulation.population.max_archived).unwrap_or(0),
        "bankrupt_firms bounded/pruned with archive"
    );
    for (firm_id, actor) in &retired_actors {
        assert_ne!(
            world.firm_status(firm_id),
            Some(AgentStatus::Active),
            "pruned/frozen {firm_id} never Active"
        );
        assert!(!world.firm_is_active(firm_id));
        assert!(world.firm_actor_is_inactive(actor));
        assert!(world.firm_actor_is_inactive(&format!("firm_{firm_id}")));
        assert!(matches!(
            world.ensure_actor_can_act(actor),
            Err(WorldError::ProfileRetired)
        ));
        let err = world
            .place_order(
                actor,
                &OrderRequest {
                    kind: "limit".to_string(),
                    side: "buy".to_string(),
                    sku: stackable_tradable_sku(&world),
                    price_cents: Some(1),
                    qty: 1,
                    ..OrderRequest::default()
                },
                T0 + 50_000,
            )
            .expect_err("frozen actor cannot trade after prune");
        assert!(matches!(err, WorldError::ProfileRetired));
    }
    // Pruned generated actors have swept venue accounts/inventory.
    let pruned_generated = &retired_actors[0];
    assert!(
        !world
            .venue_accounts
            .accounts
            .contains_key(&pruned_generated.1)
    );
    assert!(world.owned_instances(&pruned_generated.1).is_empty());
    assert!(world.owned_stacks(&pruned_generated.1).is_empty());
    assert_eq!(
        world.firm_status(&pruned_generated.0),
        Some(AgentStatus::Retired)
    );
    assert!(matches!(
        world.decline_quiet_deal(&pruned_generated.1, "x", None, T0 + 60_000),
        Err(WorldError::ProfileRetired)
    ));
    assert_eq!(
        world.firm_status(&founder.0),
        Some(AgentStatus::Retired),
        "pruned founder frozen status never falls back to content Active"
    );
    assert_conserved(&mut world, "pruned archive sweep");

    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    for (firm_id, actor) in &retired_actors {
        assert_ne!(decoded.firm_status(firm_id), Some(AgentStatus::Active));
        assert!(decoded.firm_actor_is_inactive(actor));
        assert!(matches!(
            decoded.ensure_actor_can_act(actor),
            Err(WorldError::ProfileRetired)
        ));
    }
    assert_conserved(&mut decoded, "pruned snapshot");
}

#[test]
fn agent_directory_single_pass_aggregates_1k_agents_and_bounded_tape() {
    let (mut world, _catalog, _content) = configured_world(730, |config| {
        config.simulation.population.enabled = true;
    });
    assert_eq!(world.active_agent_count(), 1_000);
    let actors: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .take(10)
        .map(|bot| bot.actor_id.clone())
        .collect();
    assert_eq!(actors.len(), 10);
    for index in 0..500_u64 {
        let actor = &actors[usize::try_from(index % 10).unwrap_or(0)];
        let _ = world.record_tape_print(tape_print(
            actor,
            "vault_retail",
            1_000 + i64::try_from(index).unwrap_or(0),
        ));
    }
    let target_actor = actors[0].clone();
    let target_firm = world
        .bots
        .bots
        .values()
        .find(|bot| bot.actor_id == target_actor)
        .expect("target firm")
        .id
        .clone();
    let started = Instant::now();
    let page = world.agent_directory(&AgentDirectoryQuery {
        query: None,
        archetype: None,
        status: Some("active".to_string()),
        limit: 5,
        cursor: None,
    });
    let elapsed = started.elapsed();
    eprintln!("agent_directory 1k agents / 500 tape: {elapsed:?}");
    assert_eq!(page.total, 1_000);
    assert_eq!(page.items.len(), 5);
    assert!(page.next_cursor.is_some());
    assert!(
        elapsed < Duration::from_secs(5),
        "directory should stay bounded at 1k agents: {elapsed:?}"
    );
    let filtered = world.agent_directory(&AgentDirectoryQuery {
        query: Some(target_firm.clone()),
        archetype: None,
        status: None,
        limit: 10,
        cursor: None,
    });
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.items[0].id, target_firm);
    assert_eq!(filtered.items[0].public_stats.prints, 50);
    assert_eq!(filtered.items[0].recent_prints.len(), 8);
    assert_eq!(filtered.items[0].recent_prints[0].role, "buyer");
}

#[test]
fn replenish_builds_focus_pool_once_per_batch_and_respects_max_births() {
    let (mut world, _catalog, _content) = enabled_world(730, |config| {
        config.simulation.population.max_births_per_tick = 2;
    });
    let generated: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .collect();
    assert!(generated.len() >= 2);
    assert!(world.retire_agent(&generated[0], T0));
    assert!(world.retire_agent(&generated[1], T0));
    let tick_ms = world.rules.tick_ms.max(1);
    let due_tick = u64::try_from(T0.div_euclid(tick_ms))
        .unwrap_or(0)
        .saturating_add(world.rules.simulation.population.replenish_delay_ticks);
    let due_ms = i64::try_from(due_tick).unwrap_or(0).saturating_mul(tick_ms);
    let serial_before = world.bots.next_agent_serial;
    let started = Instant::now();
    let births = world.replenish_population(due_ms);
    let elapsed = started.elapsed();
    eprintln!("replenish batch (2 births): {elapsed:?}");
    assert_eq!(births, 2, "both deferred slots replenished in one batch");
    assert!(world.bots.next_agent_serial >= serial_before + 2);
    assert!(elapsed < Duration::from_secs(5));
    assert_conserved(&mut world, "replenish batch");
}
