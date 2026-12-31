//! Cross-crate content schema compatibility and parity test (audit M-4, B8-1).
//!
//! The config schema is canonical in `domain::content::config` (authoring
//! `Config` payload plus runtime `GameConfig` view sharing all section types);
//! the importer re-exports those types and owns authoring policy. Other
//! documents still have importer authoring models and domain runtime subsets
//! guarded by the parity checks below. This test keeps the original
//! envelope/version, anchor, count and engine hydration checks, and adds
//! recursive field-by-field parity guards on the committed data pack:
//!
//! - importer↔domain config payloads match recursively after only documented
//!   normalization (envelope keys, authoring-only `comments`/`units`, and the
//!   default-valued `credit.insurance` omission);
//! - all seven importer authoring envelopes serialize exactly to the committed
//!   raw documents;
//! - domain typed views match the committed raw/importer sections as typed
//!   subsets with narrow, documented allowlists;
//! - golden runtime fingerprint/length guards pin the runtime `GameConfig`
//!   serialization contract, and type-identity checks pin importer aliases to
//!   the canonical domain section types.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use domain::content::config::CreditConfig;
use importer::content::generate::ContentBundle;
use importer::content::validate::load_content;
use importer::content::{CONTENT_SCHEMA_VERSION, CONTENT_VERSION};
use importer::validate::load_catalog;
use serde_json::{Value, json};

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn content_documents(dir: &Path) -> BTreeMap<String, String> {
    domain::content::CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let path = dir.join(format!("{stem}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            (stem.to_string(), text)
        })
        .collect()
}

fn importer_bundle(dir: &Path) -> ContentBundle {
    load_content(&dir.join("content")).expect("importer content loads")
}

#[test]
#[allow(clippy::too_many_lines)]
fn committed_content_matches_runtime_schema_and_counts() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("importer catalog loads");
    let importer_bundle = importer_bundle(&dir);
    let runtime_bundle = domain::content::parse_content(&content_documents(&dir.join("content")))
        .expect("runtime content parses");

    assert_eq!(
        importer_bundle.config.schema_version,
        CONTENT_SCHEMA_VERSION
    );
    assert_eq!(
        runtime_bundle.schema_version,
        domain::content::CONTENT_SCHEMA_VERSION
    );
    assert_eq!(CONTENT_SCHEMA_VERSION, runtime_bundle.schema_version);
    assert_eq!(CONTENT_VERSION, runtime_bundle.content_version);
    assert_eq!(
        importer_bundle.config.content_version,
        runtime_bundle.content_version
    );
    assert_eq!(catalog.schema_version, domain::catalog::SCHEMA_VERSION);
    catalog
        .validate_runtime()
        .expect("runtime catalog validation accepts committed catalog");

    // Config anchors shared by importer authoring model and runtime model.
    let imp_config = &importer_bundle.config.payload;
    let rt_config = &runtime_bundle.config;
    assert_eq!(imp_config.game, rt_config.game);
    assert_eq!(imp_config.currency, rt_config.currency);
    assert_eq!(imp_config.clock.tick_ms, rt_config.clock.tick_ms);
    assert_eq!(
        imp_config.clock.speed_presets,
        rt_config.clock.speed_presets
    );
    assert_eq!(
        imp_config.clock.default_speed,
        rt_config.clock.default_speed
    );
    assert_eq!(
        imp_config.clock.offline_catchup_speed,
        rt_config.clock.offline_catchup_speed
    );
    assert_eq!(
        imp_config.session.heartbeat_seconds,
        rt_config.session.heartbeat_seconds
    );
    assert_eq!(
        imp_config.session.inactive_end_seconds,
        rt_config.session.inactive_end_seconds
    );
    assert_eq!(
        imp_config.locks.purchase_lock_ms,
        rt_config.locks.purchase_lock_ms
    );
    assert_eq!(
        imp_config.locks.trade_lock_multiplier_default_bps,
        rt_config.locks.trade_lock_multiplier_default_bps
    );
    let imp_difficulties: BTreeSet<&str> =
        imp_config.difficulty.keys().map(String::as_str).collect();
    let rt_difficulties: BTreeSet<&str> = rt_config.difficulty.keys().map(String::as_str).collect();
    assert_eq!(imp_difficulties, rt_difficulties);
    for (key, imp) in &imp_config.difficulty {
        let rt = rt_config
            .difficulty
            .get(key)
            .unwrap_or_else(|| panic!("runtime config missing difficulty {key}"));
        assert_eq!(imp.name, rt.name);
        assert_eq!(imp.description, rt.description);
        assert_eq!(imp.starting_market_cents, rt.starting_market_cents);
        assert_eq!(imp.starting_vault_cents, rt.starting_vault_cents);
        assert_eq!(imp.vault_base_markup_bps, rt.vault_base_markup_bps);
        assert_eq!(
            imp.vault_base_buyback_margin_bps,
            rt.vault_base_buyback_margin_bps
        );
        assert_eq!(
            imp.seller_fee_tiers.len(),
            rt.seller_fee_tiers.len(),
            "seller fee tier count for {key}"
        );
    }
    assert_eq!(
        imp_config.promos.max_concurrent,
        rt_config.promos.max_concurrent
    );
    assert_eq!(imp_config.booms.cadence_ms, rt_config.booms.cadence_ms);
    assert_eq!(
        imp_config.vault.intake.k_soft_bps,
        rt_config.vault.intake.k_soft_bps
    );
    assert_eq!(
        imp_config.armory.pass_price_cents,
        rt_config.armory.pass_price_cents
    );
    assert_eq!(imp_config.credit.max_ltv_bps, rt_config.credit.max_ltv_bps);
    assert_eq!(
        imp_config.predictions.fee_bps,
        rt_config.predictions.fee_bps
    );
    assert_eq!(
        imp_config.leagues.season_weeks,
        rt_config.leagues.season_weeks
    );
    assert_eq!(
        imp_config.market_maker.enabled,
        rt_config.market_maker.enabled
    );
    assert_eq!(
        imp_config.market_maker.indicative_levels,
        rt_config.market_maker.indicative_levels
    );
    assert_eq!(
        imp_config.market_maker.base_spread_bps,
        rt_config.market_maker.base_spread_bps
    );
    assert_eq!(
        imp_config.market_maker.supply_tier_spread_bps,
        rt_config.market_maker.supply_tier_spread_bps
    );
    assert_eq!(
        imp_config.market_maker.confidence_penalty_bps.live,
        rt_config.market_maker.confidence_penalty_bps.live
    );
    assert_eq!(
        imp_config.market_maker.confidence_penalty_bps.heuristic,
        rt_config.market_maker.confidence_penalty_bps.heuristic
    );
    assert_eq!(
        imp_config.market_maker.confidence_penalty_bps.stale,
        rt_config.market_maker.confidence_penalty_bps.stale
    );
    assert_eq!(
        imp_config.market_maker.level_qty_weights_bps,
        rt_config.market_maker.level_qty_weights_bps
    );
    assert_eq!(
        imp_config.market_maker.max_spread_bps,
        rt_config.market_maker.max_spread_bps
    );
    assert_eq!(
        imp_config.market_maker.backed_enabled,
        rt_config.market_maker.backed_enabled
    );
    assert_eq!(
        imp_config.market_maker.capital_cents,
        rt_config.market_maker.capital_cents
    );
    assert_eq!(
        imp_config.market_maker.max_active_skus,
        rt_config.market_maker.max_active_skus
    );
    assert_eq!(
        imp_config.market_maker.levels_per_side,
        rt_config.market_maker.levels_per_side
    );
    assert_eq!(
        imp_config.market_maker.unique_units_per_side,
        rt_config.market_maker.unique_units_per_side
    );
    assert_eq!(
        imp_config.market_maker.stack_units,
        rt_config.market_maker.stack_units
    );
    assert_eq!(
        imp_config.market_maker.requote_interval_ticks,
        rt_config.market_maker.requote_interval_ticks
    );
    assert_eq!(
        imp_config.market_maker.quote_ttl_ticks,
        rt_config.market_maker.quote_ttl_ticks
    );
    assert_eq!(
        imp_config.market_maker.max_inventory_value_cents,
        rt_config.market_maker.max_inventory_value_cents
    );
    assert_eq!(
        imp_config.market_maker.category_exposure_cents,
        rt_config.market_maker.category_exposure_cents
    );
    assert_eq!(
        imp_config.market_maker.max_drawdown_bps,
        rt_config.market_maker.max_drawdown_bps
    );
    assert_eq!(
        imp_config.market_maker.min_reserve_cents,
        rt_config.market_maker.min_reserve_cents
    );
    assert_eq!(imp_config.simulation, rt_config.simulation);
    assert_eq!(
        imp_config.simulation.population.bands,
        rt_config.simulation.population.bands
    );
    assert!(imp_config.simulation.population.enabled);
    assert_eq!(
        imp_config.simulation.volatility.collar_min_bps,
        rt_config.simulation.volatility.collar_min_bps
    );
    assert_eq!(
        imp_config.simulation.order_profile.trade_hold_profile,
        rt_config.simulation.order_profile.trade_hold_profile
    );

    // Contacts: ids/avatars/trust ladders plus raw perks consumed by engine.
    assert_eq!(
        importer_bundle.contacts.payload.contacts.len(),
        runtime_bundle.contacts.len()
    );
    let raw_contacts = runtime_bundle
        .raw("contacts")
        .and_then(|doc| doc.get("contacts"))
        .and_then(Value::as_array)
        .expect("raw contacts array");
    assert_eq!(raw_contacts.len(), runtime_bundle.contacts.len());
    for imp in &importer_bundle.contacts.payload.contacts {
        let rt = runtime_bundle
            .contact(&imp.id)
            .unwrap_or_else(|| panic!("runtime contacts missing {}", imp.id));
        assert_eq!(rt.name, imp.name);
        assert_eq!(rt.avatar.initials, imp.avatar.initials);
        assert_eq!(rt.avatar.color, imp.avatar.color);
        assert_eq!(rt.avatar.accent, imp.avatar.accent);
        assert_eq!(rt.trust_levels.len(), imp.trust_levels.len());
        for (rt_level, imp_level) in rt.trust_levels.iter().zip(&imp.trust_levels) {
            assert_eq!(rt_level.level, imp_level.level);
            assert_eq!(
                rt_level.xp_required,
                i64::try_from(imp_level.xp_required).expect("xp fits i64")
            );
        }
        let raw_contact = raw_contacts
            .iter()
            .find(|contact| contact.get("id").and_then(Value::as_str) == Some(imp.id.as_str()))
            .unwrap_or_else(|| panic!("raw contacts missing {}", imp.id));
        let raw_perks = raw_contact
            .get("perks")
            .and_then(Value::as_array)
            .expect("raw perks array");
        assert_eq!(raw_perks.len(), imp.perks.len());
    }

    // Quests: ids, categories, givers and objective/reward counts.
    assert_eq!(
        importer_bundle.quests.payload.quests.len(),
        runtime_bundle.quests.quests.len()
    );
    let runtime_quests: BTreeMap<&str, &domain::content::QuestDef> = runtime_bundle
        .quests
        .quests
        .iter()
        .map(|quest| (quest.id.as_str(), quest))
        .collect();
    for imp in &importer_bundle.quests.payload.quests {
        let rt = runtime_quests
            .get(imp.id.as_str())
            .unwrap_or_else(|| panic!("runtime quests missing {}", imp.id));
        assert_eq!(rt.category, imp.category);
        assert_eq!(rt.giver, imp.giver);
        assert_eq!(rt.title, imp.title);
        assert_eq!(rt.objectives.len(), imp.objectives.len());
        assert_eq!(rt.rewards.len(), imp.rewards.len());
        assert_eq!(rt.choices.len(), imp.choices.len());
    }
    assert_eq!(
        runtime_bundle.quests.paths.len(),
        importer_bundle.quests.payload.paths.len()
    );
    assert_eq!(
        runtime_bundle.quests.flags.len(),
        importer_bundle.quests.payload.flags.len()
    );

    // Events: runtime counts and engine hydrated template counts.
    let imp_events = &importer_bundle.events.payload;
    assert_eq!(
        runtime_bundle.counts.world_events,
        imp_events.world_events.len()
    );
    assert_eq!(
        runtime_bundle.counts.flash_events,
        imp_events.flash_events.len()
    );
    assert_eq!(
        runtime_bundle.counts.macro_events,
        imp_events.macro_events.len()
    );
    assert_eq!(
        runtime_bundle.counts.predictions,
        imp_events.predictions.len()
    );
    assert_eq!(
        runtime_bundle.counts.rival_challenges,
        imp_events.rival_challenges.len()
    );
    assert_eq!(runtime_bundle.counts.titles, imp_events.titles.len());
    let raw_events = runtime_bundle.raw("events").expect("raw events");
    assert_eq!(
        raw_events["promo_campaigns"].as_array().map_or(0, Vec::len),
        imp_events.promo_campaigns.len()
    );
    assert_eq!(
        raw_events["boom_events"].as_array().map_or(0, Vec::len),
        imp_events.boom_events.len()
    );
    assert_eq!(
        raw_events["rumors"].as_array().map_or(0, Vec::len),
        imp_events.rumors.len()
    );
    let engine_events = engine::world_events::parse_events_content(raw_events);
    assert_eq!(
        engine_events.world_events.len(),
        imp_events.world_events.len()
    );
    assert_eq!(
        engine_events.flash_events.len(),
        imp_events.flash_events.len()
    );
    assert_eq!(
        engine_events.macro_events.len(),
        imp_events.macro_events.len()
    );
    assert_eq!(
        engine_events.promo_campaigns.len(),
        imp_events.promo_campaigns.len()
    );
    assert_eq!(
        engine_events.boom_events.len(),
        imp_events.boom_events.len()
    );
    assert_eq!(engine_events.rumors.len(), imp_events.rumors.len());
    assert_eq!(
        engine_events.rival_challenges.len(),
        imp_events.rival_challenges.len()
    );
    assert_eq!(
        engine_events.tournament_events.len(),
        imp_events.tournament_events.len()
    );
    assert_eq!(
        engine_events.regulatory_events.len(),
        imp_events.regulatory_events.len()
    );
    assert_eq!(
        engine_events.narrative_events.len(),
        imp_events.narrative_events.len()
    );
    assert_eq!(
        raw_events["tournament_events"]
            .as_array()
            .map_or(0, Vec::len),
        imp_events.tournament_events.len()
    );
    assert_eq!(
        raw_events["regulatory_events"]
            .as_array()
            .map_or(0, Vec::len),
        imp_events.regulatory_events.len()
    );
    assert_eq!(
        raw_events["narrative_events"]
            .as_array()
            .map_or(0, Vec::len),
        imp_events.narrative_events.len()
    );
    assert_eq!(
        engine_events.news.wire_templates.len(),
        imp_events.news.wire_templates.len()
    );
    assert_eq!(
        engine_events.news.headline_templates.len(),
        imp_events.news.headline_templates.len()
    );
    assert_eq!(runtime_bundle.titles.len(), imp_events.titles.len());

    // Firms and office: engine parsers agree with importer payloads.
    let imp_firms = &importer_bundle.firms.payload;
    let engine_firms =
        engine::world_events::parse_firms_content(runtime_bundle.raw("firms").expect("raw firms"));
    assert_eq!(engine_firms.archetypes.len(), imp_firms.archetypes.len());
    assert_eq!(engine_firms.firms.len(), imp_firms.firms.len());
    assert_eq!(engine_firms.rival_pools.len(), imp_firms.rival_pools.len());
    assert_eq!(engine_firms.analysts.len(), imp_firms.analysts.len());
    assert_eq!(
        engine_firms.league_divisions.len(),
        imp_firms.league_divisions.len()
    );
    assert_eq!(
        engine_firms.newsroom_authors.len(),
        imp_firms.newsroom_authors.len()
    );
    assert_eq!(runtime_bundle.counts.firms, imp_firms.firms.len());
    let raw_office = runtime_bundle.raw("office").expect("raw office");
    let imp_office = &importer_bundle.office.payload;
    assert_eq!(
        raw_office["themes"].as_array().map_or(0, Vec::len),
        imp_office.themes.len()
    );
    assert_eq!(
        raw_office["furniture"].as_array().map_or(0, Vec::len),
        imp_office.furniture.len()
    );
    assert_eq!(
        raw_office["decor"].as_array().map_or(0, Vec::len),
        imp_office.decor.len()
    );
    assert_eq!(
        runtime_bundle.counts.office_items,
        imp_office.furniture.len() + imp_office.decor.len()
    );
    assert_eq!(
        raw_office["slots"]["display"],
        Value::from(imp_office.slots.display)
    );
    assert_eq!(
        raw_office["slots"]["wall"],
        Value::from(imp_office.slots.wall)
    );
    assert_eq!(
        raw_office["slots"]["desk_floor"],
        Value::from(imp_office.slots.desk_floor)
    );
}

/// Recursive exact JSON comparison reporting the exact path and both values
/// on any missing/extra key, type mismatch or value mismatch.
fn compare_json_exact(expected: &Value, actual: &Value, path: &str) -> Result<(), String> {
    match (expected, actual) {
        (Value::Object(expected_map), Value::Object(actual_map)) => {
            for (key, expected_value) in expected_map {
                match actual_map.get(key) {
                    Some(actual_value) => {
                        compare_json_exact(expected_value, actual_value, &format!("{path}.{key}"))?;
                    }
                    None => {
                        return Err(format!(
                            "{path}.{key}: missing from actual; expected {expected_value}"
                        ));
                    }
                }
            }
            for (key, actual_value) in actual_map {
                if !expected_map.contains_key(key) {
                    return Err(format!(
                        "{path}.{key}: unexpected key in actual; actual {actual_value}"
                    ));
                }
            }
            Ok(())
        }
        (Value::Array(expected_items), Value::Array(actual_items)) => {
            if expected_items.len() != actual_items.len() {
                return Err(format!(
                    "{path}: array length differs; expected {} ({expected_items:?}), actual {} ({actual_items:?})",
                    expected_items.len(),
                    actual_items.len()
                ));
            }
            for (index, (expected_item, actual_item)) in
                expected_items.iter().zip(actual_items).enumerate()
            {
                compare_json_exact(expected_item, actual_item, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        (expected_scalar, actual_scalar) => {
            if std::mem::discriminant(expected_scalar) != std::mem::discriminant(actual_scalar) {
                return Err(format!(
                    "{path}: JSON type mismatch; expected {expected_scalar}, actual {actual_scalar}"
                ));
            }
            if expected_scalar != actual_scalar {
                return Err(format!(
                    "{path}: value mismatch; expected {expected_scalar}, actual {actual_scalar}"
                ));
            }
            Ok(())
        }
    }
}

fn assert_json_exact(context: &str, expected: &Value, actual: &Value) {
    if let Err(diff) = compare_json_exact(expected, actual, "$") {
        panic!("{context}: recursive parity mismatch: {diff}");
    }
}

fn normalize_indices(path: &str) -> String {
    let mut normalized = String::new();
    let mut chars = path.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '[' {
            for skipped in chars.by_ref() {
                if skipped == ']' {
                    break;
                }
            }
            normalized.push_str("[*]");
        } else {
            normalized.push(character);
        }
    }
    normalized
}

const DOMAIN_OPTIONAL_QUEST_FILTER_KEYS: [&str; 17] = [
    "venue",
    "category",
    "rarity",
    "base_id",
    "sku",
    "wear",
    "edition",
    "promo",
    "contact",
    "event_kinds",
    "source",
    "quest_category",
    "min_sticker_count",
    "container_kind",
    "article_channel",
    "min_float_micro",
    "max_float_micro",
];

/// Documented raw-only authoring keys intentionally outside the domain typed
/// models: contact perks and condition notes, title display hints.
fn raw_only_key_allowed(path: &str, key: &str) -> bool {
    let candidate = normalize_indices(&format!("{path}.{key}"));
    matches!(
        candidate.as_str(),
        "$.contacts[*].perks"
            | "$.contacts[*].unlock.conditions[*].note"
            | "$.titles[*].condition_hint"
            | "$.titles[*].reward_text"
    )
}

/// Documented domain-only shape difference: domain `ObjectiveFilters` always
/// serializes all optional filter fields while the importer omits `None`.
/// Only these exact filter keys with a JSON `null` value are allowed.
fn domain_only_key_allowed(path: &str, key: &str, value: &Value) -> bool {
    if !value.is_null() || !DOMAIN_OPTIONAL_QUEST_FILTER_KEYS.contains(&key) {
        return false;
    }
    let parent = normalize_indices(path);
    matches!(
        parent.as_str(),
        "$.quests.quests[*].objectives[*].filters"
            | "$.quests.quests[*].optional_objectives[*].filters"
    )
}

/// Recursive subset comparison: every value owned by the domain typed view
/// must match the raw value at the same path; raw-only keys and domain-only
/// keys are accepted only via the narrow documented allowlists above.
fn compare_json_subset(domain: &Value, raw: &Value, path: &str) -> Result<(), String> {
    match (domain, raw) {
        (Value::Object(domain_map), Value::Object(raw_map)) => {
            for (key, domain_value) in domain_map {
                match raw_map.get(key) {
                    Some(raw_value) => {
                        compare_json_subset(domain_value, raw_value, &format!("{path}.{key}"))?;
                    }
                    None if domain_only_key_allowed(path, key, domain_value) => {}
                    None => {
                        return Err(format!(
                            "{path}.{key}: domain typed model emits key absent from raw (domain {domain_value})"
                        ));
                    }
                }
            }
            for (key, raw_value) in raw_map {
                if !domain_map.contains_key(key) && !raw_only_key_allowed(path, key) {
                    return Err(format!(
                        "{path}.{key}: raw has key absent from domain typed model (raw {raw_value}); not on documented authoring-only allowlist"
                    ));
                }
            }
            Ok(())
        }
        (Value::Array(domain_items), Value::Array(raw_items)) => {
            if domain_items.len() != raw_items.len() {
                return Err(format!(
                    "{path}: array length differs; domain {} vs raw {}",
                    domain_items.len(),
                    raw_items.len()
                ));
            }
            for (index, (domain_item, raw_item)) in domain_items.iter().zip(raw_items).enumerate() {
                compare_json_subset(domain_item, raw_item, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        (domain_scalar, raw_scalar) => {
            if std::mem::discriminant(domain_scalar) != std::mem::discriminant(raw_scalar) {
                return Err(format!(
                    "{path}: JSON type mismatch; domain {domain_scalar}, raw {raw_scalar}"
                ));
            }
            if domain_scalar != raw_scalar {
                return Err(format!(
                    "{path}: value mismatch; domain {domain_scalar}, raw {raw_scalar}"
                ));
            }
            Ok(())
        }
    }
}

fn assert_json_subset(context: &str, domain: &Value, raw: &Value, root_path: &str) {
    if let Err(diff) = compare_json_subset(domain, raw, root_path) {
        panic!("{context}: typed subset parity mismatch: {diff}");
    }
}

fn strip_envelope(doc: &Value, label: &str) -> Value {
    let mut object = doc
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("{label}: raw document must be a JSON object"));
    for key in ["schema_version", "content_version", "generated_at"] {
        assert!(
            object.remove(key).is_some(),
            "{label}: raw document missing envelope key `{key}`"
        );
    }
    Value::Object(object)
}

/// Normalizes only the documented config shape differences between the
/// authoring payload (importer or committed raw) and the domain serialization:
/// - authoring-only `comments` and `units` are removed from the authoring side;
/// - domain envelope keys `schema_version`, `content_version`, `generated_at`
///   are removed from the domain side;
/// - when domain omits `credit.insurance` (default serialized omission), the
///   authoring value must equal the default `InsuranceConfig` serialization and
///   is removed; a non-default authoring insurance value fails here, and a
///   non-default domain insurance value stays in place for exact comparison.
fn normalize_config_pair(
    mut authoring: Value,
    mut domain: Value,
) -> Result<(Value, Value), String> {
    let authoring_object = authoring
        .as_object_mut()
        .ok_or_else(|| "authoring config must be a JSON object".to_string())?;
    for key in ["comments", "units"] {
        if authoring_object.remove(key).is_none() {
            return Err(format!(
                "authoring config missing documented authoring-only key `{key}`"
            ));
        }
    }
    let domain_object = domain
        .as_object_mut()
        .ok_or_else(|| "domain config must be a JSON object".to_string())?;
    for key in ["schema_version", "content_version", "generated_at"] {
        if domain_object.remove(key).is_none() {
            return Err(format!("domain config missing envelope key `{key}`"));
        }
    }
    let authoring_credit = authoring_object
        .get_mut("credit")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "authoring config.credit must be a JSON object".to_string())?;
    let domain_has_insurance = domain_object
        .get("credit")
        .and_then(Value::as_object)
        .ok_or_else(|| "domain config.credit must be a JSON object".to_string())?
        .contains_key("insurance");
    if !domain_has_insurance {
        let authoring_insurance = authoring_credit.remove("insurance").ok_or_else(|| {
            "domain config omits credit.insurance default but authoring config has no credit.insurance"
                .to_string()
        })?;
        let default_insurance = serde_json::to_value(CreditConfig::default().insurance)
            .map_err(|err| format!("serialize default credit insurance: {err}"))?;
        if authoring_insurance != default_insurance {
            return Err(format!(
                "domain config omits credit.insurance only when it equals the default; authoring value {authoring_insurance} differs from default {default_insurance}"
            ));
        }
    }
    Ok((authoring, domain))
}

fn assert_config_parity(
    context: &str,
    authoring_config: &Value,
    domain_config: &domain::content::config::GameConfig,
) {
    let domain_value =
        serde_json::to_value(domain_config).expect("domain config serializes to JSON");
    let (authoring, domain) = normalize_config_pair(authoring_config.clone(), domain_value)
        .unwrap_or_else(|err| panic!("{context}: normalization failed: {err}"));
    assert_json_exact(context, &authoring, &domain);
}

fn assert_authoring_envelope_matches_raw<T: serde::Serialize>(
    label: &str,
    envelope: &importer::content::ContentEnvelope<T>,
    raw: &Value,
) {
    let raw_object = raw
        .as_object()
        .unwrap_or_else(|| panic!("{label}: raw document must be a JSON object"));
    assert_eq!(
        raw_object.get("schema_version"),
        Some(&Value::from(envelope.schema_version)),
        "{label}: schema_version envelope mismatch"
    );
    assert_eq!(
        raw_object.get("content_version").and_then(Value::as_str),
        Some(envelope.content_version.as_str()),
        "{label}: content_version envelope mismatch"
    );
    assert_eq!(
        raw_object.get("generated_at").and_then(Value::as_str),
        Some(envelope.generated_at.as_str()),
        "{label}: generated_at envelope mismatch"
    );
    let payload =
        serde_json::to_value(&envelope.payload).expect("authoring payload serializes to JSON");
    let raw_payload = strip_envelope(raw, label);
    assert_json_exact(
        &format!("{label}: importer authoring payload vs committed raw payload"),
        &payload,
        &raw_payload,
    );
}

#[test]
fn recursive_json_parity_helper_reports_nested_drift() {
    let expected = json!({
        "sections": {"clock": {"tick_ms": 300_000, "speeds": [1, 5]}},
        "meta": {"version": 1}
    });

    let mut nested_value_drift = expected.clone();
    nested_value_drift["sections"]["clock"]["speeds"][1] = json!(10);
    let error = compare_json_exact(&expected, &nested_value_drift, "$")
        .expect_err("nested value drift must fail");
    assert!(
        error.contains("$.sections.clock.speeds[1]"),
        "error must report exact nested path: {error}"
    );
    assert!(
        error.contains('5') && error.contains("10"),
        "error must report both values: {error}"
    );

    let mut nested_missing = expected.clone();
    nested_missing["sections"]["clock"]
        .as_object_mut()
        .expect("clock object")
        .remove("tick_ms");
    let error = compare_json_exact(&expected, &nested_missing, "$")
        .expect_err("nested missing key must fail");
    assert!(
        error.contains("$.sections.clock.tick_ms") && error.contains("300000"),
        "error must report missing nested key and expected value: {error}"
    );

    let mut nested_extra = expected.clone();
    nested_extra["sections"]["clock"]["extra"] = json!({"deep": true});
    let error =
        compare_json_exact(&expected, &nested_extra, "$").expect_err("nested extra key must fail");
    assert!(
        error.contains("$.sections.clock.extra") && error.contains("deep"),
        "error must report extra nested key and value: {error}"
    );

    let mut nested_type_drift = expected.clone();
    nested_type_drift["sections"]["clock"]["tick_ms"] = json!("300000");
    let error = compare_json_exact(&expected, &nested_type_drift, "$")
        .expect_err("nested type mismatch must fail");
    assert!(
        error.contains("$.sections.clock.tick_ms") && error.contains("type mismatch"),
        "error must report nested type mismatch and path: {error}"
    );

    assert!(compare_json_exact(&expected, &expected, "$").is_ok());
}

#[test]
fn config_importer_and_domain_payloads_match_recursively() {
    let dir = data_dir();
    let importer_bundle = importer_bundle(&dir);
    let runtime_bundle = domain::content::parse_content(&content_documents(&dir.join("content")))
        .expect("runtime content parses");

    let importer_config =
        serde_json::to_value(&importer_bundle.config.payload).expect("serialize importer config");
    assert_config_parity(
        "committed config importer payload vs domain config",
        &importer_config,
        &runtime_bundle.config,
    );

    let raw_config = strip_envelope(
        runtime_bundle.raw("config").expect("raw config document"),
        "config.json",
    );
    assert_config_parity(
        "committed config raw payload vs domain config",
        &raw_config,
        &runtime_bundle.config,
    );
}

#[test]
fn config_normalization_does_not_hide_insurance_drift() {
    let dir = data_dir();
    let runtime_bundle = domain::content::parse_content(&content_documents(&dir.join("content")))
        .expect("runtime content parses");
    let raw_config = strip_envelope(
        runtime_bundle.raw("config").expect("raw config document"),
        "config.json",
    );
    let domain_value =
        serde_json::to_value(&runtime_bundle.config).expect("serialize domain config");

    // Committed content: domain omits default insurance, authoring carries the
    // default struct, and normalization accepts exactly that case.
    assert!(
        normalize_config_pair(raw_config.clone(), domain_value.clone()).is_ok(),
        "committed default insurance omission must normalize"
    );

    // Non-default insurance on authoring side while domain omits it must fail.
    let mut drifted_default_omission = raw_config.clone();
    drifted_default_omission["credit"]["insurance"]["enabled"] = json!(true);
    let error = normalize_config_pair(drifted_default_omission, domain_value.clone())
        .expect_err("non-default insurance cannot be hidden by default omission");
    assert!(
        error.contains("credit.insurance") && error.contains("differs from default"),
        "unexpected error: {error}"
    );

    // Non-default insurance present on both sides is compared exactly, so any
    // field mismatch still fails.
    let mut domain_with_non_default_insurance = domain_value;
    domain_with_non_default_insurance["credit"]["insurance"] =
        serde_json::to_value(CreditConfig::default().insurance).expect("serialize insurance");
    domain_with_non_default_insurance["credit"]["insurance"]["enabled"] = json!(true);
    let mut authoring_with_non_default_insurance = raw_config;
    authoring_with_non_default_insurance["credit"]["insurance"]["enabled"] = json!(true);
    authoring_with_non_default_insurance["credit"]["insurance"]["min_coverage_cents"] =
        json!(2_222);
    let (authoring, domain) = normalize_config_pair(
        authoring_with_non_default_insurance,
        domain_with_non_default_insurance,
    )
    .expect("non-default insurance stays in exact comparison");
    let error = compare_json_exact(&authoring, &domain, "$")
        .expect_err("non-default insurance field drift must be detected");
    assert!(
        error.contains("$.credit.insurance.min_coverage_cents"),
        "unexpected insurance drift error: {error}"
    );
}

#[test]
fn importer_authoring_models_match_committed_raw_documents() {
    let dir = data_dir();
    let importer_bundle = importer_bundle(&dir);
    let runtime_bundle = domain::content::parse_content(&content_documents(&dir.join("content")))
        .expect("runtime content parses");

    assert_authoring_envelope_matches_raw(
        "config.json",
        &importer_bundle.config,
        runtime_bundle.raw("config").expect("raw config"),
    );
    assert_authoring_envelope_matches_raw(
        "contacts.json",
        &importer_bundle.contacts,
        runtime_bundle.raw("contacts").expect("raw contacts"),
    );
    assert_authoring_envelope_matches_raw(
        "quests.json",
        &importer_bundle.quests,
        runtime_bundle.raw("quests").expect("raw quests"),
    );
    assert_authoring_envelope_matches_raw(
        "events.json",
        &importer_bundle.events,
        runtime_bundle.raw("events").expect("raw events"),
    );
    assert_authoring_envelope_matches_raw(
        "office.json",
        &importer_bundle.office,
        runtime_bundle.raw("office").expect("raw office"),
    );
    assert_authoring_envelope_matches_raw(
        "firms.json",
        &importer_bundle.firms,
        runtime_bundle.raw("firms").expect("raw firms"),
    );
    assert_authoring_envelope_matches_raw(
        "agent_identities.json",
        &importer_bundle.agent_identities,
        runtime_bundle
            .raw("agent_identities")
            .expect("raw agent_identities"),
    );
}

#[test]
fn domain_typed_views_match_committed_raw_subsets() {
    let dir = data_dir();
    let runtime_bundle = domain::content::parse_content(&content_documents(&dir.join("content")))
        .expect("runtime content parses");

    // Contacts: domain Contact is a typed subset; raw additionally carries
    // per-contact `perks` and unlock-condition `note` (authoring-only).
    let raw_contacts_doc = runtime_bundle.raw("contacts").expect("raw contacts");
    let raw_contacts = raw_contacts_doc
        .get("contacts")
        .expect("raw contacts array");
    let domain_contacts =
        serde_json::to_value(&runtime_bundle.contacts).expect("serialize domain contacts");
    assert_json_subset(
        "domain contacts vs committed raw contacts.contacts",
        &domain_contacts,
        raw_contacts,
        "$.contacts",
    );
    assert!(
        raw_contacts_doc.get("note").is_some()
            && raw_contacts_doc.get("trust_ladder_note").is_some(),
        "raw contacts authoring notes are expected outside the typed contacts vector"
    );

    // Quests: domain serializes all optional filter fields (null when absent)
    // while importer/raw skip `None`; all owned values must match exactly.
    let domain_quests =
        serde_json::to_value(&runtime_bundle.quests).expect("serialize domain quests");
    let raw_quests = strip_envelope(
        runtime_bundle.raw("quests").expect("raw quests"),
        "quests.json",
    );
    assert_json_subset(
        "domain quests vs committed raw quests",
        &domain_quests,
        &raw_quests,
        "$.quests",
    );

    // Titles: domain Title owns id/name/description/kind; raw additionally
    // carries display-only `condition_hint` and `reward_text`.
    let domain_titles =
        serde_json::to_value(&runtime_bundle.titles).expect("serialize domain titles");
    let raw_titles = runtime_bundle
        .raw("events")
        .expect("raw events")
        .get("titles")
        .expect("raw events.titles");
    assert_json_subset(
        "domain titles vs committed raw events.titles",
        &domain_titles,
        raw_titles,
        "$.titles",
    );

    // Agent identities: domain owns the complete committed payload.
    let domain_agent = serde_json::to_value(&runtime_bundle.agent_identities)
        .expect("serialize domain agent identities");
    let raw_agent = strip_envelope(
        runtime_bundle
            .raw("agent_identities")
            .expect("raw agent_identities"),
        "agent_identities.json",
    );
    assert_json_exact(
        "domain agent_identities vs committed raw payload",
        &domain_agent,
        &raw_agent,
    );

    // Config domain typed view vs raw payload with the same documented
    // normalization used for importer↔domain.
    let raw_config = strip_envelope(
        runtime_bundle.raw("config").expect("raw config"),
        "config.json",
    );
    assert_config_parity(
        "domain config vs committed raw config payload",
        &raw_config,
        &runtime_bundle.config,
    );
}

#[test]
fn committed_data_pins_golden_runtime_fingerprints() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("load committed catalog");
    let runtime_bundle = domain::content::parse_content(&content_documents(&dir.join("content")))
        .expect("runtime content parses");
    let metadata =
        engine::world::snapshot_metadata_for(&catalog, &runtime_bundle, &runtime_bundle.config)
            .expect("runtime snapshot metadata computes");
    assert_eq!(metadata.config_fingerprint, "a0f5789817f2f565");
    assert_eq!(metadata.content_fingerprint, "886d6224c6010b98");
    let game_config_json =
        serde_json::to_vec(&runtime_bundle.config).expect("GameConfig serializes to JSON");
    assert_eq!(game_config_json.len(), 17_651);
}

#[test]
fn importer_config_aliases_resolve_to_canonical_domain_types() {
    let dir = data_dir();
    let importer_bundle = importer_bundle(&dir);
    let config: &domain::content::config::Config = &importer_bundle.config.payload;
    let _: &domain::content::config::Units = &config.units;
    let _: &domain::content::config::ClockConfig = &config.clock;
    let _: &domain::content::config::SessionConfig = &config.session;
    let _: &domain::content::config::LocksConfig = &config.locks;
    let _: &domain::content::config::MarketConfig = &config.market;
    let _: &domain::content::config::VaultConfig = &config.vault;
    let _: &domain::content::config::PromoConfig = &config.promos;
    let _: &domain::content::config::BoomsConfig = &config.booms;
    let _: &domain::content::config::QuietDeskConfig = &config.quiet_desk;
    let _: &domain::content::config::LotHouseConfig = &config.lot_house;
    let _: &domain::content::config::ArmoryConfig = &config.armory;
    let _: &domain::content::config::CreditConfig = &config.credit;
    let _: &domain::content::config::PredictionsConfig = &config.predictions;
    let _: &domain::content::config::LeaguesConfig = &config.leagues;
    let _: &domain::content::config::ProvenanceConfig = &config.provenance;
    let _: &domain::content::config::LockerRules = &config.lockers;
    let _: &domain::content::config::BotsConfig = &config.bots;
    let _: &domain::content::config::VenueFeesConfig = &config.fees;
    let _: &domain::content::config::RiskCapsConfig = &config.risk_caps;
    let _: &domain::content::config::ValuationConfig = &config.valuation;
    let _: &domain::content::config::MarketMakerConfig = &config.market_maker;
    let _: &domain::content::config::CraftingConfig = &config.crafting;
    let _: &domain::content::config::SimulationConfig = &config.simulation;

    // Representative legacy importer alias names must be the same types, not
    // parallel copies.
    let clock: &domain::content::config::ClockConfig = &config.clock;
    let _: &importer::content::config::Clock = clock;
    let market: &domain::content::config::MarketConfig = &config.market;
    let _: &importer::content::config::MarketRules = market;
    let credit: &domain::content::config::CreditConfig = &config.credit;
    let _: &importer::content::config::CreditRules = credit;
    let lockers: &domain::content::config::LockerRules = &config.lockers;
    let _: &importer::content::config::LockerRules = lockers;
}
