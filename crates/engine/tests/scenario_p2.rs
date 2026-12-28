//! Task T52: config-gated multi-world scenario runner, strict overrides
//! validation, isolated deterministic worlds and capped/redacted telemetry.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;

use domain::content::ContentBundle;
use engine::scenario::{
    MAX_TELEMETRY_EXPORT_BYTES, ScenarioBatch, ScenarioError, ScenarioPopulationOverride,
    ScenarioRulesOverride, ScenarioSpec, ScenarioVolatilityOverride, TelemetryExport,
    parse_scenario_batch_json, run_scenario, run_scenarios, validate_scenario,
};

fn scenario_bands(count: u32) -> BTreeMap<String, u32> {
    domain::content::AGENT_ARCHETYPES
        .iter()
        .map(|archetype| ((*archetype).to_string(), count))
        .collect()
}

fn enabled_content() -> ContentBundle {
    let (_catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.simulation.scenario.enabled = true;
    content.config.simulation.scenario.max_scenarios = 4;
    content.config.simulation.scenario.max_days = 2;
    content.config.simulation.telemetry.enabled = true;
    content.config.simulation.telemetry.sample_interval_ticks = 1;
    content.config.simulation.telemetry.retention_ticks = 1;
    content.config.simulation.telemetry.max_events_per_tick = 100;
    content.config.simulation.telemetry.max_series = 16;
    assert!(content.config.validate().is_ok());
    content
}

fn spec_alpha() -> ScenarioSpec {
    ScenarioSpec {
        id: "alpha".to_string(),
        seed: 11,
        days: 1,
        speed: None,
        population: Some(ScenarioPopulationOverride {
            enabled: Some(true),
            include_founders: Some(false),
            bands: Some(scenario_bands(1)),
            ..ScenarioPopulationOverride::default()
        }),
        volatility: None,
        rules: Some(ScenarioRulesOverride {
            tick_ms: Some(43_200_000),
            ..ScenarioRulesOverride::default()
        }),
    }
}

fn spec_beta() -> ScenarioSpec {
    ScenarioSpec {
        id: "beta".to_string(),
        seed: 12,
        days: 1,
        speed: Some(10),
        population: Some(ScenarioPopulationOverride {
            enabled: Some(true),
            include_founders: Some(false),
            bands: Some(scenario_bands(2)),
            ..ScenarioPopulationOverride::default()
        }),
        volatility: Some(ScenarioVolatilityOverride {
            daily_drift_max_bps: Some(1_800),
            max_tick_move_bps: Some(700),
            momentum_weight_bps: Some(2_500),
            ..ScenarioVolatilityOverride::default()
        }),
        rules: Some(ScenarioRulesOverride {
            tick_ms: Some(43_200_000),
            max_profiles: Some(24),
            max_order_units: Some(500),
            max_pending_orders: Some(80),
            trade_lock_multiplier_default_bps: Some(12_000),
        }),
    }
}

#[test]
fn two_scenarios_are_deterministic_distinct_and_isolated() {
    let (catalog, content) = {
        let data_dir = common::curated_data_dir();
        let (catalog, content) = common::load_catalog_and_content(&data_dir);
        let mut content = content;
        content.config.simulation.scenario.enabled = true;
        content.config.simulation.scenario.max_scenarios = 4;
        content.config.simulation.scenario.max_days = 2;
        content.config.simulation.telemetry.enabled = true;
        content.config.simulation.telemetry.sample_interval_ticks = 1;
        content.config.simulation.telemetry.retention_ticks = 1;
        content.config.simulation.telemetry.max_events_per_tick = 100;
        content.config.simulation.telemetry.max_series = 16;
        content.config.clock.default_speed = 5;
        (catalog, content)
    };
    let alpha = spec_alpha();
    let beta = spec_beta();

    let first_alpha = run_scenario(&catalog, &content, &alpha).expect("alpha");
    let first_beta = run_scenario(&catalog, &content, &beta).expect("beta");
    let rerun_alpha = run_scenario(&catalog, &content, &alpha).expect("alpha rerun");
    assert_eq!(
        first_alpha, rerun_alpha,
        "identical seed/spec is deterministic"
    );
    assert_ne!(first_alpha.metrics, first_beta.metrics);
    assert_ne!(
        first_alpha.metrics.state_fingerprint,
        first_beta.metrics.state_fingerprint
    );
    assert_ne!(
        first_alpha.metrics.population_bands,
        first_beta.metrics.population_bands
    );
    assert_eq!(first_alpha.speed, 5, "default speed comes from config");
    assert_eq!(first_beta.speed, 10);
    assert_eq!(first_alpha.metrics.ticks_processed, 2);
    assert_eq!(first_beta.metrics.ticks_processed, 2);
    assert!(first_alpha.metrics.conservation_ok);
    assert!(first_beta.metrics.conservation_ok);
    assert_eq!(first_alpha.metrics.conservation_residual_cents, 0);
    assert_eq!(first_beta.metrics.conservation_residual_cents, 0);

    let batch = run_scenarios(&catalog, &content, &[alpha.clone(), beta.clone()]).expect("batch");
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0], first_alpha);
    assert_eq!(batch[1], first_beta);

    // Isolation: running beta after alpha does not leak into alpha, and
    // independent worlds produce distinct metrics even with the same seed.
    let _ = run_scenario(&catalog, &content, &beta).expect("beta isolation");
    let again_alpha = run_scenario(&catalog, &content, &alpha).expect("alpha after beta");
    assert_eq!(again_alpha, first_alpha);

    let same_seed_other_override = ScenarioSpec {
        id: "gamma".to_string(),
        seed: alpha.seed,
        days: 1,
        speed: Some(10),
        population: alpha.population.clone(),
        volatility: None,
        rules: alpha.rules.clone(),
    };
    let gamma = run_scenario(&catalog, &content, &same_seed_other_override).expect("gamma");
    assert_ne!(
        gamma.metrics.state_fingerprint,
        first_alpha.metrics.state_fingerprint
    );
    assert_ne!(gamma.metrics, first_alpha.metrics);

    // Telemetry is present because telemetry is enabled, bounded by retention,
    // deterministic and redacted to aggregate fields only.
    let telemetry = first_alpha.telemetry.as_ref().expect("telemetry");
    assert_eq!(
        telemetry.format_version,
        engine::scenario::TELEMETRY_FORMAT_VERSION
    );
    assert_eq!(telemetry.redaction, engine::scenario::TELEMETRY_REDACTION);
    assert!(telemetry.samples.len() <= 1);
    assert!(telemetry.truncated);
    assert_eq!(telemetry.samples_total, 2);
    assert!(
        telemetry
            .samples
            .windows(2)
            .all(|pair| pair[0].tick < pair[1].tick)
    );
    let rendered = telemetry
        .to_json_string_bounded()
        .expect("bounded telemetry");
    assert!(rendered.len() <= MAX_TELEMETRY_EXPORT_BYTES);
    let beta_rendered = first_beta
        .telemetry
        .as_ref()
        .expect("beta telemetry")
        .to_json_string_bounded()
        .expect("bounded beta telemetry");
    assert!(beta_rendered.len() <= MAX_TELEMETRY_EXPORT_BYTES);
    assert_ne!(rendered, beta_rendered);
    for forbidden in [
        "profile", "Alice", "cookie", "session", "operator", "secret", "token", "p_0001",
    ] {
        assert!(
            !rendered.to_ascii_lowercase().contains(forbidden),
            "telemetry leaked `{forbidden}`: {rendered}"
        );
    }
    let repeat = run_scenario(&catalog, &content, &alpha)
        .expect("alpha telemetry repeat")
        .telemetry
        .expect("telemetry repeat");
    assert_eq!(
        repeat.to_json_string_bounded().expect("repeat telemetry"),
        rendered
    );
}

#[test]
fn strict_validation_rejects_unknown_fields_bad_ranges_and_disabled_gate() {
    let (_catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    let alpha = spec_alpha();

    // Disabled by default.
    assert!(matches!(
        validate_scenario(&alpha, &content.config).unwrap_err(),
        ScenarioError::Disabled
    ));
    let err = validate_scenario(&alpha, &content.config).unwrap_err();
    assert_eq!(err.code(), "scenario_disabled");
    assert!(matches!(
        run_scenarios(
            &common::load_catalog_and_content(&common::curated_data_dir()).0,
            &content,
            std::slice::from_ref(&alpha)
        )
        .unwrap_err(),
        ScenarioError::Disabled
    ));

    content.config.simulation.scenario.enabled = true;
    content.config.simulation.scenario.max_days = 2;
    assert!(validate_scenario(&alpha, &content.config).is_ok());

    let mut zero_days = alpha.clone();
    zero_days.days = 0;
    assert!(matches!(
        validate_scenario(&zero_days, &content.config).unwrap_err(),
        ScenarioError::InvalidScenario(_)
    ));
    let mut too_many_days = alpha.clone();
    too_many_days.days = 3;
    assert!(validate_scenario(&too_many_days, &content.config).is_err());

    let mut bad_speed = alpha.clone();
    bad_speed.speed = Some(999);
    assert!(validate_scenario(&bad_speed, &content.config).is_err());

    let mut bad_id = alpha.clone();
    bad_id.id = "bad id!".to_string();
    assert!(validate_scenario(&bad_id, &content.config).is_err());

    let mut unknown_archetype = alpha.clone();
    unknown_archetype
        .population
        .as_mut()
        .expect("population")
        .bands
        .as_mut()
        .expect("bands")
        .insert("not_an_archetype".to_string(), 1);
    assert!(validate_scenario(&unknown_archetype, &content.config).is_err());

    let mut zero_band = alpha.clone();
    zero_band
        .population
        .as_mut()
        .expect("population")
        .bands
        .as_mut()
        .expect("bands")
        .insert("flipper".to_string(), 0);
    assert!(validate_scenario(&zero_band, &content.config).is_err());

    let mut bad_volatility = alpha.clone();
    bad_volatility.volatility = Some(ScenarioVolatilityOverride {
        max_tick_move_bps: Some(999_999),
        ..ScenarioVolatilityOverride::default()
    });
    assert!(validate_scenario(&bad_volatility, &content.config).is_err());

    let mut bad_tick_divisor = alpha.clone();
    bad_tick_divisor.rules = Some(ScenarioRulesOverride {
        tick_ms: Some(7_000_000),
        ..ScenarioRulesOverride::default()
    });
    assert!(validate_scenario(&bad_tick_divisor, &content.config).is_err());

    let mut bad_default_speed_config = content.config.clone();
    bad_default_speed_config.clock.default_speed = 999;
    assert!(validate_scenario(&alpha, &bad_default_speed_config).is_err());

    let mut bad_rules = alpha.clone();
    bad_rules.rules = Some(ScenarioRulesOverride {
        max_profiles: Some(0),
        ..ScenarioRulesOverride::default()
    });
    assert!(validate_scenario(&bad_rules, &content.config).is_err());

    // Strict JSON schema rejects unknown fields at top level and nested.
    let unknown_top = r#"{"scenarios":[{"id":"a","seed":1,"days":1,"extra":true}]}"#;
    let err = parse_scenario_batch_json(unknown_top).unwrap_err();
    assert_eq!(err.code(), "invalid_scenario");
    let unknown_nested =
        r#"{"scenarios":[{"id":"a","seed":1,"days":1,"rules":{"max_profiles":12,"extra":1}}]}"#;
    assert!(parse_scenario_batch_json(unknown_nested).is_err());
    let valid = r#"{"scenarios":[{"id":"a","seed":1,"days":1,"population":{"enabled":true,"bands":{"flipper":2}}}]}"#;
    let batch: ScenarioBatch = parse_scenario_batch_json(valid).expect("valid batch");
    assert_eq!(batch.scenarios[0].id, "a");

    // Batch limits: empty, duplicate ids and too many scenarios fail closed.
    let (catalog, content) = {
        let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
        let mut content = content;
        content.config.simulation.scenario.enabled = true;
        content.config.simulation.scenario.max_scenarios = 2;
        content.config.simulation.scenario.max_days = 2;
        (catalog, content)
    };
    assert!(matches!(
        run_scenarios(&catalog, &content, &[]).unwrap_err(),
        ScenarioError::InvalidScenario(_)
    ));
    let mut dup = alpha.clone();
    dup.id = alpha.id.clone();
    assert!(matches!(
        run_scenarios(&catalog, &content, &[alpha.clone(), dup.clone()]).unwrap_err(),
        ScenarioError::InvalidScenario(_)
    ));
    let third = ScenarioSpec {
        id: "third".to_string(),
        ..alpha.clone()
    };
    let beta_like = ScenarioSpec {
        id: "second".to_string(),
        ..alpha.clone()
    };
    assert!(matches!(
        run_scenarios(&catalog, &content, &[alpha, beta_like, third]).unwrap_err(),
        ScenarioError::LimitExceeded(_)
    ));

    // Telemetry export bounding drops oldest samples deterministically.
    let sample = engine::scenario::TelemetrySample {
        tick: 1,
        world_time_ms: 1,
        total_money_cents: 1,
        external_net_inflow_cents: 1,
        conservation_residual_cents: 0,
        active_agents: 1,
        tape_fills: 0,
        tape_volume_cents: 0,
        volatility_bps: 0,
        index_value_micros: 0,
        index_change_24h_bps: 0,
    };
    let export = TelemetryExport {
        format_version: engine::scenario::TELEMETRY_FORMAT_VERSION,
        redaction: engine::scenario::TELEMETRY_REDACTION.to_string(),
        scenario_id: "a".to_string(),
        seed: 1,
        days: 1,
        speed: 1,
        sample_interval_ticks: 1,
        samples_total: 100_000,
        samples_retained: 100_000,
        truncated: false,
        state_fingerprint: 1,
        samples: vec![sample; 50_000],
    };
    let bounded = export.to_json_string_bounded().expect("bounded");
    assert!(bounded.len() <= MAX_TELEMETRY_EXPORT_BYTES);
    let parsed: serde_json::Value = serde_json::from_str(&bounded).expect("json");
    assert_eq!(parsed["truncated"], true);
    let enabled = enabled_content();
    assert!(enabled.config.simulation.scenario.enabled);
}
