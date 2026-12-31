//! Bounded heterogeneous signal diffusion, routing caps and source credibility.

use std::collections::BTreeSet;

use engine::world::World;
use engine::world_events::SignalStream;
use engine::world_events::news::ArticleDraft;
use engine::world_events::signals::neutral_news_signal_delta_bps;

use super::support::{
    T0, TICK, first_active_with_archetype, quiet_world_for_diffusion, quiet_world_with,
    stackable_sku,
};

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
