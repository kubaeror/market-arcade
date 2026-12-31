//! Task T30: fair multi-venue agent activity scheduler replacing the single
//! global venue slot. Covers production-path generated agents, venue and
//! archetype coverage, bounded caps/fairness, persistence/replay determinism,
//! inactive guards, ledger/budget invariants and scheduler metrics.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::GameConfig;
use engine::exchange::OfferStatus;
use engine::items::stickers::{WEAPON_STICKER_SLOTS, sticker_slots_for_sku, sticker_slots_used};
use engine::progression::armory;
use engine::quiet::{QuietDealRequest, QuietDealStatus};
use engine::sim::bots::BotVenue;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn enabled_world_with(
    seed: u64,
    configure: impl FnOnce(&mut GameConfig),
) -> (
    World,
    domain::catalog::Catalog,
    domain::content::ContentBundle,
) {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ]
    .into_iter()
    .map(|archetype| (archetype.to_string(), 2_u32))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 64;
    content.config.simulation.population.max_archived = 64;
    configure(&mut content.config);
    let config = content.config.clone();
    let world =
        engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    (world, catalog, content)
}

fn enabled_world(seed: u64) -> World {
    enabled_world_with(seed, |_| {}).0
}

fn archetype_by_actor(world: &World) -> BTreeMap<String, String> {
    world
        .bots
        .bots
        .values()
        .map(|bot| (bot.actor_id.clone(), bot.archetype.clone()))
        .collect()
}

fn total_successful(world: &World) -> u64 {
    world
        .bot_scheduler_metrics()
        .by_venue_archetype
        .values()
        .flat_map(|by_arch| by_arch.values())
        .map(|counters| counters.successful)
        .sum()
}

#[test]
fn scheduler_drives_real_activity_across_all_venues_and_archetypes() {
    let mut world = enabled_world_with(730, |config| {
        // Test-only override (production default stays 20_000_000): active
        // prediction-market escrow debits the liquid Treasury reserve, and the
        // default target can leave the liquid reserve at its operating floor
        // while escrow is active, pausing house buybacks until settlement.
        // Raise the target only here so this mixed-venue fixture still covers
        // active Vault buybacks alongside predictions.
        config.vault.house.reserve_target_cents = 36_000_000;
    })
    .0;
    assert!(world.bots.initialized);
    assert_eq!(world.generated_active_agent_count(), 16);
    assert!(world.bots.active_count() >= 16);
    world.advance_ticks(144);

    let metrics = world.bot_scheduler_metrics();
    for venue in [
        BotVenue::Market,
        BotVenue::Vault,
        BotVenue::Exchange,
        BotVenue::Otc,
        BotVenue::Quiet,
        BotVenue::Wanted,
        BotVenue::Lots,
        BotVenue::Predictions,
        BotVenue::Circle,
        BotVenue::Craft,
        BotVenue::Armory,
    ] {
        let total = metrics.venue_totals(venue);
        assert!(
            total.successful > 0,
            "venue {} must have >=1 successful real action: {total:?}",
            venue.as_str()
        );
        if matches!(
            venue,
            BotVenue::Market
                | BotVenue::Vault
                | BotVenue::Exchange
                | BotVenue::Otc
                | BotVenue::Quiet
                | BotVenue::Wanted
                | BotVenue::Lots
                | BotVenue::Predictions
        ) {
            assert!(
                metrics.venue_success_actors(venue).len() >= 2,
                "venue {} should be active across multiple agents: {:?}",
                venue.as_str(),
                metrics.venue_success_actors(venue)
            );
        }
    }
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
        let total = metrics.archetype_totals(archetype);
        assert!(
            total.successful > 0,
            "archetype {archetype} must have successful activity: {total:?}"
        );
    }

    let prediction_archetypes = world
        .predictions
        .markets
        .values()
        .flat_map(|market| market.positions.iter())
        .filter_map(|(actor, position)| {
            (position.yes_micro > 0 || position.no_micro > 0)
                .then(|| archetype_by_actor(&world).get(actor).cloned())
                .flatten()
        })
        .collect::<BTreeSet<_>>();
    assert!(
        prediction_archetypes.len() >= 4,
        "predictions must trade across >=4 archetypes, got {prediction_archetypes:?}"
    );

    let active_actors: BTreeSet<String> = archetype_by_actor(&world).into_keys().collect();
    let exchange_bots: BTreeSet<String> = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.venue == domain::enums::Venue::Exchange)
        .filter_map(|entry| {
            [entry.buyer_id.clone(), entry.seller_id.clone()]
                .into_iter()
                .find(|actor| active_actors.contains(actor))
        })
        .collect();
    assert!(
        exchange_bots.len() >= 2,
        "exchange across agents: {exchange_bots:?}"
    );
    let otc_bots: BTreeSet<String> = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.venue == domain::enums::Venue::Otc)
        .filter_map(|entry| {
            [entry.buyer_id.clone(), entry.seller_id.clone()]
                .into_iter()
                .find(|actor| active_actors.contains(actor))
        })
        .collect();
    assert!(otc_bots.len() >= 2, "otc across agents: {otc_bots:?}");
    let quiet_bots: BTreeSet<String> = world
        .quiet
        .deals
        .values()
        .filter(|deal| active_actors.contains(&deal.profile_id))
        .map(|deal| deal.profile_id.clone())
        .collect();
    assert!(quiet_bots.len() >= 2, "quiet across agents: {quiet_bots:?}");
    assert!(
        world
            .quiet
            .deals
            .values()
            .any(|deal| deal.status == QuietDealStatus::Settled && deal.settlement.is_some()),
        "quiet desk must settle real generated-agent deals"
    );
    assert!(
        world.quiet.deals.values().any(|deal| {
            deal.profile_id.starts_with("bot_") && deal.status == QuietDealStatus::Countered
        }),
        "quiet desk must exercise real counter offers"
    );
    assert!(
        world.exchange.offers.values().any(|offer| {
            offer.status == OfferStatus::Accepted
                && active_actors.contains(&offer.profile_id)
                && active_actors.contains(&offer.partner_actor)
                && offer.settlement.is_some()
        }),
        "exchange must settle offers between generated agents"
    );
    assert!(
        world.exchange.offers.values().any(|offer| {
            offer.status == OfferStatus::Countered
                && active_actors.contains(&offer.profile_id)
                && active_actors.contains(&offer.partner_actor)
        }),
        "exchange must exercise real counter offers"
    );
    let wanted_posters: BTreeSet<String> = world
        .wanted
        .ads
        .values()
        .filter(|ad| active_actors.contains(&ad.poster_id))
        .map(|ad| ad.poster_id.clone())
        .collect();
    assert!(
        wanted_posters.len() >= 2,
        "wanted across agents: {wanted_posters:?}"
    );
    assert!(
        world.wanted.ads.values().any(|ad| ad
            .fills
            .iter()
            .any(|fill| active_actors.contains(&fill.seller_id))),
        "generated agents must fulfill wanted ads"
    );
    assert!(
        world
            .wanted
            .ads
            .values()
            .any(|ad| ad.status == engine::wanted::WantedStatus::Cancelled
                && active_actors.contains(&ad.poster_id)),
        "generated agents must cancel wanted ads"
    );
    let lot_owners: BTreeSet<String> = world
        .lots
        .lots
        .values()
        .filter(|lot| active_actors.contains(&lot.owner_id))
        .map(|lot| lot.owner_id.clone())
        .collect();
    assert!(lot_owners.len() >= 2, "lots across agents: {lot_owners:?}");
    assert!(
        world.lots.lots.values().any(|lot| {
            lot.settlement
                .as_ref()
                .is_some_and(|settlement| active_actors.contains(&settlement.buyer_id))
        }),
        "generated agents must buy lots"
    );
    assert!(
        world.lots.lots.values().any(|lot| {
            lot.bids
                .iter()
                .any(|bid| active_actors.contains(&bid.bidder_id))
        }),
        "generated agents must bid on auction/liquidation lots"
    );
    assert!(
        world.inventory.instances.values().any(|instance| {
            active_actors.contains(&instance.owner_id) && instance.provenance.certificate.is_some()
        }),
        "generated agents must certify collector circle items"
    );
    assert!(
        world.games.is_empty(),
        "generated profile-less agents must not mutate profile-only games state"
    );

    let active_firms = world.bots.active_count();
    let active_with_action = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.memory.observations > 0)
        .count();
    eprintln!(
        "agent_venues coverage: {active_with_action}/{active_firms} active agents acted; metrics={:?}",
        metrics.by_venue_archetype
    );
    assert!(
        active_with_action * 4 >= active_firms * 3,
        "warm-up activity coverage too low: {active_with_action}/{active_firms}"
    );

    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(market >= 0 && vault >= 0, "{} negative wallet", bot.id);
        assert_eq!(world.actor_cash(&bot.actor_id), market);
        assert!(
            bot.weekly_spent_cents <= bot.weekly_budget_cents,
            "{} overspent weekly budget {} > {}",
            bot.id,
            bot.weekly_spent_cents,
            bot.weekly_budget_cents
        );
        for stack in world.owned_stacks(&bot.actor_id) {
            assert_eq!(stack.owner_id, bot.actor_id);
        }
        for instance in world.owned_instances(&bot.actor_id) {
            assert_eq!(instance.owner_id, bot.actor_id);
            let slots = sticker_slots_for_sku(&world.catalog, &instance.sku);
            assert!(slots == 0 || slots == WEAPON_STICKER_SLOTS);
            for sticker in &instance.stickers {
                assert!(
                    sticker.slot < slots,
                    "illegal sticker slot {} on {} (slots {slots})",
                    sticker.slot,
                    instance.sku
                );
            }
            assert_eq!(
                usize::from(sticker_slots_used(&world, instance)),
                instance.stickers.len(),
                "sticker slots must obey the shared 5/0 eligibility helper"
            );
        }
    }
    world
        .validate_supply_ledger()
        .expect("supply ledger reconciles after multi-venue activity");
    let supply = engine::economy::money_supply(&world);
    assert_eq!(supply.conservation_residual_cents, 0);
}

#[test]
fn scheduler_caps_fairness_and_same_seed_determinism() {
    let configure = |config: &mut GameConfig| {
        config.simulation.scheduler.agent_actions_per_tick = 8;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 2;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 3;
        config.simulation.scheduler.fairness_window_ticks = 20;
    };
    let mut a = enabled_world_with(731, configure).0;
    let mut b = enabled_world_with(731, configure).0;
    let mut last_turn: BTreeMap<String, u64> = BTreeMap::new();
    for tick in 0..80_u64 {
        a.advance_ticks(1);
        b.advance_ticks(1);
        let runtime = a.bot_scheduler_last_tick_stats();
        assert!(runtime.total_actions <= 8, "total cap: {runtime:?}");
        assert!(
            runtime.agent_actions.values().all(|count| *count <= 1),
            "per-agent cap: {:?}",
            runtime.agent_actions
        );
        assert!(
            runtime.archetype_actions.values().all(|count| *count <= 2),
            "per-archetype cap: {:?}",
            runtime.archetype_actions
        );
        assert!(
            runtime.venue_actions.values().all(|count| *count <= 3),
            "per-venue cap: {:?}",
            runtime.venue_actions
        );
        assert!(runtime.order_book_skus_visited <= 48);
        assert_eq!(runtime.fairness_window_ticks, 20);
        assert_eq!(runtime.max_actions_per_agent_per_tick, 1);
        assert_eq!(runtime.tick_deadline_ms, 250);
        for firm_id in a.bots.bots.keys() {
            if let Some(last) = a.bot_scheduler_last_turn_tick(firm_id)
                && let Some(prev) = last_turn.insert(firm_id.clone(), last)
            {
                assert!(
                    last.saturating_sub(prev) <= 20,
                    "agent {firm_id} starved for {} ticks",
                    last.saturating_sub(prev)
                );
            }
        }
        if tick == 39 || tick == 79 {
            assert_eq!(
                a.to_snapshot_value().expect("a snapshot"),
                b.to_snapshot_value().expect("b snapshot"),
                "same seed/tick deterministic at tick {tick}"
            );
        }
    }
    assert_eq!(
        a.to_snapshot_value().expect("a final snapshot"),
        b.to_snapshot_value().expect("b final snapshot"),
        "same seed deterministic"
    );
    assert_eq!(
        last_turn.len(),
        a.bots.active_count(),
        "every active agent receives fair turns"
    );
    let max_gap = last_turn
        .values()
        .max()
        .copied()
        .unwrap_or(0)
        .saturating_sub(*last_turn.values().min().unwrap_or(&0));
    assert!(max_gap < 20, "fairness turn spread too wide: {max_gap}");
    assert_eq!(
        a.bot_scheduler_metrics()
            .venue_totals(BotVenue::Games)
            .successful,
        0
    );

    let mut different = enabled_world_with(732, configure).0;
    different.advance_ticks(80);
    assert_ne!(
        a.to_snapshot_value().expect("a snapshot"),
        different.to_snapshot_value().expect("diff snapshot")
    );
}

#[test]
fn fairness_window_prioritizes_overdue_agents_with_skewed_population() {
    let configure = |config: &mut GameConfig| {
        config.simulation.population.max_active = 64;
        config.simulation.population.max_archived = 64;
        config.simulation.population.bands = BTreeMap::from([
            ("market_maker".to_string(), 1_u32),
            ("flipper".to_string(), 15),
            ("sniper".to_string(), 1),
            ("collector_fund".to_string(), 1),
            ("whale".to_string(), 1),
            ("casual_cohort".to_string(), 1),
            ("unboxer_alchemist".to_string(), 1),
            ("analyst".to_string(), 1),
        ]);
        config.simulation.scheduler.agent_actions_per_tick = 24;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 24;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 24;
        config.simulation.scheduler.fairness_window_ticks = 3;
    };
    let mut world = enabled_world_with(738, configure).0;
    assert_eq!(world.generated_active_agent_count(), 22);
    assert!(world.bots.active_count() <= 64);
    assert!(world.bots.active_count() <= 24 * 3);
    let mut last_turn: BTreeMap<String, u64> = BTreeMap::new();
    let mut saw_overdue_service = false;
    for tick in 0..12_u64 {
        world.advance_ticks(1);
        let stats = world.bot_scheduler_last_tick_stats();
        assert!(stats.total_actions <= 24);
        assert!(stats.agent_actions.values().all(|count| *count <= 1));
        assert_eq!(stats.fairness_window_ticks, 3);
        saw_overdue_service |= stats.fairness_overdue_served > 0;
        if tick >= 2 {
            assert_eq!(
                stats.fairness_window_violations, 0,
                "no agent may exceed the enforced window once warmed: {stats:?}"
            );
        }
        for firm_id in world.bots.bots.keys() {
            if let Some(last) = world.bot_scheduler_last_turn_tick(firm_id)
                && let Some(prev) = last_turn.insert(firm_id.clone(), last)
            {
                assert!(
                    last.saturating_sub(prev) <= 3,
                    "agent {firm_id} violated fairness window: {prev} -> {last}"
                );
            }
        }
    }
    assert!(
        saw_overdue_service,
        "overdue-first enforcement path must serve overdue agents"
    );
    assert_eq!(last_turn.len(), world.bots.active_count());
}

#[test]
fn per_agent_cap_and_action_accounting_are_exact() {
    let configure = |config: &mut GameConfig| {
        config.simulation.scheduler.agent_actions_per_tick = 64;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 2;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 64;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 64;
        config.simulation.scheduler.fairness_window_ticks = 20;
    };
    let mut world = enabled_world_with(739, configure).0;
    let mut saw_two_actions = false;
    for _ in 0..64 {
        let actions_before = world.bots.total_actions;
        let observations_before: u64 = world
            .bots
            .bots
            .values()
            .map(|bot| bot.memory.observations)
            .sum();
        let successes_before = total_successful(&world);
        world.advance_ticks(1);
        let stats = world.bot_scheduler_last_tick_stats();
        assert!(stats.total_actions <= 64);
        assert_eq!(stats.max_actions_per_agent_per_tick, 2);
        assert!(
            stats.agent_actions.values().all(|count| *count <= 2),
            "per-agent cap exceeded: {:?}",
            stats.agent_actions
        );
        saw_two_actions |= stats.agent_actions.values().any(|count| *count == 2);
        let successes_delta = total_successful(&world) - successes_before;
        let actions_delta = world.bots.total_actions - actions_before;
        let observations_delta = world
            .bots
            .bots
            .values()
            .map(|bot| bot.memory.observations)
            .sum::<u64>()
            - observations_before;
        assert_eq!(
            actions_delta, successes_delta,
            "total_actions must increment once per successful scheduler slot"
        );
        assert_eq!(
            observations_delta, successes_delta,
            "observations must increment once per successful scheduler slot"
        );
    }
    assert!(
        saw_two_actions,
        "configured per-agent cap > 1 must allow a second slot when another venue is due"
    );
}

#[test]
fn scheduler_snapshot_replay_matches_continuous_chunked_run() {
    let mut continuous = enabled_world(733);
    continuous.advance_ticks(48);

    let mut chunked = enabled_world(733);
    chunked.advance_ticks(19);
    let snapshot = chunked.to_snapshot_value().expect("mid snapshot");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut restored = World::from_snapshot_value(snapshot).expect("decode snapshot");
    restored
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate snapshot");
    restored.advance_ticks(29);

    let mut continuous_value = continuous.to_snapshot_value().expect("continuous");
    let mut restored_value = restored.to_snapshot_value().expect("restored");
    // `World::advance_ticks` bumps the world revision once per call; tape
    // entries capture the revision at print time. Chunked API calls therefore
    // differ only by that outer bookkeeping counter, never simulation state.
    for value in [&mut continuous_value, &mut restored_value] {
        value["revision"] = serde_json::json!(0);
        if let Some(entries) = value["tape"]["entries"].as_array_mut() {
            for entry in entries {
                entry["revision"] = serde_json::json!(0);
            }
        }
    }
    assert_eq!(
        continuous_value["bots"], restored_value["bots"],
        "scheduler cursors/metrics and bot state must replay deterministically"
    );
    assert_eq!(
        continuous_value, restored_value,
        "venue state must replay deterministically across snapshot chunks"
    );
}

#[test]
fn wanted_and_quiet_expiry_refund_escrow() {
    let mut world = enabled_world(734);
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && world.bot_balances_cents(&bot.actor_id).1 > 1_000)
        .cloned()
        .expect("funded active agent");
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("stackable sku");
    let now = world.world_time_ms;
    let ad = world
        .create_actor_wanted_ad(
            &bot.actor_id,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: false,
                duration_ms: Some(300_000),
                title: "Short-lived agent ad".to_string(),
            },
            now,
        )
        .expect("agent wanted ad");
    assert_eq!(ad.status, WantedStatus::Open);
    assert_eq!(ad.escrow_remaining_cents, 100);

    world.rules.offer_expiry_ms = 300_000;
    let quiet_deal = world
        .create_incoming_quiet_offer(
            &bot.actor_id,
            &QuietDealRequest {
                counterparty_id: Some("qc_1".to_string()),
                profile_topup_cents: 10,
                message: Some("short expiry".to_string()),
                ..QuietDealRequest::default()
            },
            now,
        )
        .expect("incoming quiet offer");
    assert!(quiet_deal.status.is_open());

    world.advance_ticks(2);
    let expired_ad = world.wanted.ads.get(&ad.id).expect("ad retained");
    assert_eq!(expired_ad.status, WantedStatus::Expired);
    assert_eq!(expired_ad.escrow_remaining_cents, 0);
    let expired_deal = world
        .quiet
        .deals
        .get(&quiet_deal.id)
        .expect("deal retained");
    assert_eq!(expired_deal.status, QuietDealStatus::Expired);
    assert!(expired_deal.escrow.is_none());
}

#[test]
fn retired_and_bankrupt_agents_are_not_scheduled() {
    let mut world = enabled_world(735);
    world.advance_ticks(12);
    let active_ids: Vec<String> = world.bots.bots.keys().cloned().collect();
    assert!(active_ids.len() >= 2);
    let retired_id = active_ids[0].clone();
    let bankrupt_id = active_ids[1].clone();
    let retired_last_turn = world.bot_scheduler_last_turn_tick(&retired_id);
    assert!(
        world.retire_agent(&retired_id, world.world_time_ms),
        "retire archived active agent"
    );
    assert!(world.former_agent(&retired_id).is_some());
    assert!(!world.bots.bots.contains_key(&retired_id));
    let retired_former_observations = world
        .former_agent(&retired_id)
        .map(|former| former.last_action_tick);

    let bankrupt_last_turn = world.bot_scheduler_last_turn_tick(&bankrupt_id);
    let bankrupt_observations = world
        .bots
        .bots
        .get(&bankrupt_id)
        .expect("bankrupt candidate")
        .memory
        .observations;
    assert!(
        world.leagues.bankrupt_firms.insert(bankrupt_id.clone()),
        "bankrupt marker inserted"
    );
    assert!(
        world.firm_actor_is_inactive(
            &world
                .bots
                .bots
                .get(&bankrupt_id)
                .expect("bankrupt firm")
                .actor_id
        )
    );

    world.advance_ticks(20);
    assert_eq!(
        world.bot_scheduler_last_turn_tick(&retired_id),
        retired_last_turn,
        "retired agent must not receive scheduler turns"
    );
    assert_eq!(
        world.bot_scheduler_last_turn_tick(&bankrupt_id),
        bankrupt_last_turn,
        "bankrupt agent must not receive scheduler turns"
    );
    assert_eq!(
        world
            .former_agent(&retired_id)
            .map(|former| former.last_action_tick),
        retired_former_observations,
        "retired agent archive action tick must not change"
    );
    assert_eq!(
        world
            .bots
            .bots
            .get(&bankrupt_id)
            .expect("bankrupt firm")
            .memory
            .observations,
        bankrupt_observations,
        "bankrupt agent must not act"
    );
    assert_eq!(
        world
            .bot_scheduler_last_tick_stats()
            .agent_actions
            .get(&retired_id),
        None
    );
    assert_eq!(
        world
            .bot_scheduler_last_tick_stats()
            .agent_actions
            .get(&bankrupt_id),
        None
    );
}

#[test]
fn armory_redemption_runs_through_scheduler_when_credits_are_valid() {
    let mut world = enabled_world(736);
    let now = world.world_time_ms;
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.archetype != "analyst"
                && world.bot_balances_cents(&bot.actor_id).1
                    > world.rules.armory.pass_price_cents.saturating_add(5_000)
        })
        .cloned()
        .expect("funded active non-analyst agent");
    armory::buy_armory_pass(&mut world, &bot.actor_id, now).expect("armory pass");
    let _ = armory::earn_profile_xp(&mut world, &bot.actor_id, "quest", 5_000, now);
    assert!(world.armory_credits_for(&bot.actor_id) > 0);
    let mut redeemed = false;
    for _ in 0..144 {
        world.advance_ticks(1);
        let has_armory_item = world
            .inventory
            .instances
            .values()
            .any(|instance| instance.owner_id == bot.actor_id && instance.source == "armory")
            || world
                .inventory
                .stacks
                .values()
                .any(|stack| stack.owner_id == bot.actor_id && stack.source == "armory");
        if has_armory_item {
            redeemed = true;
            break;
        }
    }
    assert!(
        redeemed,
        "scheduler armory action must redeem valid credits"
    );
    world
        .validate_supply_ledger()
        .expect("armory redemption ledger valid");
}

#[test]
fn scheduler_opportunity_scan_is_bounded_with_long_order_book() {
    use engine::market::{Order, OrderEscrow, OrderKind, OrderSide, OrderStatus};

    let configure = |config: &mut GameConfig| {
        config.simulation.population.max_active = 64;
        config.simulation.population.max_archived = 64;
        config.simulation.population.bands = [
            "market_maker",
            "flipper",
            "sniper",
            "collector_fund",
            "whale",
            "casual_cohort",
            "unboxer_alchemist",
            "analyst",
        ]
        .into_iter()
        .map(|archetype| (archetype.to_string(), 4_u32))
        .collect();
        config.simulation.scheduler.agent_actions_per_tick = 20;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 20;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 20;
        config.simulation.scheduler.fairness_window_ticks = 20;
    };
    let mut world = enabled_world_with(737, configure).0;
    assert_eq!(world.generated_active_agent_count(), 32);
    let skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .take(80)
        .collect();
    assert!(skus.len() > 48, "need >48 tradable SKUs for a real bound");
    let base_seq = world.market.next_seq;
    for index in 0..1_000_u64 {
        let sku = &skus[usize::try_from(index).unwrap_or(0) % skus.len()];
        let round = index / u64::try_from(skus.len()).unwrap_or(1);
        let id = format!("sched_long_{index:06}");
        world.market.orders.insert(
            id.clone(),
            Order {
                id,
                owner_id: format!("long_sched_owner_{}", index % 8),
                sku: sku.clone(),
                side: if round.is_multiple_of(2) {
                    OrderSide::Buy
                } else {
                    OrderSide::Sell
                },
                kind: OrderKind::Limit,
                price_cents: Some(if round.is_multiple_of(2) {
                    1_000
                } else {
                    1_300
                }),
                qty: 1,
                remaining_qty: 1,
                filled_qty: 0,
                filled_notional_cents: 0,
                status: OrderStatus::Open,
                created_at_ms: world.world_time_ms,
                updated_at_ms: world.world_time_ms,
                seq: base_seq.saturating_add(index),
                ladder_id: None,
                iceberg_id: None,
                escrow: OrderEscrow::default(),
                budget_charged_cents: 0,
                budget_week: 0,
            },
        );
    }
    world.market.next_seq = base_seq.saturating_add(1_000);
    world.market.rebuild_book_index();
    // Inflate a Quiet counterparty's indexed inventory beyond any global scan
    // bound while keeping many distinct SKU groups and ids.
    let quiet_owner = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .actor_id
        .clone();
    let stack_skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .take(80)
        .collect();
    for round in 0..5_u64 {
        for (index, sku) in stack_skus.iter().enumerate() {
            world
                .mint_stack(&quiet_owner, sku, 1, 100, "scan_bound_test", None, None)
                .expect("quiet inventory stack");
            if round == 4 && index > 20 {
                break;
            }
        }
    }
    assert!(
        world.inventory.stacks.len() > 256,
        "test inventory must exceed the bounded quiet scan limit"
    );
    world.advance_ticks(3);
    let stats = world.bot_scheduler_last_tick_stats();
    assert_eq!(
        stats.order_book_skus_visited, 48,
        "scheduler must inspect exactly the bounded 48-SKU book prefix"
    );
    assert!(
        stats.quiet_inventory_items_visited <= 256,
        "quiet inventory scan must be bounded, visited {}",
        stats.quiet_inventory_items_visited
    );
    assert!(stats.quiet_inventory_items_visited > 0);
    assert!(
        stats.opportunity_entries_scanned <= 1_792,
        "opportunity map/peer scan must be bounded, scanned {}",
        stats.opportunity_entries_scanned
    );
    assert!(stats.total_actions <= 20);
    assert!(stats.agent_actions.values().all(|count| *count <= 1));
}
