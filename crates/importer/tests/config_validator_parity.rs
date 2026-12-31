//! Differential config validator parity checks (B8-1).
//!
//! Compares the importer authoring validation (`validate_bundle`) with the
//! domain runtime validation (`GameConfig::validate`) on the committed config
//! and a mutation matrix applied to the raw JSON. The tests pin:
//!
//! - shared hard invariants: both validators reject;
//! - documented intentional divergences: importer authoring strictness rejects
//!   while runtime domain accepts (authoring-only metadata/rules or domain
//!   serde defaults for partial/legacy documents);
//! - the safety property `domain rejects => importer rejects` (equivalently
//!   `importer accepts => domain accepts`) for the shared matrix and
//!   divergences; any unexplained importer-accepted/domain-rejected case
//!   fails these assertions.

use std::path::{Path, PathBuf};

use importer::content::generate::ContentBundle;
use importer::content::validate::{load_content, validate_bundle};
use importer::model::Catalog;
use importer::validate::load_catalog;
use serde_json::{Value, json};

type ConfigMutation = (&'static str, fn(&mut Value));

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn committed_raw_config(dir: &Path) -> Value {
    let text = std::fs::read_to_string(dir.join("content/config.json"))
        .expect("read committed config.json");
    serde_json::from_str(&text).expect("parse committed config.json")
}

fn mutate_config(base: &Value, mutation: fn(&mut Value)) -> Value {
    let mut value = base.clone();
    mutation(&mut value);
    value
}

/// Runs the importer authoring validator for a mutated raw config document,
/// rebuilding only the config envelope payload and leaving all other sections
/// and the catalog unchanged.
fn importer_validate_config(
    catalog: &Catalog,
    base_bundle: &ContentBundle,
    raw_config: &Value,
) -> Result<(), String> {
    let mut payload = raw_config
        .as_object()
        .expect("raw config must be a JSON object")
        .clone();
    for key in ["schema_version", "content_version", "generated_at"] {
        payload.remove(key);
    }
    let config: importer::content::config::Config = serde_json::from_value(Value::Object(payload))
        .map_err(|err| format!("authoring config deserialize: {err}"))?;
    let mut bundle = base_bundle.clone();
    bundle.config.payload = config;
    validate_bundle(catalog, &bundle)
        .map(|_| ())
        .map_err(|err| format!("{err:#}"))
}

fn domain_validate_config(raw_config: &Value) -> Result<(), String> {
    let config: domain::content::GameConfig = serde_json::from_value(raw_config.clone())
        .map_err(|err| format!("domain config deserialize: {err}"))?;
    config.validate().map_err(|err| err.to_string())
}

fn assert_no_authored_valid_runtime_invalid_gap(
    name: &str,
    importer: &Result<(), String>,
    domain: &Result<(), String>,
) {
    // Safety property: no config accepted by the authoring validator may be
    // rejected by the runtime validator.
    if domain.is_err() {
        assert!(
            importer.is_err(),
            "safety gap for `{name}`: domain rejects but importer accepts (domain: {})",
            domain.as_ref().err().map_or("unknown", String::as_str)
        );
    }
    if importer.is_ok() {
        assert!(
            domain.is_ok(),
            "safety gap for `{name}`: importer accepts but domain rejects (domain: {})",
            domain.as_ref().err().map_or("unknown", String::as_str)
        );
    }
}

#[test]
fn committed_config_is_accepted_by_importer_and_domain() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("load catalog");
    let bundle = load_content(&dir.join("content")).expect("load content");
    let raw = committed_raw_config(&dir);

    let importer = importer_validate_config(&catalog, &bundle, &raw);
    assert!(
        importer.is_ok(),
        "importer must accept committed config: {importer:?}"
    );
    let domain = domain_validate_config(&raw);
    assert!(
        domain.is_ok(),
        "domain must accept committed config: {domain:?}"
    );
}

fn shared_mutations() -> Vec<(&'static str, fn(&mut Value))> {
    let cases: Vec<(&'static str, fn(&mut Value))> = vec![
        ("clock.tick_ms=0", |value| {
            value["clock"]["tick_ms"] = json!(0);
        }),
        ("session.heartbeat_seconds=0", |value| {
            value["session"]["heartbeat_seconds"] = json!(0);
        }),
        ("market.tick_candle_history_ticks=0", |value| {
            value["market"]["tick_candle_history_ticks"] = json!(0);
        }),
        ("valuation.reference.min_price_cents=0", |value| {
            value["valuation"]["reference"]["min_price_cents"] = json!(0);
        }),
        ("valuation.tape_impact.min_impact_cents=0", |value| {
            value["valuation"]["tape_impact"]["min_impact_cents"] = json!(0);
        }),
        ("market_maker.indicative_levels=0", |value| {
            value["market_maker"]["indicative_levels"] = json!(0);
        }),
        ("market_maker.indicative_levels=6", |value| {
            value["market_maker"]["indicative_levels"] = json!(6);
        }),
        ("difficulty.casual.starting_market_cents=-1", |value| {
            value["difficulty"]["casual"]["starting_market_cents"] = json!(-1);
        }),
        ("vault.intake.k_soft_bps=20000", |value| {
            value["vault"]["intake"]["k_soft_bps"] = json!(20_000);
        }),
        ("provenance.min_fvm_cents=0", |value| {
            value["provenance"]["min_fvm_cents"] = json!(0);
        }),
        ("crafting.containers.max_bulk_open=0", |value| {
            value["crafting"]["containers"]["max_bulk_open"] = json!(0);
        }),
        ("promos.max_concurrent=0", |value| {
            value["promos"]["max_concurrent"] = json!(0);
        }),
        ("booms.cadence_ms=0", |value| {
            value["booms"]["cadence_ms"] = json!(0);
        }),
        ("armory.pass_price_cents=0", |value| {
            value["armory"]["pass_price_cents"] = json!(0);
        }),
        ("simulation.liquidity.desk_shards=0", |value| {
            value["simulation"]["liquidity"]["desk_shards"] = json!(0);
        }),
        ("simulation.scheduler.agent_actions_per_tick=0", |value| {
            value["simulation"]["scheduler"]["agent_actions_per_tick"] = json!(0);
        }),
        ("simulation.volatility.daily_drift_max_bps=0", |value| {
            value["simulation"]["volatility"]["daily_drift_max_bps"] = json!(0);
        }),
        ("credit.insurance.min_coverage_cents=0", |value| {
            value["credit"]["insurance"]["min_coverage_cents"] = json!(0);
        }),
        ("locks.purchase_lock_ms=0", |value| {
            value["locks"]["purchase_lock_ms"] = json!(0);
        }),
        (
            "simulation.order_profile game_30m trade_hold_ms != locks.purchase_lock_ms",
            |value| {
                value["simulation"]["order_profile"]["trade_hold_ms"] = json!(123);
            },
        ),
        (
            "simulation.order_profile realism_7d realism_trade_hold_ms <= locks.purchase_lock_ms",
            |value| {
                value["simulation"]["order_profile"]["trade_hold_profile"] = json!("realism_7d");
                value["simulation"]["order_profile"]["trade_hold_ms"] = json!(100);
                value["simulation"]["order_profile"]["realism_trade_hold_ms"] = json!(1_800_000);
            },
        ),
        (
            "simulation.calendar.season_days != leagues.season_weeks * 7",
            |value| {
                value["simulation"]["calendar"]["season_days"] = json!(7);
            },
        ),
        (
            "leagues.season_weeks=0 with calendar.season_days=7 zero-week guard",
            |value| {
                value["leagues"]["season_weeks"] = json!(0);
                value["simulation"]["calendar"]["season_days"] = json!(7);
            },
        ),
    ];
    cases
}

#[test]
#[allow(clippy::too_many_lines)]
fn shared_config_hard_invariants_are_rejected_by_both_validators() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("load catalog");
    let bundle = load_content(&dir.join("content")).expect("load content");
    let base = committed_raw_config(&dir);

    for (name, mutation) in shared_mutations() {
        let raw = mutate_config(&base, mutation);
        let importer = importer_validate_config(&catalog, &bundle, &raw);
        let domain = domain_validate_config(&raw);

        assert!(
            importer.is_err(),
            "shared invariant `{name}`: importer unexpectedly accepted {importer:?}"
        );
        assert!(
            domain.is_err(),
            "shared invariant `{name}`: domain unexpectedly accepted {domain:?}"
        );
        assert_no_authored_valid_runtime_invalid_gap(name, &importer, &domain);
    }
}

fn documented_divergences() -> Vec<(&'static str, fn(&mut Value))> {
    let cases: Vec<(&'static str, fn(&mut Value))> = vec![
        ("non-USD currency rejected by authoring rule", |value| {
            value["currency"] = json!("EUR");
        }),
        ("wrong units declaration ignored by domain", |value| {
            value["units"]["money"] = json!("usd");
        }),
        (
            "unsafe comment key rejected by authoring hygiene",
            |value| {
                value["comments"]
                    .as_object_mut()
                    .expect("comments object")
                    .insert("Bad Key".to_owned(), json!("hello"));
            },
        ),
        (
            "zero tape-impact base rejected by importer anchor, ignored by domain floor",
            |value| {
                value["valuation"]["tape_impact"]["base_impact_bps"] = json!(0);
            },
        ),
        (
            "missing valuation section accepted via domain serde defaults, rejected by authoring model",
            |value| {
                let _ = value
                    .as_object_mut()
                    .expect("config object")
                    .remove("valuation");
            },
        ),
    ];
    cases
}

#[test]
fn documented_authoring_only_divergences_match_expected_layers() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("load catalog");
    let bundle = load_content(&dir.join("content")).expect("load content");
    let base = committed_raw_config(&dir);

    for (name, mutation) in documented_divergences() {
        let raw = mutate_config(&base, mutation);
        let importer = importer_validate_config(&catalog, &bundle, &raw);
        let domain = domain_validate_config(&raw);

        // Authoring strictness: importer rejects, runtime domain accepts.
        // - currency/units/comments are authoring-only contract checks the
        //   runtime model does not carry;
        // - importer enforces richer tape-impact anchors than the runtime
        //   minimum-price floor;
        // - domain has serde defaults for partial/legacy documents while the
        //   importer authoring model requires complete sections.
        assert!(
            importer.is_err(),
            "documented divergence `{name}`: importer must reject, got {importer:?}"
        );
        assert!(
            domain.is_ok(),
            "documented divergence `{name}`: domain must accept, got {domain:?}"
        );
        assert_no_authored_valid_runtime_invalid_gap(name, &importer, &domain);
    }
}

/// Canonical domain types widened several former unsigned/narrow importer
/// fields. The authoring validator keeps the historical parse-time bounds so
/// authored documents cannot smuggle values the old importer rejected.
#[test]
#[allow(clippy::too_many_lines)]
fn widened_canonical_types_keep_authoring_bounds() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("load catalog");
    let bundle = load_content(&dir.join("content")).expect("load content");
    let base = committed_raw_config(&dir);

    let cases: Vec<ConfigMutation> = vec![
        ("quiet_desk.cut_tiers_bps negative", |value| {
            value["quiet_desk"]["cut_tiers_bps"] = json!([-400, 350, 300, 250, 200]);
        }),
        ("quiet_desk.buy_premium_range_bps negative", |value| {
            value["quiet_desk"]["buy_premium_range_bps"] = json!([-1, 12_500]);
        }),
        ("quiet_desk.sell_discount_range_bps negative", |value| {
            value["quiet_desk"]["sell_discount_range_bps"] = json!([8_000, -1]);
        }),
        ("quiet_desk.exposure.max above u8", |value| {
            value["quiet_desk"]["exposure"]["max"] = json!(256);
        }),
        ("quiet_desk.exposure.resume_threshold negative", |value| {
            value["quiet_desk"]["exposure"]["resume_threshold"] = json!(-1);
        }),
        (
            "quiet_desk.exposure.cooling_off_threshold negative",
            |value| {
                value["quiet_desk"]["exposure"]["max"] = json!(100);
                value["quiet_desk"]["exposure"]["cooling_off_threshold"] = json!(-4);
                value["quiet_desk"]["exposure"]["resume_threshold"] = json!(-5);
            },
        ),
        ("quiet_desk.exposure.decay_per_game_day negative", |value| {
            value["quiet_desk"]["exposure"]["decay_per_game_day"] = json!(-1);
        }),
        (
            "quiet_desk.exposure.base_increment_per_trade above u8",
            |value| {
                value["quiet_desk"]["exposure"]["base_increment_per_trade"] = json!(256);
            },
        ),
        (
            "quiet_desk.exposure.counterparty_risk_increment negative",
            |value| {
                value["quiet_desk"]["exposure"]["counterparty_risk_increment"] = json!(-1);
            },
        ),
        (
            "quiet_desk.exposure.trust_increment_reduction_bps negative",
            |value| {
                value["quiet_desk"]["exposure"]["trust_increment_reduction_bps"] =
                    json!([0, 0, -1, 2_000, 3_000]);
            },
        ),
        ("quiet_desk.leak.base_chance_bps negative", |value| {
            value["quiet_desk"]["leak"]["base_chance_bps"] = json!(-1);
        }),
        (
            "quiet_desk.leak.chance_per_exposure_point_bps negative",
            |value| {
                value["quiet_desk"]["leak"]["chance_per_exposure_point_bps"] = json!(-1);
            },
        ),
        (
            "quiet_desk.leak.trust_chance_reduction_bps negative",
            |value| {
                value["quiet_desk"]["leak"]["trust_chance_reduction_bps"] =
                    json!([0, 1_000, 2_000, -1, 4_000]);
            },
        ),
        ("lockers.max_lockers above u8", |value| {
            value["lockers"]["max_lockers"] = json!(256);
        }),
        ("lockers.max_auto_file_rules above u8", |value| {
            value["lockers"]["max_auto_file_rules"] = json!(256);
        }),
        (
            "lockers.default_auto_file_rules non-string number",
            |value| {
                value["lockers"]["default_auto_file_rules"] = json!([1]);
            },
        ),
        (
            "lockers.default_auto_file_rules non-string object",
            |value| {
                value["lockers"]["default_auto_file_rules"] = json!([{"rule": "x"}]);
            },
        ),
        ("leagues.cohort_size_range above u8", |value| {
            value["leagues"]["cohort_size_range"] = json!([20, 256]);
        }),
        ("leagues.inactivity_action_threshold above u8", |value| {
            value["leagues"]["inactivity_action_threshold"] = json!(256);
        }),
        ("leagues.divisions order above u8", |value| {
            value["leagues"]["divisions"][0]["order"] = json!(256);
        }),
    ];

    for (name, mutation) in cases {
        let raw = mutate_config(&base, mutation);
        let importer = importer_validate_config(&catalog, &bundle, &raw);
        let domain = domain_validate_config(&raw);
        assert!(
            importer.is_err(),
            "authoring bound `{name}`: importer unexpectedly accepted {importer:?}"
        );
        assert!(
            domain.is_ok(),
            "authoring-only bound `{name}` should stay accepted by widened domain types: {domain:?}"
        );
    }
}
