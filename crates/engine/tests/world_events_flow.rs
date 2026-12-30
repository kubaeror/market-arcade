#![allow(clippy::too_many_lines)]

//! Task 9 world systems engine tests: event director/macro channels,
//! provenance of active event kinds (R10), newsroom/Gazette/wires and
//! `QuietLeak` consumption (R9).

mod common;

use std::collections::BTreeMap;

use domain::content::ObjectiveFilters;
use domain::enums::Venue;
use domain::enums::{Difficulty, LockKind, ObjectiveKind};
use engine::progression::events::ProgressEvent;
use engine::progression::quests::filters_match;
use engine::progression::time::{DAY_MS, week_index};
use engine::quiet::{QuietLeak, QuietLeakTier};
use engine::tape::TapePrintInput;
use engine::world::{World, initialize_new_world};
use engine::world_events::EventEffects;
use engine::world_events::calendar::DIRECTOR_SLOT_MS;
use engine::world_events::news::{format_index_micros, format_usd};

const TICK: i64 = 300_000;
/// Aligned to a week/rotation boundary (1000 weeks = 250 rotations).
const T0: i64 = 7 * DAY_MS * 1000;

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
fn event_channels_apply_real_effects() {
    // Capsule flood -> Vault stock/intake hooks.
    let mut world = new_world();
    let before: BTreeMap<String, u64> = world.vault.stock_units.clone();
    let event = world
        .trigger_event_template("evt_capsule_flood", "test", T0)
        .expect("capsule flood");
    assert_eq!(event.kind, "capsule_flood");
    assert!(event.effects.supply_injected_qty > 0);
    assert!(!event.targets.is_empty());
    let mut stock_changed = false;
    for sku in &event.targets {
        let after = world.vault_stock_units(sku);
        let old = before.get(sku).copied().unwrap_or(0);
        assert!(after > old, "stock for {sku} must increase");
        stock_changed = true;
        let sku_state = world.vault.skus.get(sku).expect("sku vault state");
        assert!(sku_state.demand_bps >= 4_000);
    }
    assert!(stock_changed);
    assert!(world.world_events.has_active_kind("capsule_flood", T0));

    // Fee holiday -> non-negative fees and stacked-cut cap.
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let base_fee = world.seller_fee_bps(&alice, 10_000).bps();
    let base_exchange = world.exchange_commission_bps();
    let event = world
        .trigger_event_template("macro_fee_holiday", "test", T0)
        .expect("fee holiday");
    assert!(event.effects.market_fee_cut_bps > 0);
    let cut_fee = world.seller_fee_bps(&alice, 10_000).bps();
    assert!(cut_fee <= base_fee);
    assert!(cut_fee >= 0);
    assert_eq!(world.exchange_commission_bps(), base_exchange - 100);
    // Stack several fee holidays; the cut is capped and fees never negative.
    for _ in 0..5 {
        let stacked = world
            .trigger_event_template("macro_fee_holiday", "test", T0)
            .expect("stacked fee holiday");
        assert_eq!(stacked.kind, "fee_holiday");
    }
    assert!(world.market_fee_cut_bps() <= engine::world_events::MAX_FEE_CUT_BPS);
    assert!(world.seller_fee_bps(&alice, 10_000).bps() >= 0);
    assert!(world.seller_fee_cents(&alice, 10_000) >= 0);

    // Trade Hold Reform -> purchase lock multiplier wired.
    let mut world = new_world();
    let base_lock = world.purchase_lock_ms();
    let fast = world
        .trigger_event_template("macro_hold_reform_fast", "test", T0)
        .expect("fast reform");
    assert_eq!(fast.effects.trade_lock_multiplier_bps, 5_000);
    assert_eq!(world.trade_lock_multiplier_bps(), 5_000);
    assert_eq!(world.purchase_lock_ms(), base_lock / 2);
    assert_eq!(world.macro_state().trade_lock_multiplier_bps, 5_000);
    let mut protect_world = new_world();
    let base_lock = protect_world.purchase_lock_ms();
    let protection = protect_world
        .trigger_event_template("macro_hold_reform_protection", "test", T0)
        .expect("protection");
    assert_eq!(protection.effects.trade_lock_multiplier_bps, 40_000);
    assert_eq!(protect_world.trade_lock_multiplier_bps(), 40_000);
    assert_eq!(protect_world.purchase_lock_ms(), base_lock * 4);

    // Quiet Desk Exposé -> leak modifier.
    let mut world = new_world();
    let before = world.quiet_leak_preview_chance_bps(0, 1);
    let expose = world
        .trigger_event_template("evt_quiet_expose", "test", T0)
        .expect("quiet expose");
    assert_eq!(expose.kind, "quiet_desk_expose");
    assert_eq!(world.quiet_leak_chance_multiplier_bps(), 12_000);
    let after = world.quiet_leak_preview_chance_bps(0, 1);
    assert!(after > before);
    assert!(world.world_events.has_active_flag("quiet_desk_expose", T0));

    // Bankruptcy wave queues a structured Task 11 bot trigger.
    let mut world = new_world();
    let wave = world
        .trigger_event_template("evt_bankruptcy_wave", "test", T0)
        .expect("bankruptcy wave");
    assert_eq!(wave.kind, "bankruptcy_wave");
    assert!(
        wave.effects
            .extra_ints
            .get("firms_affected")
            .copied()
            .unwrap_or(0)
            >= 1
    );
    let triggers = world.drain_bot_triggers();
    assert!(
        triggers
            .iter()
            .any(|trigger| trigger.kind == "bankruptcy_wave")
    );
    assert!(world.drain_bot_triggers().is_empty());
}

#[test]
fn case_discontinued_stops_supply_and_preserves_held_openings() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let event = world
        .trigger_event_template("evt_case_discontinued", "test", T0)
        .expect("case discontinued");
    assert_eq!(event.kind, "case_discontinued");
    assert_eq!(event.targets.len(), 1, "one active case/capsule selected");
    let sku = event.targets[0].clone();
    let meta = world.catalog.sku(&sku).cloned().expect("catalog meta");
    assert_eq!(meta.category, "cases_capsules");
    assert!(meta.stackable);
    assert!(world.world_events.discontinued_containers.contains(&sku));
    assert!(world.vault_discontinued_supply(&sku));
    assert!(world.vault_finite_supply(&sku));
    assert!(world.vault_finite_or_scarce_supply(&sku));
    assert_eq!(world.vault_stock_units(&sku), 0);
    assert_eq!(world.vault_purchasable_stock_units(&sku), 0);
    assert!(!world.is_sku_promo_eligible(&sku));
    assert!(world.is_sku_tradable(&sku));
    assert!(
        world
            .create_vault_promo(&sku, "clearance", 1_000, 1, T0, T0 + 3_600_000)
            .is_err(),
        "discontinued SKU cannot be promoted"
    );

    let second = world
        .trigger_event_template("evt_case_discontinued", "test", T0 + 1_000)
        .expect("second discontinued");
    assert_eq!(second.targets.len(), 1);
    assert_ne!(second.targets[0], sku, "already discontinued SKU skipped");

    let _ = world
        .trigger_event_template("evt_capsule_flood", "test", T0 + 2_000)
        .expect("capsule flood");
    assert_eq!(
        world.vault_stock_units(&sku),
        0,
        "event supply injection must not restock a discontinued container"
    );

    world
        .mint_stack(&alice, &sku, 1, 100, "test", None, None)
        .expect("mint held discontinued container");
    let request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    match world.preview_buyback(&alice, &request) {
        Err(engine::WorldError::VaultBuybackSuspended { .. }) => {}
        other => panic!("expected discontinued buyback rejection, got {other:?}"),
    }
    assert!(world.execute_buyback(&alice, &request, T0).is_err());
    assert_eq!(world.vault_stock_units(&sku), 0);

    let container = world
        .catalog
        .container_by_sku(&sku)
        .cloned()
        .expect("container metadata");
    if container.requires_key {
        let key = container.key_sku.expect("container key sku");
        world
            .mint_stack(&alice, &key, 1, 100, "test", None, None)
            .expect("mint key");
    }
    let opened = world
        .open_containers(
            &alice,
            &engine::items::ContainerOpenRequest {
                sku: sku.clone(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect("held discontinued container remains openable");
    assert_eq!(opened.opened_qty, 1);
    assert!(!opened.results.is_empty());
}

#[test]
fn weapon_balance_patch_applies_signed_metadata_and_meta_deltas() {
    let mut world = new_world();
    let before = world.clone();
    let event = world
        .trigger_event_template("evt_balance_patch", "test", T0)
        .expect("balance patch");
    assert_eq!(event.kind, "weapon_balance_patch");
    assert_eq!(event.categories.len(), 2);
    let buff_category = event.categories[0].clone();
    let nerf_category = event.categories[1].clone();
    assert_ne!(buff_category, nerf_category);
    let shift = event
        .effects
        .extra_ints
        .get("buff_demand_shift_bps")
        .copied()
        .expect("buff shift metadata");
    let nerf_shift = event
        .effects
        .extra_ints
        .get("nerf_demand_shift_bps")
        .copied()
        .expect("nerf shift metadata");
    assert!(shift > 0);
    assert_eq!(nerf_shift, -shift);
    assert_eq!(event.effects.reference_shock_bps, 150);
    assert_eq!(
        event.effects.extra_ints.get("buff_reference_shock_bps"),
        Some(&150)
    );
    assert_eq!(
        event.effects.extra_ints.get("nerf_reference_shock_bps"),
        Some(&-150)
    );
    assert_eq!(event.effects.extra_ints.get("buff_category"), Some(&0));
    assert_eq!(event.effects.extra_ints.get("nerf_category"), Some(&1));
    let buff_count = usize::try_from(
        event
            .effects
            .extra_ints
            .get("buff_target_count")
            .copied()
            .expect("buff target count"),
    )
    .expect("usize");
    let nerf_count = usize::try_from(
        event
            .effects
            .extra_ints
            .get("nerf_target_count")
            .copied()
            .expect("nerf target count"),
    )
    .expect("usize");
    assert!(buff_count > 0 && nerf_count > 0);
    assert_eq!(buff_count + nerf_count, event.targets.len());
    let (buff_targets, nerf_targets) = event.targets.split_at(buff_count);
    for sku in buff_targets {
        assert_eq!(
            world.catalog.sku(sku).expect("sku meta").category,
            buff_category,
            "buff target {sku} must belong to buff category"
        );
        for key in world.vault_meta_keys_for_sku(sku) {
            assert!(
                world.vault_popularity_bps(&key) >= before.vault_popularity_bps(&key),
                "buff target key {key} must not be lowered"
            );
        }
        assert!(
            world.market_reference_price(sku).expect("buff reference")
                >= before
                    .market_reference_price(sku)
                    .expect("before buff reference")
        );
    }
    for sku in nerf_targets {
        assert_eq!(
            world.catalog.sku(sku).expect("sku meta").category,
            nerf_category,
            "nerf target {sku} must belong to nerf category"
        );
        for key in world.vault_meta_keys_for_sku(sku) {
            assert!(
                world.vault_popularity_bps(&key) <= before.vault_popularity_bps(&key),
                "nerf target key {key} must not be raised"
            );
        }
        assert!(
            world.market_reference_price(sku).expect("nerf reference")
                <= before
                    .market_reference_price(sku)
                    .expect("before nerf reference")
        );
    }
    assert!(
        world.vault_popularity_bps(&format!("category:{buff_category}"))
            > before.vault_popularity_bps(&format!("category:{buff_category}"))
    );
    assert!(
        world.vault_popularity_bps(&format!("category:{nerf_category}"))
            < before.vault_popularity_bps(&format!("category:{nerf_category}"))
    );
    assert!(
        world.vault_popularity_bps(&format!("category:{buff_category}"))
            > world.vault_popularity_bps(&format!("category:{nerf_category}")),
        "buff category demand must sit above nerf category demand"
    );
}

#[test]
fn pick_skus_samples_full_catalog_without_first_64_bias_and_is_deterministic() {
    let mut world = new_world();
    let first_64: std::collections::BTreeSet<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .take(64)
        .map(|(sku, _)| sku.clone())
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut outside_first_64 = 0usize;
    let mut sample = Vec::new();
    for step in 0..120_i64 {
        let event = world
            .trigger_event_template("evt_streamer_hype", "test", T0 + step * 1_000)
            .expect("streamer hype");
        for sku in event.targets {
            if step < 12 {
                sample.push(sku.clone());
            }
            if !first_64.contains(&sku) {
                outside_first_64 += 1;
            }
            seen.insert(sku);
        }
    }
    assert!(
        outside_first_64 > 0,
        "event targets must sample beyond the first 64 lexicographic SKUs"
    );
    assert!(
        seen.len() > 64,
        "repeated events should cover more than 64 distinct SKUs"
    );

    let mut replay = new_world();
    let mut replayed = Vec::new();
    for step in 0..12_i64 {
        let event = replay
            .trigger_event_template("evt_streamer_hype", "test", T0 + step * 1_000)
            .expect("replay streamer hype");
        replayed.extend(event.targets);
    }
    assert_eq!(
        replayed, sample,
        "same seed and trigger sequence must match"
    );
}

#[test]
fn event_lifecycle_active_kinds_quest_filter_and_schedule() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    // World scheduled events are visible on the calendar and active kinds.
    let known = world.known_world_events(T0);
    assert!(known.iter().any(|event| event.kind == "weekly_reset"));
    assert!(known.iter().any(|event| event.kind == "armory_rotation"));
    // Trigger a flash event and verify R10 active kinds + quest filter.
    let event = world
        .trigger_event_template("evt_streamer_hype", "test", T0)
        .expect("streamer hype");
    assert!(event.end_at_ms > event.start_at_ms);
    let kinds = world.active_event_kinds();
    assert!(kinds.contains(&"streamer_hype".to_string()));
    let filters = ObjectiveFilters {
        event_kinds: Some(vec!["streamer_hype".to_string()]),
        ..ObjectiveFilters::default()
    };
    let mut progress = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
    progress.active_event_kinds = kinds.clone();
    assert!(filters_match(&world, &progress, Some(&filters)));
    let mut outside = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
    outside.active_event_kinds = vec!["major".to_string()];
    assert!(!filters_match(&world, &outside, Some(&filters)));
    // Tick past the event end: event finalized and kind cleared.
    world.world_time_ms = event.end_at_ms;
    world.on_world_events_tick(event.end_at_ms);
    let finished = world
        .world_events
        .events
        .iter()
        .find(|e| e.id == event.id)
        .expect("event stored");
    assert!(finished.finalized);
    assert!(
        !world
            .active_event_kinds()
            .contains(&"streamer_hype".to_string())
    );
    // Progression event snapshot now lacks streamer_hype after clearing.
    world.record_progress_event(&alice, ProgressEvent::new(ObjectiveKind::TradeCount, 1));
}

#[test]
fn director_is_deterministic_and_respects_cooldowns() {
    type SimEvent = (String, String, i64, i64);
    fn simulate(seed: u64) -> (Vec<SimEvent>, Vec<(String, i64)>) {
        let mut world = new_world_at(T0, seed);
        for slot in 1..=320i64 {
            let now = T0 + slot * DIRECTOR_SLOT_MS;
            world.world_time_ms = now;
            world.on_world_events_tick(now);
        }
        let mut events: Vec<SimEvent> = Vec::new();
        for event in &world.world_events.events {
            if event.source == "director" {
                let key = (
                    event.template_id.clone(),
                    event.kind.clone(),
                    event.start_at_ms,
                    event.end_at_ms,
                );
                if !events.iter().any(|existing| existing == &key) {
                    events.push(key);
                }
            }
        }
        events.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
        let cooldown_for = |template_id: &str| -> i64 {
            world
                .world_events
                .content
                .flash(template_id)
                .map(|template| template.cooldown_ms)
                .or_else(|| {
                    world
                        .world_events
                        .content
                        .macro_event(template_id)
                        .map(|_| 14 * DAY_MS)
                })
                .or_else(|| {
                    world
                        .world_events
                        .content
                        .boom_event(template_id)
                        .map(|template| {
                            let global =
                                i64::try_from(world.rules.booms.cooldown_ms).unwrap_or(172_800_000);
                            template.cooldown_ms.max(global)
                        })
                })
                .unwrap_or(0)
        };
        let mut last_start: BTreeMap<String, i64> = BTreeMap::new();
        let mut repeated_templates = 0usize;
        for (template, kind, start, end) in &events {
            assert!(end >= start);
            if let Some(previous_start) = last_start.insert(template.clone(), *start) {
                let cooldown_ms = cooldown_for(template);
                assert!(
                    cooldown_ms > 0,
                    "director template {template} ({kind}) has no cooldown"
                );
                assert!(
                    start.saturating_sub(previous_start) >= cooldown_ms,
                    "template {template} ({kind}) repeated after {}ms inside cooldown {cooldown_ms}ms",
                    start - previous_start
                );
                repeated_templates += 1;
            }
        }
        assert!(
            repeated_templates > 0,
            "long simulation must select at least one repeated template to exercise cooldown checks"
        );
        for (template, last) in &last_start {
            let cooldown_ms = cooldown_for(template);
            let until = world
                .world_events
                .cooldowns
                .get(template)
                .copied()
                .unwrap_or(0);
            assert!(
                until >= last.saturating_add(cooldown_ms),
                "cooldown map for {template} must cover its last start + cooldown"
            );
        }
        let cooldowns: Vec<(String, i64)> = world
            .world_events
            .cooldowns
            .iter()
            .map(|(id, until)| (id.clone(), *until))
            .collect();
        (events, cooldowns)
    }
    let a = simulate(4242);
    let b = simulate(4242);
    assert_eq!(a.0, b.0);
    assert_eq!(a.1, b.1);
    assert!(
        !a.0.is_empty(),
        "director should fire at least one event over many slots"
    );
    // A different seed produces a different director sequence.
    let c = simulate(9999);
    assert_ne!(a.0, c.0);
}

#[test]
fn manual_world_event_emits_article_and_effects() {
    let mut world = new_world();
    let before = world.world_events.articles.len();
    let event = world
        .trigger_event_template("evt_major", "manual", T0)
        .expect("manual world event");
    assert_eq!(event.tier, "world");
    assert_eq!(event.kind, "major");
    assert!(event.effects.attention_bps > 0);
    let article = world
        .world_events
        .articles
        .iter()
        .find(|article| article.event_id.as_deref() == Some(event.id.as_str()))
        .expect("manual world event article");
    assert_eq!(article.headline, article.headline.trim());
    assert!(
        world.world_events.articles.len() > before,
        "manual world event must emit a newsroom article"
    );
    let stored = world
        .world_events
        .events
        .iter()
        .find(|stored| stored.id == event.id)
        .expect("stored event");
    assert_eq!(stored.news_id.as_deref(), Some(article.id.as_str()));
    assert!(world.trigger_event_kind("major", T0).is_ok());
}

#[test]
fn event_articles_report_only_real_macro_multipliers() {
    let neutral = EventEffects::default();
    assert_eq!(neutral.trade_lock_multiplier_bps, 10_000);
    assert_eq!(neutral.leak_chance_multiplier_bps, 10_000);
    assert_eq!(neutral.effective_trade_lock_multiplier_bps(), 10_000);
    assert_eq!(neutral.effective_leak_chance_multiplier_bps(), 10_000);
    let legacy_zero = EventEffects {
        trade_lock_multiplier_bps: 0,
        leak_chance_multiplier_bps: 0,
        ..EventEffects::default()
    };
    assert_eq!(legacy_zero.effective_trade_lock_multiplier_bps(), 10_000);
    assert_eq!(legacy_zero.effective_leak_chance_multiplier_bps(), 10_000);

    let mut ordinary = new_world();
    let event = ordinary
        .trigger_event_template("evt_streamer_hype", "test", T0)
        .expect("streamer hype");
    let article = ordinary
        .world_events
        .articles
        .iter()
        .find(|article| article.event_id.as_deref() == Some(event.id.as_str()))
        .expect("ordinary event article");
    let text = format!("{} {} {}", article.headline, article.lead, article.body);
    assert!(!text.contains("Trade lock multiplier"), "{text}");
    assert!(!text.contains("Quiet Desk leak chances"), "{text}");
    assert!(!text.contains("0 bps"), "{text}");

    let mut hold = new_world();
    let event = hold
        .trigger_event_template("macro_hold_reform_fast", "test", T0)
        .expect("trade hold reform");
    let article = hold
        .world_events
        .articles
        .iter()
        .find(|article| article.event_id.as_deref() == Some(event.id.as_str()))
        .expect("trade hold article");
    let text = format!("{} {} {}", article.headline, article.lead, article.body);
    assert!(
        text.contains("Trade lock multiplier is now 5000 bps."),
        "{text}"
    );
    assert!(!text.contains("10000x"), "{text}");

    let mut expose = new_world();
    let event = expose
        .trigger_event_template("evt_quiet_expose", "test", T0)
        .expect("quiet expose");
    let article = expose
        .world_events
        .articles
        .iter()
        .find(|article| article.event_id.as_deref() == Some(event.id.as_str()))
        .expect("quiet expose article");
    let text = format!("{} {} {}", article.headline, article.lead, article.body);
    assert!(
        text.contains("Quiet Desk leak chances are multiplied by 12000 bps"),
        "{text}"
    );
}

#[test]
fn newsroom_wires_rumors_and_quiet_leak_consumption() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    world
        .trigger_event_template("evt_capsule_flood", "test", T0)
        .expect("capsule flood");
    // Advance to next day boundary tick.
    let day = T0.div_euclid(DAY_MS) + 1;
    let boundary = day * DAY_MS;
    world.world_time_ms = boundary - TICK;
    world.advance_ticks(1);
    let articles = &world.world_events.articles;
    assert!(!articles.is_empty());
    assert!(articles.iter().any(|a| a.event_id.is_some()));
    for article in articles {
        for text in [&article.headline, &article.lead, &article.body] {
            assert!(
                !text.contains('<') && !text.contains('>'),
                "HTML leak: {text}"
            );
            assert!(!text.is_empty());
        }
    }
    // Rumor credibility + confirm/deny lifecycle.
    let rumor_now = world.world_time_ms + TICK;
    let rumor = world
        .publish_rumor(None, rumor_now)
        .expect("rumor generated");
    assert!(rumor.credibility_bps >= 0 && rumor.credibility_bps <= 10_000);
    assert!(!rumor.credibility_tier.is_empty());
    let confirmed = world
        .trigger_event_kind("rumor_confirmed", rumor_now)
        .expect("rumor confirmed");
    assert_eq!(confirmed.kind, "rumor_confirmed");
    let stored_rumor = world
        .world_events
        .rumors
        .iter()
        .find(|r| r.id == rumor.id)
        .expect("rumor");
    assert_eq!(stored_rumor.status, "confirmed");
    assert!(stored_rumor.resolved_at_ms.is_some());
    assert!(
        world
            .world_events
            .articles
            .iter()
            .any(|a| a.rumor_id.as_deref() == Some(rumor.id.as_str()) && a.is_rumor)
    );

    // QuietLeak records -> newsroom items (R9), only from actual leaks.
    let before_articles = world.world_events.articles.len();
    let profile_name = world.profile(&alice).expect("profile").name.clone();
    for (index, (tier, headline, profile_ref)) in [
        (QuietLeakTier::Rumor, "Rumor: quiet size moved", None),
        (
            QuietLeakTier::WhaleWatch,
            "Whale Watch: confirmed quiet block",
            None,
        ),
        (
            QuietLeakTier::Expose,
            "Exposé: quiet trader exposed",
            Some(alice.clone()),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let serial = world.quiet.next_leak_serial;
        world.quiet.next_leak_serial = serial + 1;
        world.quiet.leaks.push(QuietLeak {
            id: format!("qleak_{serial:06}"),
            deal_id: format!("qdeal_test_{index}"),
            tier,
            headline: headline.to_string(),
            body: format!("A leaked quiet transfer for {profile_name} near 95% of FVM."),
            sku: "crate-4090_stack".to_string(),
            qty: 2,
            value_cents: 12_345,
            pct_bps: 9_500,
            profile_id: profile_ref,
            reference_drift_bps: 0,
            at_ms: world.world_time_ms,
        });
    }
    let next_tick = world.world_time_ms + 2 * TICK;
    world.world_time_ms = next_tick;
    world.on_world_events_tick(next_tick);
    let new_articles: Vec<_> = world
        .world_events
        .articles
        .iter()
        .skip(before_articles)
        .collect();
    assert_eq!(new_articles.len(), 3);
    assert!(new_articles.iter().any(|a| a.category == "rumours"));
    assert!(new_articles.iter().any(|a| a.category == "whale_watch"));
    assert!(
        new_articles
            .iter()
            .any(|a| a.category == "quiet_desk" && a.body.contains(&profile_name))
    );
    for article in &new_articles {
        assert!(!article.body.contains('<') && !article.body.contains('>'));
        assert!(!article.body.contains("quiet_ledger"));
    }
    // Re-running the same tick does not duplicate leak articles.
    world.on_world_events_tick(next_tick);
    assert_eq!(world.world_events.articles.len(), before_articles + 3);

    // Big print -> Market Wire with real numbers.
    let data = world.market.seeds.keys().next().cloned().expect("sku");
    let print = world.record_tape_print(TapePrintInput {
        sku: data.clone(),
        qty: 10,
        unit_price_cents: 50_000,
        gross_cents: 500_000,
        venue: Venue::Market,
        buyer_id: alice.clone(),
        seller_id: "bot_nova_liquidity_group".to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    assert!(print.big_print);
    let t = next_tick + TICK;
    world.world_time_ms = t;
    world.on_world_events_tick(t);
    assert!(
        world
            .world_events
            .wires
            .iter()
            .any(|wire| wire.channel == "market_wire" && wire.body.contains("BIG PRINT"))
    );
    for wire in &world.world_events.wires {
        assert!(!wire.body.contains('<') && !wire.body.contains('>'));
    }
}

#[test]
fn gazette_generation_archive_and_featured_provenance() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    // Find a provenance-eligible SKU for a record sale.
    let eligible_sku = world
        .catalog
        .skus
        .keys()
        .find(|sku| world.sku_is_provenance_eligible(sku))
        .cloned()
        .expect("eligible sku");
    let instance_id = world
        .mint_instance(
            &alice,
            &eligible_sku,
            1000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            50_000,
            "test",
            None,
            Some(LockKind::Purchase),
        )
        .expect("instance");
    let profile_name = world.profile(&alice).expect("profile").name.clone();
    let record_print = world.record_tape_print(TapePrintInput {
        sku: eligible_sku.clone(),
        qty: 1,
        unit_price_cents: 50_000,
        gross_cents: 50_000,
        venue: Venue::Market,
        buyer_id: alice.clone(),
        seller_id: "bot_nova_liquidity_group".to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    assert!(record_print.big_print);
    // Trigger event, submit a Task 11 firm report hook and reach the week boundary.
    world
        .trigger_event_template("evt_streamer_hype", "test", T0)
        .expect("event");
    assert!(world.submit_firm_report(
        engine::world_events::FirmReportInput {
            firm_id: "nova_liquidity_group".to_string(),
            title: "Nova Liquidity Group test report".to_string(),
            body: "Depth stayed strong; spreads tightened.".to_string(),
            net_worth_change_cents: 12_345,
            realized_pnl_cents: 5_000,
            unrealized_pnl_cents: 2_000,
            top_positions: vec!["rifles".to_string()],
            ..engine::world_events::FirmReportInput::default()
        },
        T0,
    ));
    let week_boundary = T0 + 7 * DAY_MS;
    world.world_time_ms = week_boundary - TICK;
    world.advance_ticks(1);
    assert_eq!(
        world.league_settle_week(week_index(T0), world.world_time_ms),
        None
    );
    let archive = world.gazette_archive();
    assert_eq!(archive.len(), 1);
    let issue = &archive[0];
    assert_eq!(issue.issue_number, 1);
    assert_eq!(issue.title, "The Vault Gazette");
    assert!(!issue.cover_headline.is_empty());
    assert!(!issue.sections.is_empty());
    assert!(!issue.top_prints.is_empty());
    assert_eq!(issue.top_prints[0].buyer, profile_name);
    let expected_index = format_index_micros(issue.index_summary.index_value_micros);
    assert!(
        issue.cover_body.contains(&expected_index),
        "cover body must contain formatted index {expected_index}: {}",
        issue.cover_body
    );
    assert!(!issue.cover_body.contains("V730 index at 10 "));
    assert!(!issue.analyst_desk.summary.is_empty());
    assert!(!issue.firm_reports.is_empty());
    assert!(
        issue
            .firm_reports
            .iter()
            .any(|report| report.title == "Nova Liquidity Group test report")
    );
    // Featured provenance hook fired for record sale.
    assert!(
        issue.featured_items.contains(&instance_id),
        "featured items {:?}",
        issue.featured_items
    );
    assert!(
        world
            .inventory
            .instances
            .get(&instance_id)
            .expect("instance")
            .provenance
            .featured
    );
    // Archive read by issue number and pure current preview read (no mutation).
    assert!(
        world
            .gazette_issue_for_read(1, world.world_time_ms)
            .is_some()
    );
    let snapshot_before = world.to_snapshot_value().expect("snapshot");
    let current_preview = world.current_gazette_preview(world.world_time_ms);
    assert_eq!(current_preview.issue_number, 2);
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot_before,
        "Gazette preview must not mutate world"
    );
}

#[test]
fn gazette_empty_week_formats_full_index_value() {
    let world = new_world();
    // Use the next (not-yet-simulated) week so the real bootstrap boom/news
    // state can remain intact while the issue window has no stories and falls
    // back to the index-summary headline.
    assert!(!world.active_boom_views().is_empty());
    assert!(
        world
            .world_events
            .events
            .iter()
            .any(|event| event.tier == "boom" && event.kind == "sticker_boom")
    );
    let issue = world.build_gazette_issue(week_index(T0) + 1, T0 + 7 * DAY_MS);
    let expected = format_index_micros(issue.index_summary.index_value_micros);
    assert!(
        expected.contains('.'),
        "index must have two decimals: {expected}"
    );
    assert!(
        issue.cover_headline.contains(&expected),
        "headline {} missing index {expected}",
        issue.cover_headline
    );
    assert!(
        issue.cover_lead.contains(&expected),
        "lead {} missing index {expected}",
        issue.cover_lead
    );
    assert!(
        issue.cover_body.contains(&expected),
        "body {} missing index {expected}",
        issue.cover_body
    );
}

#[test]
fn whisper_placeholder_formatting_is_plain_and_usd_correct() {
    assert_eq!(format_usd(123_456), "$1,234.56");
    assert_eq!(format_usd(-5), "-$0.05");
    let mut world = new_world();
    let event = world
        .trigger_event_template("evt_whale_liquidation", "test", T0)
        .expect("event");
    let article = world
        .world_events
        .articles
        .iter()
        .find(|article| article.event_id.as_deref() == Some(event.id.as_str()))
        .expect("article");
    assert!(
        article.body.contains('$') || article.lead.contains('$') || article.headline.contains('$')
    );
    assert!(!article.headline.contains('{') && !article.body.contains('{'));
}

#[test]
fn quiet_leak_multiplier_treats_legacy_zero_as_neutral_and_honors_override() {
    let mut world = new_world();
    let expose = world
        .trigger_event_template("evt_quiet_expose", "test", T0)
        .expect("quiet expose");
    assert_eq!(world.quiet_leak_chance_multiplier_bps(), 12_000);
    {
        let stored = world
            .world_events
            .events
            .iter_mut()
            .find(|event| event.id == expose.id)
            .expect("event");
        stored.effects.leak_chance_multiplier_bps = 0;
    }
    assert_eq!(
        world.quiet_leak_chance_multiplier_bps(),
        10_000,
        "legacy 0 multiplier is neutral 1.0x"
    );
}
