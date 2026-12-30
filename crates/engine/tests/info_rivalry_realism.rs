//! Task T53: bounded heterogeneous information diffusion, real event hooks and
//! NPC-vs-NPC rivalry/competition realism.

#![allow(clippy::too_many_lines, clippy::len_zero, clippy::type_complexity)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::GameConfig;
use domain::enums::{Difficulty, Venue};
use engine::predictions::{PredictionMarketStatus, PredictionResolveParams, Resolution};
use engine::tape::TapePrintInput;
use engine::world::{World, initialize_new_world};
use engine::world_events::news::ArticleDraft;
use engine::world_events::signals::{neutral_news_signal_delta_bps, scale_event_shock_bps};
use engine::world_events::state::{
    MAX_NPC_RIVALRY_PAIR_SKUS, MAX_NPC_RIVALRY_QUOTE_SKUS, MAX_NPC_RIVALRY_RECORDS,
    MAX_NPC_RIVALRY_SKUS,
};
use engine::world_events::{EventEffects, SignalStream, WorldEvent};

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

fn silence_world_events(world: &mut World) {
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
}

fn quiet_world_with(seed: u64, configure: impl FnOnce(&mut GameConfig)) -> World {
    let mut world = enabled_world_with(seed, configure);
    silence_world_events(&mut world);
    world
}

fn quiet_world_for_diffusion(seed: u64) -> World {
    quiet_world_with(seed, |config| {
        config.simulation.news_diffusion.min_delay_ticks = 1;
        config.simulation.news_diffusion.max_delay_ticks = 4;
        config.simulation.news_diffusion.noise_bps = 1_500;
    })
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

    // Double-application guard: directly re-invoking the event-channel hook
    // for the same event id must be a no-op (no second mint/fundamental flow).
    let supply_before_retick = world
        .supply_ledger
        .sku_supply(&target)
        .map_or(0, |entry| entry.minted_units);
    let flow_before_retick = world
        .fundamental_flow(&target)
        .map_or(0, |flow| flow.minted_units);
    assert!(!world.apply_event_channels_once(&event.id));
    assert!(!world.apply_event_channels_once("missing_event"));
    assert_eq!(
        supply_before_retick,
        world
            .supply_ledger
            .sku_supply(&target)
            .map_or(0, |entry| entry.minted_units)
    );
    assert_eq!(
        flow_before_retick,
        world
            .fundamental_flow(&target)
            .map_or(0, |flow| flow.minted_units)
    );
    world.world_time_ms = T0;
    world.on_world_events_tick(T0);
    world.on_world_events_tick(T0);
    let supply_after_retick = world
        .supply_ledger
        .sku_supply(&target)
        .map_or(0, |entry| entry.minted_units);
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
    let legacy_probability = |world: &World, base: i64| -> i64 {
        let bot = world.bots.bots.get(&analyst_id).expect("analyst bot");
        let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
        let mut hash = 0xCBF2_9CE4_8422_2325u64;
        for byte in bot.id.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        let noise = i64::try_from(
            domain::rng::splitmix64(world.seed ^ hash ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15))
                % 401,
        )
        .unwrap_or(0)
            - 200;
        (base + bot.memory.bias_bps / 4 + noise).clamp(200, 9_800)
    };
    let mut unmodeled = world.clone();
    unmodeled.rules.simulation.agent_models.enabled = false;
    assert_eq!(
        unmodeled.agent_prediction_probability_bps(&analyst_id, "pred_t53_event"),
        Some(legacy_probability(&unmodeled, 2_000)),
        "legacy event-resolved baseline probability is preserved"
    );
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
    let mut unmodeled_after = world.clone();
    unmodeled_after.rules.simulation.agent_models.enabled = false;
    assert_eq!(
        unmodeled_after.agent_prediction_probability_bps(&analyst_id, "pred_t53_event"),
        Some(legacy_probability(&unmodeled_after, 6_800)),
        "active public event lifts unmodeled probability to named constant"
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
    // A public fill against an external actor makes firm A's tape volume
    // genuinely larger than firm B's on the shared SKU and reaches the intense
    // competition threshold for partner priority.
    record_fill(&mut world, &sku, &actor_a, "external_sector", 5_000, 20_000);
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
        .expect("expected pair rivalry record must be selected")
        .clone();
    assert!(world.leagues.npc_rivalries.len() <= MAX_NPC_RIVALRY_RECORDS);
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
    let mut no_rivalry = world.clone();
    no_rivalry.leagues.npc_rivalries.clear();
    let book_with_rivalry = world.liquidity_book(&sku).expect("book with rivalry");
    let book_without_rivalry = no_rivalry
        .liquidity_book(&sku)
        .expect("book without rivalry");
    assert!(
        book_with_rivalry.spread_bps <= book_without_rivalry.spread_bps,
        "rivalry spread tightening must be consumed by derived liquidity quotes"
    );
    assert!(
        book_with_rivalry
            .levels()
            .zip(book_without_rivalry.levels())
            .any(|(with, without)| with.price_cents != without.price_cents),
        "at least one derived quote price must change under active rivalry"
    );
    let partner_actor = world.firm_actor_id(&record.firm_b).expect("partner actor");
    let bonus = world.npc_rivalry_partner_bonus_bps(&record.firm_a, &partner_actor);
    assert!(bonus > 0 && bonus <= 500);
    let other_actor = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.id != record.firm_a
                && bot.id != record.firm_b
                && bot.actor_id != partner_actor
        })
        .map(|bot| bot.actor_id.clone())
        .expect("non-rival peer actor");
    let peers = vec![other_actor.clone(), partner_actor.clone()];
    let ordered = world.npc_partner_priority_order(
        &record.firm_a,
        &world.firm_actor_id(&record.firm_a).expect("firm actor"),
        &peers,
        0,
        6,
    );
    assert_eq!(
        ordered.first(),
        Some(&partner_actor),
        "active rival must be prioritized even with <=6 peers"
    );
    let many_peers: Vec<String> = (0..8).map(|idx| format!("peer_{idx:02}")).collect();
    let mut with_rival = many_peers.clone();
    with_rival.push(partner_actor.clone());
    let limited = world.npc_partner_priority_order(
        &record.firm_a,
        &world.firm_actor_id(&record.firm_a).expect("firm actor"),
        &with_rival,
        0,
        6,
    );
    assert_eq!(limited.len(), 6);
    assert_eq!(limited.first(), Some(&partner_actor));

    // Reputation effect applied once per pair/day and bounded.
    let rep_a = world
        .bots
        .bots
        .get(&record.firm_a)
        .map_or(0, |bot| bot.reputation);
    let rep_b = world
        .bots
        .bots
        .get(&record.firm_b)
        .map_or(0, |bot| bot.reputation);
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
    let unique_headlines: BTreeSet<&str> = stories
        .iter()
        .map(|story| story.headline.as_str())
        .collect();
    assert_eq!(
        unique_headlines.len(),
        stories.len(),
        "no duplicate pair story spam"
    );
    let pair_story = stories.iter().find(|story| {
        story.headline.contains(&record.firm_a_name) || story.headline.contains(&record.firm_b_name)
    });
    if let Some(story) = pair_story {
        let (leader, share_leader, share_other) =
            if record.a_liquidity_share_bps >= record.b_liquidity_share_bps {
                (
                    record.firm_a_name.as_str(),
                    record.a_liquidity_share_bps,
                    record.b_liquidity_share_bps,
                )
            } else {
                (
                    record.firm_b_name.as_str(),
                    record.b_liquidity_share_bps,
                    record.a_liquidity_share_bps,
                )
            };
        if share_leader == share_other {
            assert!(story.lead.contains("split evenly"));
        } else {
            assert!(
                story.lead.contains(leader) && story.lead.contains("leads with"),
                "story lead must attribute the liquidity-share leader correctly: {}",
                story.lead
            );
        }
        let top_name = record
            .top_sku
            .as_deref()
            .map_or_else(|| item_name.clone(), |sku| world.item_display_name(sku));
        assert!(story.body.contains(&top_name));
    }
    assert!(!item_name.is_empty());
    world.refresh_npc_rivalries(now);
    let stories_after = story_count(&world);
    let unique_after: BTreeSet<&str> = world
        .world_events
        .articles
        .iter()
        .filter(|article| article.section.as_deref() == Some("rivalry_watch"))
        .map(|article| article.headline.as_str())
        .collect();
    assert_eq!(stories_after, unique_after.len(), "no duplicate pair spam");
    assert!(stories_after >= stories_before);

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

#[test]
fn signal_pending_cap_retains_earliest_highest_priority_and_rejects_tail() {
    let mut world = quiet_world_with(734, |config| {
        config.simulation.news_diffusion.min_delay_ticks = 5;
        config.simulation.news_diffusion.max_delay_ticks = 5;
        config.simulation.news_diffusion.noise_bps = 0;
        config.simulation.news_diffusion.max_recipients_per_signal = 1;
        config.simulation.news_diffusion.max_pending_signals = 2;
        config.simulation.news_diffusion.max_deliveries_per_tick = 100;
        config.simulation.news_diffusion.max_signals_per_tick = 100;
        config.simulation.news_diffusion.attention_budget_per_agent = 32;
    });
    let sku = stackable_sku(&world);
    // Highest attention values must survive the pending cap at equal delivery
    // time; lower-attention tail deliveries are dropped/counted.
    for (index, attention) in [1_000_i64, 4_000, 3_000, 2_000].into_iter().enumerate() {
        world
            .publish_world_signal(
                SignalStream::News,
                &format!("priority_{index}"),
                Some(&sku),
                None,
                500,
                attention,
                7_500,
                T0,
                10,
            )
            .expect("signal published");
    }
    world.signal_diffusion_tick(T0);
    let board = &world.world_events.signals;
    assert_eq!(board.deliveries.len(), 2);
    let retained_attention: BTreeSet<i64> = board
        .deliveries
        .iter()
        .map(|delivery| delivery.attention_bps)
        .collect();
    assert_eq!(retained_attention, BTreeSet::from([3_000, 4_000]));
    assert!(board.dropped_count >= 2);
    assert!(board.signals.iter().all(|signal| signal.fanout_done));

    // Earliest delivery tick takes priority over higher attention on a later
    // delivery tick, with a pending cap of one.
    let mut earliest = quiet_world_with(735, |config| {
        config.simulation.news_diffusion.min_delay_ticks = 5;
        config.simulation.news_diffusion.max_delay_ticks = 5;
        config.simulation.news_diffusion.max_pending_signals = 1;
        config.simulation.news_diffusion.max_deliveries_per_tick = 100;
        config.simulation.news_diffusion.max_recipients_per_signal = 1;
    });
    let tick = u64::try_from(T0 / TICK).unwrap_or(0);
    let firm = first_active_with_archetype(&earliest, "flipper");
    earliest.world_events.signals.deliveries = vec![
        engine::world_events::SignalDelivery {
            signal_id: 9001,
            stream: SignalStream::Event,
            firm_id: firm.clone(),
            sku: sku.clone(),
            delta_bps: 100,
            attention_bps: 9_000,
            deliver_tick: tick + 5,
            expires_tick: tick + 20,
        },
        engine::world_events::SignalDelivery {
            signal_id: 9002,
            stream: SignalStream::Event,
            firm_id: firm,
            sku: sku.clone(),
            delta_bps: 100,
            attention_bps: 100,
            deliver_tick: tick + 2,
            expires_tick: tick + 20,
        },
    ];
    earliest.signal_diffusion_tick(T0);
    let kept = &earliest.world_events.signals.deliveries;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].signal_id, 9002);
    assert_eq!(kept[0].deliver_tick, tick + 2);
    assert!(earliest.world_events.signals.dropped_count >= 1);
}

#[test]
fn signal_diffusion_routing_cost_and_delivery_cap_are_bounded() {
    let mut world = quiet_world_with(736, |config| {
        config.simulation.news_diffusion.min_delay_ticks = 0;
        config.simulation.news_diffusion.max_delay_ticks = 0;
        config.simulation.news_diffusion.noise_bps = 0;
        config.simulation.news_diffusion.max_recipients_per_signal = 16;
        config.simulation.news_diffusion.max_signals_per_tick = 4;
        config.simulation.news_diffusion.max_deliveries_per_tick = 48;
        config
            .simulation
            .news_diffusion
            .max_signals_per_agent_per_tick = 4;
        config.simulation.news_diffusion.attention_budget_per_agent = 32;
        config.simulation.news_diffusion.max_pending_signals = 4_096;
    });
    let template = world
        .bots
        .bots
        .values()
        .next()
        .cloned()
        .expect("existing bot template");
    for idx in 0..1_000_u32 {
        let mut bot = template.clone();
        bot.id = format!("firm_load_{idx:04}");
        bot.actor_id = format!("bot_firm_load_{idx:04}");
        bot.archetype = match idx % 4 {
            0 => "analyst".to_string(),
            1 => "flipper".to_string(),
            2 => "whale".to_string(),
            _ => "casual_cohort".to_string(),
        };
        bot.status = "active".to_string();
        bot.model_state = engine::sim::bots::AgentModelState::default();
        world.bots.bots.insert(bot.id.clone(), bot);
    }
    let active_count = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .count();
    assert!(active_count >= 1_000);
    let sku = stackable_sku(&world);
    for idx in 0..6_u32 {
        let published = world.publish_world_signal(
            SignalStream::News,
            &format!("load_signal_{idx}"),
            Some(&sku),
            None,
            300,
            1_000 + i64::from(idx) * 100,
            7_500,
            T0,
            20,
        );
        if idx < 4 {
            assert!(published.is_some(), "within publish cap");
        } else {
            assert!(published.is_none(), "publish cap rejected excess signal");
        }
    }
    assert_eq!(world.world_events.signals.signals.len(), 4);
    world.world_time_ms = T0;
    world.signal_diffusion_tick(T0);
    let overview = world.signal_board_overview();
    assert!(overview.last_tick_deliveries_created > 4);
    assert!(overview.last_tick_deliveries_created <= 48);
    assert!(overview.last_tick_deliveries_delivered <= 48);
    let fanout_done = world
        .world_events
        .signals
        .signals
        .iter()
        .filter(|signal| signal.fanout_done)
        .count();
    assert!((1..=3).contains(&fanout_done));
    assert!(
        overview.last_tick_route_visits <= 4 * (16 * 4 + 64),
        "routing visits must be bounded per signal: {}",
        overview.last_tick_route_visits
    );
    assert!(
        overview.last_tick_route_visits < (active_count as u64).saturating_mul(4) / 2,
        "routing must not scan all active agents per signal: {} vs {} agents",
        overview.last_tick_route_visits,
        active_count
    );
    world.world_time_ms = T0 + TICK;
    world.signal_diffusion_tick(T0 + TICK);
    let fanout_after = world
        .world_events
        .signals
        .signals
        .iter()
        .filter(|signal| signal.fanout_done)
        .count();
    assert!(fanout_after > fanout_done);
    assert!(world.signal_board_overview().last_tick_deliveries_created <= 48);
}

#[test]
fn signal_sources_article_wire_rumor_and_small_credibility_are_real() {
    let mut positive = None;
    let mut negative = None;
    for idx in 0..20_000_u32 {
        let id = format!("article_neutral_{idx:05}");
        match neutral_news_signal_delta_bps(730, &id) {
            80 if positive.is_none() => positive = Some(id),
            -80 if negative.is_none() => negative = Some(id),
            _ => {}
        }
        if positive.is_some() && negative.is_some() {
            break;
        }
    }
    assert!(positive.is_some(), "neutral positive news branch reachable");
    assert!(negative.is_some(), "neutral negative news branch reachable");

    let mut world = quiet_world_with(737, |config| {
        config.simulation.news_diffusion.min_delay_ticks = 1;
        config.simulation.news_diffusion.max_delay_ticks = 1;
        config.simulation.news_diffusion.noise_bps = 0;
        config.simulation.news_diffusion.max_recipients_per_signal = 8;
        config.simulation.news_diffusion.max_deliveries_per_tick = 100;
        config.simulation.news_diffusion.max_signals_per_tick = 100;
        config.simulation.news_diffusion.max_pending_signals = 1_000;
    });
    let sku = stackable_sku(&world);
    world.world_time_ms = T0;
    let article = world.insert_news_article(
        ArticleDraft {
            category: "market".to_string(),
            channel: "newsroom_headlines".to_string(),
            headline: "Bullish article signal test".to_string(),
            lead: "lead".to_string(),
            body: "body".to_string(),
            author_desk: "desk_market".to_string(),
            related_skus: vec![sku.clone()],
            tone: Some("bull".to_string()),
            ..ArticleDraft::default()
        },
        T0,
    );
    let profile_id = world.profiles[0].id.clone();
    world.record_unboxing_wire_event(&profile_id, &sku, 1, Some(&sku), 1_000, false);
    world.news_tick(T0);
    let rumor = world
        .publish_rumor(None, T0)
        .expect("curated rumor templates publish a rumor");
    let signals = world.revealed_signals(128);
    assert!(signals.iter().any(|signal| {
        signal.stream == SignalStream::News
            && signal.source_id == article.id
            && signal.delta_bps == 220
    }));
    assert!(signals.iter().any(|signal| {
        signal.stream == SignalStream::Wire
            && signal.source_id.starts_with("wire_")
            && signal.delta_bps == -60
    }));
    assert!(signals.iter().any(|signal| {
        signal.stream == SignalStream::Rumor
            && signal.source_id == rumor.id
            && signal.delta_bps != 0
    }));

    // Tiny delta with zero credibility must not round to zero or drop.
    world.world_events.signals = engine::world_events::SignalBoardState::default();
    world.world_time_ms = T0;
    world
        .publish_world_signal(
            SignalStream::News,
            "tiny_credibility",
            Some(&sku),
            None,
            1,
            10_000,
            0,
            T0,
            5,
        )
        .expect("tiny signal published");
    world.signal_diffusion_tick(T0);
    let deliveries = &world.world_events.signals.deliveries;
    assert!(!deliveries.is_empty());
    assert!(
        deliveries
            .iter()
            .all(|delivery| delivery.delta_bps.abs() == 1),
        "tiny interpreted signal must preserve magnitude/sign: {:?}",
        deliveries
            .iter()
            .map(|delivery| delivery.delta_bps)
            .collect::<Vec<_>>()
    );
    let stats = world.signal_board_overview();
    assert!(stats.last_tick_deliveries_created > 0);
}

#[test]
fn event_shock_scale_edges_multi_event_and_speed_continuity() {
    assert_eq!(scale_event_shock_bps(0), 0);
    assert_eq!(scale_event_shock_bps(1), 1);
    assert_eq!(scale_event_shock_bps(9), 1);
    assert_eq!(scale_event_shock_bps(-9), -1);
    assert_eq!(scale_event_shock_bps(100), 10);
    assert_eq!(scale_event_shock_bps(-100), -10);
    assert_eq!(scale_event_shock_bps(60_000), 500);
    assert_eq!(scale_event_shock_bps(-60_000), -500);

    let mut world = quiet_world_with(738, |_| {});
    let sku = stackable_sku(&world);
    world.world_time_ms = T0;
    let baseline = world
        .derived_market_state(&sku)
        .expect("baseline derived state");
    let make_event = |id: &str, shock: i64, demand: i64| WorldEvent {
        id: id.to_string(),
        template_id: "test_shock".to_string(),
        kind: "test_shock".to_string(),
        name: "Test shock".to_string(),
        description: String::new(),
        tier: "flash".to_string(),
        source: "test".to_string(),
        start_at_ms: T0,
        end_at_ms: T0 + DAY,
        announced_at_ms: T0,
        params: serde_json::json!({}),
        targets: vec![sku.clone()],
        categories: Vec::new(),
        summary: String::new(),
        headline: "Test shock".to_string(),
        effects: EventEffects {
            reference_shock_bps: shock,
            demand_bps: demand,
            ..EventEffects::default()
        },
        news_id: None,
        finalized: false,
        boom_id: None,
    };
    world
        .world_events
        .events
        .push(make_event("shock_pos", 300, 1_000));
    world
        .world_events
        .events
        .push(make_event("shock_neg", -500, -1_000));
    // Totals: (300+100) + (-500-100) = -200 -> attenuated -20 bps.
    assert_eq!(world.event_shock_bps_for_sku(&sku), -20);
    assert!(
        world
            .derived_market_state(&sku)
            .expect("negative derived")
            .reference_cents
            < baseline.reference_cents
    );
    // Remove negative event; positive total 400 -> 40 bps.
    world
        .world_events
        .events
        .retain(|event| event.id != "shock_neg");
    world.speed = 1;
    let shock_speed_1 = world.event_shock_bps_for_sku(&sku);
    assert_eq!(shock_speed_1, 40);
    let derived_speed_1 = world
        .derived_market_state(&sku)
        .expect("positive derived x1");
    assert!(derived_speed_1.reference_cents > baseline.reference_cents);
    world.speed = 1_000;
    let shock_speed_1000 = world.event_shock_bps_for_sku(&sku);
    let derived_speed_1000 = world
        .derived_market_state(&sku)
        .expect("positive derived x1000");
    assert_eq!(shock_speed_1, shock_speed_1000);
    assert_eq!(
        derived_speed_1.reference_cents, derived_speed_1000.reference_cents,
        "event shock hook is speed-continuous at the same game time"
    );
}

fn record_fill(
    world: &mut World,
    sku: &str,
    buyer: &str,
    seller: &str,
    qty: u64,
    unit_price_cents: i64,
) {
    let _ = world.record_tape_print(TapePrintInput {
        sku: sku.to_string(),
        qty,
        unit_price_cents,
        gross_cents: unit_price_cents.saturating_mul(i64::try_from(qty).unwrap_or(1)),
        venue: Venue::Market,
        buyer_id: buyer.to_string(),
        seller_id: seller.to_string(),
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
}

#[test]
fn npc_daily_guards_survive_record_churn_and_prevent_repeat_effects() {
    let mut world = enabled_world(739);
    let firms: Vec<(String, String)> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .collect();
    assert!(firms.len() >= 2);
    let (firm_a, actor_a) = firms[0].clone();
    let (firm_b, actor_b) = firms[1].clone();
    let sku = stackable_sku(&world);
    let now = engine::progression::time::day_start_ms(T0) + 10 * TICK;
    let day = engine::progression::time::day_index(now);
    world.world_time_ms = now;
    record_fill(&mut world, &sku, &actor_a, &actor_b, 5, 1_000);
    record_fill(&mut world, &sku, &actor_a, "external_sector", 2, 1_500);
    world.refresh_npc_rivalries(now);
    let key_ab = if firm_a <= firm_b {
        format!("{firm_a}|{firm_b}")
    } else {
        format!("{firm_b}|{firm_a}")
    };
    let first_ab = world
        .leagues
        .npc_rivalries
        .get(&key_ab)
        .cloned()
        .expect("A/B active rivalry record");
    assert_eq!(first_ab.last_effect_day, Some(day));
    let guard = world
        .leagues
        .npc_rivalry_daily_guards
        .get(&key_ab)
        .cloned()
        .expect("A/B daily guard retained");
    assert_eq!(guard.last_effect_day, Some(day));
    assert_eq!(guard.last_story_day, Some(day));
    let stories_ab = |world: &World| -> usize {
        let a = world.firm_display_name(&firm_a);
        let b = world.firm_display_name(&firm_b);
        world
            .world_events
            .articles
            .iter()
            .filter(|article| {
                article.section.as_deref() == Some("rivalry_watch")
                    && article.headline.contains(&a)
                    && article.headline.contains(&b)
            })
            .count()
    };
    let stories_before = stories_ab(&world);
    assert!(stories_before >= 1);
    let rep_b_before = world.bots.bots.get(&firm_b).map_or(0, |bot| bot.reputation);

    // Simulate bounded-record eviction/churn: drop the selected record while
    // the compact per-pair daily guard must survive, then re-select same day.
    assert!(world.leagues.npc_rivalries.remove(&key_ab).is_some());
    assert!(
        world.leagues.npc_rivalry_daily_guards.contains_key(&key_ab),
        "daily guard survives record eviction"
    );
    world.world_time_ms = now + TICK;
    world.refresh_npc_rivalries(now + TICK);
    let returned = world
        .leagues
        .npc_rivalries
        .get(&key_ab)
        .cloned()
        .expect("A/B rivalry returns after eviction");
    assert_eq!(returned.last_effect_day, Some(day));
    assert_eq!(returned.last_story_day, guard.last_story_day);
    assert_eq!(stories_ab(&world), stories_before);
    let rep_b_after = world.bots.bots.get(&firm_b).map_or(0, |bot| bot.reputation);
    assert_eq!(
        rep_b_after, rep_b_before,
        "reputation effect must not repeat after record churn"
    );
    let guard_after = world
        .leagues
        .npc_rivalry_daily_guards
        .get(&key_ab)
        .expect("daily guard remains bounded");
    assert_eq!(guard_after.last_effect_day, Some(day));
    assert_eq!(guard_after.last_story_day, guard.last_story_day);
}

#[test]
fn npc_quote_only_pairs_and_ranked_sku_selection_work() {
    let mut world = enabled_world(740);
    world.tape.entries.clear();
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .take(MAX_NPC_RIVALRY_QUOTE_SKUS)
        .find_map(|(sku, _)| {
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
            (owners.len() >= 2).then(|| (sku.clone(), owners[0].clone(), owners[1].clone()))
        })
        .expect("quote-only SKU in ranked quote sample with two owners");
    let (sku, firm_a, firm_b) = sku;
    let now = T0 + 4 * TICK;
    world.world_time_ms = now;
    world.refresh_npc_rivalries(now);
    let quote_only = world.leagues.npc_rivalries.values().find(|record| {
        record.shared_quote_skus.iter().any(|value| value == &sku)
            && record.shared_fill_skus.is_empty()
            && ((record.firm_a == firm_a && record.firm_b == firm_b)
                || (record.firm_a == firm_b && record.firm_b == firm_a))
    });
    assert!(
        quote_only.is_some(),
        "quote-only competition without fills must create a rivalry pair"
    );

    // Ranking: target SKU is lexicographically last after 25 tiny-fill SKUs
    // but has by far the largest activity score, so it must be selected in the
    // ranked quote prefix and form a quote+fill pair.
    let mut ranked = enabled_world(741);
    ranked.tape.entries.clear();
    let pairs: Vec<(String, String, String)> = ranked
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && ranked.is_sku_tradable(sku))
        .filter_map(|(sku, _)| {
            let book = ranked.liquidity_book(sku).ok()?;
            if !book.executable {
                return None;
            }
            let mut owners: Vec<String> = book
                .levels()
                .filter_map(|level| ranked.firm_id_for_actor_alias(&level.owner_id))
                .collect();
            owners.sort();
            owners.dedup();
            (owners.len() >= 2).then(|| (sku.clone(), owners[0].clone(), owners[1].clone()))
        })
        .collect();
    assert!(pairs.len() > 26);
    let (target_sku, firm_a, firm_b) = pairs
        .last()
        .cloned()
        .expect("lexicographically late quoted SKU");
    let actor_a = ranked.firm_actor_id(&firm_a).expect("actor a");
    let actor_b = ranked.firm_actor_id(&firm_b).expect("actor b");
    let earlier: Vec<String> = ranked
        .catalog
        .skus
        .keys()
        .filter(|sku| sku.as_str() < target_sku.as_str() && ranked.is_sku_tradable(sku))
        .take(25)
        .cloned()
        .collect();
    assert_eq!(earlier.len(), 25);
    let now = T0 + 6 * TICK;
    ranked.world_time_ms = now;
    for sku in &earlier {
        record_fill(&mut ranked, sku, &actor_a, "external_sector", 1, 10);
    }
    record_fill(&mut ranked, &target_sku, &actor_a, &actor_b, 100, 10_000);
    ranked.refresh_npc_rivalries(now);
    let key = if firm_a <= firm_b {
        format!("{firm_a}|{firm_b}")
    } else {
        format!("{firm_b}|{firm_a}")
    };
    let record = ranked
        .leagues
        .npc_rivalries
        .get(&key)
        .expect("ranked target pair exists");
    assert!(
        record
            .shared_quote_skus
            .iter()
            .any(|sku| sku == &target_sku)
    );
    assert!(record.shared_fill_skus.iter().any(|sku| sku == &target_sku));
    assert_eq!(record.top_sku.as_deref(), Some(target_sku.as_str()));
    assert!(record.shared_quote_skus.len() <= MAX_NPC_RIVALRY_SKUS);
    assert!(ranked.npc_rivalry_stats().tracked_shared_skus <= MAX_NPC_RIVALRY_PAIR_SKUS);
}

#[test]
fn signal_diffusion_pending_dedup_attention_cap_and_clone_parity() {
    use engine::world_events::state::SignalDelivery;

    let mut world = quiet_world_for_diffusion(742);
    let sku = stackable_sku(&world);
    let active: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && !world.leagues.bankrupt_firms.contains(&bot.id))
        .map(|bot| bot.id.clone())
        .collect();
    assert!(active.len() >= 4);
    let now = T0 + 6 * TICK;
    world.world_time_ms = now;
    world
        .rules
        .simulation
        .news_diffusion
        .max_recipients_per_signal = 3;
    world
        .rules
        .simulation
        .news_diffusion
        .attention_budget_per_agent = 1;
    let signal_id = world
        .publish_world_signal(
            SignalStream::News,
            "test_attention_cap",
            Some(&sku),
            None,
            180,
            5_000,
            8_000,
            now,
            10,
        )
        .expect("published signal");
    for firm in &active {
        world.world_events.signals.deliveries.push(SignalDelivery {
            signal_id: signal_id.saturating_add(100),
            stream: SignalStream::News,
            firm_id: firm.clone(),
            sku: sku.clone(),
            delta_bps: 100,
            attention_bps: 5_000,
            deliver_tick: 99_999,
            expires_tick: 99_999,
        });
    }
    let far_tick = u64::try_from(now.div_euclid(TICK).max(0))
        .unwrap_or(0)
        .saturating_add(10_000);
    for delivery in &mut world.world_events.signals.deliveries {
        delivery.deliver_tick = far_tick;
        delivery.expires_tick = far_tick;
    }
    let deliveries_before = world.world_events.signals.deliveries.clone();
    world.signal_diffusion_tick(now);
    assert_eq!(
        world.world_events.signals.last_tick_deliveries_created, 0,
        "existing pending deliveries must count toward the per-recipient attention cap"
    );
    assert_eq!(
        world.world_events.signals.deliveries, deliveries_before,
        "cap-rejected fan-out must not mutate existing deliveries"
    );

    // A pre-existing delivery for the same (signal, firm) pair must still
    // suppress duplicate fan-out under the borrowed pending-key lookup.
    let mut duplicate = quiet_world_for_diffusion(743);
    let dup_sku = stackable_sku(&duplicate);
    let dup_active: Vec<String> = duplicate
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && !duplicate.leagues.bankrupt_firms.contains(&bot.id))
        .map(|bot| bot.id.clone())
        .collect();
    duplicate.world_time_ms = now;
    duplicate
        .rules
        .simulation
        .news_diffusion
        .max_recipients_per_signal = 3;
    let dup_signal = duplicate
        .publish_world_signal(
            SignalStream::News,
            "test_pending_dedup",
            Some(&dup_sku),
            None,
            180,
            5_000,
            8_000,
            now,
            10,
        )
        .expect("published duplicate signal");
    for firm in &dup_active {
        duplicate
            .world_events
            .signals
            .deliveries
            .push(SignalDelivery {
                signal_id: dup_signal,
                stream: SignalStream::News,
                firm_id: firm.clone(),
                sku: dup_sku.clone(),
                delta_bps: 100,
                attention_bps: 5_000,
                deliver_tick: 99_999,
                expires_tick: 99_999,
            });
    }
    let dup_far_tick = u64::try_from(now.div_euclid(TICK).max(0))
        .unwrap_or(0)
        .saturating_add(10_000);
    for delivery in &mut duplicate.world_events.signals.deliveries {
        delivery.deliver_tick = dup_far_tick;
        delivery.expires_tick = dup_far_tick;
    }
    let dup_deliveries_before = duplicate.world_events.signals.deliveries.clone();
    duplicate.signal_diffusion_tick(now);
    assert_eq!(
        duplicate.world_events.signals.last_tick_deliveries_created,
        0
    );
    assert_eq!(
        duplicate.world_events.signals.deliveries,
        dup_deliveries_before
    );
    assert!(
        duplicate
            .world_events
            .signals
            .signals
            .iter()
            .all(|signal| signal.fanout_done)
    );

    // Deterministic clone parity across identical signal boards/delivery runs.
    let mut left = quiet_world_for_diffusion(744);
    let mut right = left.clone();
    let parity_sku = stackable_sku(&left);
    for world in [&mut left, &mut right] {
        world.world_time_ms = now;
        for (source, delta, ttl) in [("parity_a", 120, 12), ("parity_b", -90, 8)] {
            world
                .publish_world_signal(
                    SignalStream::News,
                    source,
                    Some(&parity_sku),
                    None,
                    delta,
                    4_500,
                    9_000,
                    now,
                    ttl,
                )
                .expect("parity signal published");
        }
        world.signal_diffusion_tick(now);
    }
    assert_eq!(left.world_events.signals, right.world_events.signals);
    for firm in left
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
    {
        assert_eq!(
            left.agent_signal_memory(&firm),
            right.agent_signal_memory(&firm),
            "signal memory differs for {firm}"
        );
    }
}

#[test]
fn npc_rivalry_incremental_tape_cache_matches_cold_rebuild() {
    let mut warm = enabled_world(745);
    let bots: Vec<(String, String)> = warm
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .take(2)
        .collect();
    assert_eq!(bots.len(), 2);
    let (_, actor_a) = bots[0].clone();
    let (_, actor_b) = bots[1].clone();
    let sku = stackable_sku(&warm);
    let now = T0 + 12 * TICK;
    warm.world_time_ms = now;
    record_fill(&mut warm, &sku, &actor_a, &actor_b, 3, 4_000);
    record_fill(&mut warm, &sku, &actor_a, "external_sector", 2, 1_500);
    warm.refresh_npc_rivalries(now);
    assert!(!warm.leagues.npc_rivalries.is_empty());

    // Clone resets the transient tape cache while keeping persisted state.
    let mut cold = warm.clone();
    warm.market.orders.clear();
    cold.market.orders.clear();
    warm.liquidity.desks.clear();
    cold.liquidity.desks.clear();
    let later = now + TICK;
    warm.world_time_ms = later;
    cold.world_time_ms = later;
    record_fill(&mut warm, &sku, &actor_b, &actor_a, 5, 6_500);
    record_fill(&mut cold, &sku, &actor_b, &actor_a, 5, 6_500);
    warm.refresh_npc_rivalries(later);
    cold.refresh_npc_rivalries(later);

    assert_eq!(warm.leagues, cold.leagues);
    assert_eq!(warm.leagues.npc_rivalries, cold.leagues.npc_rivalries);
    assert_eq!(warm.world_events, cold.world_events);
    assert!(
        warm.leagues
            .npc_rivalries
            .values()
            .any(|record| { record.shared_fill_skus.iter().any(|value| value == &sku) })
    );
}
