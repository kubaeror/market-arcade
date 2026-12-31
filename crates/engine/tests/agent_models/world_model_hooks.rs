//! World-level agent model behavior, learning, order differentiation and hooks.

use domain::enums::Venue;
use engine::market::{OrderSide, OrderStatus};
use engine::mib::MibSignal;
use engine::sim::bots::{
    AgentModelState, AgentOrderSide, AgentSignalKind, MAX_AGENT_MODEL_STATE_BYTES,
    MAX_PERSISTED_SIGNAL_ENTRIES, compute_agent_reservation_quote,
};
use engine::world::World;

use super::support::{cfg_i64, isolated_market_maker_world, legacy_world};

#[test]
fn world_agents_respond_heterogeneously_to_news_and_queue_state_is_bounded() {
    let mut world = legacy_world();
    let ids: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "flipper")
        .map(|bot| bot.id.clone())
        .take(2)
        .collect();
    assert!(ids.len() >= 2, "need two flipper firms");
    let value_id = ids[0].clone();
    let momentum_id = ids[1].clone();
    if let Some(bot) = world.bots.bots.get_mut(&value_id) {
        bot.strategy_traits = vec!["value_hunter".to_string(), "news_sensitive".to_string()];
    }
    if let Some(bot) = world.bots.bots.get_mut(&momentum_id) {
        bot.strategy_traits = vec!["momentum_reader".to_string(), "risk_seeking".to_string()];
    }
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("stackable sku");

    let value_before = world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote");
    let momentum_before = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote");
    assert_eq!(
        value_before,
        world
            .agent_reservation_price(&value_id, &sku)
            .expect("repeat"),
        "world reservation read must be deterministic"
    );
    world
        .rules
        .simulation
        .agent_models
        .max_signal_memory_entries = 3;
    let config = world.rules.simulation.agent_models.clone();
    let current_tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);

    // Public news signal becomes visible homogeneously; traits/attention make reactions differ.
    world.mib.collected.push(MibSignal::AttentionSignal {
        sku: Some(sku.clone()),
        score_bps: 4_000,
        reason: "test_news_shock".to_string(),
        related_id: None,
    });
    let value_after = world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote after news");
    let momentum_after = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote after news");
    let value_move = (value_after.fair_cents - value_before.fair_cents).abs();
    let momentum_move = (momentum_after.fair_cents - momentum_before.fair_cents).abs();
    assert!(value_move > 0 && momentum_move > 0);
    assert_ne!(value_move, momentum_move);
    assert!(
        (value_after.signal_bps).abs() <= cfg_i64(config.max_belief_deviation_bps)
            && (momentum_after.signal_bps).abs() <= cfg_i64(config.max_belief_deviation_bps)
    );

    // Future signals cannot be injected; current signals enter the bounded persisted queue.
    assert!(
        !world.record_agent_signal(
            &value_id,
            &sku,
            900,
            AgentSignalKind::News,
            current_tick + 5
        ),
        "future signal ticks must be rejected"
    );
    assert_eq!(
        world
            .agent_model_state(&value_id)
            .expect("state")
            .signal_memory
            .len(),
        0
    );
    let before_future_noise = world
        .agent_reservation_price(&value_id, &sku)
        .expect("quote before future signal");
    for index in 0..32 {
        assert!(world.record_agent_signal(
            &value_id,
            &sku,
            200 + i64::from(index) * 10,
            AgentSignalKind::News,
            current_tick
        ));
    }
    let state = world.agent_model_state(&value_id).expect("state");
    let cap = usize::from(config.max_signal_memory_entries).clamp(1, MAX_PERSISTED_SIGNAL_ENTRIES);
    assert!(
        state.signal_memory.len() <= cap,
        "signal queue cap exceeded: {} > {cap}",
        state.signal_memory.len()
    );
    assert!(
        state
            .signal_memory
            .iter()
            .all(|entry| { entry.delta_bps.abs() <= 2_000 && entry.observed_tick <= current_tick })
    );
    let bytes = world.agent_model_state_bytes(&value_id).expect("bytes");
    assert!(
        bytes <= MAX_AGENT_MODEL_STATE_BYTES,
        "state bytes {bytes} exceed budget {MAX_AGENT_MODEL_STATE_BYTES}"
    );
    assert!(state.learned_bias_bps.abs() <= cfg_i64(config.max_belief_deviation_bps));
    let after_record = world
        .agent_reservation_price(&value_id, &sku)
        .expect("quote after queued signal");
    assert_ne!(before_future_noise.fair_cents, after_record.fair_cents);

    // Uncollected pending MIB signals (future/uncollected news) must not influence models.
    let before_pending = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("quote before pending");
    world.emit_mib(MibSignal::AttentionSignal {
        sku: Some(sku.clone()),
        score_bps: 5_000,
        reason: "uncollected_future_news".to_string(),
        related_id: None,
    });
    let after_pending = world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("quote after pending");
    assert_eq!(
        before_pending, after_pending,
        "uncollected pending signals must not be visible to agent models"
    );
}

#[test]
fn learning_changes_future_behavior_deterministically_within_bounds() {
    let mut first = legacy_world();
    let mut second = first.clone();
    let firm_id = first
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "flipper")
        .map(|bot| bot.id.clone())
        .expect("flipper");
    let sku = first
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.stackable && first.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    let tick = u64::try_from(first.world_time_ms / first.rules.tick_ms.max(1)).unwrap_or(0);
    let before_quote = first
        .agent_reservation_price(&firm_id, &sku)
        .expect("before quote");
    let before_state = first.agent_model_state(&firm_id).expect("state").clone();
    assert_eq!(before_state.learning_steps, 0);

    assert!(first.record_agent_realized_outcome(&firm_id, &sku, 1_500, tick));
    assert!(second.record_agent_realized_outcome(&firm_id, &sku, 1_500, tick));
    assert!(!first.record_agent_realized_outcome(&firm_id, &sku, 1_500, tick + 10));

    let first_state = first.agent_model_state(&firm_id).expect("state").clone();
    let second_state = second.agent_model_state(&firm_id).expect("state").clone();
    assert_eq!(first_state, second_state, "learning must be deterministic");
    assert_eq!(first_state.learning_steps, 1);
    assert!(first_state.learned_bias_bps > 0);
    assert!(
        first_state.learned_bias_bps.abs()
            <= cfg_i64(first.rules.simulation.agent_models.max_belief_deviation_bps)
    );
    let after_quote = first
        .agent_reservation_price(&firm_id, &sku)
        .expect("after quote");
    assert_ne!(
        before_quote.fair_cents, after_quote.fair_cents,
        "learned belief must change future reservation prices"
    );
    assert!(after_quote.fair_cents >= before_quote.fair_cents);

    // Repeated outcomes must stay bounded by the configured belief cap.
    let max_dev = cfg_i64(first.rules.simulation.agent_models.max_belief_deviation_bps);
    for _ in 0..400 {
        let _ = first.record_agent_realized_outcome(&firm_id, &sku, 2_000, tick);
    }
    let saturated = first.agent_model_state(&firm_id).expect("state");
    assert!(saturated.learned_bias_bps.abs() <= max_dev);
    assert_eq!(saturated.learned_bias_bps, max_dev);
    let quote = first
        .agent_reservation_price(&firm_id, &sku)
        .expect("saturated quote");
    assert!(quote.signal_bps.abs() <= max_dev);
    assert!(quote.signal_bps > 0);

    // Negative outcomes learn in the opposite direction and remain bounded.
    let mut loser = legacy_world();
    let loser_id = loser
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "flipper")
        .map(|bot| bot.id.clone())
        .expect("flipper");
    let loser_tick = u64::try_from(loser.world_time_ms / loser.rules.tick_ms.max(1)).unwrap_or(0);
    for _ in 0..400 {
        let _ = loser.record_agent_realized_outcome(&loser_id, &sku, -2_000, loser_tick);
    }
    let loser_state = loser.agent_model_state(&loser_id).expect("state");
    let loser_max = cfg_i64(loser.rules.simulation.agent_models.max_belief_deviation_bps);
    assert!(loser_state.learned_bias_bps.abs() <= loser_max);
    assert_eq!(loser_state.learned_bias_bps, -loser_max);
    assert!(loser_state.learning_steps >= 400);

    // Empty SKU is the explicit aggregate-only outcome path: it updates
    // learned beliefs but never writes per-SKU signal memory.
    let mut aggregate = legacy_world();
    let aggregate_id = aggregate
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let aggregate_tick =
        u64::try_from(aggregate.world_time_ms / aggregate.rules.tick_ms.max(1)).unwrap_or(0);
    assert!(aggregate.record_agent_realized_outcome(&aggregate_id, "", 1_000, aggregate_tick));
    let aggregate_state = aggregate
        .agent_model_state(&aggregate_id)
        .expect("aggregate state");
    assert_eq!(aggregate_state.learning_steps, 1);
    assert!(aggregate_state.learned_bias_bps > 0);
    assert!(aggregate_state.signal_memory.is_empty());
}

#[test]
fn same_archetype_market_makers_place_different_orders_under_identical_state() {
    let make_world = |traits: [&str; 3]| isolated_market_maker_world(true, traits);
    let (mut value_world, value_id, value_actor, sku) =
        make_world(["value_hunter", "patient_entry", "risk_averse"]);
    let (mut momentum_world, momentum_id, momentum_actor, _) =
        make_world(["momentum_reader", "fast_reaction", "risk_seeking"]);
    let value_profile = value_world
        .agent_behavior_profile(&value_id)
        .expect("value profile");
    let momentum_profile = momentum_world
        .agent_behavior_profile(&momentum_id)
        .expect("momentum profile");
    assert_ne!(value_profile, momentum_profile);
    let value_quote = value_world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote");
    let momentum_quote = momentum_world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote");
    assert_ne!(
        value_quote, momentum_quote,
        "different traits must produce different model reservation quotes"
    );
    let open_orders = |world: &World, actor_id: &str| {
        let mut orders: Vec<(String, i64, u64)> = world
            .market
            .orders
            .values()
            .filter(|order| {
                order.owner_id == actor_id
                    && order.sku == sku
                    && order.status.is_open()
                    && order.status != OrderStatus::Cancelled
            })
            .map(|order| {
                (
                    format!("{:?}", order.side),
                    order.price_cents.unwrap_or(0),
                    order.qty,
                )
            })
            .collect();
        orders.sort();
        orders
    };
    // Seed liquidity directly at the identical initial state so the order
    // comparison observes model-driven quotes without a later fractional-cent
    // reference tick sweeping a since-stale quote off the book.
    value_world.bots_seed_initial_liquidity(value_world.world_time_ms);
    momentum_world.bots_seed_initial_liquidity(momentum_world.world_time_ms);
    let value_orders = open_orders(&value_world, &value_actor);
    let momentum_orders = open_orders(&momentum_world, &momentum_actor);
    value_world.advance_ticks(8);
    momentum_world.advance_ticks(8);
    let value_after = value_world
        .agent_reservation_price(&value_id, &sku)
        .expect("value quote after");
    let momentum_after = momentum_world
        .agent_reservation_price(&momentum_id, &sku)
        .expect("momentum quote after");
    assert_ne!(
        value_after, momentum_after,
        "traits must keep producing different quotes after ticks"
    );
    assert_ne!(
        value_after.bid_cents, momentum_after.bid_cents,
        "quotes: value {value_after:?} momentum {momentum_after:?}"
    );
    assert!(
        !value_orders.is_empty(),
        "value market maker must quote {sku} under {value_id}"
    );
    assert!(
        !momentum_orders.is_empty(),
        "momentum market maker must quote {sku} under {momentum_id}"
    );
    assert_ne!(
        value_orders, momentum_orders,
        "same archetype/state with different traits must place different quotes/orders"
    );
    assert!(
        value_orders
            .iter()
            .any(|(side, _, _)| side == &format!("{:?}", OrderSide::Buy))
    );
    assert!(
        momentum_world
            .agent_reservation_price(&momentum_id, &sku)
            .is_some()
    );
    let _ = value_world.agent_order_intention(&value_id, &sku, AgentOrderSide::Buy, 4);
}

#[test]
fn forecast_and_signal_hooks_expose_bounded_inputs_without_lookahead() {
    let mut world = legacy_world();
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "analyst")
        .or_else(|| world.bots.bots.values().find(|bot| bot.is_active()))
        .map(|bot| bot.id.clone())
        .expect("bot");
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    let inputs = world
        .agent_forecast_inputs(&firm_id, &sku)
        .expect("forecast hook");
    assert!(inputs.fvm_cents > 0);
    assert!(inputs.fundamental_anchor_cents > 0);
    assert!(inputs.volatility_bps >= 0);
    assert!(inputs.spread_hint_bps > 0);
    let config = world.rules.simulation.agent_models.clone();
    let state = AgentModelState::default();
    let profile = world
        .agent_effective_behavior_profile(&firm_id)
        .expect("profile");
    let quote = compute_agent_reservation_quote(&profile, &state, &inputs, &config);
    assert_eq!(
        Some(quote),
        world.agent_reservation_price(&firm_id, &sku),
        "world read helper must agree with pure model"
    );
    let view = world.agent_model_read_view(&firm_id).expect("view");
    assert_eq!(view.profile, profile);
    assert!(view.signal_queue_len <= MAX_PERSISTED_SIGNAL_ENTRIES);
    let total = world.agent_model_state_bytes_total();
    assert!(
        total
            <= world
                .bots
                .active_count()
                .saturating_mul(MAX_AGENT_MODEL_STATE_BYTES)
    );

    // Future-dated world events are not consulted by the model hook.
    let before = world.agent_forecast_inputs(&firm_id, &sku).expect("inputs");
    let future_ms = world.world_time_ms.saturating_add(86_400_000);
    if let Some(event) = world.world_events.events.first_mut() {
        event.start_at_ms = future_ms;
        event.end_at_ms = future_ms.saturating_add(3_600_000);
    }
    let after = world.agent_forecast_inputs(&firm_id, &sku).expect("inputs");
    assert_eq!(
        before, after,
        "future events must not leak into model inputs"
    );
    let inputs_again = world.agent_forecast_inputs(&firm_id, &sku).expect("inputs");
    assert_eq!(after, inputs_again, "forecast hook must be deterministic");
    let _ = Venue::Market;
}
