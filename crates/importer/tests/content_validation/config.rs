use importer::content::validate::{load_content, validate_bundle};
use importer::validate::load_catalog;

use super::support::{assert_invalid, committed, data_dir};

#[test]
fn committed_config_contains_enabled_simulation_section() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).unwrap();
    let bundle = load_content(&dir.join("content")).unwrap();
    validate_bundle(&catalog, &bundle).expect("committed content validates");
    let simulation = &bundle.config.payload.simulation;
    let mut expected = domain::content::config::SimulationConfig::default();
    expected.population.enabled = true;
    assert_eq!(simulation, &expected);
    assert!(simulation.population.enabled);
    assert_eq!(simulation.population.bands.len(), 8);
    assert_eq!(simulation.population.bands.values().sum::<u32>(), 1_000);
    assert_eq!(simulation.population.stress_multiplier_bps, 20_000);
    assert_eq!(simulation.liquidity.min_desks_per_sku, 2);
    assert!(!simulation.liquidity.allow_legacy_anonymous_quotes);
    assert!(simulation.narratives_enabled);
    assert!(!simulation.game_demand.enabled);
    assert!(!simulation.rfq.enabled);
    assert!(!simulation.stream.enabled);
    assert!(!simulation.telemetry.enabled);
    assert!(!simulation.scenario.enabled);
    assert_eq!(simulation.order_profile.trade_hold_profile, "game_30m");
}

#[test]
fn simulation_config_generation_is_deterministic() {
    let first = importer::content::config::to_json();
    let second = importer::content::config::to_json();
    assert_eq!(first, second);
    let value: serde_json::Value = serde_json::from_str(&first).expect("config JSON");
    assert!(
        value
            .get("simulation")
            .and_then(|section| section.as_object())
            .is_some()
    );
    assert_eq!(
        value["simulation"]["population"]["bands"]["market_maker"],
        100
    );
    assert_eq!(value["simulation"]["population"]["bands"]["analyst"], 50);
}

#[test]
fn importer_config_rejects_unknown_simulation_fields() {
    let text = std::fs::read_to_string(data_dir().join("content/config.json"))
        .expect("read committed config");
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("config JSON");
    value["simulation"]["unknown_flag"] = serde_json::json!(true);
    let err = serde_json::from_value::<importer::content::config::Config>(value)
        .expect_err("unknown simulation field rejected");
    assert!(err.to_string().contains("unknown field"), "{err}");

    let mut value: serde_json::Value = serde_json::from_str(&text).expect("config JSON");
    value["simulation"]["population"]["unknown_band"] = serde_json::json!(true);
    let err = serde_json::from_value::<importer::content::config::Config>(value)
        .expect_err("unknown nested simulation field rejected");
    assert!(err.to_string().contains("unknown field"), "{err}");
}

#[test]
fn simulation_config_section_is_validated_by_content_validator() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.simulation.liquidity.min_desks_per_sku = 1;
    assert_invalid(&catalog, &bundle, "min_desks_per_sku");

    let (catalog, mut bundle) = committed();
    bundle
        .config
        .payload
        .simulation
        .population
        .bands
        .insert("liquidity_desk".to_string(), 10);
    assert_invalid(&catalog, &bundle, "liquidity_desk");

    let (catalog, mut bundle) = committed();
    bundle.config.payload.simulation.population.enabled = true;
    bundle
        .config
        .payload
        .simulation
        .liquidity
        .allow_legacy_anonymous_quotes = true;
    assert_invalid(&catalog, &bundle, "legacy");

    let (catalog, mut bundle) = committed();
    bundle.config.payload.simulation.volatility.collar_min_bps = 10_000;
    assert_invalid(&catalog, &bundle, "collar_min_bps");

    let (catalog, mut bundle) = committed();
    bundle.config.payload.simulation.instruments.enabled = true;
    bundle.config.payload.simulation.instruments.max_instruments = 0;
    assert_invalid(&catalog, &bundle, "max_instruments");

    let (catalog, mut bundle) = committed();
    bundle.config.payload.simulation.realism.enabled = true;
    bundle
        .config
        .payload
        .simulation
        .realism
        .max_negotiation_rounds = 0;
    assert_invalid(&catalog, &bundle, "max_negotiation_rounds");

    let (catalog, mut bundle) = committed();
    bundle.config.payload.simulation.market_events.enabled = true;
    bundle
        .config
        .payload
        .simulation
        .market_events
        .max_active_events = 0;
    assert_invalid(&catalog, &bundle, "max_active_events");
}

#[test]
fn committed_config_contains_default_disabled_insurance_section() {
    let (catalog, bundle) = committed();
    validate_bundle(&catalog, &bundle).expect("committed content validates");
    let insurance = &bundle.config.payload.credit.insurance;
    assert_eq!(
        insurance,
        &domain::content::config::InsuranceConfig::default()
    );
    assert!(!insurance.enabled);
    let value: serde_json::Value =
        serde_json::from_str(&importer::content::config::to_json()).expect("config json");
    assert_eq!(value["credit"]["insurance"]["enabled"], false);
    assert_eq!(
        value["credit"]["insurance"]["default_auction_discount_bps"],
        1500
    );
}

#[test]
fn insurance_config_section_is_validated_by_content_validator() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.credit.insurance.max_coverage_cents = 500;
    bundle.config.payload.credit.insurance.enabled = true;
    assert_invalid(&catalog, &bundle, "credit.insurance coverage bounds");

    let (catalog, mut bundle) = committed();
    bundle.config.payload.credit.insurance.premium_rate_bps = 10_001;
    assert_invalid(&catalog, &bundle, "credit.insurance premium rate");

    let (catalog, mut bundle) = committed();
    bundle.config.payload.credit.insurance.default_term_days = 100;
    assert_invalid(&catalog, &bundle, "credit.insurance term days");
}

#[test]
fn market_maker_config_anchors_are_validated() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.market_maker.indicative_levels = 6;
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker.indicative_levels must be between 1 and 5",
    );

    let (catalog, mut bundle) = committed();
    bundle
        .config
        .payload
        .market_maker
        .level_qty_weights_bps
        .pop();
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker.level_qty_weights_bps length must equal indicative_levels",
    );

    let (catalog, mut bundle) = committed();
    bundle
        .config
        .payload
        .market_maker
        .supply_tier_spread_bps
        .truncate(5);
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker.supply_tier_spread_bps must have 6 entries",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.market_maker.min_spread_bps = 2_000;
    bundle.config.payload.market_maker.max_spread_bps = 1_000;
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker spread bounds must satisfy 1 <= min <= max <= 10000",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.market_maker.max_active_skus = 129;
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker.max_active_skus must be between 1 and 128",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.market_maker.levels_per_side = 6;
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker.levels_per_side must be between 1 and 5",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.market_maker.min_reserve_cents =
        bundle.config.payload.market_maker.capital_cents;
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker capital/reserve must satisfy 0 <= min_reserve < capital",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.market_maker.quote_ttl_ticks = 0;
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker.quote_ttl_ticks must be between 1 and 10000",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.market_maker.max_inventory_value_cents = 0;
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker inventory/category exposure caps must be positive",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.market_maker.max_drawdown_bps = 0;
    assert_invalid(
        &catalog,
        &bundle,
        "market_maker.max_drawdown_bps must be within 1..=10000",
    );
}

#[test]
fn config_tick_anchor_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.clock.tick_ms = 123_456;
    assert_invalid(&catalog, &bundle, "tick_ms must be 300000");
}

#[test]
fn armory_offer_pricing_bounds_are_validated() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.armory.offer_max_fvm_cents = 801;
    assert_invalid(
        &catalog,
        &bundle,
        "armory offer max FVM exceeds max credits × target value per credit",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.armory.offer_max_ev_bps_per_pass = 4_000;
    assert_invalid(
        &catalog,
        &bundle,
        "armory offer EV budget exceeds pass EV multiple",
    );

    let (catalog, mut bundle) = committed();
    bundle
        .config
        .payload
        .armory
        .offer_max_profile_redeemable_fvm_cents = 3_999;
    assert_invalid(
        &catalog,
        &bundle,
        "armory profile-redeemable FVM cap below min profile limit × max offer FVM",
    );

    let (catalog, mut bundle) = committed();
    bundle
        .config
        .payload
        .armory
        .offer_target_value_per_credit_cents = 0;
    assert_invalid(&catalog, &bundle, "armory offer pricing bounds are invalid");
}

#[test]
fn promo_config_requires_achievable_hero_capacity_and_cooling() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.promos.promo_overhang_ms = 0;
    assert_invalid(&catalog, &bundle, "promos configuration anchors");
    let (catalog, mut bundle) = committed();
    bundle.config.payload.promos.max_concurrent = 8;
    bundle.config.payload.promos.max_clearance_concurrent = 2;
    bundle.config.payload.promos.hero_min_active = 3;
    bundle.config.payload.promos.featured_skus_range = vec![4, 5];
    assert_invalid(&catalog, &bundle, "promos.max_concurrent must cover");
}
