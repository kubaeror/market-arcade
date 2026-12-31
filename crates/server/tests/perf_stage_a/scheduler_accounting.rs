use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use domain::enums::Difficulty;
use engine::sim::{
    BotStage, BotVenue, SchedulerStep, SimContext, TickStagePhase,
    advance_ticks_with_context_observed_with_scheduler,
};

use super::support::*;

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines, clippy::type_complexity)]
fn perf_stage_a_scheduler_breakdown_200_ticks() {
    const SCHED_TICKS: usize = 200;

    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(
        active_agents >= 1_000,
        "seed 730 full config should seed at least 1000 active agents, got {active_agents}"
    );
    let profile = world
        .create_profile("Stage A Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    println!("perf_stage_a_sched: seed=730 active_agents={active_agents} ticks={SCHED_TICKS}");

    let ticks_before = world.ticks_processed;
    let tick_ms = world.rules.tick_ms.max(1);
    let mut category_samples: BTreeMap<(SchedulerStep, Option<BotVenue>, String), Vec<Duration>> =
        BTreeMap::new();
    let mut step_samples: BTreeMap<SchedulerStep, Vec<Duration>> = BTreeMap::new();
    let mut scheduler_totals: Vec<Duration> = Vec::with_capacity(SCHED_TICKS);
    let mut residuals: Vec<Duration> = Vec::with_capacity(SCHED_TICKS);
    let mut finalize_count = 0_usize;
    let overall_start = Instant::now();

    for tick in 0..SCHED_TICKS {
        world.world_time_ms = world.world_time_ms.saturating_add(tick_ms);
        let mut scheduler_tick_duration: Option<Duration> = None;
        let mut pending_bot: Option<(BotStage, Instant)> = None;
        let mut pending_sched: Option<(SchedulerStep, Option<BotVenue>, String, Instant)> = None;
        let mut tick_step_sum = Duration::ZERO;
        let mut tick_finalize_count = 0_usize;
        let summary = advance_ticks_with_context_observed_with_scheduler(
            &mut world,
            1,
            &SimContext::default(),
            |_, _| {},
            |stage, phase| match phase {
                TickStagePhase::Start => {
                    // Retry-safe: replace any unterminated bot-stage Start.
                    pending_bot = Some((stage, Instant::now()));
                }
                TickStagePhase::End => {
                    let (started_stage, started) =
                        pending_bot.take().expect("bot End without Start");
                    assert_eq!(started_stage, stage, "mismatched bot stage End");
                    if started_stage == BotStage::SchedulerTick {
                        scheduler_tick_duration = Some(started.elapsed());
                    }
                }
            },
            |step, phase, venue, archetype| match phase {
                TickStagePhase::Start => {
                    // Retry-safe: replace any unterminated scheduler step Start.
                    match step {
                        SchedulerStep::ExecuteAction => {
                            assert!(venue.is_some(), "ExecuteAction requires a venue");
                            assert!(!archetype.is_empty(), "ExecuteAction requires archetype");
                        }
                        SchedulerStep::PostAction => {
                            assert!(!archetype.is_empty(), "PostAction requires archetype");
                        }
                        SchedulerStep::Finalize => {
                            assert!(venue.is_none(), "Finalize must not carry a venue");
                            assert!(archetype.is_empty(), "Finalize must not carry archetype");
                        }
                    }
                    pending_sched = Some((step, venue, archetype.to_string(), Instant::now()));
                }
                TickStagePhase::End => {
                    let (started_step, started_venue, started_arch, started) =
                        pending_sched.take().expect("scheduler End without Start");
                    assert_eq!(started_step, step, "mismatched scheduler step End");
                    assert_eq!(started_venue, venue, "mismatched scheduler venue End");
                    assert_eq!(
                        started_arch, archetype,
                        "mismatched scheduler archetype End"
                    );
                    let duration = started.elapsed();
                    tick_step_sum = tick_step_sum.saturating_add(duration);
                    step_samples.entry(step).or_default().push(duration);
                    if step == SchedulerStep::Finalize {
                        tick_finalize_count += 1;
                    } else {
                        category_samples
                            .entry((step, venue, started_arch))
                            .or_default()
                            .push(duration);
                    }
                }
            },
        );
        assert!(pending_bot.is_none(), "missing bot End after tick {tick}");
        assert!(
            pending_sched.is_none(),
            "missing scheduler End after tick {tick}"
        );
        assert_eq!(summary.ticks, 1, "tick {tick}");
        // The observed batch runner executes pure stage hooks directly;
        // mirror production's single per-tick revision bump.
        world.revision = world.revision.saturating_add(1);

        let scheduler_total = scheduler_tick_duration
            .unwrap_or_else(|| panic!("scheduler_tick missing in tick {tick}"));
        assert_eq!(
            tick_finalize_count, 1,
            "expected exactly one Finalize pair in tick {tick}"
        );
        finalize_count += tick_finalize_count;
        scheduler_totals.push(scheduler_total);
        residuals.push(
            scheduler_total
                .checked_sub(tick_step_sum)
                .unwrap_or_else(|| {
                    panic!(
                        "scheduler step sum {tick_step_sum:?} exceeded SchedulerTick total {scheduler_total:?} on tick {tick}"
                    )
                }),
        );
    }
    let elapsed = overall_start.elapsed();

    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(SCHED_TICKS).unwrap_or(u64::MAX)),
        "all {SCHED_TICKS} ticks must be processed"
    );
    assert_eq!(scheduler_totals.len(), SCHED_TICKS);
    assert_eq!(finalize_count, SCHED_TICKS, "one Finalize per tick");
    assert_eq!(step_samples.len(), SchedulerStep::ALL.len());

    let mut step_sum_ms: BTreeMap<SchedulerStep, f64> = BTreeMap::new();
    for step in SchedulerStep::ALL {
        let durations = step_samples.remove(&step).expect("step samples");
        assert!(!durations.is_empty(), "step {step:?} has no samples");
        let mut sorted = durations.clone();
        sorted.sort_unstable();
        let sum_ms: f64 = durations.iter().map(|duration| to_ms(*duration)).sum();
        let mean = mean_ms(&durations);
        let p95 = to_ms(percentile(&sorted, 95));
        let max = to_ms(sorted.last().copied().unwrap_or_default());
        assert!(sum_ms.is_finite() && mean.is_finite() && p95.is_finite() && max.is_finite());
        assert!(sum_ms >= 0.0 && mean >= 0.0);
        step_sum_ms.insert(step, sum_ms);
        println!(
            "perf_stage_a_sched: step={} count={} sum_ms={sum_ms:.3} mean_ms={mean:.3} p95_ms={p95:.3} max_ms={max:.3}",
            step.as_str(),
            durations.len(),
        );
    }

    let mut category_rows: Vec<(
        SchedulerStep,
        Option<BotVenue>,
        String,
        usize,
        f64,
        f64,
        f64,
        f64,
    )> = category_samples
        .into_iter()
        .map(|((step, venue, archetype), durations)| {
            let mut sorted = durations.clone();
            sorted.sort_unstable();
            let sum_ms: f64 = durations.iter().map(|duration| to_ms(*duration)).sum();
            let mean = mean_ms(&durations);
            let p95 = to_ms(percentile(&sorted, 95));
            let max = to_ms(sorted.last().copied().unwrap_or_default());
            assert!(sum_ms.is_finite() && mean.is_finite() && p95.is_finite() && max.is_finite());
            (
                step,
                venue,
                archetype,
                durations.len(),
                sum_ms,
                mean,
                p95,
                max,
            )
        })
        .collect();
    category_rows.sort_by(|left, right| {
        right
            .4
            .total_cmp(&left.4)
            .then_with(|| right.3.cmp(&left.3))
            .then_with(|| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)))
            .then_with(|| left.2.cmp(&right.2))
    });
    for (rank, (step, venue, archetype, count, sum_ms, mean, p95, max)) in
        category_rows.iter().take(15).enumerate()
    {
        println!(
            "perf_stage_a_sched: category_rank={} step={} venue={} archetype={} count={} sum_ms={sum_ms:.3} mean_ms={mean:.3} p95_ms={p95:.3} max_ms={max:.3}",
            rank + 1,
            step.as_str(),
            venue.map_or("none", BotVenue::as_str),
            archetype,
            count,
        );
    }

    let scheduler_sum_ms: f64 = scheduler_totals
        .iter()
        .map(|duration| to_ms(*duration))
        .sum();
    let scheduler_mean = mean_ms(&scheduler_totals);
    let mut sorted_totals = scheduler_totals.clone();
    sorted_totals.sort_unstable();
    let scheduler_max = to_ms(sorted_totals.last().copied().unwrap_or_default());
    let residual_sum_ms: f64 = residuals.iter().map(|duration| to_ms(*duration)).sum();
    let residual_mean = mean_ms(&residuals);
    let residual_max = to_ms(residuals.iter().copied().max().unwrap_or_default());
    let execute_sum = step_sum_ms
        .get(&SchedulerStep::ExecuteAction)
        .copied()
        .unwrap_or(0.0);
    let post_sum = step_sum_ms
        .get(&SchedulerStep::PostAction)
        .copied()
        .unwrap_or(0.0);
    let finalize_sum = step_sum_ms
        .get(&SchedulerStep::Finalize)
        .copied()
        .unwrap_or(0.0);
    assert!(
        scheduler_sum_ms.is_finite()
            && execute_sum.is_finite()
            && post_sum.is_finite()
            && finalize_sum.is_finite()
            && residual_sum_ms.is_finite()
    );
    assert!(residual_sum_ms >= 0.0);
    let residual_share = if scheduler_sum_ms > 0.0 {
        residual_sum_ms / scheduler_sum_ms * 100.0
    } else {
        0.0
    };
    println!(
        "perf_stage_a_sched: scheduler_tick_sum_ms={scheduler_sum_ms:.3} scheduler_tick_mean_ms={scheduler_mean:.3} scheduler_tick_max_ms={scheduler_max:.3} execute_sum_ms={execute_sum:.3} post_action_sum_ms={post_sum:.3} finalize_sum_ms={finalize_sum:.3} residual_sum_ms={residual_sum_ms:.3} residual_mean_ms={residual_mean:.3} residual_max_ms={residual_max:.3} residual_share_pct={residual_share:.3} finalize_count={finalize_count}"
    );
    println!("perf_stage_a_sched: total_elapsed_ms={:.3}", to_ms(elapsed));
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_accounting_cost_200_ticks() {
    const ACCOUNTING_TICKS: usize = 200;
    const BOT_SAMPLE: usize = 10;
    const CALLS_PER_BOT: usize = 20;
    const REFRESH_CALLS: usize = 20;

    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(
        active_agents >= 1_000,
        "seed 730 full config should seed at least 1000 active agents, got {active_agents}"
    );
    let profile = world
        .create_profile("Stage A Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    println!(
        "perf_stage_a_accounting: seed=730 active_agents={active_agents} ticks={ACCOUNTING_TICKS}"
    );

    let ticks_before = world.ticks_processed;
    for tick in 0..ACCOUNTING_TICKS {
        let summary = world.advance_ticks(1);
        assert_eq!(summary.ticks, 1, "tick {tick}");
    }
    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(ACCOUNTING_TICKS).unwrap_or(u64::MAX)),
        "all {ACCOUNTING_TICKS} ticks must be processed"
    );

    let actor_ids: Vec<String> = world
        .bots
        .bots
        .iter()
        .filter(|(_, bot)| bot.is_active())
        .take(BOT_SAMPLE)
        .map(|(_, bot)| bot.actor_id.clone())
        .collect();
    assert!(!actor_ids.is_empty(), "expected at least one active bot");

    let mut financial_durations: Vec<Duration> =
        Vec::with_capacity(actor_ids.len() * CALLS_PER_BOT);
    let mut per_actor: Vec<(String, usize, f64, Duration, Duration)> =
        Vec::with_capacity(actor_ids.len());
    let mut non_null_results = 0_usize;
    for actor_id in &actor_ids {
        let mut actor_durations: Vec<Duration> = Vec::with_capacity(CALLS_PER_BOT);
        for call in 0..CALLS_PER_BOT {
            let start = Instant::now();
            let result = black_box(world.agent_financials(actor_id));
            let elapsed = start.elapsed();
            assert!(
                result.is_some(),
                "agent_financials returned None for active bot {actor_id} call {call}"
            );
            non_null_results += 1;
            let elapsed_ms = to_ms(elapsed);
            assert!(
                elapsed_ms.is_finite() && elapsed_ms >= 0.0,
                "invalid duration for {actor_id} call {call}: {elapsed_ms}"
            );
            actor_durations.push(elapsed);
            financial_durations.push(elapsed);
        }
        let mut sorted = actor_durations.clone();
        sorted.sort_unstable();
        per_actor.push((
            actor_id.clone(),
            actor_durations.len(),
            mean_ms(&actor_durations),
            percentile(&sorted, 95),
            sorted.last().copied().unwrap_or_default(),
        ));
    }
    assert_eq!(
        financial_durations.len(),
        actor_ids.len() * CALLS_PER_BOT,
        "unexpected agent_financials sample count"
    );

    let mut sorted_fin = financial_durations.clone();
    sorted_fin.sort_unstable();
    let fin_mean = mean_ms(&financial_durations);
    let fin_p50 = percentile(&sorted_fin, 50);
    let fin_p95 = percentile(&sorted_fin, 95);
    let fin_max = sorted_fin.last().copied().unwrap_or_default();
    assert!(fin_mean.is_finite() && fin_mean >= 0.0);
    println!(
        "perf_stage_a_accounting: actor_financials count={} bot_count={} calls_per_bot={CALLS_PER_BOT} non_null_results={non_null_results} mean_ms={fin_mean:.4} p50_ms={:.4} p95_ms={:.4} max_ms={:.4}",
        financial_durations.len(),
        actor_ids.len(),
        to_ms(fin_p50),
        to_ms(fin_p95),
        to_ms(fin_max),
    );

    per_actor.sort_by(|left, right| right.2.total_cmp(&left.2));
    for (rank, (actor_id, count, mean, p95, max)) in per_actor.iter().take(10).enumerate() {
        println!(
            "perf_stage_a_accounting: actor_rank={} actor_id={actor_id} count={count} mean_ms={mean:.4} p95_ms={:.4} max_ms={:.4}",
            rank + 1,
            to_ms(*p95),
            to_ms(*max),
        );
    }

    let refresh_bot_count = actor_ids.len().min(REFRESH_CALLS);
    let mut refresh_durations: Vec<Duration> = Vec::with_capacity(REFRESH_CALLS);
    for call in 0..REFRESH_CALLS {
        let refresh_actor = &actor_ids[call % refresh_bot_count];
        let start = Instant::now();
        let result = black_box(world.refresh_agent_accounting(refresh_actor));
        let elapsed = start.elapsed();
        assert!(
            result.is_some(),
            "refresh_agent_accounting returned None for active bot {refresh_actor} call {call}"
        );
        let elapsed_ms = to_ms(elapsed);
        assert!(
            elapsed_ms.is_finite() && elapsed_ms >= 0.0,
            "invalid refresh duration for {refresh_actor} call {call}: {elapsed_ms}"
        );
        refresh_durations.push(elapsed);
    }
    let mut sorted_refresh = refresh_durations.clone();
    sorted_refresh.sort_unstable();
    let refresh_mean = mean_ms(&refresh_durations);
    let refresh_p50 = percentile(&sorted_refresh, 50);
    let refresh_p95 = percentile(&sorted_refresh, 95);
    let refresh_max = sorted_refresh.last().copied().unwrap_or_default();
    assert!(refresh_mean.is_finite() && refresh_mean >= 0.0);
    println!(
        "perf_stage_a_accounting: refresh_agent_accounting bot_count={refresh_bot_count} count={} mean_ms={refresh_mean:.4} p50_ms={:.4} p95_ms={:.4} max_ms={:.4}",
        refresh_durations.len(),
        to_ms(refresh_p50),
        to_ms(refresh_p95),
        to_ms(refresh_max),
    );

    let bots_count = world.bots.bots.len();
    let active_bots_count = world.bots.active_count();
    let lots_count = world.lots.lots.len();
    let quiet_deals_count = world.quiet.deals.len();
    let wanted_ads_count = world.wanted.ads.len();
    let market_icebergs_count = world.market.icebergs.len();
    let market_orders_count = world.market.orders.len();
    let prediction_markets_count = world.predictions.markets.len();
    let interbank_loans_count = world.credit.interbank.loans.len();
    let inventory_instances_count = world.inventory.instances.len();
    let inventory_stacks_count = world.inventory.stacks.len();
    let rfq_quotes_count = world.rfq.quotes.len();
    assert!(bots_count >= 1, "expected at least one bot in world");
    println!(
        "perf_stage_a_accounting: bots_bots={bots_count} bots_active={active_bots_count} lots_lots={lots_count} quiet_deals={quiet_deals_count} wanted_ads={wanted_ads_count} market_icebergs={market_icebergs_count} market_orders={market_orders_count} predictions_markets={prediction_markets_count} interbank_loans={interbank_loans_count} inventory_instances={inventory_instances_count} inventory_stacks={inventory_stacks_count} rfq_quotes={rfq_quotes_count}"
    );

    let elapsed = overall_start.elapsed();
    println!(
        "perf_stage_a_accounting: total_elapsed_ms={:.3}",
        to_ms(elapsed)
    );
}
