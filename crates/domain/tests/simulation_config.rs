//! `SimulationConfig` schema tests: staged defaults, partial/legacy serde
//! defaults, exact population bands, round-trip and validation bounds.

use std::collections::BTreeMap;
use std::path::PathBuf;

use domain::content::config::{GameConfig, SimulationConfig};
use domain::content::{AGENT_ARCHETYPES, CONTENT_FILES, parse_content};
use serde_json::json;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn content_texts() -> BTreeMap<String, String> {
    let dir = data_dir().join("content");
    CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let text = std::fs::read_to_string(dir.join(format!("{stem}.json")))
                .unwrap_or_else(|err| panic!("read {stem}.json: {err}"));
            (stem.to_string(), text)
        })
        .collect()
}

fn default_bands() -> BTreeMap<String, u32> {
    BTreeMap::from([
        ("market_maker".to_string(), 100),
        ("flipper".to_string(), 220),
        ("sniper".to_string(), 120),
        ("collector_fund".to_string(), 90),
        ("whale".to_string(), 50),
        ("unboxer_alchemist".to_string(), 120),
        ("casual_cohort".to_string(), 250),
        ("analyst".to_string(), 50),
    ])
}

fn assert_invalid(config: &SimulationConfig, needle: &str) {
    let err = config
        .validate()
        .expect_err("simulation config should be invalid");
    let rendered = err.to_string();
    assert!(
        rendered.contains(needle),
        "expected error containing `{needle}`, got: {rendered}"
    );
}

#[test]
fn defaults_are_staged_and_band_counts_are_exact() {
    let config = SimulationConfig::default();
    assert!(config.validate().is_ok());

    assert!(!config.population.enabled);
    assert!(config.population.include_founders);
    assert_eq!(config.population.bands, default_bands());
    assert_eq!(config.population.bands.len(), 8);
    assert_eq!(config.population.bands.values().sum::<u32>(), 1_000);
    assert_eq!(config.population.stress_multiplier_bps, 20_000);
    assert_eq!(config.population.max_active, 2_000);
    assert_eq!(config.population.max_archived, 4_000);

    assert_eq!(config.liquidity.min_desks_per_sku, 2);
    assert!(!config.liquidity.allow_legacy_anonymous_quotes);
    assert!(!config.liquidity.allow_indicative_fallback);
    assert!(config.narratives_enabled);

    assert_eq!(config.volatility.daily_drift_max_bps, 1_200);
    assert_eq!(config.volatility.max_tick_move_bps, 500);
    assert_eq!(config.volatility.collar_min_bps, 3_500);
    assert_eq!(config.volatility.collar_max_bps, 25_000);
    assert_eq!(config.volatility.speed_amplification_max_bps, 35_000);

    assert!(!config.game_demand.enabled);
    assert!(!config.realism.enabled);
    assert!(config.realism.is_default());
    assert!(!config.market_events.enabled);
    assert!(config.market_events.is_default());
    assert!(!config.rfq.enabled);
    assert!(!config.stream.enabled);
    assert!(!config.telemetry.enabled);
    assert!(!config.scenario.enabled);
    assert_eq!(config.order_profile.trade_hold_profile, "game_30m");
    assert_eq!(config.order_profile.trade_hold_ms, 1_800_000);
    assert_eq!(config.order_profile.realism_trade_hold_ms, 604_800_000);

    assert_eq!(AGENT_ARCHETYPES.len(), 8);
    assert!(AGENT_ARCHETYPES.contains(&"analyst"));
    for archetype in AGENT_ARCHETYPES {
        assert!(
            config.population.bands.contains_key(archetype),
            "{archetype}"
        );
    }
}

#[test]
fn partial_and_legacy_json_deserialize_with_nested_defaults() {
    let empty: SimulationConfig = serde_json::from_str("{}").expect("empty defaults");
    assert_eq!(empty, SimulationConfig::default());

    let partial: SimulationConfig = serde_json::from_str(
        r#"{
            "population": {"enabled": true},
            "liquidity": {"min_desks_per_sku": 4},
            "volatility": {"collar_max_bps": 30000},
            "order_profile": {"maker_rebate_bps": 25}
        }"#,
    )
    .expect("partial simulation config");
    let defaults = SimulationConfig::default();
    assert!(partial.population.enabled);
    assert_eq!(partial.population.bands, default_bands());
    assert_eq!(
        partial.population.include_founders,
        defaults.population.include_founders
    );
    assert_eq!(partial.liquidity.min_desks_per_sku, 4);
    assert_eq!(
        partial.liquidity.levels_per_side,
        defaults.liquidity.levels_per_side
    );
    assert_eq!(
        partial.liquidity.desk_shards,
        defaults.liquidity.desk_shards
    );
    assert_eq!(partial.volatility.collar_max_bps, 30_000);
    assert_eq!(
        partial.volatility.collar_min_bps,
        defaults.volatility.collar_min_bps
    );
    assert_eq!(partial.order_profile.maker_rebate_bps, 25);
    assert_eq!(
        partial.order_profile.taker_fee_bps,
        defaults.order_profile.taker_fee_bps
    );
    assert_eq!(partial.scheduler, defaults.scheduler);
    assert_eq!(partial.agent_models, defaults.agent_models);
    assert_eq!(partial.fundamentals, defaults.fundamentals);
    assert_eq!(partial.news_diffusion, defaults.news_diffusion);
    assert_eq!(partial.rivalry, defaults.rivalry);
    assert_eq!(partial.game_demand, defaults.game_demand);
    assert_eq!(partial.calendar, defaults.calendar);
    assert_eq!(partial.rfq, defaults.rfq);
    assert_eq!(partial.stream, defaults.stream);
    assert_eq!(partial.telemetry, defaults.telemetry);
    assert_eq!(partial.scenario, defaults.scenario);
    assert_eq!(partial.realism, defaults.realism);
    assert_eq!(partial.market_events, defaults.market_events);
    assert_eq!(partial.narratives_enabled, defaults.narratives_enabled);

    // A legacy `GameConfig` without a `simulation` section still parses with
    // the complete staged default section.
    let legacy: GameConfig = serde_json::from_value(json!({
        "schema_version": 1,
        "content_version": "test",
        "generated_at": "2026-01-01T00:00:00Z",
        "clock": {"tick_ms": 300_000, "speed_presets": [1]},
        "session": {"heartbeat_seconds": 10, "inactive_end_seconds": 30},
        "locks": {
            "purchase_lock_ms": 1_800_000,
            "reward_lock_ms": 21_600_000,
            "offer_expiry_ms": 43_200_000,
            "trade_lock_multiplier_default_bps": 10_000
        },
        "difficulty": {},
        "lockers": {"default_lockers": [], "max_lockers": 8, "max_auto_file_rules": 4},
        "vault": {
            "min_buyback_margin_bps": 300,
            "pricing": {},
            "intake": {"k_soft_bps": 13_000, "k_hard_bps": 20_000, "states": {"resume_threshold_bps": 8_000}},
            "house": {}
        }
    }))
    .expect("legacy config without simulation");
    assert_eq!(legacy.simulation, SimulationConfig::default());
}

#[test]
fn realism_config_defaults_disabled_roundtrips_and_validates_bounds() {
    let config = SimulationConfig::default();
    let realism = &config.realism;
    assert!(!realism.enabled);
    assert!(realism.is_default());
    assert_eq!(realism.max_negotiation_rounds, 3);
    assert_eq!(realism.max_sponsor_payment_cents, 1_000_000);

    let encoded = serde_json::to_value(realism).expect("serialize realism");
    let decoded: domain::content::config::SimulationRealismConfig =
        serde_json::from_value(encoded).expect("deserialize realism");
    assert_eq!(&decoded, realism);
    // Default section is omitted from serialized defaults.
    assert!(
        serde_json::to_value(&config)
            .expect("simulation json")
            .get("realism")
            .is_none()
    );

    let mut bad = config.clone();
    bad.realism.max_negotiation_rounds = 0;
    assert_invalid(&bad, "max_negotiation_rounds");
    let mut bad = config.clone();
    bad.realism.max_active_rumor_cycles = 40;
    assert_invalid(&bad, "max_active_rumor_cycles");
    let mut bad = config;
    bad.realism.auction_snipe_shade_bps = 1_001;
    assert_invalid(&bad, "auction_snipe_shade_bps");

    let unknown: serde_json::Error =
        serde_json::from_str::<SimulationConfig>(r#"{"realism": {"mystery": 1}}"#)
            .expect_err("unknown nested realism field");
    assert!(unknown.to_string().contains("unknown field"));
}

#[test]
fn market_events_config_defaults_disabled_roundtrips_and_validates_bounds() {
    let config = SimulationConfig::default();
    let market_events = &config.market_events;
    assert!(!market_events.enabled);
    assert!(market_events.is_default());
    assert_eq!(market_events.max_active_events, 4);
    assert_eq!(market_events.max_history_events, 32);
    let encoded = serde_json::to_value(market_events).expect("serialize market events");
    let decoded: domain::content::config::SimulationMarketEventsConfig =
        serde_json::from_value(encoded).expect("deserialize market events");
    assert_eq!(&decoded, market_events);
    assert!(
        serde_json::to_value(&config)
            .expect("simulation json")
            .get("market_events")
            .is_none()
    );

    let mut bad = config.clone();
    bad.market_events.max_active_events = 0;
    assert_invalid(&bad, "max_active_events");
    let mut bad = config.clone();
    bad.market_events.min_duration_ticks = 10;
    bad.market_events.max_duration_ticks = 5;
    assert_invalid(&bad, "durations");
    let mut bad = config;
    bad.market_events.max_supply_shock_bps = 5_001;
    assert_invalid(&bad, "max_supply_shock_bps");
}

#[test]
fn simulation_config_roundtrips_and_rejects_unknown_fields() {
    let config = SimulationConfig::default();
    let encoded = serde_json::to_value(&config).expect("serialize simulation config");
    let decoded: SimulationConfig =
        serde_json::from_value(encoded).expect("deserialize simulation config");
    assert_eq!(decoded, config);

    let top_unknown: serde_json::Error =
        serde_json::from_str::<SimulationConfig>(r#"{"mystery_section": {}}"#)
            .expect_err("unknown top-level field");
    assert!(
        top_unknown.to_string().contains("unknown field"),
        "{top_unknown}"
    );

    let nested_unknown: serde_json::Error =
        serde_json::from_str::<SimulationConfig>(r#"{"population": {"mystery": 1}}"#)
            .expect_err("unknown nested field");
    assert!(
        nested_unknown.to_string().contains("unknown field"),
        "{nested_unknown}"
    );
}

#[test]
fn committed_config_contains_the_enabled_simulation_section() {
    let bundle = parse_content(&content_texts()).expect("committed content parses");
    let simulation = &bundle.config.simulation;
    let mut expected = SimulationConfig::default();
    expected.population.enabled = true;
    assert_eq!(simulation, &expected);
    let raw = bundle.raw("config").expect("raw config");
    assert_eq!(raw["simulation"]["population"]["enabled"], json!(true));
    assert_eq!(
        raw["simulation"]["population"]["bands"]["analyst"],
        json!(50)
    );
}

#[test]
fn game_config_validation_propagates_simulation_validation() {
    let bundle = parse_content(&content_texts()).expect("committed content parses");
    let mut config = bundle.config.clone();
    config.simulation.liquidity.min_desks_per_sku = 1;
    let err = config.validate().expect_err("invalid simulation rejected");
    assert!(err.to_string().contains("min_desks_per_sku"), "{err}");
}

#[test]
fn game_config_validates_calendar_and_league_season_alignment() {
    let bundle = parse_content(&content_texts()).expect("committed content parses");
    let mut config = bundle.config.clone();
    assert_eq!(
        config.simulation.calendar.season_days,
        u16::from(config.leagues.season_weeks) * 7
    );
    config.validate().expect("committed aligned config valid");

    config.simulation.calendar.season_days = 49;
    let err = config
        .validate()
        .expect_err("mismatched calendar/league season length rejected");
    assert!(err.to_string().contains("season_days"), "{err}");

    config.simulation.calendar.season_days = 28;
    config.leagues.season_weeks = 4;
    config
        .validate()
        .expect("aligned 4-week / 28-day seasons valid");
}

#[test]
fn population_band_validation_rejects_unknown_missing_and_oversized_bands() {
    let mut config = SimulationConfig::default();
    config
        .population
        .bands
        .insert("liquidity_desk".to_string(), 10);
    assert_invalid(&config, "liquidity_desk");

    let mut config = SimulationConfig::default();
    config.population.enabled = true;
    config.population.bands.remove("analyst");
    assert_invalid(&config, "analyst");

    let mut config = SimulationConfig::default();
    config.population.enabled = true;
    config.population.bands.insert("whale".to_string(), 0);
    assert_invalid(&config, "whale");

    let mut config = SimulationConfig::default();
    config.population.enabled = true;
    config.population.bands = BTreeMap::new();
    assert_invalid(&config, "bands");

    let mut config = SimulationConfig::default();
    config.population.max_active = 900;
    assert_invalid(&config, "max_active");

    let mut config = SimulationConfig::default();
    config.population.max_active = 1_500;
    assert_invalid(&config, "stress");

    let mut config = SimulationConfig::default();
    config.population.stress_multiplier_bps = 5_000;
    assert_invalid(&config, "stress_multiplier_bps");
}

#[test]
fn enabled_simulation_rejects_legacy_anonymous_quote_flags() {
    let mut config = SimulationConfig::default();
    config.population.enabled = true;
    config.liquidity.allow_legacy_anonymous_quotes = true;
    assert_invalid(&config, "legacy");

    let mut config = SimulationConfig::default();
    config.population.enabled = true;
    config.liquidity.allow_indicative_fallback = true;
    assert_invalid(&config, "indicative");
}

#[test]
#[allow(clippy::too_many_lines)]
fn every_simulation_section_validates_bounds() {
    let mut config = SimulationConfig::default();
    config.scheduler.agent_actions_per_tick = 0;
    assert_invalid(&config, "agent_actions_per_tick");

    let mut config = SimulationConfig::default();
    config.scheduler.max_actions_per_venue_per_tick = 1_000;
    assert_invalid(&config, "max_actions_per_venue_per_tick");

    let mut config = SimulationConfig::default();
    config.liquidity.min_desks_per_sku = 1;
    assert_invalid(&config, "min_desks_per_sku");

    let mut config = SimulationConfig::default();
    config.liquidity.desk_shards = 1;
    assert_invalid(&config, "desk_shards");

    let mut config = SimulationConfig::default();
    config.liquidity.levels_per_side = 0;
    assert_invalid(&config, "levels_per_side");

    let mut config = SimulationConfig::default();
    config.volatility.collar_min_bps = 10_000;
    assert_invalid(&config, "collar_min_bps");

    let mut config = SimulationConfig::default();
    config.volatility.max_tick_move_bps = 0;
    assert_invalid(&config, "max_tick_move_bps");

    let mut config = SimulationConfig::default();
    config.volatility.speed_amplification_max_bps = 45_000;
    assert_invalid(&config, "speed_amplification_max_bps");

    let mut config = SimulationConfig::default();
    config.volatility.target_daily_range_high_liquidity_bps = vec![900, 400];
    assert_invalid(&config, "target_daily_range_high_liquidity_bps");

    let mut config = SimulationConfig::default();
    config.agent_models.max_focus_skus_per_agent = 0;
    assert_invalid(&config, "max_focus_skus_per_agent");

    let mut config = SimulationConfig::default();
    config.agent_models.learning_rate_bps = 10_001;
    assert_invalid(&config, "learning_rate_bps");

    let mut config = SimulationConfig::default();
    config.fundamentals.max_hedge_ratio_bps = 10_001;
    assert_invalid(&config, "max_hedge_ratio_bps");

    let mut config = SimulationConfig::default();
    config.fundamentals.demand_cycle_ticks = 3;
    assert_invalid(&config, "demand_cycle_ticks");

    let mut config = SimulationConfig::default();
    config.news_diffusion.min_delay_ticks = 10;
    config.news_diffusion.max_delay_ticks = 5;
    assert_invalid(&config, "max_delay_ticks");

    let mut config = SimulationConfig::default();
    config.news_diffusion.noise_bps = 10_001;
    assert_invalid(&config, "noise_bps");

    let mut config = SimulationConfig::default();
    config.news_diffusion.max_deliveries_per_tick = 0;
    assert_invalid(&config, "max_deliveries_per_tick");

    let mut config = SimulationConfig::default();
    config.rivalry.max_open_challenges_per_agent = 20;
    assert_invalid(&config, "max_open_challenges_per_agent");

    let mut config = SimulationConfig::default();
    config.game_demand.max_npc_actions_per_tick = 0;
    assert_invalid(&config, "max_npc_actions_per_tick");

    let mut config = SimulationConfig::default();
    config.game_demand.ev_calibration_micro = 3_000_000;
    assert_invalid(&config, "ev_calibration_micro");

    let mut config = SimulationConfig::default();
    config.calendar.buckets_per_day = 0;
    assert_invalid(&config, "buckets_per_day");

    let mut config = SimulationConfig::default();
    config.calendar.peak_activity_multiplier_bps = 0;
    assert_invalid(&config, "peak_activity_multiplier_bps");

    let mut config = SimulationConfig::default();
    config
        .calendar
        .archetype_activity_multipliers_bps
        .insert("casual_cohort".to_string(), 15_000);
    config
        .calendar
        .venue_activity_multipliers_bps
        .insert("games".to_string(), 12_000);
    config.validate().expect("calendar override maps valid");
    let roundtrip: SimulationConfig =
        serde_json::from_value(serde_json::to_value(&config).expect("serialize"))
            .expect("deserialize");
    assert_eq!(roundtrip, config);

    let mut config = SimulationConfig::default();
    config
        .calendar
        .archetype_activity_multipliers_bps
        .insert("unknown_archetype".to_string(), 15_000);
    assert_invalid(&config, "archetype_activity_multipliers_bps");

    // T44 optional flags default off and serialize only when enabled.
    assert!(
        !SimulationConfig::default()
            .fundamentals
            .demand_cycles_enabled
    );
    assert!(
        !SimulationConfig::default()
            .fundamentals
            .forecast_tracking_enabled
    );
    let mut deep = SimulationConfig::default();
    deep.fundamentals.demand_cycles_enabled = true;
    deep.fundamentals.forecast_tracking_enabled = true;
    let encoded = serde_json::to_value(&deep).expect("serialize deep flags");
    assert_eq!(
        encoded["fundamentals"]["demand_cycles_enabled"],
        json!(true)
    );
    assert_eq!(
        encoded["fundamentals"]["forecast_tracking_enabled"],
        json!(true)
    );
    let decoded: SimulationConfig = serde_json::from_value(encoded).expect("decode deep flags");
    assert_eq!(decoded, deep);
    assert!(
        serde_json::to_value(SimulationConfig::default())
            .expect("default")
            .get("instruments")
            .is_none(),
        "default instruments section is omitted"
    );

    // T45 instruments section is config-gated, validated and roundtrips.
    assert!(!SimulationConfig::default().instruments.enabled);
    let mut instruments = SimulationConfig::default();
    instruments.instruments.enabled = true;
    instruments.instruments.max_basket_legs = 0;
    assert_invalid(&instruments, "max_basket_legs");
    let mut instruments = SimulationConfig::default();
    instruments.instruments.max_instruments = 0;
    assert_invalid(&instruments, "max_instruments");
    let mut instruments = SimulationConfig::default();
    instruments.instruments.fee_bps = 10_001;
    assert_invalid(&instruments, "fee_bps");
    let mut instruments = SimulationConfig::default();
    instruments.instruments.price_min_cents = 50;
    instruments.instruments.price_max_cents = 10;
    assert_invalid(&instruments, "price bounds");
    let mut instruments = SimulationConfig::default();
    instruments.instruments.enabled = true;
    instruments.instruments.max_basket_legs = 4;
    instruments.instruments.max_instruments = 8;
    let value = serde_json::to_value(&instruments).expect("serialize instruments");
    assert_eq!(value["instruments"]["enabled"], json!(true));
    let decoded: SimulationConfig =
        serde_json::from_value(value).expect("decode instruments config");
    assert_eq!(decoded, instruments);

    let mut config = SimulationConfig::default();
    config
        .calendar
        .venue_activity_multipliers_bps
        .insert("unknown_venue".to_string(), 15_000);
    assert_invalid(&config, "venue_activity_multipliers_bps");

    let mut config = SimulationConfig::default();
    config
        .calendar
        .venue_activity_multipliers_bps
        .insert("games".to_string(), 50_001);
    assert_invalid(&config, "venue_activity_multipliers_bps.games");

    let mut config = SimulationConfig::default();
    config
        .calendar
        .archetype_activity_multipliers_bps
        .insert("casual_cohort".to_string(), 0);
    assert_invalid(&config, "archetype_activity_multipliers_bps.casual_cohort");

    let mut config = SimulationConfig::default();
    config.order_profile.taker_fee_bps = 10_001;
    assert_invalid(&config, "taker_fee_bps");

    let mut config = SimulationConfig::default();
    config.order_profile.trade_hold_profile = "instant".to_string();
    assert_invalid(&config, "trade_hold_profile");

    let mut config = SimulationConfig::default();
    config.order_profile.max_pegged_offset_bps = 10_001;
    assert_invalid(&config, "max_pegged_offset_bps");

    let mut config = SimulationConfig::default();
    config.rfq.max_quote_size_units = 0;
    assert_invalid(&config, "max_quote_size_units");

    let mut config = SimulationConfig::default();
    config.stream.max_queue_events = 0;
    assert_invalid(&config, "max_queue_events");

    let mut config = SimulationConfig::default();
    config.telemetry.retention_ticks = 0;
    assert_invalid(&config, "retention_ticks");

    let mut config = SimulationConfig::default();
    config.scenario.max_days = 0;
    assert_invalid(&config, "max_days");
}

#[test]
fn trade_hold_profile_duration_cross_checks_and_active_selector() {
    let config = parse_content(&content_texts())
        .expect("committed content parses")
        .config;
    config.validate().expect("default config valid");
    assert_eq!(
        config.simulation.order_profile.active_trade_hold_ms(),
        1_800_000
    );
    assert!(!config.simulation.order_profile.uses_realism_trade_hold());

    let mut bad_game = config.clone();
    bad_game.simulation.order_profile.trade_hold_ms = 123_456;
    let err = bad_game.validate().expect_err("game_30m duration mismatch");
    assert!(err.to_string().contains("trade_hold_ms"), "{err}");

    let mut realism = config.clone();
    realism.simulation.order_profile.trade_hold_profile = "realism_7d".to_string();
    realism
        .validate()
        .expect("realism profile valid with default durations");
    assert_eq!(
        realism.simulation.order_profile.active_trade_hold_ms(),
        604_800_000
    );
    assert!(realism.simulation.order_profile.uses_realism_trade_hold());

    let mut bad_realism = realism.clone();
    bad_realism.simulation.order_profile.realism_trade_hold_ms = bad_realism.locks.purchase_lock_ms;
    let err = bad_realism
        .validate()
        .expect_err("realism duration must exceed legacy lock");
    assert!(err.to_string().contains("realism_trade_hold_ms"), "{err}");
}
