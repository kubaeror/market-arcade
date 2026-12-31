use std::collections::{BTreeMap, BTreeSet};

use domain::catalog::{
    Catalog, SCHEMA_VERSION as CATALOG_SCHEMA_VERSION, Sku, SourceInfo, parse_catalog,
};
use domain::content::{CONTENT_FILES, ContentBundle, parse_content, parse_content_values};
use domain::games::{
    EventTagPolicy, GameCaseDef, GameCaseFamily, GameCaseRarity, GameDropEntry, GameMissionDef,
    GamesArtifact, PRICE_BASIS_LIVE_MEDIAN, PoolType, SeasonDef, event_tag_policy,
    validate_games_artifact, validate_games_catalog_refs, validate_games_event_tags,
};
use serde_json::{Value, json};

use super::support::*;

fn validation_error(artifact: &GamesArtifact) -> String {
    validate_games_artifact(artifact)
        .expect_err("artifact should fail validation")
        .to_string()
}

fn assert_validation_contains(artifact: &GamesArtifact, needle: &str) {
    let message = validation_error(artifact);
    assert!(
        message.to_lowercase().contains(&needle.to_lowercase()),
        "error `{message}` did not contain `{needle}`"
    );
}

fn synthetic_sku(id: &str, category: &str) -> Sku {
    Sku {
        id: id.to_owned(),
        base_id: format!("base_{id}"),
        kind: "unique_skin_variant".to_owned(),
        category: category.to_owned(),
        rarity: "rarity_rare".to_owned(),
        wear: Some("fn".to_owned()),
        wear_name: Some("Factory New".to_owned()),
        edition: Some("normal".to_owned()),
        min_float_micro: Some(100),
        max_float_micro: Some(900_000),
        display_name: format!("Synthetic {id}"),
        market_hash_name: Some(format!("Synthetic {id}")),
        image: "placeholder-item.svg".to_owned(),
        seed_price_cents: 1_000,
        liquidity_tier: "high".to_owned(),
        tags: vec![category.to_owned()],
        stackable: false,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
        phase: None,
    }
}

fn category_for_pool(pool_type: PoolType) -> &'static str {
    match pool_type {
        PoolType::KnifeOnly => "knives",
        PoolType::GloveOnly => "gloves",
        PoolType::StickerOnly | PoolType::Mixed => "stickers",
        PoolType::AgentOnly => "agents",
        PoolType::CharmOnly => "charms",
        PoolType::WeaponOnly => "rifles",
    }
}

fn synthetic_catalog(artifact: &GamesArtifact) -> Catalog {
    let mut skus = Vec::new();
    let mut seen = BTreeSet::new();
    for case in &artifact.cases {
        let category = category_for_pool(case.pool_type);
        let ids = case
            .drop_table
            .iter()
            .map(|entry| entry.sku.as_str())
            .chain(case.theme.hero_skus.iter().map(String::as_str));
        for id in ids {
            if seen.insert(id.to_owned()) {
                skus.push(synthetic_sku(id, category));
            }
        }
    }
    Catalog {
        schema_version: CATALOG_SCHEMA_VERSION,
        catalog_version: "1.0.0".to_owned(),
        generated_at: "2026-12-24T00:00:00Z".to_owned(),
        game: "Counter-Strike 2".to_owned(),
        currency: "USD".to_owned(),
        price_unit: "usd_cents".to_owned(),
        probability_unit: "bps".to_owned(),
        float_unit: "micro".to_owned(),
        source: SourceInfo {
            name: "synthetic".to_owned(),
            repository_url: "https://example.invalid".to_owned(),
            license: "test".to_owned(),
            data_base_url: "https://example.invalid".to_owned(),
            files: Vec::new(),
            snapshot_sha256: "0".repeat(64),
            attribution: "synthetic test catalog".to_owned(),
        },
        categories: Vec::new(),
        rarities: Vec::new(),
        collections: Vec::new(),
        base_items: Vec::new(),
        skus,
        containers: Vec::new(),
    }
}

fn load_committed_content() -> ContentBundle {
    let dir = data_dir().join("content");
    let texts: BTreeMap<String, String> = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let text = std::fs::read_to_string(dir.join(format!("{stem}.json")))
                .unwrap_or_else(|err| panic!("read {stem}.json: {err}"));
            (stem.to_owned(), text)
        })
        .collect();
    parse_content(&texts).expect("committed content parses")
}

fn content_with_events(events: Value) -> ContentBundle {
    let dir = data_dir().join("content");
    let mut values = BTreeMap::new();
    for stem in CONTENT_FILES {
        let text = std::fs::read_to_string(dir.join(format!("{stem}.json")))
            .unwrap_or_else(|err| panic!("read {stem}.json: {err}"));
        let value: Value = serde_json::from_str(&text).expect("content JSON value");
        values.insert(stem.to_owned(), value);
    }
    values.insert("events".to_owned(), events);
    parse_content_values(&values).expect("content with synthetic events parses")
}

fn load_events_value() -> Value {
    let text =
        std::fs::read_to_string(data_dir().join("content/events.json")).expect("read events.json");
    serde_json::from_str(&text).expect("events JSON value")
}

#[test]
fn validate_games_artifact_accepts_generated_valid_structure() {
    let artifact = valid_artifact();
    validate_games_artifact(&artifact).expect("synthetic valid artifact validates");
}

#[test]
#[allow(clippy::too_many_lines)]
fn validate_games_artifact_rejects_family_rarity_pool_probability_and_top_tier_drift() {
    // One family count drift.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| case.family == GameCaseFamily::Standard)
        .expect("standard case");
    artifact.cases[index].family = GameCaseFamily::Seasonal;
    assert_validation_contains(&artifact, "family count");

    // Standard rarity count drift.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| {
            case.family == GameCaseFamily::Standard && case.rarity == GameCaseRarity::Common
        })
        .expect("standard common case");
    artifact.cases[index].rarity = GameCaseRarity::Rare;
    assert_validation_contains(&artifact, "rarity count");

    // Standard pool_type mix drift.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| {
            case.family == GameCaseFamily::Standard && case.pool_type == PoolType::KnifeOnly
        })
        .expect("standard knife-only case");
    artifact.cases[index].pool_type = PoolType::Mixed;
    assert_validation_contains(&artifact, "pool_type");

    // Knife-only case with a rifle SKU violates the catalog pool_type rule.
    let artifact = valid_artifact();
    let mut catalog = synthetic_catalog(&artifact);
    let knife_sku = artifact
        .cases
        .iter()
        .find(|case| case.pool_type == PoolType::KnifeOnly)
        .expect("knife-only case")
        .drop_table[0]
        .sku
        .clone();
    catalog
        .skus
        .iter_mut()
        .find(|sku| sku.id == knife_sku)
        .expect("knife sku")
        .category = "rifles".to_owned();
    let error = validate_games_catalog_refs(&artifact, &catalog).expect_err("pool violation");
    assert!(error.to_string().contains("pool_type"), "{error}");

    // Probability sum drift.
    let mut artifact = valid_artifact();
    artifact.cases[0].drop_table[0].probability_bps = 9_749;
    assert_validation_contains(&artifact, "probability");

    // Family top-tier sum drift for chance_1 (sum stays 10,000 and top_chance_bps tracks it).
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| case.family == GameCaseFamily::Chance1)
        .expect("chance_1 case");
    artifact.cases[index].drop_table[0].probability_bps = 9_899;
    artifact.cases[index].drop_table[1].probability_bps = 101;
    artifact.cases[index].top_chance_bps = 101;
    assert_validation_contains(&artifact, "chance_1");

    // Standard/seasonal rarity top-chance mapping drift (common must stay 250).
    for family in [GameCaseFamily::Standard, GameCaseFamily::Seasonal] {
        let mut artifact = valid_artifact();
        let index = artifact
            .cases
            .iter()
            .position(|case| case.family == family && case.rarity == GameCaseRarity::Common)
            .expect("common case");
        artifact.cases[index].drop_table[0].probability_bps = 9_900;
        artifact.cases[index].drop_table[1].probability_bps = 100;
        artifact.cases[index].top_chance_bps = 100;
        assert_validation_contains(&artifact, "common");
    }

    // Coinflip with three entries.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| case.family == GameCaseFamily::Coinflip50_50)
        .expect("coinflip case");
    let case = &mut artifact.cases[index];
    let sku_a = case.drop_table[0].sku.clone();
    let sku_b = case.drop_table[1].sku.clone();
    case.drop_table = vec![
        GameDropEntry {
            sku: sku_a,
            probability_bps: 5_000,
            is_top_tier: false,
        },
        GameDropEntry {
            sku: sku_b.clone(),
            probability_bps: 2_500,
            is_top_tier: true,
        },
        GameDropEntry {
            sku: format!("{sku_b}_c"),
            probability_bps: 2_500,
            is_top_tier: false,
        },
    ];
    case.top_chance_bps = 2_500;
    assert_validation_contains(&artifact, "coinflip");

    // Coinflip with two unequal entries.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| case.family == GameCaseFamily::Coinflip50_50)
        .expect("coinflip case");
    artifact.cases[index].drop_table[0].probability_bps = 5_100;
    artifact.cases[index].drop_table[1].probability_bps = 4_900;
    artifact.cases[index].top_chance_bps = 4_900;
    assert_validation_contains(&artifact, "5000");

    // Duplicate SKU inside a case table.
    let mut artifact = valid_artifact();
    let duplicate_sku = artifact.cases[0].drop_table[0].sku.clone();
    artifact.cases[0].drop_table[1].sku = duplicate_sku;
    assert_validation_contains(&artifact, "duplicate");

    // Non-canonical drop_table ordering.
    let mut artifact = valid_artifact();
    artifact.cases[0].drop_table.swap(0, 1);
    assert_validation_contains(&artifact, "sorted");

    // Missing top-tier entry.
    let mut artifact = valid_artifact();
    for entry in &mut artifact.cases[0].drop_table {
        entry.is_top_tier = false;
    }
    artifact.cases[0].top_chance_bps = 0;
    assert_validation_contains(&artifact, "is_top_tier");
}

#[test]
fn validate_games_artifact_rejects_price_rtp_theme_hero_and_progression_drift() {
    // price_cents < reference_ev_cents.
    let mut artifact = valid_artifact();
    let reference_ev = artifact.cases[0].reference_ev_cents;
    artifact.cases[0].price_cents = reference_ev - 1;
    assert_validation_contains(&artifact, "price_cents");

    // Computed RTP outside 8,500..=9,200 bps while keeping price/EV/RTP formula-consistent.
    let mut artifact = valid_artifact();
    artifact.cases[0].reference_ev_cents = 1;
    artifact.cases[0].target_rtp_bps = 8_950;
    artifact.cases[0].price_cents = 2;
    artifact.cases[0].computed_rtp_bps = 5_000;
    assert_validation_contains(&artifact, "computed_rtp_bps");

    // price_basis must match the exact constant (case-sensitive, no typo).
    for mutated in [
        "pricebook_live_median_price_cents".to_owned(),
        PRICE_BASIS_LIVE_MEDIAN.to_ascii_uppercase(),
        format!("{PRICE_BASIS_LIVE_MEDIAN} "),
    ] {
        let mut artifact = valid_artifact();
        artifact.cases[0].price_basis = mutated;
        assert_validation_contains(&artifact, "price_basis");
    }

    // Missing progression title ref.
    let mut artifact = valid_artifact();
    artifact.pass_tiers[0].title_id = "missing_title".to_owned();
    assert_validation_contains(&artifact, "title");

    // Oversized case id and tag.
    let mut artifact = valid_artifact();
    artifact.cases[0].id = "a".repeat(65);
    assert_validation_contains(&artifact, "64");
    let mut artifact = valid_artifact();
    artifact.cases[0].tags[0] = "a".repeat(33);
    assert_validation_contains(&artifact, "tag");

    // Too many hero SKUs.
    let mut artifact = valid_artifact();
    artifact.cases[0].theme.hero_skus = (0..5).map(|n| format!("hero_{n}")).collect();
    assert_validation_contains(&artifact, "hero_skus");

    // Invalid theme accent color.
    let mut artifact = valid_artifact();
    artifact.cases[0].theme.accent = "not-a-color".to_owned();
    assert_validation_contains(&artifact, "accent");

    // Nine and eleven pass tiers.
    let mut artifact = valid_artifact();
    artifact.pass_tiers.pop();
    assert_validation_contains(&artifact, "pass tiers");
    let mut artifact = valid_artifact();
    let extra_tier = artifact.pass_tiers.last().cloned().expect("last tier");
    artifact.pass_tiers.push(extra_tier);
    assert_validation_contains(&artifact, "pass tiers");

    // Four and six missions for spring.
    let mut artifact = valid_artifact();
    let index = artifact
        .missions
        .iter()
        .position(|mission| mission.season_id == "spring")
        .expect("spring mission");
    artifact.missions.remove(index);
    assert_validation_contains(&artifact, "mission");
    let mut artifact = valid_artifact();
    let template = artifact
        .missions
        .iter()
        .find(|mission| mission.season_id == "spring")
        .cloned()
        .expect("spring mission");
    artifact.missions.push(GameMissionDef {
        id: "extra_mission_spring".to_owned(),
        ..template
    });
    assert_validation_contains(&artifact, "mission");
}

#[test]
fn validate_games_artifact_rejects_bad_season_event_tag_shapes() {
    // Event tags are seasonal-only.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| case.family == GameCaseFamily::Standard)
        .expect("standard case");
    artifact.cases[index].event_tag = Some("world_event:content_update".to_owned());
    assert_validation_contains(&artifact, "seasonal");

    // Invalid event tag grammar.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| case.family == GameCaseFamily::Seasonal)
        .expect("seasonal case");
    artifact.cases[index].event_tag = Some("flash:streamer_hype".to_owned());
    assert_validation_contains(&artifact, "malformed");

    // More than four event-tagged cases in total.
    let mut artifact = valid_artifact();
    let mut tagged_per_season = BTreeMap::new();
    for season in SEASON_IDS {
        let index = artifact
            .cases
            .iter()
            .position(|case| {
                case.family == GameCaseFamily::Seasonal && case.season_id.as_deref() == Some(season)
            })
            .expect("seasonal case");
        artifact.cases[index].event_tag = Some("world_event:content_update".to_owned());
        tagged_per_season.insert(season, index);
    }
    let spring_first = tagged_per_season["spring"];
    let spring_second = artifact
        .cases
        .iter()
        .enumerate()
        .filter(|(_, case)| {
            case.family == GameCaseFamily::Seasonal && case.season_id.as_deref() == Some("spring")
        })
        .map(|(index, _)| index)
        .nth(1)
        .expect("second spring seasonal case");
    artifact.cases[spring_second].event_tag = Some("world_event:content_update".to_owned());
    assert_ne!(spring_first, spring_second);
    assert_validation_contains(&artifact, "event_tag count");

    // Two event-tagged cases in one season (total stays at three).
    let mut artifact = valid_artifact();
    let spring_cases: Vec<usize> = artifact
        .cases
        .iter()
        .enumerate()
        .filter(|(_, case)| {
            case.family == GameCaseFamily::Seasonal && case.season_id.as_deref() == Some("spring")
        })
        .map(|(index, _)| index)
        .collect();
    artifact.cases[spring_cases[0]].event_tag = Some("world_event:content_update".to_owned());
    artifact.cases[spring_cases[1]].event_tag = Some("boom:rifle_meta_boom".to_owned());
    let summer_index = artifact
        .cases
        .iter()
        .position(|case| {
            case.family == GameCaseFamily::Seasonal && case.season_id.as_deref() == Some("summer")
        })
        .expect("summer seasonal case");
    artifact.cases[summer_index].event_tag = Some("world_event:major".to_owned());
    assert_validation_contains(&artifact, "spring");

    // Short/flash event tags are never accepted, via the content policy or a policy map.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| {
            case.family == GameCaseFamily::Seasonal && case.season_id.as_deref() == Some("spring")
        })
        .expect("spring seasonal case");
    artifact.cases[index].event_tag = Some("world_event:weekly_reset".to_owned());
    let policy = event_tag_policy(&load_committed_content()).expect("event policy");
    let error = validate_games_event_tags(&artifact, &policy).expect_err("short tag rejected");
    assert!(error.to_string().contains("event_tag"), "{error}");
    let short_policy = EventTagPolicy {
        allowed: BTreeMap::from([("world_event:weekly_reset".to_owned(), 3_600_000)]),
    };
    let error = validate_games_event_tags(&artifact, &short_policy).expect_err("short duration");
    assert!(error.to_string().contains("shorter"), "{error}");
}

#[test]
fn validate_games_catalog_refs_rejects_vanilla_unknown_category_and_pool_violation() {
    let artifact = valid_artifact();
    let catalog = synthetic_catalog(&artifact);
    validate_games_catalog_refs(&artifact, &catalog).expect("baseline catalog refs valid");

    let knife_case = artifact
        .cases
        .iter()
        .find(|case| {
            case.family == GameCaseFamily::Standard && case.pool_type == PoolType::KnifeOnly
        })
        .expect("standard knife-only case");
    let sample_sku = knife_case.drop_table[0].sku.clone();

    // Vanilla/no-float unique.
    let mut vanilla_catalog = catalog.clone();
    let sku = vanilla_catalog
        .skus
        .iter_mut()
        .find(|sku| sku.id == sample_sku)
        .expect("sample sku");
    sku.stackable = false;
    sku.min_float_micro = None;
    sku.max_float_micro = None;
    let error = validate_games_catalog_refs(&artifact, &vanilla_catalog).expect_err("vanilla");
    assert!(error.to_string().contains("vanilla"), "{error}");

    // Unique SKU missing usable bounds.
    let mut unbounded_catalog = catalog.clone();
    unbounded_catalog
        .skus
        .iter_mut()
        .find(|sku| sku.id == sample_sku)
        .expect("sample sku")
        .max_float_micro = None;
    let error = validate_games_catalog_refs(&artifact, &unbounded_catalog)
        .expect_err("unique bounds required");
    assert!(error.to_string().contains("bounds"), "{error}");

    // Excluded categories and non-eligible categories.
    for (category, needle) in [
        ("cases_capsules", "excluded"),
        ("keys", "excluded"),
        ("unknown_category", "eligible"),
    ] {
        let mut excluded_catalog = catalog.clone();
        excluded_catalog
            .skus
            .iter_mut()
            .find(|sku| sku.id == sample_sku)
            .expect("sample sku")
            .category = category.to_owned();
        let error = validate_games_catalog_refs(&artifact, &excluded_catalog)
            .expect_err("category rejected");
        assert!(error.to_string().contains(needle), "{error}");
    }

    // Pool type category mismatch on a knife-only case.
    let mut mismatch_catalog = catalog.clone();
    mismatch_catalog
        .skus
        .iter_mut()
        .find(|sku| sku.id == sample_sku)
        .expect("sample sku")
        .category = "rifles".to_owned();
    let error =
        validate_games_catalog_refs(&artifact, &mismatch_catalog).expect_err("pool mismatch");
    assert!(error.to_string().contains("pool_type"), "{error}");

    // Missing SKU.
    let mut missing_catalog = catalog.clone();
    missing_catalog.skus.retain(|sku| sku.id != sample_sku);
    let error = validate_games_catalog_refs(&artifact, &missing_catalog).expect_err("missing sku");
    assert!(error.to_string().contains("unknown sku"), "{error}");

    // Hero SKU not from the case's own drop table.
    let mut hero_artifact = artifact.clone();
    hero_artifact.cases[0]
        .theme
        .hero_skus
        .push("hero_not_in_table".to_owned());
    let error =
        validate_games_catalog_refs(&hero_artifact, &catalog).expect_err("hero not in table");
    assert!(error.to_string().contains("hero_skus"), "{error}");
}

#[test]
fn event_tag_policy_requires_twelve_hour_minimum_and_existing_kind() {
    let mut events = load_events_value();
    events["world_events"] = json!([
        {"kind": "long_event", "duration_ms": 43_200_000},
        {"kind": "short_event", "duration_ms": 3_600_000}
    ]);
    events["boom_events"] = json!([
        {"kind": "long_boom", "duration_range_ms": [43_200_000, 129_600_000]},
        {"kind": "short_boom", "duration_range_ms": [21_600_000, 86_400_000]}
    ]);
    events["flash_events"] = json!([
        {"kind": "streamer_hype", "duration_range_ms": [6_000, 72_000]}
    ]);
    events["macro_events"] = json!([
        {"kind": "seasonal_demand_surge", "duration_range_ms": [604_800_000]}
    ]);
    let content = content_with_events(events);
    let policy = event_tag_policy(&content).expect("event policy parses");
    assert_eq!(
        policy.allowed,
        BTreeMap::from([
            ("boom:long_boom".to_owned(), 43_200_000),
            ("world_event:long_event".to_owned(), 43_200_000),
        ])
    );
    assert!(!policy.allowed.contains_key("world_event:short_event"));
    assert!(!policy.allowed.contains_key("boom:short_boom"));
    assert!(
        !policy
            .allowed
            .keys()
            .any(|key| key.contains("streamer_hype"))
    );
    assert!(
        !policy
            .allowed
            .keys()
            .any(|key| key.contains("seasonal_demand_surge"))
    );

    // Artifact tag referencing the accepted long-lived kind validates.
    let mut artifact = valid_artifact();
    let index = artifact
        .cases
        .iter()
        .position(|case| {
            case.family == GameCaseFamily::Seasonal && case.season_id.as_deref() == Some("spring")
        })
        .expect("spring seasonal case");
    artifact.cases[index].event_tag = Some("boom:long_boom".to_owned());
    validate_games_event_tags(&artifact, &policy).expect("long-lived boom tag accepted");

    // A missing kind is rejected while parsing the policy.
    let mut events = load_events_value();
    events["world_events"] = json!([{"duration_ms": 43_200_000}]);
    events["boom_events"] = json!([
        {"kind": "long_boom", "duration_range_ms": [43_200_000]}
    ]);
    let content = content_with_events(events);
    let error = event_tag_policy(&content).expect_err("missing kind rejected");
    assert!(error.to_string().contains("kind"), "{error}");

    // Missing/invalid boom duration range is rejected too.
    let mut events = load_events_value();
    events["world_events"] = json!([{"kind": "long_event", "duration_ms": 43_200_000}]);
    events["boom_events"] = json!([{"kind": "broken_boom", "duration_range_ms": []}]);
    let content = content_with_events(events);
    assert!(event_tag_policy(&content).is_err());
}

#[test]
fn committed_blueprint_validates_and_all_supporting_references_resolve() {
    let text = std::fs::read_to_string(blueprint_path()).expect("read blueprint copy");
    let value: Value = serde_json::from_str(&text).expect("blueprint JSON");
    let seasons: Vec<SeasonDef> =
        serde_json::from_value(value["seasons"].clone()).expect("blueprint seasons");
    let cases: Vec<GameCaseDef> =
        serde_json::from_value(value["cases"].clone()).expect("blueprint cases");
    let (game_titles, pass_tiers, missions, achievements) = valid_progression();
    let artifact = GamesArtifact {
        schema_version: u32::try_from(value["schema_version"].as_u64().expect("schema_version"))
            .expect("u32"),
        games_version: value["games_version"]
            .as_str()
            .expect("games_version")
            .to_owned(),
        generated_at: value["generated_at"]
            .as_str()
            .expect("generated_at")
            .to_owned(),
        seasons,
        game_titles,
        pass_tiers,
        missions,
        achievements,
        cases,
    };
    validate_games_artifact(&artifact).expect("blueprint validates against domain rules");

    let catalog_text =
        std::fs::read_to_string(data_dir().join("catalog.json")).expect("read catalog");
    let catalog = parse_catalog(&catalog_text).expect("committed catalog parses");
    validate_games_catalog_refs(&artifact, &catalog).expect("all catalog refs resolve");

    let distinct: BTreeSet<&str> = artifact
        .cases
        .iter()
        .flat_map(|case| case.drop_table.iter().map(|entry| entry.sku.as_str()))
        .collect();
    assert_eq!(distinct.len(), 890);
    for sku in &distinct {
        assert!(catalog.sku(sku).is_some(), "missing catalog sku {sku}");
    }

    let policy = event_tag_policy(&load_committed_content()).expect("event policy");
    validate_games_event_tags(&artifact, &policy).expect("blueprint event tags valid");
    assert_eq!(artifact.cases.len(), 100);
}
