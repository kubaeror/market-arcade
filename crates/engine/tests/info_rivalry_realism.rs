//! Task T53: bounded heterogeneous information diffusion, real event hooks and
//! NPC-vs-NPC rivalry/competition realism.

#![allow(
    clippy::too_many_lines,
    clippy::assert_is_empty,
    clippy::len_zero,
    clippy::type_complexity
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::GameConfig;
use domain::enums::{Difficulty, Venue};
use engine::predictions::{PredictionMarketStatus, PredictionResolveParams, Resolution};
use engine::tape::TapePrintInput;
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const DAY: i64 = 86_400_000;

fn enabled_world_with(seed: u64, configure: impl FnOnce(&mut GameConfig)) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = [
        ("market_maker", 4_u32),
        ("flipper", 4),
        ("sniper", 2),
        ("collector_fund", 2),
        ("whale", 2),
        ("casual_cohort", 2),
        ("unboxer_alchemist", 2),
        ("analyst", 2),
    ]
    .into_iter()
    .map(|(archetype, count)| (archetype.to_string(), count))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 64;
    content.config.simulation.population.max_archived = 64;
    configure(&mut content.config);
    let config = content.config.clone();
    let mut world =
        initialize_new_world(&catalog, &content, &config, seed, T0).expect("world initializes");
    world
        .create_profile("T53 Tester", Difficulty::Standard, None, T0)
        .expect("profile");
    world.ensure_bots_initialized(T0);
    world
}

fn enabled_world(seed: u64) -> World {
    enabled_world_with(seed, |_| {})
}

fn quiet_world_for_diffusion(seed: u64) -> World {
    let mut world = enabled_world_with(seed, |config| {
        config.simulation.news_diffusion.min_delay_ticks = 1;
        config.simulation.news_diffusion.max_delay_ticks = 4;
        config.simulation.news_diffusion.noise_bps = 1_500;
    });
    let day = engine::progression::time::day_index(T0);
    world.world_events.content.flash_events.clear();
    world.world_events.content.macro_events.clear();
    world.world_events.content.world_events.clear();
    world.world_events.content.boom_events.clear();
    world.world_events.active_booms.clear();
    world.world_events.boom_history.clear();
    world.world_events.events.clear();
    world.world_events.signals = engine::world_events::SignalBoardState::default();
    world.world_events.last_daily_beat_day = Some(day);
    world.world_events.last_day_index = Some(day);
    world.leagues.last_day_index = Some(day);
    world.world_events.last_director_slot =
        Some(T0.div_euclid(engine::world_events::DIRECTOR_SLOT_MS));
    world.leagues.analyst.consensus_day = day;
    world.world_time_ms = T0;
    world
}

fn first_active_with_archetype(world: &World, archetype: &str) -> String {
    world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == archetype)
        .map(|bot| bot.id.clone())
        .min()
        .expect("active archetype firm")
}

fn stackable_sku(world: &World) -> String {
    world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .min()
        .expect("stackable sku")
}

#[test]
fn heterogeneous_diffusion_bounded_delay_noise_and_no_lookahead() {
    let mut world = quiet_world_for_diffusion(730);
    let sku = stackable_sku(&world);
    let flippers: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "flipper")
        .map(|bot| bot.id.clone())
        .collect();
    assert!(flippers.len() >= 2, "need at least two flippers");
    let value_id = flippers[0].clone();
    let momentum_id = flippers[1].clone();
    if let Some(bot) = world.bots.bots.get_mut(&value_id) {
        bot.strategy_traits = vec!["value_hunter".to_string()];
    }
    if let Some(bot) = world.bots.bots.get_mut(&momentum_id) {
        bot.strategy_traits = vec!["momentum_reader".to_string()];
    }
    let analyst_id = first_active_with_archetype(&world, "analyst");

    let value_before = world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote");
    let momentum_before = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote");
    let analyst_before = world
        .agent_reservation_price(&analyst_id, &sku)
        .expect("analyst quote");

    // Publish a future-reveal public signal. It must not be revealed or
    // delivered before its reveal tick (no lookahead).
    let reveal_at = T0 + 2 * TICK;
    let signal_id = world
        .publish_world_signal(
            engine::world_events::SignalStream::News,
            "t53_news_reveal_test",
            Some(&sku),
            None,
            900,
            8_000,
            7_500,
            reveal_at,
            12,
        )
        .expect("signal published");
    assert!(signal_id > 0);
    world.signal_diffusion_tick(T0);
    let before = world.signal_board_overview();
    assert_eq!(before.revealed_signals_count, 0);
    assert_eq!(before.pending_deliveries, 0);
    assert!(
        world
            .revealed_signals(10)
            .iter()
            .all(|signal| signal.id != signal_id),
        "unrevealed signal must not appear in public reads"
    );
    for firm in [&value_id, &momentum_id, &analyst_id] {
        assert!(
            world
                .agent_signal_memory(firm)
                .iter()
                .all(|entry| entry.sku != sku),
            "agent {firm} must not receive a signal before reveal"
        );
    }
    let current_tick = u64::try_from(T0 / TICK).unwrap_or(0);
    assert!(!world.record_agent_signal(
        &value_id,
        &sku,
        500,
        engine::sim::bots::AgentSignalKind::News,
        current_tick + 10,
    ));

    // Advance through reveal + max configured delay. Agents must receive
    // heterogeneous delayed/interpreted signals bounded by hard caps.
    let reveal_tick = u64::try_from(reveal_at / TICK).unwrap_or(0);
    for step in 1..=8_i64 {
        let now = T0 + step * TICK;
        world.world_time_ms = now;
        world.signal_diffusion_tick(now);
    }
    let after = world.signal_board_overview();
    assert!(after.revealed_signals_count >= 1);
    assert!(
        after.delivered_count >= 3,
        "signal must reach multiple agents"
    );
    let max_delta = 2_000i64;
    let mut deltas = BTreeSet::new();
    let mut observed_ticks = BTreeSet::new();
    for firm in [&value_id, &momentum_id, &analyst_id] {
        let memory = world.agent_signal_memory(firm);
        assert!(memory.len() <= engine::sim::bots::MAX_PERSISTED_SIGNAL_ENTRIES);
        let entry = memory
            .iter()
            .find(|entry| entry.sku == sku)
            .unwrap_or_else(|| panic!("{firm} must receive the revealed signal"));
        assert!(i64::from(entry.delta_bps).abs() <= max_delta);
        assert_ne!(entry.delta_bps, 0);
        assert!(entry.observed_tick >= reveal_tick);
        deltas.insert(entry.delta_bps);
        observed_ticks.insert(entry.observed_tick);
    }
    assert!(
        deltas.len() >= 2,
        "private noise/attention must create heterogeneous interpretations: {deltas:?}"
    );
    assert!(
        observed_ticks.len() >= 2,
        "per-agent delay must stagger deliveries: {observed_ticks:?}"
    );
    assert!(world.world_events.signals.signals.len() <= 512);
    assert!(world.world_events.signals.deliveries.len() <= 4_096);
    let roundtrip: World =
        serde_json::from_value(serde_json::to_value(&world).expect("serialize world"))
            .expect("deserialize world");
    assert_eq!(roundtrip.world_events.signals, world.world_events.signals);

    // Value vs momentum vs analyst profiles must translate the same shock
    // into different reservation quotes, while all stay bounded.
    let value_after = world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote after");
    let momentum_after = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote after");
    let analyst_after = world
        .agent_reservation_price(&analyst_id, &sku)
        .expect("analyst quote after");
    let moves = [
        value_after.fair_cents - value_before.fair_cents,
        momentum_after.fair_cents - momentum_before.fair_cents,
        analyst_after.fair_cents - analyst_before.fair_cents,
    ];
    assert!(
        moves.iter().any(|movement| *movement != 0),
        "delivered signal must move at least one agent quote: {moves:?}"
    );
    assert!(
        moves.iter().filter(|movement| **movement != 0).count() >= 2,
        "multiple heterogeneous agents must react: {moves:?}"
    );
    assert!(moves.iter().collect::<BTreeSet<_>>().len() >= 2);

    // Repeated seed reproduces the exact diffusion board.
    let mut twin = quiet_world_for_diffusion(730);
    twin.publish_world_signal(
        engine::world_events::SignalStream::News,
        "t53_news_reveal_test",
        Some(&sku),
        None,
        900,
        8_000,
        7_500,
        reveal_at,
        12,
    );
    twin.signal_diffusion_tick(T0);
    for step in 1..=8_i64 {
        let now = T0 + step * TICK;
        twin.world_time_ms = now;
        twin.signal_diffusion_tick(now);
    }
    assert_eq!(twin.world_events.signals, world.world_events.signals);
}

#[test]
fn event_supply_analyst_prediction_and_ledger_hooks_are_real_and_idempotent() {
    let mut world = enabled_world(731);
    let analyst_id = first_active_with_archetype(&world, "analyst");
    let analyst = world
        .active_analyst_personas()
        .into_iter()
        .min_by_key(|a| a.id.clone())
        .expect("analyst persona");
    let day = engine::progression::time::day_index(T0);
    world.validate_supply_ledger().expect("ledger valid before");
    let baseline = world.clone();

    // Trigger a real supply-shock event template.
    let event = world
        .trigger_event_template("evt_capsule_flood", "test", T0)
        .expect("capsule flood event");
    assert_eq!(event.kind, "capsule_flood");
    assert!(event.effects.supply_injected_qty > 0);
    assert!(!event.targets.is_empty());
    let target = event.targets[0].clone();
    let derived_before = baseline
        .derived_market_state(&target)
        .expect("derived before");
    let flow = world.fundamental_flow(&target).cloned().unwrap_or_default();
    assert!(
        flow.minted_units > 0,
        "supply event must record tracked fundamental issuance for {target}"
    );
    let supply = world
        .supply_ledger
        .sku_supply(&target)
        .cloned()
        .expect("target supply ledger entry");
    assert!(supply.minted_units > 0);
    assert_eq!(
        supply.minted_units - supply.burned_units,
        supply.live_units(),
        "event mint must stay conserved in supply ledger"
    );
    world
        .validate_supply_ledger()
        .expect("event supply must keep ledger valid");
    assert!(
        world.event_shock_bps_for_sku(&target) != 0,
        "active event must expose a bounded public shock hook"
    );
    let derived_after = world.derived_market_state(&target).expect("derived after");
    assert_ne!(
        (
            derived_before.reference_cents,
            derived_before.mid_offset_bps
        ),
        (derived_after.reference_cents, derived_after.mid_offset_bps),
        "event shock must move derived anchor/pricing"
    );
    assert!(world.world_events.applied_event_ids.contains(&event.id));
    assert!(
        world.revealed_signals(32).iter().any(|signal| signal.stream
            == engine::world_events::SignalStream::Event
            && signal.sku.as_deref() == Some(target.as_str())),
        "event reveal must publish a bounded public signal"
    );
    let analyst_before = baseline
        .analyst_expected_return_bps(&target, day, &analyst.id)
        .expect("analyst estimate before");
    let analyst_after = world
        .analyst_expected_return_bps(&target, day, &analyst.id)
        .expect("analyst estimate after");
    assert_ne!(
        analyst_after, analyst_before,
        "analyst forecast must reflect public event shock"
    );

    // Double-application guard: same-tick tick hook must not mint twice.
    let supply_before_retick = world
        .supply_ledger
        .sku_supply(&target)
        .map(|entry| entry.minted_units)
        .unwrap_or(0);
    world.world_time_ms = T0;
    world.on_world_events_tick(T0);
    world.on_world_events_tick(T0);
    let supply_after_retick = world
        .supply_ledger
        .sku_supply(&target)
        .map(|entry| entry.minted_units)
        .unwrap_or(0);
    assert_eq!(supply_before_retick, supply_after_retick);

    // Event-driven prediction probability/outcome hook (public event only).
    world.ensure_prediction_markets(T0);
    let mut market = world
        .predictions
        .markets
        .values()
        .next()
        .cloned()
        .expect("prediction template market");
    market.id = "pred_t53_event".to_string();
    market.resolve_kind = "event_resolved".to_string();
    market.status = PredictionMarketStatus::Open;
    market.observed_yes = false;
    market.created_at_ms = T0;
    market.close_at_ms = T0 + DAY;
    market.resolve_at_ms = T0 + 2 * DAY;
    market.price_history.clear();
    market.positions.clear();
    market.params = PredictionResolveParams {
        event_kind: Some("streamer_hype".to_string()),
        ..Default::default()
    };
    world
        .predictions
        .markets
        .insert(market.id.clone(), market.clone());
    let probability_before = world
        .agent_prediction_probability_bps(&analyst_id, "pred_t53_event")
        .expect("probability before");
    world.world_time_ms = T0;
    let hype = world
        .trigger_event_template("evt_streamer_hype", "test", T0)
        .expect("streamer hype");
    assert_eq!(hype.kind, "streamer_hype");
    let probability_after = world
        .agent_prediction_probability_bps(&analyst_id, "pred_t53_event")
        .expect("probability after");
    assert!(
        probability_after > probability_before,
        "active public event must raise event-resolved probability: before {probability_before}, after {probability_after}"
    );
    world.observe_prediction_market("pred_t53_event");
    assert!(
        matches!(world.resolve_prediction_outcome(&market), Resolution::Yes),
        "public event outcome must resolve the market YES"
    );
}

#[test]
fn npc_rivalry_competition_stats_feed_effects_histories_and_archival() {
    let mut world = enabled_world(732);
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .filter_map(|(sku, _)| {
            let book = world.liquidity_book(sku).ok()?;
            if !book.executable {
                return None;
            }
            let mut owners: Vec<String> = book
                .levels()
                .filter_map(|level| world.firm_id_for_actor_alias(&level.owner_id))
                .collect();
            owners.sort();
            owners.dedup();
            if owners.len() >= 2 {
                Some((sku.clone(), owners))
            } else {
                None
            }
        })
        .map(|(sku, owners)| (sku, owners[0].clone(), owners[1].clone()))
        .next()
        .expect("tradable SKU with two quoting firms");
    let (sku, firm_a, firm_b) = sku;
    let actor_a = world.firm_actor_id(&firm_a).expect("actor a");
    let actor_b = world.firm_actor_id(&firm_b).expect("actor b");
    let now = T0 + 10 * TICK;
    world.world_time_ms = now;
    // Real public tape fills between the two quoting firms with different
    // sizes/prices produce genuine shared flow, liquidity share and price war.
    let _ = world.record_tape_print(TapePrintInput {
        sku: sku.clone(),
        qty: 2,
        unit_price_cents: 1_000,
        gross_cents: 2_000,
        venue: Venue::Market,
        buyer_id: actor_a.clone(),
        seller_id: actor_b.clone(),
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    let _ = world.record_tape_print(TapePrintInput {
        sku: sku.clone(),
        qty: 3,
        unit_price_cents: 1_250,
        gross_cents: 3_750,
        venue: Venue::Market,
        buyer_id: actor_b.clone(),
        seller_id: actor_a.clone(),
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    // A second public fill against an external actor makes firm A's tape
    // volume genuinely larger than firm B's on the shared SKU.
    let _ = world.record_tape_print(TapePrintInput {
        sku: sku.clone(),
        qty: 2,
        unit_price_cents: 1_400,
        gross_cents: 2_800,
        venue: Venue::Market,
        buyer_id: actor_a.clone(),
        seller_id: "external_sector".to_string(),
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    world.refresh_npc_rivalries(now);
    assert!(!world.leagues.npc_rivalries.is_empty());
    assert!(
        world.leagues.npc_rivalries.len() <= engine::world_events::state::MAX_NPC_RIVALRY_RECORDS
    );
    let record = world
        .leagues
        .npc_rivalries
        .values()
        .find(|record| {
            (record.firm_a == firm_a && record.firm_b == firm_b)
                || (record.firm_a == firm_b && record.firm_b == firm_a)
        })
        .or_else(|| world.leagues.npc_rivalries.values().next())
        .expect("npc rivalry record")
        .clone();
    assert_eq!(record.status, "active");
    assert!(
        record.shared_fill_skus.iter().any(|value| value == &sku)
            || record.shared_quote_skus.iter().any(|value| value == &sku),
        "rivalry must be grounded in real quote/fill overlap"
    );
    assert!(record.shared_quote_skus.iter().any(|value| value == &sku));
    assert!(record.a_volume_cents + record.b_volume_cents > 0);
    assert_eq!(
        record.a_liquidity_share_bps + record.b_liquidity_share_bps,
        10_000
    );
    assert!(record.price_war_bps > 0);
    assert!(record.competition_score > 0);
    assert!(record.intensity_bps > 0);
    assert!(record.history.len() <= engine::world_events::state::MAX_NPC_RIVALRY_HISTORY);
    assert!(record.history.len() >= 1);

    let stats = world.npc_rivalry_stats();
    assert!(stats.total_pairs >= 1 && stats.active_pairs >= 1);
    assert!(stats.max_intensity_bps > 0);
    let public_view = world.rivals_view(None, now);
    assert!(!public_view.npc_rivalries.is_empty());
    let top = &public_view.npc_rivalries[0];
    assert!(!top.firm_a_name.is_empty() && !top.firm_b_name.is_empty());
    assert!(!top.shared_sku_names.is_empty());
    assert!(public_view.npc_rivalry_stats.total_pairs >= 1);
    let profile = world
        .rival_profile_view(&record.firm_a, now)
        .expect("profile view");
    assert!(!profile.npc_rivalries.is_empty());

    // Spread tightening and partner priority effects are bounded and wired.
    let tightening = world.npc_rivalry_spread_tightening_bps(&record.firm_a, &sku);
    assert!(tightening > 0 && tightening <= 120);
    let partner_actor = world.firm_actor_id(&record.firm_b).expect("partner actor");
    let bonus = world.npc_rivalry_partner_bonus_bps(&record.firm_a, &partner_actor);
    assert!(bonus > 0 && bonus <= 500);

    // Reputation effect applied once per pair/day and bounded.
    let rep_a = world
        .bots
        .bots
        .get(&record.firm_a)
        .map(|bot| bot.reputation)
        .unwrap_or(0);
    let rep_b = world
        .bots
        .bots
        .get(&record.firm_b)
        .map(|bot| bot.reputation)
        .unwrap_or(0);
    assert!(rep_a != 0 || rep_b != 0, "rivalry must affect reputation");
    assert!(rep_a.abs() <= 1_000 && rep_b.abs() <= 1_000);

    // Real generated-firm story with catalog item name; no duplicate spam.
    let story_count = |world: &World| -> usize {
        world
            .world_events
            .articles
            .iter()
            .filter(|article| article.section.as_deref() == Some("rivalry_watch"))
            .count()
    };
    let stories_before = story_count(&world);
    assert!(stories_before >= 1, "rivalry story must be published");
    let item_name = world.item_display_name(&sku);
    let stories: Vec<_> = world
        .world_events
        .articles
        .iter()
        .filter(|article| article.section.as_deref() == Some("rivalry_watch"))
        .collect();
    assert!(stories.iter().all(|story| {
        !story.related_skus.is_empty()
            && story
                .body
                .contains(&world.item_display_name(&story.related_skus[0]))
            && !story.headline.contains("firm_")
            && !story.body.contains('<')
    }));
    assert!(stories.iter().any(|story| {
        story.headline.contains(&record.firm_a_name) || story.headline.contains(&record.firm_b_name)
    }));
    assert!(!item_name.is_empty());
    world.refresh_npc_rivalries(now);
    assert_eq!(story_count(&world), stories_before, "no duplicate spam");

    // Gazette NPC Rival Watch rows expose the pair.
    let issue = world.build_gazette_issue(engine::progression::time::week_index(now), now);
    assert!(issue.npc_rivalries.iter().any(|row| {
        row.shared_skus >= 1
            && !row.top_sku_name.is_empty()
            && row.top_sku_name != row.firm_a
            && row.competition_score > 0
    }));

    // History stays bounded across refreshes with changed stats.
    for step in 1..=12_i64 {
        let stamp = now + step * TICK;
        world.world_time_ms = stamp;
        let _ = world.record_tape_print(TapePrintInput {
            sku: sku.clone(),
            qty: 1 + u64::try_from(step).unwrap_or(1),
            unit_price_cents: 1_000 + step * 25,
            gross_cents: 1_000 + step * 25,
            venue: Venue::Market,
            buyer_id: if step % 2 == 0 {
                actor_a.clone()
            } else {
                actor_b.clone()
            },
            seller_id: if step % 2 == 0 {
                actor_b.clone()
            } else {
                actor_a.clone()
            },
            side: None,
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            fee_cents: 0,
        });
        world.refresh_npc_rivalries(stamp);
    }
    for record in world.leagues.npc_rivalries.values() {
        assert!(record.history.len() <= engine::world_events::state::MAX_NPC_RIVALRY_HISTORY);
    }

    // Bankruptcy/retirement archives the pair while preserving resolvable refs.
    world.record_firm_bankruptcy(&record.firm_b, 0, now + 20 * TICK);
    let stamp = now + 21 * TICK;
    world.world_time_ms = stamp;
    world.refresh_npc_rivalries(stamp);
    let archived = world
        .leagues
        .npc_rivalries
        .get(&record.key)
        .expect("archived record retained");
    assert_eq!(archived.status, "archived");
    let archived_view = world
        .npc_rivalries_for_firm(&record.firm_b, 8)
        .into_iter()
        .find(|view| view.key == record.key)
        .expect("archived view resolves");
    assert_eq!(archived_view.status, "archived");
    assert!(!archived_view.firm_b_name.is_empty());
    assert!(world.npc_rivalry_stats().archived_pairs >= 1);
    assert!(world.firm_profile(&record.firm_b).is_some());
    let roundtrip: World =
        serde_json::from_value(serde_json::to_value(&world).expect("serialize world"))
            .expect("deserialize world");
    assert_eq!(roundtrip.leagues.npc_rivalries, world.leagues.npc_rivalries);
}

#[test]
fn repeated_seed_npc_rivalry_stats_are_deterministic() {
    fn snapshot(seed: u64) -> (BTreeMap<String, (i64, i64, i64, i64)>, usize) {
        let mut world = enabled_world(seed);
        let sku = stackable_sku(&world);
        let firms: Vec<(String, String)> = world
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
            .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
            .collect();
        assert!(firms.len() >= 2);
        let now = T0 + 6 * TICK;
        world.world_time_ms = now;
        for i in 0..4_i64 {
            let (buyer, seller) = if i % 2 == 0 {
                (&firms[0].1, &firms[1].1)
            } else {
                (&firms[1].1, &firms[0].1)
            };
            let _ = world.record_tape_print(TapePrintInput {
                sku: sku.clone(),
                qty: 1 + u64::try_from(i).unwrap_or(0),
                unit_price_cents: 1_000 + i * 30,
                gross_cents: 1_000 + i * 30,
                venue: Venue::Market,
                buyer_id: buyer.clone(),
                seller_id: seller.clone(),
                side: None,
                trade_id: None,
                order_id: None,
                maker_order_id: None,
                related_ids: Vec::new(),
                fee_cents: 0,
            });
        }
        world.refresh_npc_rivalries(now);
        let stats = world
            .leagues
            .npc_rivalries
            .iter()
            .map(|(key, record)| {
                (
                    key.clone(),
                    (
                        record.competition_score,
                        record.intensity_bps,
                        record.price_war_bps,
                        record.a_liquidity_share_bps,
                    ),
                )
            })
            .collect();
        (stats, world.leagues.npc_rivalries.len())
    }
    let first = snapshot(733);
    let second = snapshot(733);
    assert_eq!(first, second);
    assert!(first.1 >= 1);
}
