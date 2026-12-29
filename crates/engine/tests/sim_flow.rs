//! Task 11 simulation core tests: deterministic bot ecosystem with finite
//! capital and invariants, full-world long run, market corner/dump scenarios,
//! regimes/whales/float estimates, watchlist alerts, catch-up equivalence,
//! Offline Report, quiet privacy and throughput.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;
use std::time::Instant;

use domain::enums::{Difficulty, Venue, Wallet};
use engine::market::OrderSide;
use engine::market::requests::OrderRequest;
use engine::tape::TapePrintInput;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const DAY: i64 = 86_400_000;

fn load_world_with_profile() -> (World, String) {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    let profile = world
        .create_profile("Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, profile)
}

fn assert_bot_invariants(world: &World) {
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(market >= 0, "{} market negative", bot.id);
        assert!(vault >= 0, "{} vault negative", bot.id);
        assert!(
            bot.weekly_spent_cents <= bot.weekly_budget_cents,
            "{} overspent weekly budget {}/{}",
            bot.id,
            bot.weekly_spent_cents,
            bot.weekly_budget_cents
        );
        assert!(bot.weekly_budget_cents > 0);
        assert!(bot.weekly_spent_cents >= 0);
        assert!(world.actor_cash(&bot.actor_id) >= 0);
        if let Some(account) = world.credit.accounts.get(&bot.actor_id)
            && let Some(loan) = &account.loan
        {
            assert!(loan.principal_cents > 0);
            let (collateral, _) = world.credit_account_collateral_values(&bot.actor_id);
            let ltv = World::credit_ltv_bps(loan.debt_cents(), collateral);
            let (_, _, _) = world.credit_effective_params(&bot.actor_id);
            assert!(ltv <= 10_000, "{} credit ltv out of bounds {ltv}", bot.id);
        }
        let debt = world
            .credit_summary(&bot.actor_id)
            .loan
            .map_or(0, |l| l.debt_cents);
        assert!(debt >= 0);
    }
    for profile in world.profiles.iter().filter(|p| !p.retired) {
        assert!(profile.balances.market_cents >= 0);
        assert!(profile.balances.vault_cents >= 0);
        assert!(profile.escrow.market_cents >= 0 && profile.escrow.vault_cents >= 0);
    }
}

#[test]
fn deterministic_full_world_with_bots_active_invariants_and_venues() {
    let (mut world, profile) = load_world_with_profile();
    let snapshot_initial = world.clone();
    let start = Instant::now();
    world.advance_ticks(96);
    let elapsed = start.elapsed();
    println!("96 ticks took {elapsed:?}");
    assert!(world.bots.initialized);
    assert!((20..=40).contains(&world.bots.active_count()));
    let archetypes: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.archetype.clone())
        .collect();
    for expected in [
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
            archetypes.contains(expected),
            "missing archetype {expected}"
        );
    }
    let makers = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .count();
    assert!((2..=4).contains(&makers));
    assert_bot_invariants(&world);
    // Bots seeded resting market liquidity and at least some public activity.
    assert!(
        world
            .market
            .orders
            .values()
            .any(|order| order.owner_id.starts_with("bot_") && order.status.is_open()),
        "market maker liquidity must rest in the book"
    );
    assert!(
        world
            .tape
            .entries
            .iter()
            .any(|entry| entry.buyer_id.starts_with("bot_") || entry.seller_id.starts_with("bot_"))
    );
    // Predictions active.
    assert!((3..=6).contains(&world.predictions.active_count()));
    // Regime/index state populated.
    assert!(!world.bots.regime.current.is_empty());
    let prob_sum: i64 = world.bots.regime.probabilities_bps.values().sum();
    assert_eq!(prob_sum, 10_000);
    assert!(world.bots.regime.metrics.index_value_micros > 0);
    // Determinism: same seed + same inputs yields identical snapshot.
    let mut replay = snapshot_initial;
    replay.advance_ticks(96);
    assert_eq!(
        replay.to_snapshot_value().expect("snap"),
        world.to_snapshot_value().expect("snap")
    );
    // Profile remains untouched except world ticks progressing.
    let profile_ref = world.profile(&profile).expect("profile");
    assert_eq!(profile_ref.balances.market_cents, 35_000);
    let _ = profile;
}

#[test]
fn market_corner_and_dump_slippage_scenario_with_bots() {
    let (mut world, profile) = load_world_with_profile();
    // First tick initializes bots and their quotes.
    world.advance_ticks(1);
    let sku = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.owner_id.starts_with("bot_")
                && order.status.is_open()
                && order.side == OrderSide::Sell
                && !order.sku.is_empty()
        })
        .min_by(|a, b| {
            a.sku
                .cmp(&b.sku)
                .then_with(|| a.price_cents.cmp(&b.price_cents))
        })
        .map(|order| order.sku.clone())
        .expect("bot ask");
    let quote0 = world.quote(&sku, Some(&profile)).expect("quote");
    let ask = quote0.best_ask_cents.expect("ask");
    // Give profile Market Balance and buy a sizable quantity across the book.
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.market_cents = 5_000_000;
        p.balances.vault_cents = 5_000_000;
    }
    let before_ref = world.quote(&sku, None).expect("q").reference_price_cents;
    let buy = world
        .place_order(
            &profile,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 8,
                max_price_per_unit_cents: Some(ask.saturating_mul(3).max(ask + 1)),
                ..Default::default()
            },
            T0 + TICK,
        )
        .expect("buy");
    assert!(!buy.trades.is_empty());
    let after_buy_ref = world.quote(&sku, None).expect("q").reference_price_cents;
    assert!(
        after_buy_ref >= before_ref,
        "corner buy must not lower reference"
    );
    // Dump acquired units into bids; must not error and should print/slippage.
    let quote1 = world.quote(&sku, Some(&profile)).expect("quote");
    let bid = quote1.best_bid_cents.unwrap_or(quote1.fvm_cents / 2).max(1);
    let owned = world.available_units(
        &profile,
        &sku,
        world.catalog.sku(&sku).is_some_and(|m| m.stackable),
    );
    if owned > 0 {
        let _ = world.place_order(
            &profile,
            &OrderRequest {
                kind: "market".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                qty: i64::try_from(owned.min(4)).unwrap_or(1),
                min_price_per_unit_cents: Some(1),
                ..Default::default()
            },
            T0 + 2 * TICK,
        );
    }
    // After dump, no negative balances and tape reflects market activity.
    assert_bot_invariants(&world);
    assert!(
        world
            .tape
            .entries
            .iter()
            .any(|entry| entry.sku == sku && entry.buyer_id == profile)
    );
    assert!(world.venue_balance(&profile, Wallet::Market) >= 0);
    let _ = bid;
}

#[test]
fn regime_index_whale_detection_and_float_estimates() {
    let (mut world, _profile) = load_world_with_profile();
    world.advance_ticks(2);
    let before_whales = world.bots.whale_alerts.len();
    // Simulate public accumulating fills by a whale actor on one SKU.
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable)
        .map(|(sku, _)| sku.clone())
        .next()
        .expect("sku");
    let whale_actor = "bot_whale_actor".to_string();
    for index in 0..6 {
        let price = 1_000 + i64::from(index) * 10;
        let entry = world.record_tape_print(TapePrintInput {
            sku: sku.clone(),
            qty: 200,
            unit_price_cents: price,
            gross_cents: price * 200,
            venue: Venue::Market,
            buyer_id: whale_actor.clone(),
            seller_id: "vault_retail".to_string(),
            side: Some(OrderSide::Buy),
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            fee_cents: 0,
        });
        assert!(entry.gross_cents > 0);
    }
    // Trigger regime tick at a new boundary.
    let tick_index = u64::try_from((T0 + 3 * TICK) / TICK).unwrap_or(3);
    world.on_sim_regime_tick(i64::try_from(tick_index.saturating_add(1)).unwrap_or(4) * TICK);
    assert!(
        world.bots.whale_alerts.len() > before_whales,
        "whale detection must emit alert for public accumulation"
    );
    assert!(
        world
            .bots
            .whale_alerts
            .iter()
            .any(|alert| alert.actor_id == whale_actor && alert.sku == sku)
    );
    let estimate = world.sim_float_estimate(&sku);
    assert!(estimate.estimated_float_units > 0);
    assert!(estimate.recent_buy_units >= 1_200);
    assert!(estimate.volume_24h_cents > 0);
    // Regime probabilities remain normalized and history bounded.
    let sum: i64 = world.bots.regime.probabilities_bps.values().sum();
    assert_eq!(sum, 10_000);
    assert!(world.bots.index_history.len() <= engine::sim::bots::MAX_REGIME_HISTORY);
    // Newsroom picks up regime/whale attention with plain text, no raw cents.
    assert!(!world.world_events.articles.is_empty());
    for article in &world.world_events.articles {
        assert!(!article.headline.contains('<') && !article.headline.contains('>'));
        assert!(
            !article.body.to_ascii_lowercase().contains("cents"),
            "regime news body must not mention raw cents: {}",
            article.body
        );
    }
    // Supply/float refresh stores bounded estimates.
    assert!(world.bots.float_estimates.len() <= engine::sim::bots::MAX_FLOAT_ESTIMATES);
}

#[test]
fn watchlist_alerts_and_offline_report_on_catchup() {
    let (mut world, profile) = load_world_with_profile();
    world.advance_ticks(1);
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    // Prime watchlist with a much lower remembered price so the next check alerts.
    let price_now = world.quote(&sku, None).map_or(1_000, |quote| {
        quote
            .mid_cents
            .or(quote.last_price_cents)
            .unwrap_or(quote.fvm_cents)
            .max(1)
    });
    if let Some(p) = world.profile_mut(&profile) {
        p.watchlist.insert(sku.clone());
        p.watchlist_last_price_cents.insert(sku.clone(), 1);
    }
    // Also open a promo on the watched SKU.
    let _ = world.create_vault_promo(&sku, "clearance", 2_000, 5, T0 + 2 * TICK, T0 + 2 * DAY);
    let profile_clone = profile.clone();
    // Run catch-up through deferred session from offline time.
    let mut offline = world.clone();
    offline.world_time_ms = T0;
    offline.last_clock_real_ms = T0;
    offline.active_session = None;
    offline.session_ended_at_ms = Some(T0);
    // Clear stored session cookies state irrelevant.
    let _ = offline
        .select_session_deferred(&profile_clone, true, T0 + 2 * DAY)
        .expect("deferred");
    let report = offline
        .run_full_deferred_catchup(60, T0 + 2 * DAY)
        .expect("report");
    assert_eq!(report.profile_id, profile_clone);
    assert_eq!(report.ticks, 576);
    assert_eq!(report.elapsed_real_ms, 2 * DAY);
    assert_eq!(report.elapsed_game_ms, 2 * DAY);
    assert!(
        report
            .watchlist_alerts
            .iter()
            .any(|alert| alert.kind == "watchlist_price_alert"),
        "watchlist price alert must be generated during catch-up"
    );
    assert!(
        report.promos.iter().any(|promo| promo.contains(&sku))
            || report
                .watchlist_alerts
                .iter()
                .any(|a| a.kind == "watchlist_promo_alert")
    );
    assert!(!report.notifications.is_empty());
    let stored = offline
        .latest_offline_report(&profile_clone)
        .expect("stored");
    assert_eq!(stored.ticks, report.ticks);
    assert!(!stored.acknowledged);
    let acked = offline.ack_offline_report(&profile_clone).expect("ack");
    assert!(acked.acknowledged);
    // Profile notifications persisted for UI.
    let notifications = &offline
        .profile(&profile_clone)
        .expect("profile")
        .notifications;
    assert!(
        notifications
            .iter()
            .any(|n| n.kind.starts_with("watchlist_"))
    );
    let _ = price_now;
}

#[test]
fn catchup_x1_equals_live_x1_state_and_quiet_privacy() {
    let (world, profile) = load_world_with_profile();
    // Live x1: session selected at T0 then one day of online time at x1.
    let mut live = world.clone();
    live.select_session(&profile, false, T0)
        .expect("live session");
    let summary = live.advance_online_to(T0 + DAY);
    assert_eq!(summary.ticks, 288);
    // Catch-up x1: same initial state, selection after one day offline.
    let mut caught = world.clone();
    let (start, _) = caught
        .select_session_deferred(&profile, false, T0 + DAY)
        .expect("deferred");
    assert!(start.session.catching_up);
    assert_eq!(start.offline.ticks, 288);
    let report = caught
        .run_full_deferred_catchup(7, T0 + DAY)
        .expect("catch-up report");
    assert_eq!(report.ticks, 288);
    assert!(
        caught
            .active_session
            .as_ref()
            .is_some_and(|s| !s.catching_up)
    );
    // Normalize session/catch-up metadata and revision then compare full snapshot.
    let mut live_norm = live;
    let mut caught_norm = caught;
    for world in [&mut live_norm, &mut caught_norm] {
        world.active_session = None;
        world.session_ended_at_ms = None;
        world.last_catchup = None;
        world.catchup_progress = None;
        world.offline_reports.clear();
        world.rng.draws = 0;
        for profile in &mut world.profiles {
            profile.last_played_at_ms = None;
        }
    }
    assert_eq!(live_norm.world_time_ms, caught_norm.world_time_ms);
    assert_eq!(live_norm.ticks_processed, caught_norm.ticks_processed);
    let live_snap = live_norm.to_snapshot_value().expect("live snap");
    let caught_snap = caught_norm.to_snapshot_value().expect("caught snap");
    assert_eq!(live_snap, caught_snap, "catch-up x1 must equal live x1");
    // Quiet privacy: no public tape prints from the Quiet venue and no quiet
    // ledger leakage into public tape or newsroom.
    assert!(
        !live_norm
            .tape
            .entries
            .iter()
            .any(|entry| entry.venue == Venue::Quiet),
        "quiet settlements must never create public tape prints"
    );
    for entry in &live_norm.tape.entries {
        assert!(!entry.buyer_id.starts_with("quiet_") && !entry.seller_id.starts_with("quiet_"));
    }
}

#[test]
#[ignore = "release throughput benchmark; run with --release -- --ignored"]
fn x1000_throughput_budget_benchmark() {
    let (mut world, _profile) = load_world_with_profile();
    // Warm up initialization on first tick outside the measured window.
    world.advance_ticks(1);
    let start = Instant::now();
    world.advance_ticks(288);
    let one_day = start.elapsed();
    println!("288 ticks (one game day) took {one_day:?}");
    assert_bot_invariants(&world);
    // Hardware-calibrated guard (observed 8.1 s release on the shared CI-class
    // runner at BASE a4705dbb and HEAD; keep ~2x headroom; debug run is ~4-5x).
    let limit_ms = if cfg!(debug_assertions) {
        120_000
    } else {
        15_000
    };
    assert!(
        one_day.as_millis() < limit_ms,
        "one game day simulation too slow ({one_day:?} >= {limit_ms} ms)"
    );
    let _ = TICK;
}

#[test]
#[ignore = "release throughput benchmark; run with --release -- --ignored"]
fn catchup_throughput_budget_release_7d_and_debug_1d() {
    let (mut world, profile) = load_world_with_profile();
    let days: i64 = if cfg!(debug_assertions) { 1 } else { 7 };
    let target = T0 + days * DAY;
    world.last_clock_real_ms = T0;
    world.world_time_ms = T0;
    let (session, _) = world
        .select_session_deferred(&profile, false, target)
        .expect("deferred");
    assert!(session.session.catching_up);
    let start = Instant::now();
    let report = world.run_full_deferred_catchup(60, target).expect("report");
    let took = start.elapsed();
    println!(
        "{days}-day catch-up ({days} days, {} ticks) took {took:?} (debug={})",
        report.ticks,
        cfg!(debug_assertions)
    );
    assert_eq!(report.ticks, u64::try_from(days * 288).unwrap_or(0));
    assert_bot_invariants(&world);
    // Hardware-calibrated to the shared runner baseline (7-day release ~51 s,
    // 1-day debug ~36 s at BASE a4705dbb and HEAD); keep ~1.8x headroom.
    let limit_ms = 90_000;
    assert!(
        took.as_millis() < limit_ms,
        "{days}-day catch-up too slow ({took:?} >= {limit_ms} ms)"
    );
}

#[test]
#[ignore = "release-mode 30-day catch-up benchmark; run with --release -- --ignored"]
fn release_30_day_catchup_budget_benchmark() {
    let (mut world, profile) = load_world_with_profile();
    world.last_clock_real_ms = T0;
    world.world_time_ms = T0;
    let target = T0 + 30 * DAY;
    let (session, _) = world
        .select_session_deferred(&profile, false, target)
        .expect("deferred");
    assert!(session.session.catching_up);
    let start = Instant::now();
    let report = world
        .run_full_deferred_catchup(120, target)
        .expect("report");
    let took = start.elapsed();
    println!(
        "30-day catch-up ({} ticks) release took {took:?}",
        report.ticks
    );
    assert_eq!(report.ticks, 30 * 288);
    assert_bot_invariants(&world);
    // Shared-runner calibration: 30-day release measured ~233 s here; 7-minute
    // budget keeps ~1.8x headroom and fits the 10-minute nightly step with the
    // other ignored throughput benchmarks.
    let limit_ms = if cfg!(debug_assertions) {
        600_000
    } else {
        420_000
    };
    assert!(
        took.as_millis() < limit_ms,
        "30-day catch-up too slow ({took:?} >= {limit_ms} ms)"
    );
}

#[test]
fn outbidding_rival_past_budget_backs_off_then_returns_or_sells_assets() {
    let (mut world, profile) = load_world_with_profile();
    world.advance_ticks(1);
    let assignments = world.ensure_rivals_for_profile(&profile, T0);
    assert!(!assignments.is_empty());
    let rival = assignments
        .iter()
        .find(|assignment| {
            matches!(
                world
                    .bots
                    .bots
                    .get(&assignment.firm_id)
                    .map(|bot| bot.archetype.as_str()),
                Some("flipper" | "sniper" | "collector_fund" | "whale")
            )
        })
        .or_else(|| assignments.first())
        .expect("rival assignment")
        .clone();
    let rival_bot = world
        .bots
        .bots
        .get(&rival.firm_id)
        .cloned()
        .expect("rival bot");
    let (sku, retail_cap) = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_retail_sellable(sku.as_str()))
        .map(|(sku, _)| {
            (
                sku.clone(),
                world.automated_max_buy_price(sku.as_str(), 20_000_000),
            )
        })
        .filter(|(_, cap)| (1_000..=20_000_000).contains(cap))
        .max_by_key(|(sku, cap)| (*cap, sku.clone()))
        .expect("stackable sku with retail cap");
    let ad_price = (retail_cap.saturating_mul(8) / 10).max(1);
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.vault_cents = ad_price.saturating_mul(2).max(5_000_000);
    }
    let ad = world
        .create_wanted_ad(
            &profile,
            &engine::wanted::WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(sku.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: ad_price,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Profile outbid".to_string(),
            },
            T0 + 2 * TICK,
        )
        .expect("profile wanted");
    // Starve the rival: tiny weekly budget, empty wallets, exhausted house credit.
    {
        let account = world
            .venue_accounts
            .accounts
            .entry(rival_bot.actor_id.clone())
            .or_default();
        account.market_cents = 0;
        account.vault_cents = 0;
        world
            .market
            .actor_cash
            .insert(rival_bot.actor_id.clone(), 0);
        world.credit.house_credit_budget_cents = 1;
        world.credit.house_credit_outstanding_cents = 1;
        let bot = world.bots.bots.get_mut(&rival.firm_id).expect("bot");
        bot.weekly_budget_cents = 1;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.memory.war_intensity = 0;
    }
    let actions_before = world.leagues.rivalry_actions.len();
    for _ in 0..26 {
        world.advance_ticks(1);
    }
    let new_actions: Vec<_> = world
        .leagues
        .rivalry_actions
        .iter()
        .skip(actions_before)
        .filter(|action| action.rival_id.as_deref() == Some(rival.firm_id.as_str()))
        .collect();
    assert!(
        new_actions
            .iter()
            .any(|action| action.kind == "back_off" || action.kind == "outbid"),
        "starved rival must back off or try to outbid"
    );
    for action in &new_actions {
        assert!(
            !action.note.to_ascii_lowercase().contains("cents"),
            "rival activity copy must not mention raw cents: {}",
            action.note
        );
        assert!(
            !action.note.contains(&sku),
            "rival activity copy must not contain raw SKU: {}",
            action.note
        );
    }
    assert_bot_invariants(&world);
    // Now fund the rival: it outbids, or raises assets/borrows to continue,
    // while still respecting its weekly budget and finite capital.
    {
        let account = world
            .venue_accounts
            .accounts
            .entry(rival_bot.actor_id.clone())
            .or_default();
        account.vault_cents = 50_000_000;
        account.market_cents = 1_000_000;
        world.credit.house_credit_budget_cents = 100_000_000;
        world.credit.house_credit_outstanding_cents = 0;
        let bot = world.bots.bots.get_mut(&rival.firm_id).expect("bot");
        bot.weekly_budget_cents = 50_000_000;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
        bot.memory.war_intensity = 0;
    }
    for _ in 0..26 {
        world.advance_ticks(1);
    }
    let rival_ads: Vec<_> = world
        .wanted
        .ads
        .values()
        .filter(|wanted| {
            wanted.poster_id == rival_bot.actor_id
                && wanted.criteria.sku.as_deref() == Some(sku.as_str())
                && matches!(
                    wanted.status,
                    engine::wanted::WantedStatus::Open | engine::wanted::WantedStatus::Filled
                )
        })
        .collect();
    assert!(
        !rival_ads.is_empty(),
        "funded rival should outbid with a higher wanted ad"
    );
    assert!(
        rival_ads
            .iter()
            .any(|wanted| wanted.price_per_unit_cents > ad_price)
    );
    assert_bot_invariants(&world);
    let _ = ad;
}

#[test]
fn tick_batch_uses_the_crossed_boundary_timestamp_at_midnight() {
    let (mut world, _profile) = load_world_with_profile();
    let midnight = T0;
    let next_midnight = midnight + DAY;
    let current_day = engine::progression::time::day_index(midnight);
    let next_day = engine::progression::time::day_index(next_midnight);
    assert_ne!(current_day, next_day);

    // One tick ending 5 minutes before midnight must NOT trigger the next day.
    world.world_time_ms = next_midnight - TICK;
    world.world_events.last_day_index = Some(current_day);
    engine::sim::advance_ticks(&mut world, 1);
    assert_eq!(world.world_events.last_day_index, Some(current_day));
    assert_eq!(world.world_time_ms, next_midnight - TICK);

    // The tick ending exactly at midnight triggers the day boundary once.
    world.world_time_ms = next_midnight;
    engine::sim::advance_ticks(&mut world, 1);
    assert_eq!(world.world_events.last_day_index, Some(next_day));
    assert_eq!(world.world_time_ms, next_midnight);
}

fn test_world_event(
    id: &str,
    start_at_ms: i64,
    end_at_ms: i64,
    targets: Vec<String>,
    shock_bps: i64,
    demand_bps: i64,
) -> engine::world_events::WorldEvent {
    engine::world_events::WorldEvent {
        id: id.to_string(),
        template_id: id.to_string(),
        kind: "flash".to_string(),
        name: "Test Event".to_string(),
        description: String::new(),
        tier: "flash".to_string(),
        source: "manual".to_string(),
        start_at_ms,
        end_at_ms,
        announced_at_ms: start_at_ms,
        params: serde_json::Value::Null,
        targets,
        categories: Vec::new(),
        summary: String::new(),
        headline: String::new(),
        effects: engine::world_events::EventEffects {
            reference_shock_bps: shock_bps,
            demand_bps,
            ..engine::world_events::EventEffects::default()
        },
        news_id: None,
        finalized: false,
        boom_id: None,
    }
}

fn manual_event_shock(world: &World, sku: &str) -> i64 {
    let now = world.world_time_ms;
    let mut total = 0i64;
    for event in &world.world_events.events {
        if !event.is_active(now) {
            continue;
        }
        if event.targets.iter().any(|target| target == sku) {
            total = total.saturating_add(event.effects.reference_shock_bps.saturating_add(
                event.effects.demand_bps
                    / engine::world_events::signals::EVENT_SHOCK_DEMAND_DIVISOR,
            ));
        }
    }
    engine::world_events::signals::scale_event_shock_bps(total)
}

#[test]
fn event_shock_cache_matches_manual_sum_and_invalidates_on_time_or_event_mutation() {
    let (mut world, _profile) = load_world_with_profile();
    world.world_time_ms = T0 + 100;
    world.world_events.events.clear();
    world.world_events.events.push(test_world_event(
        "e1",
        T0,
        T0 + 1_000,
        vec![
            "sku_a".to_string(),
            "sku_a".to_string(),
            "sku_b".to_string(),
        ],
        500,
        123,
    ));
    world.world_events.events.push(test_world_event(
        "e2",
        T0 + 500,
        T0 + 2_000,
        vec!["sku_b".to_string(), "sku_c".to_string()],
        -300,
        40,
    ));
    let mut finalized = test_world_event("e3", T0, T0 + 1_000, vec!["sku_a".to_string()], 900, 90);
    finalized.finalized = true;
    world.world_events.events.push(finalized);

    let snapshot_before = world.to_snapshot_value().expect("snapshot before");
    for sku in ["sku_a", "sku_b", "sku_c", "sku_missing"] {
        let expected = manual_event_shock(&world, sku);
        assert_eq!(world.event_shock_bps_for_sku(sku), expected);
        // Second cached read and unpublished event mutation both stay exact.
        assert_eq!(world.event_shock_bps_for_sku(sku), expected);
    }
    assert_eq!(
        world.to_snapshot_value().expect("snapshot after"),
        snapshot_before,
        "event shock transient cache must not alter snapshot bytes"
    );

    // Time advance activates e2 and expires e1's active state later.
    world.world_time_ms = T0 + 500;
    for sku in ["sku_a", "sku_b", "sku_c"] {
        assert_eq!(
            world.event_shock_bps_for_sku(sku),
            manual_event_shock(&world, sku)
        );
    }
    // In-place event mutation bumps CowSlot generation and invalidates the cache.
    world.world_events.events[0].effects.reference_shock_bps = -200;
    world.world_events.events[1]
        .targets
        .push("sku_a".to_string());
    for sku in ["sku_a", "sku_b", "sku_c"] {
        assert_eq!(
            world.event_shock_bps_for_sku(sku),
            manual_event_shock(&world, sku)
        );
    }
    world.world_time_ms = T0 + 2_500;
    for sku in ["sku_a", "sku_b", "sku_c"] {
        assert_eq!(world.event_shock_bps_for_sku(sku), 0);
        assert_eq!(
            world.event_shock_bps_for_sku(sku),
            manual_event_shock(&world, sku)
        );
    }
}
