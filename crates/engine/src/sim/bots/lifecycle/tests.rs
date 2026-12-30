use std::collections::BTreeMap;

use domain::catalog::parse_catalog;
use domain::content::agent::AGENT_ARCHETYPES;
use domain::content::{CONTENT_FILES, parse_content};

use super::*;
use crate::sim::bots::AgentStatus;
use crate::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

fn enabled_world() -> World {
    let data_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
    let catalog = parse_catalog(&catalog_text).expect("catalog parses");
    let documents = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let path = data_dir.join("content").join(format!("{stem}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            (stem.to_string(), text)
        })
        .collect::<BTreeMap<_, _>>();
    let mut content = parse_content(&documents).expect("content parses");
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = AGENT_ARCHETYPES
        .iter()
        .map(|archetype| ((*archetype).to_string(), 1_u32))
        .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 60;
    initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world")
}

#[test]
fn lifecycle_birth_and_death_counters_track_transitions() {
    let mut world = enabled_world();
    let before_births = world.bots.lifecycle_births_total;
    let before_deaths = world.bots.lifecycle_deaths_total;
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype != "market_maker")
        .expect("retirable non-market-maker firm")
        .id
        .clone();
    let archetype = world
        .bots
        .bots
        .get(&firm_id)
        .expect("firm")
        .archetype
        .clone();
    assert!(world.retire_agent(&firm_id, T0 + 1_000));
    assert_eq!(world.bots.lifecycle_deaths_total, before_deaths + 1);
    let former = world
        .bots
        .former_agents
        .get(&firm_id)
        .expect("archived former");
    assert_eq!(former.status, AgentStatus::Retired);
    assert!(world.birth_agent(&archetype, T0 + 2_000).is_some());
    assert_eq!(world.bots.lifecycle_births_total, before_births + 1);
}

#[test]
fn split_off_failure_is_atomic_and_leaves_no_orphan_account() {
    let mut world = enabled_world();
    let parent = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.id.starts_with("firm_")
                && world.bot_balances_cents(&bot.actor_id).0 > 0
                && world.bot_balances_cents(&bot.actor_id).1 > 0
        })
        .expect("funded generated parent")
        .clone();
    let before_bots = world.bots.bots.clone();
    let before_accounts = world.venue_accounts.accounts.clone();
    let before_actor_cash = world.market.actor_cash.clone();
    let before_inventory = world.inventory.clone();
    let before_ledger = world.ledger.clone();
    let before_serial = world.bots.next_agent_serial;
    let before_revision = world.revision;
    let result = world.split_off_agent_with_fault(&parent.id, T0 + 1_000);
    assert!(result.is_none(), "forced failure returns None");
    assert_eq!(world.bots.bots, before_bots);
    assert_eq!(world.venue_accounts.accounts, before_accounts);
    assert_eq!(world.market.actor_cash, before_actor_cash);
    assert_eq!(world.inventory, before_inventory);
    assert_eq!(world.ledger, before_ledger);
    assert_eq!(world.bots.next_agent_serial, before_serial);
    assert_eq!(world.revision, before_revision);
    assert!(
        !world
            .venue_accounts
            .accounts
            .keys()
            .any(|actor| actor != &parent.actor_id
                && actor.starts_with("bot_firm_")
                && !before_accounts.contains_key(actor))
    );
}

#[test]
fn batch_retire_reindex_matches_per_retire_rebuild() {
    let mut batch_world = enabled_world();
    let mut reference_world = enabled_world();
    assert_eq!(batch_world, reference_world);
    let now = T0;
    batch_world.on_agent_lifecycle_tick(now);

    let tick_index = reference_world.lifecycle_tick_index(now);
    let config = reference_world.rules.simulation.population.clone();
    if config.birth_cadence_ticks > 0
        && tick_index.is_multiple_of(config.birth_cadence_ticks)
        && reference_world.bots.last_lifecycle_birth_tick != Some(tick_index)
    {
        reference_world.bots.last_lifecycle_birth_tick = Some(tick_index);
        let _ = reference_world.replenish_population(now);
    }
    if config.retire_cadence_ticks > 0
        && tick_index.is_multiple_of(config.retire_cadence_ticks)
        && reference_world.bots.last_lifecycle_retire_tick != Some(tick_index)
    {
        reference_world.bots.last_lifecycle_retire_tick = Some(tick_index);
        let cap = usize::try_from(config.max_retirements_per_tick).unwrap_or(1);
        let retire_salt = reference_world.seed
            ^ fnv1a(b"agent_retire_pick")
            ^ tick_index.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut candidates: Vec<(u64, String)> = reference_world
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
            .map(|bot| {
                (
                    domain::rng::splitmix64(retire_salt ^ fnv1a(bot.id.as_bytes())),
                    bot.id.clone(),
                )
            })
            .collect();
        candidates.sort_by_key(|candidate| candidate.0);
        candidates.truncate(cap);
        for (_, firm_id) in candidates {
            let _ = reference_world.retire_agent(&firm_id, now);
        }
    }
    assert!(
        batch_world.bots.lifecycle_deaths_total > 0,
        "test must exercise at least one retirement"
    );
    assert_eq!(batch_world, reference_world);
}

#[test]
fn batch_births_with_reused_used_sets_match_per_birth_rebuild() {
    let mut batch_world = enabled_world();
    let mut single_world = enabled_world();
    assert_eq!(batch_world, single_world);
    let batch_focus = batch_world.bot_focus_pool();
    let single_focus = single_world.bot_focus_pool();
    let mut used = batch_world.lifecycle_used_sets();
    let archetypes = ["flipper", "sniper", "unboxer_alchemist", "market_maker"];
    let mut batch_ids = Vec::new();
    let mut single_ids = Vec::new();
    for (index, archetype) in archetypes.iter().enumerate() {
        let now = T0 + 1_000 + i64::try_from(index).expect("index");
        let batch_id = batch_world
            .birth_agent_with_pool_tracked(archetype, now, batch_focus.as_ref(), Some(&mut used))
            .expect("batch birth");
        let single_id = single_world
            .birth_agent_with_pool_tracked(archetype, now, single_focus.as_ref(), None)
            .expect("single birth");
        batch_ids.push(batch_id);
        single_ids.push(single_id);
    }
    assert_eq!(batch_ids, single_ids);
    let rebuilt = batch_world.lifecycle_used_sets();
    assert_eq!(used.ids, rebuilt.ids);
    assert_eq!(used.names, rebuilt.names);
    assert_eq!(used.slugs, rebuilt.slugs);
    assert_eq!(
        batch_world, single_world,
        "reused identity sets and per-birth rebuilds must be equivalent"
    );
}
