//! Content validator tests: the committed content pack passes, deliberate
//! corruptions fail loudly, and generation is byte-for-byte deterministic.

use std::path::{Path, PathBuf};

use importer::content::generate::{CONTENT_FILES, generate_content};
use importer::content::validate::{
    MIN_CAMPAIGN_QUESTS, MIN_CONTACT_QUESTS, MIN_DAILY, MIN_LEGACY, MIN_TOTAL_QUESTS, MIN_WEEKLY,
    load_content, validate_bundle, validate_loot_value_bounds,
};
use importer::model::Catalog;
use importer::validate::load_catalog;

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn committed() -> (Catalog, importer::content::generate::ContentBundle) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog = load_catalog(&dir).unwrap();
    let bundle = load_content(&dir.join("content")).unwrap();
    (catalog, bundle)
}

fn assert_invalid(
    catalog: &Catalog,
    bundle: &importer::content::generate::ContentBundle,
    needle: &str,
) {
    let err = validate_bundle(catalog, bundle).unwrap_err();
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains(needle),
        "expected error containing `{needle}`, got: {rendered}"
    );
}

#[test]
fn committed_content_validates_with_required_counts() {
    let (catalog, bundle) = committed();
    let summary = validate_bundle(&catalog, &bundle).unwrap();
    let counts = &summary.quests;
    assert!(counts.total >= MIN_TOTAL_QUESTS);
    assert!(counts.campaign >= MIN_CAMPAIGN_QUESTS);
    assert!(counts.contact >= MIN_CONTACT_QUESTS);
    assert!(counts.weekly >= MIN_WEEKLY);
    assert!(counts.daily >= MIN_DAILY);
    assert!(counts.job >= 24);
    assert!(counts.armory >= 12);
    assert!(counts.legacy >= MIN_LEGACY);
    assert_eq!(summary.contacts, 12);
    assert_eq!(summary.perks, 60);
    assert_eq!(summary.paths, 4);
    assert_eq!(summary.world_events, 5);
    assert_eq!(summary.flash_events, 19);
    assert_eq!(summary.macro_events, 6);
    assert_eq!(summary.promo_campaigns, 13);
    assert_eq!(summary.boom_events, 9);
    assert!(summary.titles >= 15);
    assert!(summary.prediction_templates >= 6);
    assert_eq!(summary.prediction_templates, 12);
    assert_eq!(summary.market_events, 6);
    assert!(summary.rival_challenges >= 4);
    assert!(summary.office_themes >= 6);
    assert!(summary.analysts >= 4);
    assert_eq!(summary.league_divisions, 6);
    let firm_total: usize = summary.firms.values().sum();
    assert!((20..=40).contains(&firm_total));
    assert!(summary.campaign_quests_with_choices >= 8);
    assert_eq!(summary.campaign_quests_with_choices, 10);
}

#[test]
fn committed_content_validates_against_full_catalog() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).unwrap();
    let bundle = load_content(&dir.join("content")).unwrap();
    let summary = validate_bundle(&catalog, &bundle).unwrap();
    assert_eq!(summary.quests.total, 271);
    assert_eq!(summary.contacts, 12);
    assert_eq!(summary.perks, 60);
}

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
fn market_event_templates_validate_links_categories_and_bounds() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.tournament_events[0].linked_prediction_template =
        "missing_pred".to_owned();
    assert_invalid(&catalog, &bundle, "missing prediction template");

    let (catalog, mut bundle) = committed();
    bundle.events.payload.regulatory_events[0].target_categories =
        vec!["not_a_category".to_owned()];
    assert_invalid(&catalog, &bundle, "unknown category");

    let (catalog, mut bundle) = committed();
    bundle.events.payload.narrative_events[0].demand_shock_bps = 9_999;
    assert_invalid(&catalog, &bundle, "max_demand_shock_bps");

    let (catalog, mut bundle) = committed();
    bundle.events.payload.tournament_events[0].outcome_event_kind =
        bundle.events.payload.regulatory_events[0]
            .outcome_event_kind
            .clone();
    assert_invalid(&catalog, &bundle, "reuses outcome_event_kind");

    let (catalog, mut bundle) = committed();
    let pred = bundle
        .events
        .payload
        .predictions
        .iter_mut()
        .find(|prediction| prediction.id == "pred_regulatory_outcome")
        .expect("regulatory prediction template");
    pred.resolve_params.insert(
        "event_kind".to_owned(),
        importer::content::Param::text("tournament"),
    );
    assert_invalid(&catalog, &bundle, "resolve_params.event_kind");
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
fn duplicate_quest_id_is_rejected() {
    let (catalog, mut bundle) = committed();
    let first = bundle.quests.payload.quests[0].id.clone();
    bundle.quests.payload.quests[1].id = first;
    assert_invalid(&catalog, &bundle, "duplicate quest id");
}

#[test]
fn unknown_objective_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].objectives[0].kind = "steal_knife".to_owned();
    assert_invalid(&catalog, &bundle, "unknown objective kind");
}

#[test]
fn unknown_reward_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].rewards[0].kind = "pony".to_owned();
    assert_invalid(&catalog, &bundle, "unknown reward kind");
}

#[test]
fn missing_title_reward_reference_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].rewards[0].kind = "title".to_owned();
    bundle.quests.payload.quests[0].rewards[0].title_id = Some("title_nope".to_owned());
    assert_invalid(&catalog, &bundle, "missing title");
}

#[test]
fn missing_questline_milestone_is_rejected() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if quest.contact_questline.as_deref() == Some("mara_voss") && quest.milestone == Some(1) {
            quest.milestone = Some(4);
            quest.id.push_str("_x");
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "missing questline milestone");
}

#[test]
fn unknown_flag_in_choice_is_rejected() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| !quest.choices.is_empty())
        .unwrap();
    quest.choices[0].effects[0].kind = "set_flag".to_owned();
    quest.choices[0].effects[0].flag = Some("flag_not_declared".to_owned());
    assert_invalid(&catalog, &bundle, "undeclared flag");
}

#[test]
fn missing_capstone_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.paths[0].capstone_quest = "capstone_gone".to_owned();
    assert_invalid(&catalog, &bundle, "does not exist");
}

#[test]
fn unknown_contact_giver_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].giver = "mystery_person".to_owned();
    assert_invalid(&catalog, &bundle, "unknown giver");
}

#[test]
fn unknown_loot_sku_is_rejected() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if let Some(loot) = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
        {
            loot.sku = Some("sku-does-not-exist".to_owned());
            loot.category = None;
            loot.rarity = None;
            loot.base_id = None;
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "missing SKU");
}

#[test]
fn html_in_text_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].description = "Buy the <b>dip</b> now.".to_owned();
    assert_invalid(&catalog, &bundle, "must not contain HTML");
}

#[test]
fn missing_flash_event_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .events
        .payload
        .flash_events
        .retain(|event| event.kind != "streamer_hype");
    assert_invalid(
        &catalog,
        &bundle,
        "missing flash event kind `streamer_hype`",
    );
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
fn missing_contact_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .contacts
        .payload
        .contacts
        .retain(|contact| contact.id != "mara_voss");
    assert_invalid(&catalog, &bundle, "missing required contact `mara_voss`");
}

#[test]
fn too_few_weekly_templates_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .quests
        .payload
        .quests
        .retain(|quest| quest.category != "weekly");
    assert_invalid(&catalog, &bundle, "weekly templates 0 below minimum");
}

#[test]
fn office_economic_effect_must_be_none() {
    let (catalog, mut bundle) = committed();
    bundle.office.payload.economic_effect = "xp".to_owned();
    assert_invalid(&catalog, &bundle, "economic_effect must be `none`");
}

#[test]
fn template_placeholder_missing_from_vocabulary_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.news.wire_templates[0].template =
        "{handle} unboxed {nope} from {container}.".to_owned();
    assert_invalid(
        &catalog,
        &bundle,
        "missing from news.placeholder_vocabulary",
    );
}

#[test]
fn unused_vocabulary_entry_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .events
        .payload
        .news
        .placeholder_vocabulary
        .insert("{unused_token}".to_owned(), "Never rendered.".to_owned());
    assert_invalid(&catalog, &bundle, "never used by any template");
}

#[test]
fn flash_duration_range_must_be_positive_and_ascending() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.flash_events[0].duration_range_ms = vec![21_600_000, 3_600_000];
    assert_invalid(
        &catalog,
        &bundle,
        "duration range must be [positive min, larger max]",
    );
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
fn armory_challenges_require_rotation_reset_group() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if quest.category == "armory" {
            quest.reset_group = None;
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "must reset with group `armory_rotation`");
}

#[test]
fn rival_challenge_category_must_be_catalog_id_or_any() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.rival_challenges[0].objective.category =
        Some("not_a_category".to_owned());
    assert_invalid(&catalog, &bundle, "references unknown category");
}

#[test]
fn prediction_close_before_resolve_must_be_positive() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.predictions[0].close_before_resolve_ms = 0;
    assert_invalid(
        &catalog,
        &bundle,
        "close_before_resolve_ms must be positive",
    );
}

#[test]
fn prediction_close_must_precede_minimum_window() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.predictions[0].close_before_resolve_ms = 86_400_000;
    assert_invalid(
        &catalog,
        &bundle,
        "close_before_resolve_ms must be shorter than the minimum window",
    );
}

#[test]
fn macro_duration_range_must_be_positive_and_ascending() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.macro_events[0].duration_range_ms = vec![0, 0];
    assert_invalid(
        &catalog,
        &bundle,
        "duration range must be [positive min, larger max]",
    );
}

#[test]
fn news_channel_metadata_is_checked() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.news.channels[0].name = String::new();
    assert_invalid(&catalog, &bundle, "news channel name must not be empty");
}

#[test]
fn rival_challenge_description_placeholders_are_scanned() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.rival_challenges[0].description =
        "Highest realized P&L on {not_a_declared_token} this week wins.".to_owned();
    assert_invalid(
        &catalog,
        &bundle,
        "missing from news.placeholder_vocabulary",
    );
}

#[test]
fn non_campaign_journal_text_hygiene_is_checked() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| quest.category == "weekly")
        .unwrap();
    quest.journal = "Buy the <b>dip</b> today.".to_owned();
    assert_invalid(&catalog, &bundle, "must not contain HTML");
}

#[test]
fn contact_trust_and_perk_levels_must_be_exactly_1_to_5() {
    let (catalog, mut bundle) = committed();
    bundle.contacts.payload.contacts[0].trust_levels[1].level = 1;
    assert_invalid(&catalog, &bundle, "trust levels must be exactly 1..=5");

    let (catalog, mut bundle) = committed();
    bundle.contacts.payload.contacts[0].perks[0].level = 2;
    assert_invalid(&catalog, &bundle, "duplicate perk level");
}

#[test]
fn firm_metadata_ids_must_be_unique() {
    let (catalog, mut bundle) = committed();
    bundle.firms.payload.newsroom_authors[1].id =
        bundle.firms.payload.newsroom_authors[0].id.clone();
    assert_invalid(&catalog, &bundle, "duplicate newsroom author id");

    let (catalog, mut bundle) = committed();
    bundle.firms.payload.league_divisions[1].id =
        bundle.firms.payload.league_divisions[0].id.clone();
    assert_invalid(&catalog, &bundle, "duplicate league division id");

    let (catalog, mut bundle) = committed();
    bundle.firms.payload.external_flows.standard[0].id =
        bundle.firms.payload.external_flows.casual[0].id.clone();
    assert_invalid(&catalog, &bundle, "duplicate external flow id");
}

#[test]
fn objective_float_filters_must_be_bounded_and_ordered() {
    let (catalog, mut bundle) = committed();
    let objective = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .flat_map(|quest| quest.objectives.iter_mut())
        .find(|objective| {
            objective.filters.as_ref().is_some_and(|filters| {
                filters.max_float_micro.is_some() || filters.min_float_micro.is_some()
            })
        })
        .unwrap();
    let filters = objective.filters.as_mut().unwrap();
    filters.min_float_micro = Some(500_000);
    filters.max_float_micro = Some(100_000);
    assert_invalid(
        &catalog,
        &bundle,
        "min_float_micro must not exceed max_float_micro",
    );

    let (catalog, mut bundle) = committed();
    let objective = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .flat_map(|quest| quest.objectives.iter_mut())
        .find(|objective| {
            objective.filters.as_ref().is_some_and(|filters| {
                filters.max_float_micro.is_some() || filters.min_float_micro.is_some()
            })
        })
        .unwrap();
    objective.filters.as_mut().unwrap().max_float_micro = Some(2_000_000);
    assert_invalid(&catalog, &bundle, "must not exceed 1000000 micro");
}

#[test]
fn promo_filter_requires_vault_purchase_objective() {
    let (catalog, mut bundle) = committed();
    let objective = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .flat_map(|quest| quest.objectives.iter_mut())
        .find(|objective| objective.kind == "trade_count")
        .unwrap();
    objective.filters = Some(importer::content::quests::ObjectiveFilters {
        promo: Some(true),
        ..Default::default()
    });
    assert_invalid(
        &catalog,
        &bundle,
        "promo filter is only valid on vault_purchase",
    );
}

#[test]
fn rival_reward_amount_must_be_positive() {
    let (catalog, mut bundle) = committed();
    let reward = bundle.events.payload.rival_challenges[0]
        .rewards
        .iter_mut()
        .find(|reward| reward.kind == "cash")
        .unwrap();
    reward.amount_cents = Some(0);
    assert_invalid(&catalog, &bundle, "cash reward amount must be positive");
}

#[test]
fn shared_campaign_chapters_1_to_12_must_be_path_free() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| quest.category == "campaign" && quest.chapter == Some(1))
        .unwrap();
    quest.path = Some("architect".to_owned());
    assert_invalid(&catalog, &bundle, "shared campaign quest");
}

#[test]
fn prediction_duration_range_must_be_within_one_to_seven_days() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.predictions[0].duration_range_days = vec![0, 8];
    assert_invalid(&catalog, &bundle, "duration_range_days");
}

#[test]
fn container_ev_house_edge_bounds_are_validated() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.crafting.containers.ev_house_edge_bps = 999;
    assert_invalid(
        &catalog,
        &bundle,
        "crafting.containers.ev_house_edge_bps must be between 1000 and 5000 bps",
    );

    let (catalog, mut bundle) = committed();
    bundle.config.payload.crafting.containers.ev_house_edge_bps = 5_001;
    assert_invalid(
        &catalog,
        &bundle,
        "crafting.containers.ev_house_edge_bps must be between 1000 and 5000 bps",
    );
}

#[test]
fn committed_full_catalog_containers_meet_ev_ceiling_at_references_and_fallback() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("full catalog");
    let bundle = load_content(&dir.join("content")).expect("content");
    let pricebook =
        importer::validate::load_pricebook_file(&dir.join("pricebook.json")).expect("pricebook");
    assert_eq!(catalog.containers.len(), 473);
    importer::content::validate::validate_container_ev_ceilings(
        &catalog,
        &bundle.config.payload,
        Some(&pricebook),
    )
    .expect("all 473 containers respect the EV house-edge ceiling");

    // Conservative seed fallback must also enforce the ceiling (no PriceBook).
    importer::content::validate::validate_container_ev_ceilings(
        &catalog,
        &bundle.config.payload,
        None,
    )
    .expect("all containers respect the seed-fallback EV ceiling");

    // Lowering a fallback-priced container below its floor must fail loudly.
    let mut broken = catalog.clone();
    let container = broken
        .containers
        .iter()
        .find(|container| container.sku == "crate-4469_stack")
        .expect("repriced container");
    let container_sku = container.sku.clone();
    let sku = broken
        .skus
        .iter_mut()
        .find(|sku| sku.id == container_sku)
        .expect("container sku");
    sku.seed_price_cents = 1;
    let err = importer::content::validate::validate_container_ev_ceilings(
        &broken,
        &bundle.config.payload,
        Some(&pricebook),
    )
    .expect_err("underpriced fallback container must fail validation");
    assert!(format!("{err:#}").contains("crate-4469_stack"), "{err:#}");

    // Lowering a committed PriceBook median below its floor must fail loudly.
    let mut broken_book = pricebook.clone();
    let entry = broken_book
        .entries
        .iter_mut()
        .find(|entry| {
            entry.market_hash_name == "Sealed Dead Hand Terminal" && entry.version.is_none()
        })
        .expect("dead hand pricebook entry");
    entry.median_price_cents = Some(98);
    entry.min_price_cents = Some(1);
    entry.max_price_cents = Some(4451);
    entry.mean_price_cents = Some(187);
    let err = importer::content::validate::validate_container_ev_ceilings(
        &catalog,
        &bundle.config.payload,
        Some(&broken_book),
    )
    .expect_err("underpriced committed container must fail validation");
    assert!(format!("{err:#}").contains("crate-5181_stack"), "{err:#}");
}

#[test]
fn container_ev_ceiling_acquisition_ignores_key_when_not_required() {
    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("full catalog");
    let bundle = load_content(&dir.join("content")).expect("content");
    let index = engine::catalog_index::CatalogIndex::from_catalog(&catalog);
    let crafting = domain::content::CraftingConfig::default();
    let sku = "crate-4669_stack";
    let container = index.container_by_sku(sku).expect("key-required case");
    assert!(container.requires_key);
    let ev = engine::items::containers::container_ev_per_open_for_catalog(
        &index,
        &crafting,
        container,
        |other| {
            index
                .sku(other)
                .map_or(1, |meta| meta.seed_price_cents.max(1))
        },
    );
    let required = engine::items::containers::container_open_required_acquisition_cents(ev, 1_000);
    let key_ref = container
        .key_sku
        .as_deref()
        .and_then(|key| index.sku(key))
        .map_or(1, |meta| meta.seed_price_cents.max(1));
    assert!(key_ref > 1);

    let mut broken = catalog.clone();
    let container_entry = broken
        .containers
        .iter_mut()
        .find(|entry| entry.sku == sku)
        .expect("container");
    container_entry.requires_key = false;
    broken
        .skus
        .iter_mut()
        .find(|entry| entry.id == sku)
        .expect("sku")
        .seed_price_cents = required.saturating_sub(1).max(1);
    let err = importer::content::validate::validate_container_ev_ceilings(
        &broken,
        &bundle.config.payload,
        None,
    )
    .expect_err("key must be ignored when requires_key is false");
    assert!(format!("{err:#}").contains(sku), "{err:#}");

    broken
        .containers
        .iter_mut()
        .find(|entry| entry.sku == sku)
        .expect("container")
        .requires_key = true;
    importer::content::validate::validate_container_ev_ceilings(
        &broken,
        &bundle.config.payload,
        None,
    )
    .expect("acquisition includes the key reference when requires_key is true");
}

#[test]
fn generation_is_deterministic_and_matches_committed_files() {
    let dir = data_dir();
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("content");
    generate_content(&dir, &out).unwrap();
    let committed_dir = dir.join("content");
    for name in CONTENT_FILES {
        let generated = std::fs::read_to_string(out.join(name)).unwrap();
        let committed = std::fs::read_to_string(committed_dir.join(name)).unwrap();
        assert_eq!(
            generated, committed,
            "generated `{name}` differs from the committed file"
        );
    }
}

#[test]
fn content_envelope_generated_at_must_be_rfc3339() {
    let (catalog, mut bundle) = committed();
    bundle.events.generated_at = "2026-12-20 00:00:00".to_owned();
    assert_invalid(&catalog, &bundle, "RFC 3339");
}

#[test]
fn invalid_promo_campaign_category_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.promo_campaigns[0].categories = vec!["not_a_category".to_owned()];
    assert_invalid(&catalog, &bundle, "unknown category");
}

#[test]
fn missing_boom_bust_template_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .events
        .payload
        .boom_events
        .retain(|template| template.kind != "sticker_bust");
    assert_invalid(&catalog, &bundle, "missing boom event kind");
}

#[test]
fn promo_campaign_price_bounds_order_is_validated() {
    let (catalog, mut bundle) = committed();
    let campaign = &mut bundle.events.payload.promo_campaigns[0];
    campaign.min_price_cents = Some(600);
    campaign.max_price_cents = Some(500);
    assert_invalid(
        &catalog,
        &bundle,
        "min_price_cents must be <= max_price_cents",
    );
}

#[test]
fn template_and_config_ranges_must_intersect() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.promo_campaigns[0].duration_range_ms = vec![1_000, 2_000];
    assert_invalid(
        &catalog,
        &bundle,
        "does not intersect campaign config range",
    );

    let (catalog, mut bundle) = committed();
    bundle.events.payload.promo_campaigns[0].discount_range_bps = vec![8_000, 9_000];
    assert_invalid(
        &catalog,
        &bundle,
        "does not intersect promos config min/max",
    );

    let (catalog, mut bundle) = committed();
    bundle.events.payload.boom_events[0].duration_range_ms = vec![1_000, 2_000];
    assert_invalid(&catalog, &bundle, "does not intersect booms config range");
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

#[test]
fn repeatable_quest_with_live_state_objective_is_rejected() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| quest.id == "legacy_3")
        .expect("legacy_3");
    assert!(!quest.repeatable, "live-state legacy contract is one-time");
    quest.repeatable = true;
    assert_invalid(&catalog, &bundle, "live-state objective");
}

#[test]
fn generic_loot_value_bounds_are_validated() {
    let (catalog, mut bundle) = committed();
    {
        let quest = bundle
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| quest.id == "camp_3_4")
            .expect("camp_3_4");
        let loot = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("generic loot");
        loot.quantity = 100;
    }
    assert_invalid(&catalog, &bundle, "generic loot");

    let dir = data_dir();
    let catalog = load_catalog(&dir).expect("full catalog");
    let bundle = load_content(&dir.join("content")).expect("content");
    let pricebook_text =
        std::fs::read_to_string(dir.join("pricebook.json")).expect("read pricebook");
    let pricebook = domain::pricebook::parse_pricebook(&pricebook_text).expect("parse pricebook");
    let crafting = domain::content::CraftingConfig::default();
    validate_loot_value_bounds(
        &catalog,
        &bundle.quests.payload,
        Some(&pricebook),
        &crafting,
    )
    .expect("committed generic loot stays inside value bounds");
    let mut over_cap = bundle.clone();
    {
        let quest = over_cap
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| quest.id == "camp_3_4")
            .expect("camp_3_4");
        quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("generic loot")
            .quantity = 100;
    }
    let err = validate_loot_value_bounds(
        &catalog,
        &over_cap.quests.payload,
        Some(&pricebook),
        &crafting,
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("generic loot"), "{err:#}");

    // Unique generic pools include the maximum float/pattern premium: this
    // base's only in-range variant (484c) exceeds the 500c unit bound once the
    // 30% maximum attribute premium is included.
    let (catalog, mut bundle) = committed();
    {
        let quest = bundle
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| quest.id == "camp_3_4")
            .expect("camp_3_4");
        let loot = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("generic loot");
        loot.sku = None;
        loot.category = None;
        loot.rarity = None;
        loot.base_id = Some("skin-e30d23329629".to_owned());
        loot.quantity = 1;
    }
    let err =
        validate_loot_value_bounds(&catalog, &bundle.quests.payload, None, &crafting).unwrap_err();
    assert!(format!("{err:#}").contains("inside value band"), "{err:#}");
}

#[test]
fn non_tradable_quest_loot_is_rejected() {
    let (catalog, mut bundle) = committed();
    {
        let quest = bundle
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| {
                quest
                    .rewards
                    .iter()
                    .any(|reward| reward.kind == "loot" && reward.loot.is_some())
            })
            .expect("quest with loot reward");
        let loot = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("loot spec");
        loot.sku = Some("key-1385_stack".to_owned());
        loot.base_id = None;
        loot.category = None;
        loot.rarity = None;
    }
    assert_invalid(&catalog, &bundle, "not reward-eligible");

    let (catalog, mut bundle) = committed();
    {
        let quest = bundle
            .quests
            .payload
            .quests
            .iter_mut()
            .find(|quest| {
                quest
                    .rewards
                    .iter()
                    .any(|reward| reward.kind == "loot" && reward.loot.is_some())
            })
            .expect("quest with loot reward");
        let loot = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
            .expect("loot spec");
        loot.sku = None;
        loot.base_id = None;
        loot.category = Some("keys".to_owned());
        loot.rarity = None;
    }
    assert_invalid(&catalog, &bundle, "loot pool has no reward-eligible items");
}
