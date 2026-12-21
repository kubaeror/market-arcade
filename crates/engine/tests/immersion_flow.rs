//! Faza 4 immersion tests: autonomous daily scheduler cadence, new event
//! channels, price target alerts, streak + daily recap, auction/offer
//! notifications and legacy hydration backfills.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{ContactId, Difficulty};
use engine::lots::{CreateAuctionRequest, LotKind};
use engine::progression::time::{DAY_MS, day_index};
use engine::venues::StackLine;
use engine::world::{World, initialize_new_world};
use engine::world_events::calendar::DIRECTOR_SLOT_MS;
use std::collections::BTreeSet;

const T0: i64 = 7 * DAY_MS * 1000;
const TICK: i64 = 300_000;

fn new_world_at(now_ms: i64, seed: u64) -> World {
    let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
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
    let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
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
