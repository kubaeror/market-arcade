//! Faza 4 immersion tests: autonomous daily scheduler cadence, new event
//! channels, price target alerts, streak + daily recap, auction/offer
//! notifications and legacy hydration backfills.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{ContactId, Difficulty, ObjectiveKind};
use engine::exchange::{ExchangeOfferRequest, OfferInitiator, OfferStatus};
use engine::lots::{CreateAuctionRequest, LotKind};
use engine::progression::events::ProgressEvent;
use engine::progression::time::{DAY_MS, day_index};
use engine::venues::StackLine;
use engine::world::{World, initialize_new_world};
use engine::world_events::calendar::DIRECTOR_SLOT_MS;
use std::collections::BTreeSet;

const T0: i64 = 7 * DAY_MS * 1000;
const TICK: i64 = 300_000;

fn new_world_at(now_ms: i64, seed: u64) -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, seed, now_ms).expect("world")
}

fn new_world() -> World {
    new_world_at(T0, 730)
}

fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

#[test]
fn new_event_templates_have_real_channels_and_bounded_scheduling() {
    let mut world = new_world();
    let content = world.world_events.content.clone();
    assert!(content.flash("evt_armory_drop").is_some());
    assert!(content.flash("evt_vault_flash_sale").is_some());
    assert!(content.boom_by_kind("charm_agent_boom").is_some());
    assert!(content.boom_by_kind("rifle_meta_boom").is_some());
    assert!(content.promo_campaign_by_kind("seasonal_cheer").is_some());
    assert!(content.promo_campaign_by_kind("case_opening").is_some());
    assert!(
        content
            .promo_campaign_by_kind("collector_carousel")
            .is_some()
    );
    assert!(content.promo_campaign_by_kind("anniversary_sale").is_some());

    let armory = world
        .trigger_event_template("evt_armory_drop", "test", T0)
        .expect("armory drop");
    assert_eq!(armory.kind, "armory_drop");
    assert!(armory.effects.attention_bps > 0);
    assert!(world.world_events.has_active_flag("armory_drop", T0));
    assert!(armory.end_at_ms > armory.start_at_ms);

    let sale = world
        .trigger_event_template("evt_vault_flash_sale", "test", T0)
        .expect("vault flash sale");
    assert_eq!(sale.kind, "vault_flash_sale");
    assert!(!sale.effects.promo_ids.is_empty());
    assert!(!sale.targets.is_empty());
    for promo_id in &sale.effects.promo_ids {
        let promo = world
            .vault
            .promos
            .iter()
            .find(|promo| promo.id == *promo_id)
            .expect("promo created");
        assert!(promo.discount_bps > 0 && promo.discount_bps < 10_000);
        assert!(promo.is_active(T0));
    }

    let charm = world
        .trigger_event_template("charm_agent_boom", "test", world.world_time_ms)
        .expect("charm boom");
    assert_eq!(charm.kind, "charm_agent_boom");
    assert!(charm.boom_id.is_some());
    assert!(
        world
            .world_events
            .has_active_flag("charm_agent_boom", world.world_time_ms)
    );
}

fn simulate_days(seed: u64, days: u64) -> (World, Vec<(String, String, i64, i64)>) {
    let mut world = new_world_at(T0, seed);
    for day in 0..days {
        let now = T0 + i64::try_from(day).unwrap_or(0) * DAY_MS + DAY_MS / 2;
        world.world_time_ms = now;
        world.on_world_events_tick(now);
        // Idempotent repeat at the same timestamp adds no duplicate events.
        let before = world.world_events.events.len();
        world.on_world_events_tick(now);
        assert_eq!(world.world_events.events.len(), before);
        let active_flash: Vec<&engine::world_events::WorldEvent> = world
            .world_events
            .events
            .iter()
            .filter(|event| event.tier == "flash" && event.is_active(now))
            .collect();
        let active_macro: Vec<&engine::world_events::WorldEvent> = world
            .world_events
            .events
            .iter()
            .filter(|event| event.tier == "macro" && event.is_active(now))
            .collect();
        assert!(active_flash.len() <= 3, "flash cap exceeded");
        assert!(active_macro.len() <= 2, "macro cap exceeded");
        let flash_kinds: BTreeSet<&str> = active_flash.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(flash_kinds.len(), active_flash.len());
        let macro_kinds: BTreeSet<&str> = active_macro.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(macro_kinds.len(), active_macro.len());
    }
    let events = world
        .world_events
        .events
        .iter()
        .filter(|event| event.tier == "flash" || event.tier == "macro")
        .map(|event| {
            (
                event.template_id.clone(),
                event.kind.clone(),
                event.start_at_ms,
                event.end_at_ms,
            )
        })
        .collect();
    (world, events)
}

#[test]
fn autonomous_scheduler_is_lively_every_game_day_and_deterministic() {
    let (world, events_a) = simulate_days(4242, 24);
    let (_world_b, events_b) = simulate_days(4242, 24);
    assert_eq!(events_a, events_b, "scheduler must be deterministic");
    for day in 0..24u64 {
        let day_start = T0 + i64::try_from(day).unwrap_or(0) * DAY_MS;
        let day_end = day_start + DAY_MS;
        let started_today = world.world_events.events.iter().any(|event| {
            matches!(event.tier.as_str(), "flash" | "macro" | "boom")
                && event.start_at_ms >= day_start
                && event.start_at_ms < day_end
        });
        assert!(
            started_today,
            "game day {day} had no autonomous event/boom activity"
        );
    }
    let flash_or_macro_days: BTreeSet<i64> = events_a
        .iter()
        .map(|(_, _, start, _)| start.div_euclid(DAY_MS))
        .collect();
    assert!(
        flash_or_macro_days.len() >= 20,
        "expected at least one flash/macro policy on almost every day, got {} days",
        flash_or_macro_days.len()
    );
    // A tiny number of days can be skipped only when active caps are already
    // saturated with long-running events; those days stay lively via active
    // content plus the 6h boom cadence.
    assert!(
        events_a.len() >= 20,
        "expected sustained autonomous activity, got {}",
        events_a.len()
    );
}

#[test]
fn scheduler_catchup_after_restart_matches_continuous_run() {
    let (world, _) = simulate_days(9001, 8);
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut resumed = World::from_snapshot_value(snapshot).expect("decode");
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    resumed
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate decoded snapshot");
    for day in 8..16u64 {
        let now = T0 + i64::try_from(day).unwrap_or(0) * DAY_MS + DAY_MS / 2;
        resumed.world_time_ms = now;
        resumed.on_world_events_tick(now);
    }
    let (_continuous, expected) = simulate_days(9001, 16);
    let after_resume: Vec<(String, String, i64, i64)> = resumed
        .world_events
        .events
        .iter()
        .filter(|event| event.tier == "flash" || event.tier == "macro")
        .map(|event| {
            (
                event.template_id.clone(),
                event.kind.clone(),
                event.start_at_ms,
                event.end_at_ms,
            )
        })
        .collect();
    // Booms can include extra runtime fields depending on snapshot timing;
    // flash/macro sequence must match continuous execution.
    assert_eq!(after_resume, expected);
}

#[test]
fn price_target_alerts_fire_once_rearm_and_validate() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alert Alice");
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    // Validation: unknown SKU, empty thresholds, inverted thresholds.
    assert!(matches!(
        world.set_price_alert(&alice, "missing-sku", Some(100), None),
        Err(engine::WorldError::InvalidSku(_))
    ));
    assert!(matches!(
        world.set_price_alert(&alice, &sku, None, None),
        Err(engine::WorldError::InvalidPrice(_))
    ));
    assert!(matches!(
        world.set_price_alert(&alice, &sku, Some(100), Some(200)),
        Err(engine::WorldError::InvalidPrice(_))
    ));
    let price_now = world.quote(&sku, None).map_or(1_000, |quote| {
        quote
            .mid_cents
            .or(quote.last_price_cents)
            .unwrap_or(quote.fvm_cents)
            .max(1)
    });
    let alert = world
        .set_price_alert(&alice, &sku, None, Some(price_now + 500))
        .expect("alert set");
    assert_eq!(alert.below_cents, Some(price_now + 500));
    assert!(
        world
            .profile(&alice)
            .expect("profile")
            .watchlist
            .contains(&sku),
        "setting a price alert watches the SKU"
    );
    assert_eq!(world.profile_price_alerts(&alice).expect("alerts").len(), 1);
    assert!(
        !world
            .profile(&alice)
            .expect("p")
            .notifications
            .iter()
            .any(|n| n.kind == "watchlist_target_alert")
    );
    let tick_end = (world.world_time_ms / TICK + 1) * TICK;
    world.on_sim_watchlist_tick(tick_end);
    let count_after_first = world
        .profile(&alice)
        .expect("p")
        .notifications
        .iter()
        .filter(|note| note.kind == "watchlist_target_alert")
        .count();
    assert_eq!(count_after_first, 1);
    let message = world
        .profile(&alice)
        .expect("p")
        .notifications
        .iter()
        .find(|note| note.kind == "watchlist_target_alert")
        .expect("notification")
        .message
        .clone();
    assert!(message.contains("fell to") && message.contains("target"));
    // Same tick and later ticks without a new crossing stay idempotent.
    world.on_sim_watchlist_tick(tick_end);
    world.on_sim_watchlist_tick(tick_end + TICK);
    assert_eq!(
        world
            .profile(&alice)
            .expect("p")
            .notifications
            .iter()
            .filter(|note| note.kind == "watchlist_target_alert")
            .count(),
        1
    );
    // Re-arm: price moving back above the threshold resets the latch.
    if let Some(rule) = world
        .profile_mut(&alice)
        .expect("p")
        .price_alerts
        .get_mut(&sku)
    {
        rule.below_cents = Some(1);
        rule.below_triggered = false;
    }
    world.on_sim_watchlist_tick(tick_end + 2 * TICK);
    assert_eq!(
        world
            .profile(&alice)
            .expect("p")
            .notifications
            .iter()
            .filter(|note| note.kind == "watchlist_target_alert")
            .count(),
        1,
        "price above threshold must not fire a below alert"
    );
    if let Some(rule) = world
        .profile_mut(&alice)
        .expect("p")
        .price_alerts
        .get_mut(&sku)
    {
        rule.below_cents = Some(price_now + 500);
    }
    world.on_sim_watchlist_tick(tick_end + 3 * TICK);
    let count = world
        .profile(&alice)
        .expect("p")
        .notifications
        .iter()
        .filter(|note| note.kind == "watchlist_target_alert")
        .count();
    assert_eq!(count, 2, "re-armed crossing fires a new alert");
    // Above threshold fires too.
    assert!(world.set_price_alert(&alice, &sku, Some(1), None).is_ok());
    world.on_sim_watchlist_tick(tick_end + 4 * TICK);
    let above_message = world
        .profile(&alice)
        .expect("p")
        .notifications
        .iter()
        .rev()
        .find(|note| note.kind == "watchlist_target_alert")
        .expect("above notification")
        .message
        .clone();
    assert!(above_message.contains("rose to"));
    let remaining = world
        .remove_price_alert(&alice, &sku)
        .expect("remove alert");
    assert!(remaining.is_empty());
}

#[test]
fn daily_streak_titles_and_daily_recap_are_bounded_and_cosmetic() {
    let mut world = new_world();
    let alice = profile(&mut world, "Streak Alice");
    // Tick-driven check-in: select on day 0, tick, re-select same day, tick:
    // one check-in only and the first-ever check-in is silent.
    world.select_session(&alice, true, T0).expect("session");
    world.world_time_ms = T0 + TICK;
    world.on_world_events_tick(T0 + TICK);
    world.leave_session(None, T0 + 1_000).expect("leave");
    world
        .select_session(&alice, true, T0 + 2_000)
        .expect("again");
    world.world_time_ms = T0 + 2 * TICK;
    world.on_world_events_tick(T0 + 2 * TICK);
    let profile_state = world.profile(&alice).expect("profile");
    assert_eq!(profile_state.login_streak_days, 1);
    assert_eq!(profile_state.best_login_streak_days, 1);
    assert_eq!(
        profile_state
            .notifications
            .iter()
            .filter(|note| note.kind == "daily_streak")
            .count(),
        0,
        "first-ever check-in sets up the streak silently"
    );
    world.leave_session(None, T0 + 3_000).expect("leave");
    // Next day continues the streak.
    let day1 = T0 + DAY_MS;
    world.world_time_ms = day1;
    world.last_clock_real_ms = day1;
    world
        .select_session(&alice, true, day1 + 1_000)
        .expect("day 2");
    world.world_time_ms = day1 + TICK;
    world.on_world_events_tick(day1 + TICK);
    assert_eq!(world.profile(&alice).expect("p").login_streak_days, 2);
    world.leave_session(None, day1 + 2_000).expect("leave2");
    // Jump two days: streak resets to 1.
    let day4 = T0 + 4 * DAY_MS;
    world.world_time_ms = day4;
    world.last_clock_real_ms = day4;
    world
        .select_session(&alice, true, day4 + 1_000)
        .expect("day4");
    world.world_time_ms = day4 + TICK;
    world.on_world_events_tick(day4 + TICK);
    assert_eq!(world.profile(&alice).expect("p").login_streak_days, 1);
    world.leave_session(None, day4 + 2_000).expect("leave4");
    // Simulate a six-day streak so the next check-in awards the weekly title.
    if let Some(profile) = world.profile_mut(&alice) {
        profile.login_streak_days = 6;
        profile.last_login_day = Some(day_index(day4));
    }
    let day5 = T0 + 5 * DAY_MS;
    world.world_time_ms = day5;
    world.last_clock_real_ms = day5;
    world
        .select_session(&alice, true, day5 + 1_000)
        .expect("day5");
    world.world_time_ms = day5 + TICK;
    world.on_world_events_tick(day5 + TICK);
    let profile_state = world.profile(&alice).expect("p");
    assert_eq!(profile_state.login_streak_days, 7);
    assert!(
        profile_state
            .titles
            .iter()
            .any(|t| t == "title_streak_week")
    );
    assert_eq!(
        profile_state
            .notifications
            .iter()
            .filter(|note| note.kind == "daily_streak")
            .count(),
        3,
        "returning check-ins notify once per new game day"
    );
    // No free cash is minted by check-ins beyond the starting balances.
    assert_eq!(
        profile_state.balances.market_cents, 35_000,
        "daily streak must not be a money printer"
    );

    // Daily recap card generated at day boundary and bounded.
    let mut recap_world = new_world();
    let _ = profile(&mut recap_world, "Recap Bob");
    for day in 0..18i64 {
        let now = T0 + day * DAY_MS;
        recap_world.world_time_ms = now;
        recap_world.news_on_day_boundary(now);
    }
    let recaps = recap_world.daily_recaps();
    assert!(!recaps.is_empty());
    assert!(recaps.len() <= 14);
    let last = recaps.last().expect("recap");
    assert!(last.headline.contains("recap"));
    assert!(last.index_value_micros > 0);
    assert!(last.world_time_ms > 0);
    // Idempotent for the same day.
    let last_day = last.day_index;
    recap_world.record_daily_recap(T0 + 17 * DAY_MS);
    assert_eq!(
        recap_world
            .daily_recaps()
            .iter()
            .filter(|recap| recap.day_index == last_day)
            .count(),
        1
    );
}

#[test]
fn daily_boundary_mover_articles_and_recap_use_stable_tiebreaks() {
    fn configure_movers(world: &mut World, changes_cents: [i64; 3]) -> Vec<String> {
        let skus: Vec<String> = world.catalog.skus.keys().take(3).cloned().collect();
        assert_eq!(skus.len(), 3);
        for state in world.market.skus.values_mut() {
            state.daily_candles.clear();
            state.seed_price_cents = 10_000;
            state.fvm_cents = 10_000;
        }
        for (sku, change) in skus.iter().zip(changes_cents) {
            let state = world.market.ensure_state(sku).expect("market state");
            state.daily_candles.clear();
            state.seed_price_cents = 10_000;
            state.fvm_cents = 10_000 + change;
        }
        skus
    }

    let now = T0 + DAY_MS;
    let mut world = new_world();
    world.world_time_ms = now;
    let skus = configure_movers(&mut world, [300, -300, 100]);
    world.news_on_day_boundary(now);
    let mover_articles: Vec<_> = world
        .world_events
        .articles
        .iter()
        .filter(|article| article.section.as_deref() == Some("movers"))
        .collect();
    assert_eq!(mover_articles.len(), 2);
    assert_eq!(mover_articles[0].related_skus, vec![skus[0].clone()]);
    assert_eq!(mover_articles[1].related_skus, vec![skus[1].clone()]);
    assert_eq!(mover_articles[0].world_time_ms, now);
    assert_eq!(mover_articles[1].world_time_ms, now + 1);
    let recap = world.daily_recaps().pop().expect("recap");
    assert_eq!(recap.top_mover_sku.as_deref(), Some(skus[0].as_str()));
    assert_eq!(recap.top_mover_change_bps, 300);

    // Larger absolute move leads, with sku-ascending tie-break and signed bps.
    let now = T0 + 2 * DAY_MS;
    let mut world = new_world();
    world.world_time_ms = now;
    let skus = configure_movers(&mut world, [250, -400, 400]);
    world.news_on_day_boundary(now);
    let mover_articles: Vec<_> = world
        .world_events
        .articles
        .iter()
        .filter(|article| article.section.as_deref() == Some("movers"))
        .collect();
    assert_eq!(mover_articles.len(), 2);
    assert_eq!(mover_articles[0].related_skus, vec![skus[1].clone()]);
    assert_eq!(mover_articles[1].related_skus, vec![skus[2].clone()]);
    let recap = world.daily_recaps().pop().expect("recap");
    assert_eq!(recap.top_mover_sku.as_deref(), Some(skus[1].as_str()));
    assert_eq!(recap.top_mover_change_bps, -400);
}

#[test]
fn auction_ending_soon_and_incoming_exchange_offer_notifications() {
    let mut world = new_world();
    let alice = profile(&mut world, "Auction Alice");
    let bob = profile(&mut world, "Auction Bob");
    let state = world
        .profile_mut(&alice)
        .expect("alice")
        .contacts
        .get_mut(&ContactId::IrisChen)
        .expect("contact");
    state.unlocked = true;
    state.level = 3;
    let stack_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("stack sku");
    world
        .mint_stack(&alice, &stack_sku, 5, 500, "test", None, None)
        .expect("mint");
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Ending soon lot".to_string(),
                description: "Test auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                start_price_cents: 1_000,
                duration_ms: 6 * 60 * 60 * 1_000,
                ..CreateAuctionRequest::default()
            },
            world.world_time_ms,
        )
        .expect("auction");
    assert_eq!(auction.kind, LotKind::CollectorAuction);
    world
        .set_lot_watch(&bob, &auction.id, true)
        .expect("watch auction");
    // Advance the world clock 5h45m (inside the 30-minute ending window) and
    // run the venues tick that owns lots.
    let near_end = auction.end_at_ms - 15 * 60 * 1_000;
    world.world_time_ms = near_end;
    world.on_venues_tick(near_end);
    for profile_id in [&alice, &bob] {
        let notifications = &world.profile(profile_id).expect("p").notifications;
        let ending: Vec<_> = notifications
            .iter()
            .filter(|note| note.kind == "auction_ending_soon")
            .collect();
        assert_eq!(ending.len(), 1, "one ending alert per profile");
        assert!(ending[0].message.contains("Ending soon lot"));
    }
    // Idempotent on the next tick inside the window.
    world.world_time_ms = near_end + TICK;
    world.on_venues_tick(near_end + TICK);
    assert_eq!(
        world
            .profile(&alice)
            .expect("p")
            .notifications
            .iter()
            .filter(|note| note.kind == "auction_ending_soon")
            .count(),
        1
    );
    // Settling the lot prunes its id from the bounded ending-notified set.
    let after_end = auction.end_at_ms + TICK;
    world.world_time_ms = after_end;
    world.on_venues_tick(after_end);
    assert!(!world.lots.ending_notified.contains(&auction.id));

    // Incoming Exchange offer creates one notification.
    let carol = profile(&mut world, "Offer Carol");
    let request = engine::exchange::ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        receive_stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: 10_000,
        ..engine::exchange::ExchangeOfferRequest::default()
    };
    let before = world
        .profile(&carol)
        .expect("p")
        .notifications
        .iter()
        .filter(|note| note.kind == "exchange_offer_received")
        .count();
    let _ = world
        .create_incoming_exchange_offer(&carol, &request, world.world_time_ms)
        .expect("incoming offer");
    assert_eq!(
        world
            .profile(&carol)
            .expect("p")
            .notifications
            .iter()
            .filter(|note| note.kind == "exchange_offer_received")
            .count(),
        before + 1
    );
}

#[test]
fn legacy_hydration_backfills_new_templates_campaigns_and_fields_without_reset() {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut old = new_world_at(T0, 731);
    let alice = profile(&mut old, "Legacy Alice");
    // Simulate an older snapshot: stale/empty event content, missing profile
    // alert/streak fields, and no active campaigns.
    old.world_events.content.flash_events.clear();
    old.world_events.content.promo_campaigns.clear();
    old.world_events.content.boom_events.clear();
    old.vault.promo_campaigns.clear();
    old.vault.promos.clear();
    old.world_events.boom_bootstrapped = false;
    old.world_events.active_booms.clear();
    old.world_events.boom_history.clear();
    old.world_events.next_boom_due_ms = None;
    old.world_events.last_boom_started_ms = None;
    old.world_events.boom_cooldowns.clear();
    let revision_before = old.revision;
    let mut snapshot = old.to_snapshot_value().expect("snapshot");
    if let Some(profiles) = snapshot.get_mut("profiles").and_then(|v| v.as_array_mut()) {
        for profile in profiles {
            if let Some(obj) = profile.as_object_mut() {
                obj.remove("price_alerts");
                obj.remove("login_streak_days");
                obj.remove("best_login_streak_days");
                obj.remove("last_login_day");
            }
        }
    }
    if let Some(events) = snapshot
        .get_mut("world_events")
        .and_then(|v| v.as_object_mut())
    {
        events.remove("daily_recaps");
        events.remove("last_daily_beat_day");
        events.remove("event_start_notified");
        events.remove("boom_start_notified");
        events.remove("campaign_start_notified");
    }
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode");
    {
        let profile = decoded.profile(&alice).expect("profile");
        assert!(profile.price_alerts.is_empty());
        assert_eq!(profile.login_streak_days, 0);
        assert_eq!(profile.best_login_streak_days, 0);
        assert_eq!(profile.last_login_day, None);
    }
    assert!(decoded.daily_recaps().is_empty());
    decoded
        .hydrate_legacy_market(&catalog, &config)
        .expect("market hydrate");
    decoded.hydrate_world_content(&content);
    assert_eq!(
        decoded.revision, revision_before,
        "hydration must not bump revision"
    );
    assert_eq!(decoded.world_events.content.flash_events.len(), 19);
    assert_eq!(decoded.world_events.content.promo_campaigns.len(), 13);
    assert_eq!(decoded.world_events.content.boom_events.len(), 9);
    let active = decoded
        .vault_active_campaign_views(None)
        .expect("campaigns");
    assert!((4..=6).contains(&active.len()));
    assert!(!decoded.active_boom_views().is_empty());
    assert!(
        decoded
            .profile(&alice)
            .expect("p")
            .notifications
            .iter()
            .all(|note| !note.kind.starts_with("promo_")
                && note.kind != "boom_started"
                && note.kind != "event_started"),
        "hydration must not burst event/promo/boom notifications"
    );
    // The next director tick at a later slot still schedules activity.
    let next_now = decoded.world_time_ms + DIRECTOR_SLOT_MS;
    decoded.world_time_ms = next_now;
    decoded.on_world_events_tick(next_now);
    assert!(decoded.world_events.last_daily_beat_day.is_some());
}

#[test]
fn scheduled_major_and_content_update_notify_autonomously_and_distinct_same_day_starts() {
    let mut world = new_world();
    let alice = profile(&mut world, "World Alert");

    // Content Update becomes due after its active bootstrap window ends.
    let content_day = T0 + 4 * DAY_MS;
    world.world_time_ms = content_day;
    world.on_world_events_tick(content_day);
    assert!(
        world
            .world_events
            .events
            .iter()
            .any(|event| event.kind == "content_update" && event.source == "schedule"),
        "scheduled content update must start autonomously"
    );
    assert!(
        world
            .profile(&alice)
            .expect("profile")
            .notifications
            .iter()
            .any(|note| { note.kind == "event_started" && note.title.contains("Content Update") }),
        "scheduled content update must notify profiles"
    );

    // Major starts on its next 56-day period boundary.
    let major_day = T0 + 35 * DAY_MS;
    world.world_time_ms = major_day;
    world.on_world_events_tick(major_day);
    assert!(
        world
            .world_events
            .events
            .iter()
            .any(|event| event.kind == "major" && event.source == "schedule"),
        "scheduled major must start autonomously"
    );
    let major_notifications = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .iter()
        .filter(|note| note.kind == "event_started" && note.title.contains("Major Tournament"))
        .count();
    assert_eq!(major_notifications, 1);
    // Distinct same-day event ids each alert independently (dedupe is by
    // event id, not by kind/day).
    let total_event_started = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .iter()
        .filter(|note| note.kind == "event_started")
        .count();
    world
        .trigger_event_template("evt_streamer_hype", "operator", major_day)
        .expect("first same-day flash event");
    let after_first = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .iter()
        .filter(|note| note.kind == "event_started")
        .count();
    assert_eq!(
        after_first,
        total_event_started + 1,
        "first same-day distinct event must notify"
    );
    world
        .trigger_event_template("evt_vault_flash_sale", "operator", major_day)
        .expect("second same-day flash event");
    let after_second = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .iter()
        .filter(|note| note.kind == "event_started")
        .count();
    assert_eq!(
        after_second,
        total_event_started + 2,
        "second distinct same-day event must also notify"
    );
}

#[test]
fn event_wires_and_new_headline_templates_are_rendered() {
    let mut world = new_world();
    let armory = world
        .trigger_event_template("evt_armory_drop", "test", T0)
        .expect("armory drop");
    let sale = world
        .trigger_event_template("evt_vault_flash_sale", "test", T0)
        .expect("vault flash sale");
    let armory_wire = world
        .world_events
        .wires
        .iter()
        .find(|wire| wire.trigger == "armory_drop")
        .expect("armory_drop wire published");
    assert_eq!(armory_wire.event_id.as_deref(), Some(armory.id.as_str()));
    assert!(armory_wire.body.contains(&armory.name));
    assert!(!armory_wire.body.contains("{event}"));
    let sale_wire = world
        .world_events
        .wires
        .iter()
        .find(|wire| wire.trigger == "vault_flash_sale")
        .expect("vault_flash_sale wire published");
    assert_eq!(sale_wire.event_id.as_deref(), Some(sale.id.as_str()));
    assert!(sale_wire.body.contains(&sale.name));

    // Boom start uses the head_boom template.
    let charm = world
        .trigger_event_template("charm_agent_boom", "test", T0)
        .expect("charm boom");
    let boom_article = world
        .world_events
        .articles
        .iter()
        .find(|article| article.event_id.as_deref() == Some(charm.id.as_str()))
        .expect("boom article");
    assert!(
        boom_article.headline.contains("sweeps"),
        "boom headline should use head_boom: {}",
        boom_article.headline
    );

    // Rumor verdict uses head_rumor_verdict.
    let rumor = world
        .publish_rumor(Some("rumor_price_target"), T0)
        .expect("rumor");
    let confirmed = world
        .trigger_event_template("evt_rumor_confirmed", "test", T0)
        .expect("rumor confirmed");
    let verdict_article = world
        .world_events
        .articles
        .iter()
        .find(|article| {
            article.rumor_id.as_deref() == Some(rumor.id.as_str())
                && article.event_id.as_deref() == Some(confirmed.id.as_str())
        })
        .expect("verdict article");
    assert!(
        verdict_article.headline.contains("verdict on")
            && verdict_article.headline.contains(&rumor.headline),
        "verdict headline should use head_rumor_verdict: {}",
        verdict_article.headline
    );

    // Daily recap uses head_vault_today.
    let mut recap_world = new_world();
    let _ = profile(&mut recap_world, "Recap Writer");
    recap_world.record_daily_recap(T0 + DAY_MS);
    let recap = recap_world.daily_recaps().pop().expect("recap");
    assert!(recap.headline.contains("Daily Vault recap"));
    assert!(
        !recap.headline.contains("leads at"),
        "recap headline must not repeat the mover: {}",
        recap.headline
    );
    if let Some(name) = &recap.top_mover_name {
        assert_eq!(
            recap.headline.matches(name.as_str()).count(),
            1,
            "mover name must appear once in recap headline: {}",
            recap.headline
        );
    }
}

#[test]
fn new_rival_challenges_progress_from_real_stats() {
    let mut world = new_world();
    let alice = profile(&mut world, "Challenge Alice");
    let firm_ids: Vec<String> = world
        .leagues
        .content
        .firms
        .iter()
        .map(|firm| firm.id.clone())
        .collect();
    assert!(firm_ids.len() >= 2);
    let offered_ids: Vec<String> = world
        .leagues
        .rival_challenges
        .iter()
        .filter(|challenge| challenge.profile_id == alice && challenge.status == "offered")
        .map(|challenge| challenge.id.clone())
        .collect();
    for id in offered_ids {
        let _ = world.decline_rival_challenge(&alice, &id, T0);
    }

    let news_offer = world
        .offer_rival_challenge(&alice, &firm_ids[0], "rival_newsroom_sprint", T0)
        .expect("newsroom offer");
    let news = world
        .accept_rival_challenge(&alice, &news_offer.id, T0)
        .expect("accept newsroom challenge");
    let initial = world.challenge_progress_view(&news, T0 + TICK);
    assert_eq!(initial.current_value, 0);
    assert!(!initial.can_claim);
    for _ in 0..5 {
        world.record_article_read(&alice, "newsroom_headlines", false);
    }
    let progress = world.challenge_progress_view(&news, T0 + TICK);
    assert!(
        progress.current_value >= progress.required_value && progress.can_claim,
        "newsroom challenge must complete: {progress:?}"
    );
    let claimed = world
        .claim_rival_challenge(&alice, &news_offer.id, T0 + TICK)
        .expect("claim newsroom challenge");
    assert_eq!(claimed.status, "claimed");

    let armory_offer = world
        .offer_rival_challenge(&alice, &firm_ids[1], "rival_armory_push", T0 + TICK)
        .expect("armory offer");
    let armory = world
        .accept_rival_challenge(&alice, &armory_offer.id, T0 + TICK)
        .expect("accept armory challenge");
    assert!(!world.challenge_progress_view(&armory, T0 + TICK).can_claim);
    world.record_progress_event(&alice, ProgressEvent::new(ObjectiveKind::ArmoryPass, 2));
    let progress = world.challenge_progress_view(&armory, T0 + TICK);
    assert!(
        progress.current_value >= progress.required_value && progress.can_claim,
        "armory challenge must complete: {progress:?}"
    );
    assert_eq!(
        world
            .claim_rival_challenge(&alice, &armory_offer.id, T0 + TICK)
            .expect("claim armory challenge")
            .status,
        "claimed"
    );
}

#[test]
fn price_alert_cap_matches_tick_scan_limit() {
    let mut world = new_world();
    let alice = profile(&mut world, "Capped Alice");
    let skus: Vec<String> = world.catalog.skus.keys().take(61).cloned().collect();
    assert_eq!(skus.len(), 61);
    for sku in &skus[..60] {
        world
            .set_price_alert(&alice, sku, Some(100_000), None)
            .expect("within cap");
    }
    assert_eq!(
        world.profile_price_alerts(&alice).expect("alerts").len(),
        60
    );
    let err = world
        .set_price_alert(&alice, &skus[60], Some(100_000), None)
        .expect_err("61st alert rejected");
    assert!(matches!(err, engine::WorldError::InvalidPrice(_)));
    // Replacing an existing rule at the cap is allowed.
    world
        .set_price_alert(&alice, &skus[0], Some(120_000), Some(50))
        .expect("replace existing alert");
    assert_eq!(
        world.profile_price_alerts(&alice).expect("alerts").len(),
        60
    );
}

#[test]
fn manual_pvp_and_autonomous_incoming_offers_notify_recipients() {
    let mut world = new_world();
    let alice = profile(&mut world, "PvP Alice");
    let bob = profile(&mut world, "PvP Bob");
    let dave = profile(&mut world, "Auto Dave");
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("stackable sku");
    for owner in [&alice, &bob] {
        world
            .mint_stack(owner, &sku, 2, 200, "test", None, None)
            .expect("mint stack");
    }
    let request = ExchangeOfferRequest {
        partner_id: format!("profile_{bob}"),
        give_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        ..ExchangeOfferRequest::default()
    };
    let offer = world
        .create_exchange_offer(&alice, &request, world.world_time_ms)
        .expect("pvp offer");
    assert_eq!(offer.status, OfferStatus::Pending);
    let bob_notes: Vec<_> = world
        .profile(&bob)
        .expect("bob")
        .notifications
        .iter()
        .filter(|note| note.kind == "exchange_offer_received" && note.message.contains(&offer.id))
        .collect();
    assert_eq!(bob_notes.len(), 1, "PvP recipient must be notified");
    assert!(bob_notes[0].message.contains("PvP Alice"));
    assert!(
        world
            .profile(&alice)
            .expect("alice")
            .notifications
            .iter()
            .all(|note| note.kind != "exchange_offer_received"
                || !note.message.contains(&offer.id)),
        "sender is not notified about their own outgoing offer"
    );

    // Autonomous midday tick creates an incoming partner offer for Dave.
    let tick_end = T0 + 144 * TICK;
    world.world_time_ms = tick_end;
    world.on_venues_tick(tick_end);
    let incoming: Vec<_> = world
        .exchange
        .offers
        .values()
        .filter(|offer| {
            offer.profile_id == dave
                && offer.initiator == OfferInitiator::Partner
                && offer.status.is_open()
        })
        .collect();
    assert!(!incoming.is_empty(), "autonomous incoming offer expected");
    let dave_notes: Vec<_> = world
        .profile(&dave)
        .expect("dave")
        .notifications
        .iter()
        .filter(|note| note.kind == "exchange_offer_received")
        .collect();
    assert_eq!(dave_notes.len(), 1);
    assert!(dave_notes[0].message.contains(&incoming[0].id));
    // Repeating the same tick does not duplicate offers or notifications.
    let offers_before = world.exchange.offers.len();
    world.on_venues_tick(tick_end);
    assert_eq!(world.exchange.offers.len(), offers_before);
    assert_eq!(
        world
            .profile(&dave)
            .expect("dave")
            .notifications
            .iter()
            .filter(|note| note.kind == "exchange_offer_received")
            .count(),
        1
    );
}

#[test]
fn campaign_start_notified_set_is_pruned_to_retained_campaigns() {
    let mut world = new_world();
    let _ = profile(&mut world, "Campaign Prune");
    world
        .world_events
        .campaign_start_notified
        .insert("camp_missing".to_string());
    world.ensure_vault_campaigns();
    assert!(
        !world
            .world_events
            .campaign_start_notified
            .contains("camp_missing")
    );
    let retained: BTreeSet<String> = world
        .vault
        .promo_campaigns
        .iter()
        .map(|campaign| campaign.id.clone())
        .collect();
    assert!(
        world
            .world_events
            .campaign_start_notified
            .iter()
            .all(|id| retained.contains(id)),
        "notified set must stay bounded to retained campaigns"
    );
}

#[test]
fn distinct_same_day_campaign_starts_notify_and_start_id_sets_prune() {
    let mut world = new_world();
    let alice = profile(&mut world, "Promo Same Day");
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.world_events.campaign_start_notified.clear();
    world.world_events.event_start_notified.clear();
    world.world_events.boom_start_notified.clear();
    let now = T0 + DAY_MS;
    world.world_time_ms = now;
    world.ensure_vault_campaigns();
    let active: Vec<String> = world
        .vault
        .promo_campaigns
        .iter()
        .filter(|campaign| world.vault_campaign_state(campaign, now) == "active")
        .map(|campaign| campaign.id.clone())
        .collect();
    assert!(
        active.len() >= 2,
        "need at least two same-day active campaigns for this test"
    );
    let promo_notes = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .iter()
        .filter(|note| note.kind == "promo_started")
        .count();
    assert_eq!(
        promo_notes,
        active.len(),
        "each distinct same-day campaign start must notify"
    );
    assert!(
        active
            .iter()
            .all(|id| world.world_events.campaign_start_notified.contains(id)),
        "notified campaign ids must be recorded after queueing"
    );
    // Re-ensuring does not duplicate starts or alerts.
    world.ensure_vault_campaigns();
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .notifications
            .iter()
            .filter(|note| note.kind == "promo_started")
            .count(),
        promo_notes
    );
    // Event and boom id sets are pruned against retained history.
    world
        .world_events
        .event_start_notified
        .insert("wevt_missing".to_string());
    world
        .world_events
        .boom_start_notified
        .insert("boom_missing".to_string());
    world.world_events.prune_start_notified();
    assert!(
        !world
            .world_events
            .event_start_notified
            .contains("wevt_missing")
    );
    assert!(
        !world
            .world_events
            .boom_start_notified
            .contains("boom_missing")
    );
}

#[test]
fn autonomous_incoming_offers_are_idempotent_per_tick_and_rotate_profiles() {
    let mut world = new_world();
    let profiles: Vec<String> = (0..10)
        .map(|index| profile(&mut world, &format!("Fair Auto {index}")))
        .collect();
    let first_tick = T0 + 144 * TICK;
    world.world_time_ms = first_tick;
    world.on_venues_tick(first_tick);
    let day_one: BTreeSet<String> = world
        .exchange
        .offers
        .values()
        .filter(|offer| {
            offer.initiator == OfferInitiator::Partner && offer.created_at_ms == first_tick
        })
        .map(|offer| offer.profile_id.clone())
        .collect();
    assert_eq!(day_one.len(), 8, "midday hook capped at 8 offers");
    let offers_after_first = world.exchange.offers.len();
    // Repeating the same midday tick must not deliver extra offers to profiles
    // 9-10 after the first 8 have already been served.
    world.on_venues_tick(first_tick);
    world.on_venues_tick(first_tick);
    assert_eq!(world.exchange.offers.len(), offers_after_first);
    // Next day's midday tick rotates the scan start and reaches the rest.
    let second_tick = first_tick + 288 * TICK;
    world.world_time_ms = second_tick;
    world.on_venues_tick(second_tick);
    let day_two: BTreeSet<String> = world
        .exchange
        .offers
        .values()
        .filter(|offer| {
            offer.initiator == OfferInitiator::Partner && offer.created_at_ms == second_tick
        })
        .map(|offer| offer.profile_id.clone())
        .collect();
    assert_eq!(day_two.len(), 8);
    let union: BTreeSet<String> = day_one.union(&day_two).cloned().collect();
    assert_eq!(
        union.len(),
        profiles.len(),
        "day-rotated scan must serve every profile over two days"
    );
    assert!(profiles.iter().all(|id| union.contains(id)));
}

#[test]
fn lot_ending_alert_global_cap_applies_inside_recipient_loop() {
    let mut world = new_world();
    let alice = profile(&mut world, "Cap Owner");
    let watchers: Vec<String> = (0..11)
        .map(|index| profile(&mut world, &format!("Cap Watcher {index}")))
        .collect();
    let state = world
        .profile_mut(&alice)
        .expect("alice")
        .contacts
        .get_mut(&ContactId::IrisChen)
        .expect("contact");
    state.unlocked = true;
    state.level = 3;
    let stack_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("stack sku");
    world
        .mint_stack(&alice, &stack_sku, 5, 500, "test", None, None)
        .expect("mint");
    let mut lots = Vec::new();
    for index in 0..3 {
        let lot = world
            .create_auction_lot(
                &alice,
                &CreateAuctionRequest {
                    title: format!("Cap lot {index}"),
                    description: "Cap test".to_string(),
                    stacks: vec![StackLine {
                        sku: stack_sku.clone(),
                        qty: 1,
                    }],
                    start_price_cents: 1_000,
                    duration_ms: 6 * 60 * 60 * 1_000,
                    ..CreateAuctionRequest::default()
                },
                world.world_time_ms,
            )
            .expect("auction");
        lots.push(lot);
    }
    // Lot 1: 10 recipients, lot 2: 12 recipients, lot 3: 6 recipients.
    for watcher in &watchers[..9] {
        world
            .set_lot_watch(watcher, &lots[0].id, true)
            .expect("watch lot 1");
    }
    for watcher in &watchers {
        world
            .set_lot_watch(watcher, &lots[1].id, true)
            .expect("watch lot 2");
    }
    for watcher in &watchers[..5] {
        world
            .set_lot_watch(watcher, &lots[2].id, true)
            .expect("watch lot 3");
    }
    let near_end = lots[0].end_at_ms - 15 * 60 * 1_000;
    world.world_time_ms = near_end;
    world.on_venues_tick(near_end);
    let total: usize = world
        .profiles
        .iter()
        .map(|profile| {
            profile
                .notifications
                .iter()
                .filter(|note| note.kind == "auction_ending_soon")
                .count()
        })
        .sum();
    assert_eq!(
        total, 24,
        "global cap must stop mid-recipient loop at 24 notifications"
    );
}
