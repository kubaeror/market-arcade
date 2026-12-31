//! Agent model state budgets, multi-byte SKUs, hydration, disabled mode and
//! generated population profiles.

use std::collections::BTreeSet;

use engine::economy::money_supply;
use engine::market::OrderStatus;
use engine::sim::bots::{
    AgentModelState, AgentSignalKind, AgentSignalMemory, MAX_AGENT_MODEL_STATE_BYTES,
    MAX_PERSISTED_LEARNING_STEPS, MAX_PERSISTED_SIGNAL_ENTRIES, MAX_SIGNAL_SKU_LEN,
};
use engine::world::World;

use super::support::{
    cfg_i64, enabled_world, isolated_market_maker_world, legacy_world,
    world_with_agent_models_enabled, worst_case_model_state,
};

#[test]
fn multi_byte_skus_and_worst_case_state_stay_within_budget() {
    let mut world = legacy_world();
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
    let boundary_sku = format!("{}😀", "a".repeat(MAX_SIGNAL_SKU_LEN - 1));
    let cjk_sku = "皮肤".repeat(40);
    let emoji_sku = "😀".repeat(40);
    let mixed_sku = format!("{}é{}", "皮".repeat(30), "😀".repeat(10));
    for (sku, kind) in [
        (boundary_sku.as_str(), AgentSignalKind::News),
        (cjk_sku.as_str(), AgentSignalKind::Analyst),
        (emoji_sku.as_str(), AgentSignalKind::Private),
        (mixed_sku.as_str(), AgentSignalKind::Flow),
    ] {
        assert!(world.record_agent_signal(&firm_id, sku, 500, kind, tick));
    }
    let state = world.agent_model_state(&firm_id).expect("state");
    assert!(
        state
            .signal_memory
            .iter()
            .any(|entry| { entry.sku == "a".repeat(MAX_SIGNAL_SKU_LEN - 1) })
    );
    for entry in &state.signal_memory {
        assert!(entry.sku.len() <= MAX_SIGNAL_SKU_LEN);
        assert!(entry.sku.is_char_boundary(entry.sku.len()));
        assert!(std::str::from_utf8(entry.sku.as_bytes()).is_ok());
    }
    assert!(world.agent_model_state_bytes(&firm_id).expect("bytes") <= MAX_AGENT_MODEL_STATE_BYTES);

    let config = world.rules.simulation.agent_models.clone();
    let max_dev = cfg_i64(config.max_belief_deviation_bps);
    let huge_tick = u64::MAX / 2;
    let mut worst = worst_case_model_state(huge_tick);
    worst.enforce_caps(&config, huge_tick);
    assert!(worst.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert!(worst.signal_memory.len() < MAX_PERSISTED_SIGNAL_ENTRIES);
    assert!(worst.learning_steps <= MAX_PERSISTED_LEARNING_STEPS);
    assert_eq!(worst.last_decision_tick, Some(huge_tick));
    assert!(worst.learned_bias_bps.abs() <= max_dev);
    assert!(worst.learned_value_weight_delta_bps.abs() <= 1_000);
    let mut idempotent = worst.clone();
    idempotent.enforce_caps(&config, huge_tick);
    assert_eq!(idempotent, worst, "hydration clamping must be idempotent");

    let mut value = world.to_snapshot_value().expect("snapshot");
    let current_tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
    let raw_state = serde_json::to_value(worst_case_model_state(current_tick)).expect("state json");
    if let Some(bot) = value
        .get_mut("bots")
        .and_then(|bots| bots.get_mut("bots"))
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|bots| bots.get_mut(&firm_id))
        .and_then(serde_json::Value::as_object_mut)
    {
        bot.insert("model_state".to_string(), raw_state);
    }
    let hydrated = World::from_snapshot_value(value.clone()).expect("hydrate worst case");
    let hydrated_again = World::from_snapshot_value(value).expect("hydrate worst case again");
    let hydrated_state = hydrated
        .agent_model_state(&firm_id)
        .expect("hydrated state");
    assert_eq!(
        hydrated_state,
        hydrated_again.agent_model_state(&firm_id).expect("state")
    );
    assert!(hydrated_state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert!(hydrated_state.signal_memory.len() < MAX_PERSISTED_SIGNAL_ENTRIES);
    assert!(hydrated_state.learning_steps <= MAX_PERSISTED_LEARNING_STEPS);
    assert_eq!(hydrated_state.last_decision_tick, Some(current_tick));
    assert!(hydrated_state.learned_bias_bps.abs() <= max_dev);
    assert_eq!(
        hydrated.agent_model_state_bytes(&firm_id),
        Some(hydrated_state.serialized_bytes())
    );
}

#[test]
fn snapshot_hydration_truncates_overlong_multi_byte_skus_safely() {
    let world = legacy_world();
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let current_tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
    let overlong_skus = [
        format!("a{}😀", "a".repeat(MAX_SIGNAL_SKU_LEN - 2)),
        format!("b{}😀", "皮".repeat(40)),
        format!("c{}", "😀".repeat(40)),
        format!("d{}é{}", "皮".repeat(30), "😀".repeat(10)),
        format!("e{}{}", "a".repeat(55), "😀".repeat(10)),
        format!("f{}", "é".repeat(50)),
    ];
    let raw_state = AgentModelState {
        learned_bias_bps: 999_999,
        learned_value_weight_delta_bps: -999_999,
        learning_steps: u32::MAX,
        signal_memory: overlong_skus
            .iter()
            .enumerate()
            .map(|(index, sku)| AgentSignalMemory {
                sku: sku.clone(),
                delta_bps: 99_999,
                observed_tick: current_tick,
                kind: if index % 2 == 0 {
                    AgentSignalKind::News
                } else {
                    AgentSignalKind::Private
                },
            })
            .collect(),
        last_decision_tick: Some(u64::MAX),
    };
    assert!(
        overlong_skus
            .iter()
            .all(|sku| sku.len() > MAX_SIGNAL_SKU_LEN && !sku.is_ascii())
    );
    let mut value = world.to_snapshot_value().expect("snapshot");
    if let Some(bot) = value
        .get_mut("bots")
        .and_then(|bots| bots.get_mut("bots"))
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|bots| bots.get_mut(&firm_id))
        .and_then(serde_json::Value::as_object_mut)
    {
        bot.insert(
            "model_state".to_string(),
            serde_json::to_value(raw_state).expect("state json"),
        );
    }
    let hydrated = World::from_snapshot_value(value.clone()).expect("hydrate multi-byte state");
    let hydrated_again = World::from_snapshot_value(value).expect("hydrate multi-byte again");
    let state = hydrated.agent_model_state(&firm_id).expect("state");
    assert_eq!(
        state,
        hydrated_again.agent_model_state(&firm_id).expect("state"),
        "multi-byte hydration must be deterministic"
    );
    assert_eq!(state.signal_memory.len(), overlong_skus.len());
    assert_eq!(
        state.signal_memory[0].sku,
        "a".repeat(MAX_SIGNAL_SKU_LEN - 1)
    );
    for entry in &state.signal_memory {
        assert!(entry.sku.len() <= MAX_SIGNAL_SKU_LEN);
        assert!(entry.sku.is_char_boundary(entry.sku.len()));
        assert!(std::str::from_utf8(entry.sku.as_bytes()).is_ok());
        assert!(entry.delta_bps.abs() <= 2_000);
    }
    assert!(state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert!(state.learning_steps <= MAX_PERSISTED_LEARNING_STEPS);
    assert_eq!(state.last_decision_tick, Some(current_tick));
    let config = hydrated.rules.simulation.agent_models.clone();
    let max_dev = cfg_i64(config.max_belief_deviation_bps);
    assert!(state.learned_bias_bps.abs() <= max_dev);
    assert!(state.learned_value_weight_delta_bps.abs() <= 1_000);
    assert_eq!(
        hydrated.agent_model_state_bytes(&firm_id),
        Some(state.serialized_bytes())
    );
}

#[test]
fn write_path_byte_budget_prunes_deterministically() {
    let run_sequence = || {
        let mut world = legacy_world();
        let firm_id = world
            .bots
            .bots
            .values()
            .find(|bot| bot.is_active())
            .map(|bot| bot.id.clone())
            .expect("bot");
        let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
        let skus: Vec<String> = (0..MAX_PERSISTED_SIGNAL_ENTRIES)
            .map(|index| {
                let mut sku = "\"".repeat(MAX_SIGNAL_SKU_LEN - 1);
                sku.push(char::from(b'0' + u8::try_from(index).unwrap_or(0)));
                sku
            })
            .collect();
        assert!(skus.iter().all(|sku| sku.len() == MAX_SIGNAL_SKU_LEN));
        for (index, sku) in skus.iter().enumerate() {
            assert!(world.record_agent_signal(
                &firm_id,
                sku,
                500 + i64::try_from(index).unwrap_or(0),
                AgentSignalKind::News,
                tick
            ));
            let bytes = world.agent_model_state_bytes(&firm_id).expect("bytes");
            assert!(
                bytes <= MAX_AGENT_MODEL_STATE_BYTES,
                "write {index} bytes {bytes} exceed budget"
            );
        }
        let state = world.agent_model_state(&firm_id).expect("state").clone();
        let config = world.rules.simulation.agent_models.clone();
        let mut idempotent = state.clone();
        idempotent.enforce_caps(&config, tick);
        assert_eq!(
            idempotent, state,
            "write-path budget enforcement is idempotent"
        );
        (state, world)
    };
    let (first_state, first_world) = run_sequence();
    let (second_state, second_world) = run_sequence();
    assert_eq!(
        first_state, second_state,
        "write-path pruning must be deterministic"
    );
    assert_eq!(
        first_world.to_snapshot_value().expect("snapshot"),
        second_world.to_snapshot_value().expect("snapshot")
    );
    assert!(first_state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert!(
        first_state.signal_memory.len() < MAX_PERSISTED_SIGNAL_ENTRIES,
        "worst-case writes must trigger oldest-entry pruning"
    );
    assert!(first_state.signal_memory.iter().all(|entry| {
        entry.sku.len() <= MAX_SIGNAL_SKU_LEN
            && entry.sku.is_char_boundary(entry.sku.len())
            && entry.delta_bps.abs() <= 2_000
    }));
    let newest_sku = format!("{}5", "\"".repeat(MAX_SIGNAL_SKU_LEN - 1));
    assert!(
        first_state
            .signal_memory
            .iter()
            .any(|entry| entry.sku == newest_sku),
        "newest worst-case write must be retained"
    );
    let oldest_sku = format!("{}0", "\"".repeat(MAX_SIGNAL_SKU_LEN - 1));
    assert!(
        !first_state
            .signal_memory
            .iter()
            .any(|entry| entry.sku == oldest_sku),
        "oldest worst-case entries must be pruned first"
    );
}

#[test]
fn disabled_agent_models_keep_legacy_behavior_and_empty_state() {
    let (mut value_world, value_id, value_actor, sku) =
        isolated_market_maker_world(false, ["value_hunter", "patient_entry", "risk_averse"]);
    let (mut momentum_world, momentum_id, momentum_actor, _) =
        isolated_market_maker_world(false, ["momentum_reader", "fast_reaction", "risk_seeking"]);
    assert!(
        value_world
            .agent_reservation_price(&value_id, &sku)
            .is_none(),
        "disabled model read hooks must not expose model quotes"
    );
    assert!(
        value_world.agent_forecast_inputs(&value_id, &sku).is_none(),
        "disabled model forecast hook must be absent"
    );
    value_world.advance_ticks(8);
    momentum_world.advance_ticks(8);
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
    // Seed liquidity directly at the post-advance state so a fractional-cent
    // reference tick does not stale-cancel the just-placed quote before this
    // legacy-behavior comparison.
    value_world.bots_seed_initial_liquidity(value_world.world_time_ms);
    momentum_world.bots_seed_initial_liquidity(momentum_world.world_time_ms);
    let value_orders = open_orders(&value_world, &value_actor);
    let momentum_orders = open_orders(&momentum_world, &momentum_actor);
    assert!(!value_orders.is_empty(), "disabled MM must still quote");
    assert_eq!(
        value_orders, momentum_orders,
        "disabled mode must ignore trait profiles/attention"
    );
    for bot in value_world.bots.bots.values() {
        assert!(
            bot.model_state.is_empty(),
            "disabled mode must not persist model state for {}",
            bot.id
        );
    }
    let tick =
        u64::try_from(value_world.world_time_ms / value_world.rules.tick_ms.max(1)).unwrap_or(0);
    assert!(!value_world.record_agent_signal(&value_id, &sku, 250, AgentSignalKind::News, tick));
    assert!(!value_world.record_agent_realized_outcome(&value_id, &sku, 500, tick));
    assert!(
        value_world
            .agent_model_state(&value_id)
            .expect("state")
            .is_empty()
    );
    let mut disabled_snapshot = value_world.to_snapshot_value().expect("snapshot");
    if let Some(bot) = disabled_snapshot
        .get_mut("bots")
        .and_then(|bots| bots.get_mut("bots"))
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|bots| bots.get_mut(&value_id))
        .and_then(serde_json::Value::as_object_mut)
    {
        bot.insert(
            "model_state".to_string(),
            serde_json::to_value(worst_case_model_state(tick)).expect("state"),
        );
    }
    let hydrated =
        World::from_snapshot_value(disabled_snapshot).expect("disabled snapshot hydrates");
    assert!(
        hydrated
            .agent_model_state(&value_id)
            .expect("state")
            .is_empty(),
        "disabled hydration must drop persisted model state"
    );
    let (mut enabled_world, enabled_id, _, enabled_sku) =
        isolated_market_maker_world(true, ["value_hunter", "patient_entry", "risk_averse"]);
    assert!(
        enabled_world
            .agent_reservation_price(&enabled_id, &enabled_sku)
            .is_some()
    );
    enabled_world.advance_ticks(8);
    assert!(
        enabled_world
            .bots
            .bots
            .values()
            .any(|bot| !bot.model_state.is_empty())
    );
    let _ = momentum_id;
}

#[test]
fn generated_population_profiles_are_distinct_bounded_and_snapshot_safe() {
    let mut first = enabled_world(730);
    let mut second = enabled_world(730);
    let mut titles: BTreeSet<(i64, i64, i64, i64)> = BTreeSet::new();
    for bot in first.bots.bots.values().filter(|bot| bot.is_active()) {
        let profile = first.agent_behavior_profile(&bot.id).expect("profile");
        let config = &first.rules.simulation.agent_models;
        assert!(profile.value_weight_bps <= cfg_i64(config.max_model_weight_bps));
        assert!(profile.momentum_weight_bps <= cfg_i64(config.max_model_weight_bps));
        assert!(profile.risk_aversion_bps <= 10_000);
        assert!(profile.attention_limit >= 1);
        assert!(profile.horizon_ticks <= config.memory_horizon_ticks);
        assert!(profile.private_signal_bias.abs() <= cfg_i64(config.max_belief_deviation_bps));
        assert!(profile.learning_rate_bps <= cfg_i64(config.learning_rate_bps));
        titles.insert((
            profile.value_weight_bps,
            profile.momentum_weight_bps,
            profile.risk_aversion_bps,
            profile.private_signal_bias,
        ));
    }
    assert!(
        titles.len() >= 8,
        "generated agents must use heterogeneous profiles, got {} distinct",
        titles.len()
    );
    // Visibility helpers bound focus and attention per agent.
    let sample = first
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let focus = first.agent_focus_skus(&sample);
    let profile = first.agent_behavior_profile(&sample).expect("profile");
    assert!(focus.len() <= usize::from(profile.attention_limit));
    assert!(
        focus.len() <= usize::from(first.rules.simulation.agent_models.max_focus_skus_per_agent)
    );

    // Run real activity, then verify conservation, determinism and bounded model state.
    first.advance_ticks(24);
    second.advance_ticks(24);
    assert_eq!(
        first.to_snapshot_value().expect("first snapshot"),
        second.to_snapshot_value().expect("second snapshot"),
        "same seed must produce identical agent model state"
    );
    let supply = money_supply(&first);
    assert_eq!(supply.conservation_residual_cents, 0);
    first.validate_supply_ledger().expect("ledger reconciles");
    let config = first.rules.simulation.agent_models.clone();
    let max_dev = cfg_i64(config.max_belief_deviation_bps);
    let max_signal =
        usize::from(config.max_signal_memory_entries).clamp(1, MAX_PERSISTED_SIGNAL_ENTRIES);
    let mut total_bytes = 0usize;
    let mut nonempty = 0usize;
    for bot in first.bots.bots.values().filter(|bot| bot.is_active()) {
        let state = first.agent_model_state(&bot.id).expect("state");
        assert!(state.learned_bias_bps.abs() <= max_dev);
        assert!(state.signal_memory.len() <= max_signal);
        assert!(
            state
                .signal_memory
                .iter()
                .all(|entry| { entry.delta_bps.abs() <= 2_000 && entry.sku.len() <= 64 })
        );
        let bytes = first.agent_model_state_bytes(&bot.id).expect("bytes");
        assert!(bytes <= MAX_AGENT_MODEL_STATE_BYTES);
        total_bytes = total_bytes.saturating_add(bytes);
        if !state.is_empty() {
            nonempty += 1;
        }
    }
    assert!(nonempty > 0, "agent activity must persist model state");
    let active = first.bots.active_count();
    assert!(total_bytes <= active.saturating_mul(MAX_AGENT_MODEL_STATE_BYTES));
    let metrics = first.agent_model_metrics();
    assert_eq!(metrics.active_agents, active);
    assert_eq!(metrics.agents_with_state, nonempty);
    assert!(metrics.total_state_bytes <= metric_bytes_cap(active));
    eprintln!(
        "agent model state measurement: active={} with_state={} signals={} total_bytes={} max_bytes={}",
        metrics.active_agents,
        metrics.agents_with_state,
        metrics.total_signal_entries,
        metrics.total_state_bytes,
        metrics.max_state_bytes
    );
    let view = first.agent_model_read_view(&sample).expect("read view");
    assert_eq!(view.firm_id, sample);
    assert!(view.state_bytes <= MAX_AGENT_MODEL_STATE_BYTES);

    // Snapshot roundtrip preserves the bounded state.
    let mut value = first.to_snapshot_value().expect("snapshot");
    let snapshot_bytes = serde_json::to_vec(&value).map_or(0, |bytes| bytes.len());
    eprintln!("agent model snapshot bytes: {snapshot_bytes}");
    let decoded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    for bot in first.bots.bots.values().filter(|bot| bot.is_active()) {
        assert_eq!(
            first.agent_model_state(&bot.id),
            decoded.agent_model_state(&bot.id),
            "model state must survive snapshot roundtrip for {}",
            bot.id
        );
    }
    // Hydration clamps hand-edited/legacy over-cap model state and defaults
    // missing `model_state` fields cleanly.
    let active_ids: Vec<String> = first
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .collect();
    let corrupt_id = active_ids[0].clone();
    let legacy_id = active_ids[1].clone();
    let corrupt_state = serde_json::json!({
        "learned_bias_bps": 99_999_999_i64,
        "learned_value_weight_delta_bps": -99_999_999_i64,
        "learning_steps": 7,
        "signal_memory": [
            {
                "sku": "x".repeat(300),
                "delta_bps": 99_999,
                "observed_tick": 0,
                "kind": "news"
            }
        ],
        "last_decision_tick": 1
    });
    if let Some(bots) = value
        .get_mut("bots")
        .and_then(|bots| bots.get_mut("bots"))
        .and_then(serde_json::Value::as_object_mut)
    {
        if let Some(bot) = bots
            .get_mut(&corrupt_id)
            .and_then(serde_json::Value::as_object_mut)
        {
            bot.insert("model_state".to_string(), corrupt_state);
        }
        if let Some(bot) = bots
            .get_mut(&legacy_id)
            .and_then(serde_json::Value::as_object_mut)
        {
            bot.remove("model_state");
        }
    }
    let hydrated = World::from_snapshot_value(value).expect("decode corrupted/legacy model state");
    let clamped = hydrated.agent_model_state(&corrupt_id).expect("state");
    assert!(clamped.learned_bias_bps.abs() <= max_dev);
    assert!(
        clamped.learned_value_weight_delta_bps.abs()
            <= engine::sim::bots::MAX_LEARNED_WEIGHT_DELTA_BPS
    );
    assert!(clamped.signal_memory.len() <= max_signal);
    assert!(clamped.signal_memory.iter().all(|entry| {
        entry.sku.len() <= engine::sim::bots::MAX_SIGNAL_SKU_LEN && entry.delta_bps.abs() <= 2_000
    }));
    let defaulted = hydrated.agent_model_state(&legacy_id).expect("state");
    assert!(defaulted.is_empty());
}

#[test]
fn live_tick_pruning_expires_signals_and_preserves_snapshot_roundtrip() {
    let mut world = world_with_agent_models_enabled(true);
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let tick = u64::try_from(world.world_time_ms / world.rules.tick_ms.max(1)).unwrap_or(0);
    let sku = "expired_signal_regression_sku";
    assert!(world.record_agent_signal(&firm_id, sku, 900, AgentSignalKind::Private, tick));
    assert!(
        world
            .agent_model_state(&firm_id)
            .expect("state")
            .signal_memory
            .iter()
            .any(|entry| entry.sku == sku),
        "recorded signal must be visible before it expires"
    );
    let config = world.rules.simulation.agent_models.clone();
    let decay_ticks = u64::from(config.signal_decay_ticks)
        .min(u64::from(config.memory_horizon_ticks))
        .max(1);
    world.advance_ticks(decay_ticks + 2);
    let state = world.agent_model_state(&firm_id).expect("state");
    assert!(
        state.signal_memory.iter().all(|entry| entry.sku != sku),
        "live ticks must prune signals past the decay horizon"
    );
    assert!(
        state.signal_memory.iter().all(|entry| {
            entry.observed_tick <= tick + decay_ticks + 2
                && tick + decay_ticks + 2 - entry.observed_tick <= decay_ticks
        }),
        "live signal memory must stay inside the decay window"
    );
    let value = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    let reencoded = decoded.to_snapshot_value().expect("reencode snapshot");
    assert_eq!(
        value, reencoded,
        "live pruning keeps snapshot decode/reencode canonical"
    );
    assert_eq!(
        world.agent_model_state(&firm_id),
        decoded.agent_model_state(&firm_id),
        "model state must survive snapshot roundtrip after live pruning"
    );
}

#[test]
fn live_tick_pruning_clears_archived_bot_signals_and_skips_when_disabled() {
    // Archived/former rows persisted in the bot registry must still have
    // stale signal memory pruned on live ticks (matching hydration).
    let mut archived_world = world_with_agent_models_enabled(true);
    let archived_id = archived_world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let tick = u64::try_from(archived_world.world_time_ms / archived_world.rules.tick_ms.max(1))
        .unwrap_or(0);
    let sku = "archived_stale_signal_sku";
    {
        let bot = archived_world
            .bots
            .bots
            .get_mut(&archived_id)
            .expect("archived bot row");
        bot.status = "former".to_string();
        bot.model_state = AgentModelState {
            signal_memory: vec![AgentSignalMemory {
                sku: sku.to_string(),
                delta_bps: 500,
                observed_tick: tick,
                kind: AgentSignalKind::Private,
            }],
            ..AgentModelState::default()
        };
    }
    assert!(
        !archived_world.bots.bots[&archived_id].is_active(),
        "fixture row must be archived/inactive"
    );
    let config = archived_world.rules.simulation.agent_models.clone();
    let decay_ticks = u64::from(config.signal_decay_ticks)
        .min(u64::from(config.memory_horizon_ticks))
        .max(1);
    archived_world.advance_ticks(decay_ticks + 2);
    let archived_state = archived_world
        .agent_model_state(&archived_id)
        .expect("archived state");
    assert!(
        archived_state.signal_memory.is_empty(),
        "archived bot stale signals must be pruned on live ticks"
    );

    // Disabled config makes the live pruning pass a strict no-op: an already
    // recorded state is left untouched even past the decay horizon.
    let mut disabled_world = world_with_agent_models_enabled(true);
    let firm_id = disabled_world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .map(|bot| bot.id.clone())
        .expect("bot");
    let tick = u64::try_from(disabled_world.world_time_ms / disabled_world.rules.tick_ms.max(1))
        .unwrap_or(0);
    assert!(disabled_world.record_agent_signal(
        &firm_id,
        "disabled_tick_signal_sku",
        500,
        AgentSignalKind::News,
        tick
    ));
    let state_before = disabled_world
        .agent_model_state(&firm_id)
        .expect("state before disabled ticks")
        .clone();
    disabled_world
        .rules
        .make_mut()
        .simulation
        .agent_models
        .enabled = false;
    let config = disabled_world.rules.simulation.agent_models.clone();
    let decay_ticks = u64::from(config.signal_decay_ticks)
        .min(u64::from(config.memory_horizon_ticks))
        .max(1);
    disabled_world.advance_ticks(decay_ticks + 2);
    assert_eq!(
        disabled_world.agent_model_state(&firm_id),
        Some(&state_before),
        "disabled-config ticks must leave existing model state untouched"
    );
}

#[test]
fn decision_tick_enforces_model_byte_budget_and_snapshot_roundtrip() {
    let (mut world, firm_id, _, _) =
        isolated_market_maker_world(true, ["value_hunter", "patient_entry", "risk_averse"]);
    let tick_ms = world.rules.tick_ms.max(1);
    let tick = u64::try_from(world.world_time_ms / tick_ms).unwrap_or(0);
    let config = world.rules.simulation.agent_models.clone();
    let max_dev = cfg_i64(config.max_belief_deviation_bps);
    let near_budget_state = |quote_padding: usize| {
        let mut remaining = quote_padding;
        let signal_memory = (0..MAX_PERSISTED_SIGNAL_ENTRIES)
            .map(|index| {
                let quotes = remaining.min(MAX_SIGNAL_SKU_LEN - 1);
                remaining -= quotes;
                let mut sku = "\"".repeat(quotes);
                sku.push_str(&"a".repeat(MAX_SIGNAL_SKU_LEN - quotes - 1));
                sku.push(char::from(b'0' + u8::try_from(index).unwrap_or(0)));
                AgentSignalMemory {
                    sku,
                    delta_bps: 2_000,
                    observed_tick: tick,
                    kind: AgentSignalKind::Private,
                }
            })
            .collect();
        AgentModelState {
            learned_bias_bps: max_dev,
            learned_value_weight_delta_bps: engine::sim::bots::MAX_LEARNED_WEIGHT_DELTA_BPS,
            learning_steps: 400,
            signal_memory,
            last_decision_tick: None,
        }
    };
    let state = (0..=MAX_SIGNAL_SKU_LEN * MAX_PERSISTED_SIGNAL_ENTRIES)
        .find_map(|quotes| {
            let candidate = near_budget_state(quotes);
            let mut with_decision = candidate.clone();
            with_decision.last_decision_tick = Some(tick);
            (candidate.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES
                && with_decision.serialized_bytes() > MAX_AGENT_MODEL_STATE_BYTES)
                .then_some(candidate)
        })
        .expect("construct state just below the byte budget");
    assert!(state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES);
    assert_eq!(state.signal_memory.len(), MAX_PERSISTED_SIGNAL_ENTRIES);
    world.bots.bots.get_mut(&firm_id).expect("bot").model_state = state;
    for step in 1..=12_u64 {
        let tick_end_ms = i64::try_from(tick + step)
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        world.world_time_ms = tick_end_ms;
        world.on_sim_bots_actions(tick_end_ms);
        if world
            .agent_model_state(&firm_id)
            .expect("state")
            .last_decision_tick
            .is_some()
        {
            break;
        }
    }
    let state = world.agent_model_state(&firm_id).expect("state");
    assert!(
        state.last_decision_tick.is_some(),
        "isolated market maker must record a decision"
    );
    assert!(
        state.serialized_bytes() <= MAX_AGENT_MODEL_STATE_BYTES,
        "decision tick must keep live model state within the byte budget"
    );
    let value = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    let reencoded = decoded.to_snapshot_value().expect("reencode snapshot");
    assert_eq!(
        value, reencoded,
        "budget-enforced live state keeps snapshot decode/reencode canonical"
    );
}

fn metric_bytes_cap(active: usize) -> usize {
    active.saturating_mul(MAX_AGENT_MODEL_STATE_BYTES)
}
