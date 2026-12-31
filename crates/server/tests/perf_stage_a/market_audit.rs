use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use domain::enums::{Difficulty, TradePlatform};
use engine::sim::{DeadlineStage, SimContext, TickStagePhase, advance_ticks_with_context_observed};

use super::support::*;

#[derive(Clone, Copy, Default)]
struct AuditTickStats {
    mib_delta: u64,
    market_skus: usize,
    market_orders: usize,
    wanted_ads: usize,
    live_lots: usize,
    quiet_deals: usize,
    quiet_exposures: usize,
    exchange_offers: usize,
    trade_lock_notified: usize,
    inventory_stacks: usize,
    world_events: usize,
    tape_entries: usize,
}

#[test]
#[ignore = "release performance audit; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
fn perf_stage_a_market_stage_audit_200_ticks() {
    use std::collections::BTreeSet;

    use engine::mib::MibSignal;
    use engine::venues::StackLine;
    use engine::wanted::{WantedFulfillRequest, WantedStatus};

    const AUDIT_TICKS: usize = 200;
    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(active_agents >= 1_000);
    let profile = world
        .create_profile("Stage A Audit 2", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    let tick_ms = world.rules.tick_ms.max(1);
    let mut samples: BTreeMap<DeadlineStage, Vec<Duration>> = BTreeMap::new();
    let mut per_tick_stats: Vec<AuditTickStats> = Vec::with_capacity(AUDIT_TICKS);

    for tick in 0..AUDIT_TICKS {
        world.world_time_ms = world.world_time_ms.saturating_add(tick_ms);
        let mib_before = world.mib.total_emitted;
        let mut tick_durations: BTreeMap<DeadlineStage, Duration> = BTreeMap::new();
        let mut pending: Option<(DeadlineStage, Instant)> = None;
        let summary = advance_ticks_with_context_observed(
            &mut world,
            1,
            &SimContext::default(),
            |stage, phase| match phase {
                TickStagePhase::Start => {
                    // Retry-safe: replace any unterminated Start from an
                    // aborted attempt.
                    pending = Some((stage, Instant::now()));
                }
                TickStagePhase::End => {
                    let (started_stage, started) = pending.take().expect("End without Start");
                    assert_eq!(started_stage, stage, "mismatched stage End");
                    tick_durations.insert(stage, started.elapsed());
                }
            },
        );
        assert!(pending.is_none(), "missing End after tick {tick}");
        assert_eq!(summary.ticks, 1, "tick {tick}");
        // The observed batch runner executes pure stage hooks directly;
        // mirror production's single per-tick revision bump.
        world.revision = world.revision.saturating_add(1);
        for stage in DeadlineStage::ALL {
            let duration = tick_durations
                .remove(&stage)
                .unwrap_or_else(|| panic!("stage {stage:?} missing in tick {tick}"));
            samples.entry(stage).or_default().push(duration);
        }
        assert!(tick_durations.is_empty());
        per_tick_stats.push(AuditTickStats {
            mib_delta: world.mib.total_emitted.saturating_sub(mib_before),
            market_skus: world.market.skus.len(),
            market_orders: world.market.orders.len(),
            wanted_ads: world.wanted.ads.len(),
            live_lots: world.lots.lots.values().filter(|lot| lot.is_live()).count(),
            quiet_deals: world.quiet.deals.len(),
            quiet_exposures: world.quiet.exposures.len(),
            exchange_offers: world.exchange.offers.len(),
            trade_lock_notified: world.trade_lock_notified.len(),
            inventory_stacks: world.inventory.stacks.len(),
            world_events: world.world_events.events.len(),
            tape_entries: world.tape.entries.len(),
        });
    }

    for stage in DeadlineStage::ALL {
        let durations = samples.get(&stage).expect("stage samples");
        assert_eq!(durations.len(), AUDIT_TICKS);
    }
    println!(
        "perf_stage_a_audit: warm_ticks={AUDIT_TICKS} catalog_skus={} market_skus={} market_orders={} wanted_ads={} live_lots={} quiet_deals={} quiet_exposures={} exchange_offers={} trade_lock_notified={} inv_instances={} inv_stacks={} ledger_skus={} ledger_unique={} world_events={} tape_entries={} mib_collected={}",
        world.catalog.skus.len(),
        world.market.skus.len(),
        world.market.orders.len(),
        world.wanted.ads.len(),
        world.lots.lots.values().filter(|lot| lot.is_live()).count(),
        world.quiet.deals.len(),
        world.quiet.exposures.len(),
        world.exchange.offers.len(),
        world.trade_lock_notified.len(),
        world.inventory.instances.len(),
        world.inventory.stacks.len(),
        world.supply_ledger.skus.len(),
        world.supply_ledger.unique_instances.len(),
        world.world_events.events.len(),
        world.tape.entries.len(),
        world.mib.collected.len(),
    );

    let mut supply_signals = 0usize;
    let mut armory_signals = 0usize;
    for signal in &world.mib.collected {
        if let MibSignal::SupplyChange { source, .. } = signal {
            supply_signals += 1;
            if source.starts_with("armory") {
                armory_signals += 1;
            }
        }
    }
    println!(
        "perf_stage_a_audit: mib_history collected={} supply_change={} armory_supply_change={}",
        world.mib.collected.len(),
        supply_signals,
        armory_signals
    );

    let watch_stages = [
        DeadlineStage::Bots,
        DeadlineStage::Market,
        DeadlineStage::WorldEvents,
        DeadlineStage::Venues,
        DeadlineStage::Regime,
        DeadlineStage::Maintenance,
        DeadlineStage::Vault,
    ];
    for stage in watch_stages {
        let durations = samples.get(&stage).expect("stage samples");
        let mut ranked: Vec<usize> = (0..AUDIT_TICKS).collect();
        ranked.sort_by(|left, right| {
            durations[*right]
                .cmp(&durations[*left])
                .then_with(|| left.cmp(right))
        });
        for (rank, tick) in ranked.iter().copied().enumerate().take(3) {
            let stats = per_tick_stats[tick];
            println!(
                "perf_stage_a_audit: slow_stage={} rank={} tick={tick} ms={:.3} mib_delta={} market_skus={} market_orders={} wanted_ads={} live_lots={} quiet_deals={} quiet_exposures={} exchange_offers={} trade_lock_notified={} inv_stacks={} world_events={} tape_entries={}",
                stage.as_str(),
                rank + 1,
                to_ms(durations[tick]),
                stats.mib_delta,
                stats.market_skus,
                stats.market_orders,
                stats.wanted_ads,
                stats.live_lots,
                stats.quiet_deals,
                stats.quiet_exposures,
                stats.exchange_offers,
                stats.trade_lock_notified,
                stats.inventory_stacks,
                stats.world_events,
                stats.tape_entries,
            );
        }
    }

    let mut probe_time = world.world_time_ms;

    bench_profile_call("market.on_market_tick", 10, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_market_tick(probe_time);
    });
    bench_profile_call("market.on_market_maker_tick", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_market_maker_tick(probe_time);
    });
    bench_profile_call("market.expire_rfq", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.expire_rfq(probe_time);
    });
    bench_profile_call("market.process_advanced_orders_tick", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.process_advanced_orders_tick(probe_time);
    });
    bench_profile_call("market.requote_liquidity", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.requote_liquidity(probe_time))
    });
    bench_profile_call("market.on_auto_buy_tick", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_auto_buy_tick(probe_time);
    });

    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    for meta in world.catalog.skus.values() {
        *category_counts.entry(meta.category.clone()).or_insert(0) += 1;
    }
    let (top_category, top_category_count) = category_counts
        .iter()
        .max_by(|left, right| left.1.cmp(right.1).then_with(|| right.0.cmp(left.0)))
        .map(|(category, count)| (category.clone(), *count))
        .unwrap_or_default();
    bench_profile_call(
        "market.armory_peer_catalog_scan",
        5,
        &format!(
            "category={top_category} category_skus={top_category_count} total_skus={}",
            world.catalog.skus.len()
        ),
        || {
            let mut shocks: BTreeMap<String, i64> = BTreeMap::new();
            for (peer_sku, peer) in &world.catalog.skus {
                if peer.category == top_category {
                    shocks.insert(peer_sku.clone(), -50);
                }
            }
            black_box(shocks.len())
        },
    );

    bench_profile_call("venues.on_venues_tick", 10, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_venues_tick(probe_time);
    });
    bench_profile_call(
        "venues.sweep_trade_lock_notifications",
        5,
        &format!(
            "instances={} stacks={}",
            world.inventory.instances.len(),
            world.inventory.stacks.len()
        ),
        || {
            probe_time = probe_time.saturating_add(tick_ms);
            world.world_time_ms = probe_time;
            black_box(world.sweep_trade_lock_notifications(probe_time))
        },
    );

    bench_profile_call("world_events.on_world_events_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_world_events_tick(probe_time);
    });
    bench_profile_call("world_events.process_booms_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.process_booms_tick(probe_time);
    });
    bench_profile_call("world_events.news_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.news_tick(probe_time);
    });
    bench_profile_call("world_events.rivals_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.rivals_tick(probe_time);
    });
    bench_profile_call("world_events.analyst_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.analyst_tick(probe_time);
    });
    bench_profile_call("world_events.league_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.league_tick(probe_time);
    });
    bench_profile_call("world_events.on_realism_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_realism_tick(probe_time);
    });
    bench_profile_call("world_events.on_market_events_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_market_events_tick(probe_time);
    });
    bench_profile_call("world_events.signal_diffusion_tick", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.signal_diffusion_tick(probe_time);
    });
    bench_profile_call("world_events.recompute_macro_state", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.recompute_macro_state(probe_time);
    });
    bench_profile_call("world_events.sync_active_event_kinds", 1, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.sync_active_event_kinds(probe_time);
    });

    bench_profile_call("vault.on_vault_tick", 5, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.on_vault_tick(probe_time);
    });
    bench_profile_call(
        "vault.update_vault_meta_tick",
        3,
        &format!("vault_skus={}", world.vault.skus.len()),
        || {
            probe_time = probe_time.saturating_add(tick_ms);
            world.world_time_ms = probe_time;
            let tick_index = u64::try_from(probe_time.div_euclid(tick_ms)).unwrap_or(0);
            world.update_vault_meta_tick(tick_index);
        },
    );
    bench_profile_call("vault.refresh_vault_intake_states", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.refresh_vault_intake_states(probe_time))
    });
    bench_profile_call("vault.sync_promo_overhangs_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.sync_promo_overhangs_tick(probe_time);
    });
    bench_profile_call("vault.ensure_vault_campaigns", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.ensure_vault_campaigns();
    });
    bench_profile_call("vault.refresh_vault_promos_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.refresh_vault_promos_tick())
    });
    bench_profile_call("vault.update_vault_house_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.update_vault_house_tick(probe_time))
    });
    bench_profile_call("vault.refresh_provenance_tick", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        black_box(world.refresh_provenance_tick(64))
    });
    bench_profile_call("vault.prune_vault_quotas", 3, "", || {
        probe_time = probe_time.saturating_add(tick_ms);
        world.world_time_ms = probe_time;
        world.prune_vault_quotas();
    });

    macro_rules! bench_tick_step {
        ($label:expr, $iterations:expr, $body:expr) => {{
            bench_profile_call($label, $iterations, "", || {
                probe_time = probe_time.saturating_add(tick_ms);
                world.world_time_ms = probe_time;
                $body
            });
        }};
    }

    bench_tick_step!("predictions.on_predictions_tick", 5, {
        world.on_predictions_tick(probe_time);
    });
    bench_tick_step!("regime.on_sim_regime_tick", 5, {
        world.on_sim_regime_tick(probe_time);
    });
    bench_tick_step!("regime.on_forecasts_tick", 5, {
        world.on_forecasts_tick(probe_time);
    });
    bench_tick_step!("regime.on_instruments_tick", 5, {
        world.on_instruments_tick(probe_time);
    });
    bench_tick_step!("watchlist.on_sim_watchlist_tick", 3, {
        world.on_sim_watchlist_tick(probe_time);
    });
    bench_tick_step!("office.on_office_tick", 3, {
        world.on_office_tick(probe_time);
    });
    bench_tick_step!("progression.on_progression_tick", 3, {
        world.on_progression_tick(probe_time);
    });
    bench_tick_step!("maintenance.on_sim_bots_maintenance", 5, {
        world.on_sim_bots_maintenance(probe_time);
    });
    bench_tick_step!("maintenance.on_agent_business_tick", 5, {
        world.on_agent_business_tick(probe_time);
    });
    bench_tick_step!("maintenance.on_agent_realism_tick", 5, {
        world.on_agent_realism_tick(probe_time);
    });
    bench_tick_step!("maintenance.on_agent_lifecycle_tick", 5, {
        world.on_agent_lifecycle_tick(probe_time);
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
        20,
        &format!("actor={accounting_actor}"),
        || black_box(world.refresh_agent_accounting(&accounting_actor)),
    );
    bench_profile_call(
        "bots.agent_financials",
        20,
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
    let mut wanted_probe: Option<(String, String, WantedFulfillRequest)> = None;
    for ad in world.wanted.ads.values() {
        if ad.status != WantedStatus::Open || ad.remaining == 0 || ad.criteria.requires_unique() {
            continue;
        }
        let Some(sku) = ad.criteria.sku.clone() else {
            continue;
        };
        if !world.catalog.sku(&sku).is_some_and(|meta| meta.stackable) {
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
            wanted_probe = Some((
                ad.id.clone(),
                stack.owner_id.clone(),
                WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![StackLine {
                        sku: sku.clone(),
                        qty: ad.remaining,
                    }],
                },
            ));
            break;
        }
        if wanted_probe.is_some() {
            break;
        }
    }
    if let Some((ad_id, seller_id, request)) = wanted_probe {
        let start = Instant::now();
        let result = world.fulfill_wanted_ad_as(&seller_id, &ad_id, &request, world.world_time_ms);
        let elapsed = start.elapsed();
        println!(
            "perf_stage_a_audit: wanted_fulfill_probe elapsed_ms={:.3} ok={} error={:?}",
            to_ms(elapsed),
            result.is_ok(),
            result.as_ref().err()
        );
    } else {
        println!("perf_stage_a_audit: wanted_fulfill_probe skipped=no_candidate");
    }

    let mut cow_ticks: Vec<Duration> = Vec::with_capacity(10);
    let mut cow_drops: Vec<Duration> = Vec::with_capacity(10);
    let mut cow_copy_bytes: Vec<u64> = Vec::with_capacity(10);
    for _ in 0..10 {
        let backup = world.clone();
        let before = engine::cow::partition_copy_bytes();
        let start = Instant::now();
        let summary = world.advance_ticks(1);
        let tick_elapsed = start.elapsed();
        let after = engine::cow::partition_copy_bytes();
        assert_eq!(summary.ticks, 1);
        let drop_start = Instant::now();
        drop(backup);
        let drop_elapsed = drop_start.elapsed();
        cow_ticks.push(tick_elapsed);
        cow_drops.push(drop_elapsed);
        cow_copy_bytes.push(after.saturating_sub(before));
    }
    let cow_tick_mean = mean_ms(&cow_ticks);
    let cow_drop_mean = mean_ms(&cow_drops);
    let copy_mb_mean = cow_copy_bytes
        .iter()
        .map(|bytes| *bytes as f64 / (1024.0 * 1024.0))
        .sum::<f64>()
        / f64::from(u32::try_from(cow_copy_bytes.len()).unwrap_or(1).max(1));
    println!(
        "perf_stage_a_audit: cow_backup ticks=10 tick_mean_ms={cow_tick_mean:.3} external_backup_drop_mean_ms={cow_drop_mean:.3} tick_plus_drop_mean_ms={:.3} partition_copy_mb_mean={copy_mb_mean:.3}",
        cow_tick_mean + cow_drop_mean
    );

    println!(
        "perf_stage_a_audit: total_elapsed_ms={:.3}",
        to_ms(overall_start.elapsed())
    );
}
