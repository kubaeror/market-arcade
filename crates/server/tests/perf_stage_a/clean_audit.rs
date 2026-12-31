use std::hint::black_box;
use std::time::{Duration, Instant};

use domain::enums::{Difficulty, TradePlatform};
use engine::world::World;

use super::support::*;

#[test]
#[ignore = "release performance audit; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_clean_component_audit_200_ticks() {
    use std::collections::BTreeSet;

    use engine::wanted::{WantedFulfillRequest, WantedStatus, sku_matches_criteria};

    fn advance_probe_time(world: &mut World, probe_time: &mut i64, tick_ms: i64) -> i64 {
        *probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = *probe_time;
        *probe_time
    }

    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(active_agents >= 1_000);
    let profile = world
        .create_profile("Stage A Clean Audit", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    for tick in 0..200 {
        let summary = world.advance_ticks(1);
        assert_eq!(summary.ticks, 1, "tick {tick}");
    }
    let tick_ms = world.rules.tick_ms.max(1);
    let current_tick = world.current_tick();
    println!(
        "perf_stage_a_clean: warm_ticks=200 current_tick={current_tick} world_time_ms={}",
        world.world_time_ms
    );

    bench_profile_call("cow.inventory_clone_drop", 5, "", || {
        let mut slot = world.inventory.clone();
        let len = slot.make_mut().stacks.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.bots_clone_drop", 5, "", || {
        let mut slot = world.bots.clone();
        let len = slot.make_mut().bots.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.market_clone_drop", 5, "", || {
        let mut slot = world.market.clone();
        let len = slot.make_mut().orders.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.supply_ledger_clone_drop", 5, "", || {
        let mut slot = world.supply_ledger.clone();
        let len = slot.make_mut().skus.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.tape_clone_drop", 5, "", || {
        let mut slot = world.tape.clone();
        let len = slot.make_mut().entries.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.mib_clone_drop", 5, "", || {
        let mut slot = world.mib.clone();
        let len = slot.make_mut().collected.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.world_events_clone_drop", 5, "", || {
        let mut slot = world.world_events.clone();
        let len = slot.make_mut().events.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.vault_clone_drop", 5, "", || {
        let mut slot = world.vault.clone();
        let len = slot.make_mut().skus.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.profiles_clone_drop", 5, "", || {
        let mut slot = world.profiles.clone();
        let len = slot.make_mut().len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.ledger_clone_drop", 5, "", || {
        let mut slot = world.ledger.clone();
        let len = slot.make_mut().len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.wanted_clone_drop", 5, "", || {
        let mut slot = world.wanted.clone();
        let len = slot.make_mut().ads.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.exchange_clone_drop", 5, "", || {
        let mut slot = world.exchange.clone();
        let len = slot.make_mut().offers.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.quiet_clone_drop", 5, "", || {
        let mut slot = world.quiet.clone();
        let len = slot.make_mut().deals.len();
        black_box(&slot);
        len
    });
    bench_profile_call("cow.lots_clone_drop", 5, "", || {
        let mut slot = world.lots.clone();
        let len = slot.make_mut().lots.len();
        black_box(&slot);
        len
    });

    let mut probe_time = world.world_time_ms;

    bench_profile_call("market.on_market_tick", 3, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_market_tick(time);
    });
    bench_profile_call("market.requote_liquidity", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        black_box(world.requote_liquidity(time))
    });
    bench_profile_call("market.on_market_maker_tick", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_market_maker_tick(time);
    });
    bench_profile_call("market.process_advanced_orders_tick", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.process_advanced_orders_tick(time);
    });
    bench_profile_call("market.on_auto_buy_tick", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_auto_buy_tick(time);
    });
    bench_profile_call("market.expire_rfq", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.expire_rfq(time);
    });
    bench_profile_call("venues.on_venues_tick", 3, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_venues_tick(time);
    });
    bench_profile_call("venues.sweep_trade_lock_notifications", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        black_box(world.sweep_trade_lock_notifications(time))
    });

    bench_profile_call("vault.on_vault_tick", 2, "", || {
        let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
        world.on_vault_tick(time);
    });
    macro_rules! bench_probe_tick {
        ($label:expr, $body:expr) => {{
            bench_profile_call($label, 1, "", || {
                let time = advance_probe_time(&mut world, &mut probe_time, tick_ms);
                $body(time);
            });
        }};
    }
    bench_probe_tick!("vault.update_vault_meta_tick", |time: i64| {
        let tick_index = u64::try_from(time.div_euclid(tick_ms)).unwrap_or(0);
        world.update_vault_meta_tick(tick_index);
    });
    bench_probe_tick!("vault.refresh_vault_intake_states", |time: i64| {
        black_box(world.refresh_vault_intake_states(time));
    });
    bench_probe_tick!("vault.sync_promo_overhangs_tick", |time: i64| {
        world.sync_promo_overhangs_tick(time);
    });
    bench_probe_tick!("vault.ensure_vault_campaigns", |_time: i64| {
        world.ensure_vault_campaigns();
    });
    bench_probe_tick!("vault.refresh_vault_promos_tick", |_time: i64| {
        black_box(world.refresh_vault_promos_tick());
    });
    bench_probe_tick!("vault.update_vault_house_tick", |time: i64| {
        black_box(world.update_vault_house_tick(time));
    });
    bench_probe_tick!("vault.refresh_provenance_tick", |_time: i64| {
        black_box(world.refresh_provenance_tick(64));
    });
    bench_probe_tick!("vault.prune_vault_quotas", |_time: i64| {
        world.prune_vault_quotas();
    });

    bench_probe_tick!("world_events.on_world_events_tick", |time: i64| {
        world.on_world_events_tick(time);
    });
    bench_probe_tick!("world_events.process_booms_tick", |time: i64| {
        world.process_booms_tick(time);
    });
    bench_probe_tick!("world_events.news_tick", |time: i64| {
        world.news_tick(time);
    });
    bench_probe_tick!("world_events.rivals_tick", |time: i64| {
        world.rivals_tick(time);
    });
    bench_probe_tick!("world_events.analyst_tick", |time: i64| {
        world.analyst_tick(time);
    });
    bench_probe_tick!("world_events.league_tick", |time: i64| {
        world.league_tick(time);
    });
    bench_probe_tick!("world_events.on_realism_tick", |time: i64| {
        world.on_realism_tick(time);
    });
    bench_probe_tick!("world_events.on_market_events_tick", |time: i64| {
        world.on_market_events_tick(time);
    });
    bench_probe_tick!("world_events.signal_diffusion_tick", |time: i64| {
        world.signal_diffusion_tick(time);
    });
    bench_probe_tick!("world_events.recompute_macro_state", |time: i64| {
        world.recompute_macro_state(time);
    });
    bench_probe_tick!("world_events.sync_active_event_kinds", |time: i64| {
        world.sync_active_event_kinds(time);
    });

    bench_probe_tick!("predictions.on_predictions_tick", |time: i64| {
        world.on_predictions_tick(time);
    });
    bench_probe_tick!("regime.on_sim_regime_tick", |time: i64| {
        world.on_sim_regime_tick(time);
    });
    bench_probe_tick!("regime.on_forecasts_tick", |time: i64| {
        world.on_forecasts_tick(time);
    });
    bench_probe_tick!("regime.on_instruments_tick", |time: i64| {
        world.on_instruments_tick(time);
    });
    bench_probe_tick!("watchlist.on_sim_watchlist_tick", |time: i64| {
        world.on_sim_watchlist_tick(time);
    });
    bench_probe_tick!("office.on_office_tick", |time: i64| {
        world.on_office_tick(time);
    });
    bench_probe_tick!("progression.on_progression_tick", |time: i64| {
        world.on_progression_tick(time);
    });
    bench_probe_tick!("maintenance.on_sim_bots_maintenance", |time: i64| {
        world.on_sim_bots_maintenance(time);
    });
    bench_probe_tick!("maintenance.on_agent_business_tick", |time: i64| {
        world.on_agent_business_tick(time);
    });
    bench_probe_tick!("maintenance.on_agent_realism_tick", |time: i64| {
        world.on_agent_realism_tick(time);
    });
    bench_probe_tick!("maintenance.on_agent_lifecycle_tick", |time: i64| {
        world.on_agent_lifecycle_tick(time);
    });
    bench_probe_tick!("maintenance.refresh_agent_reputation", |time: i64| {
        black_box(world.refresh_agent_reputation(time));
    });
    bench_probe_tick!("maintenance.refresh_agent_careers", |time: i64| {
        black_box(world.refresh_agent_careers(time));
    });

    let accounting_actor = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .expect("active bot");
    bench_profile_call(
        "bots.refresh_agent_accounting",
        10,
        &format!("actor={accounting_actor}"),
        || black_box(world.refresh_agent_accounting(&accounting_actor)),
    );
    bench_profile_call(
        "bots.agent_financials",
        10,
        &format!("actor={accounting_actor}"),
        || black_box(world.agent_financials(&accounting_actor)),
    );

    let active_actors: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .collect();
    let mut wanted_candidates: Vec<(String, String, WantedFulfillRequest)> = Vec::new();
    for ad in world.wanted.ads.values() {
        if ad.status != WantedStatus::Open
            || ad.remaining == 0
            || ad.expires_at_ms <= world.world_time_ms
            || ad.criteria.requires_unique()
        {
            continue;
        }
        let Some(sku) = ad.criteria.sku.clone() else {
            continue;
        };
        if !world.catalog.sku(&sku).is_some_and(|meta| meta.stackable)
            || !sku_matches_criteria(&world, &sku, &ad.criteria)
        {
            continue;
        }
        for stack in world.inventory.stacks.values() {
            if stack.owner_id == ad.poster_id
                || !active_actors.contains(&stack.owner_id)
                || stack.sku != sku
                || stack.qty < ad.remaining
                || stack.is_collateral()
                || stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
            {
                continue;
            }
            wanted_candidates.push((
                ad.id.clone(),
                stack.owner_id.clone(),
                WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![engine::wanted::StackLine {
                        sku: sku.clone(),
                        qty: ad.remaining,
                    }],
                },
            ));
            break;
        }
        if wanted_candidates.len() >= 10 {
            break;
        }
    }
    let mut wanted_attempts = 0usize;
    for (ad_id, seller_id, request) in wanted_candidates {
        wanted_attempts += 1;
        let start = Instant::now();
        let result = world.fulfill_wanted_ad_as(&seller_id, &ad_id, &request, world.world_time_ms);
        let elapsed = start.elapsed();
        println!(
            "perf_stage_a_clean: wanted_fulfill attempt={wanted_attempts} elapsed_ms={:.3} ok={} error={:?}",
            to_ms(elapsed),
            result.is_ok(),
            result.as_ref().err()
        );
        if result.is_ok() {
            break;
        }
    }
    if wanted_attempts == 0 {
        println!("perf_stage_a_clean: wanted_fulfill skipped=no_candidate");
    }

    let mut cow_ticks: Vec<Duration> = Vec::with_capacity(5);
    let mut cow_drops: Vec<Duration> = Vec::with_capacity(5);
    for _ in 0..5 {
        let backup = world.clone();
        let start = Instant::now();
        let summary = world.advance_ticks(1);
        let tick_elapsed = start.elapsed();
        assert_eq!(summary.ticks, 1);
        let drop_start = Instant::now();
        drop(backup);
        cow_drops.push(drop_start.elapsed());
        cow_ticks.push(tick_elapsed);
    }
    println!(
        "perf_stage_a_clean: cow_backup ticks=5 tick_mean_ms={:.3} external_backup_drop_mean_ms={:.3} current_tick={}",
        mean_ms(&cow_ticks),
        mean_ms(&cow_drops),
        world.current_tick()
    );

    println!(
        "perf_stage_a_clean: total_elapsed_ms={:.3}",
        to_ms(overall_start.elapsed())
    );
}
