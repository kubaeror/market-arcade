//! Public event supply/analyst/prediction hooks and event shock scaling.

use engine::predictions::{PredictionMarketStatus, PredictionResolveParams, Resolution};
use engine::world::World;
use engine::world_events::signals::scale_event_shock_bps;
use engine::world_events::{EventEffects, WorldEvent};

use super::support::{
    DAY, T0, enabled_world, first_active_with_archetype, quiet_world_with, stackable_sku,
};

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
