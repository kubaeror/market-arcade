//! Cross-crate content schema compatibility test (audit M-4).
//!
//! The importer owns the authoring/validation model while `domain`/`engine`
//! own the runtime subset. This test loads the committed data pack through
//! both models and asserts envelope/version alignment, key config anchors,
//! representative contact/quest fields and counts, events/firms/office
//! section counts, and engine hydration parser outputs agree. It is a
//! high-signal compatibility check, not a full field-by-field diff of every
//! nested payload field.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use importer::content::generate::ContentBundle;
use importer::content::validate::load_content;
use importer::content::{CONTENT_SCHEMA_VERSION, CONTENT_VERSION};
use importer::validate::load_catalog;
use serde_json::Value;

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
