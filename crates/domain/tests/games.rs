//! Pure domain tests for the VAULT730 games artifact schema and validation.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use domain::catalog::{
    Catalog, SCHEMA_VERSION as CATALOG_SCHEMA_VERSION, Sku, SourceInfo, parse_catalog,
};
use domain::content::{CONTENT_FILES, ContentBundle, parse_content, parse_content_values};
use domain::games::{
    AchievementCounter, BattleMode, ELIGIBLE_GAME_CATEGORIES, EventTagPolicy,
    GAME_ACHIEVEMENT_COUNT, GAME_MAX_TITLES, GAME_MIN_ALWAYS_PURCHASABLE, GAME_MISSIONS_PER_SEASON,
    GAME_PASS_TIER_COUNT, GAME_RARITY_TIERS, GAME_SEASON_COUNT, GAME_STANDARD_TOP_CHANCE_BPS,
    GameAchievementDef, GameCaseDef, GameCaseFamily, GameCaseRarity, GameCaseTheme, GameDropEntry,
    GameMissionDef, GameTitleDef, GameTitleKind, GamesArtifact, MissionCounter,
    PRICE_BASIS_LIVE_MEDIAN, PassTierDef, PoolType, SeasonDef, SeasonTheme, event_tag_policy,
    is_usable_pricebook_entry, parse_games_artifact, pricebook_version_for,
    validate_games_artifact, validate_games_catalog_refs, validate_games_event_tags,
};
use domain::pricebook::{ALLOWED_VERSIONS, Availability, PriceBookEntry};
use serde_json::{Value, json};

const SEASON_IDS: [&str; 4] = ["spring", "summer", "autumn", "winter"];

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn blueprint_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../importer/src/games/blueprint.json")
}

fn valid_seasons() -> Vec<SeasonDef> {
    let themes = [
        ("spring", "Spring", "blossom_pastel", "blossom", "#f472b6"),
        ("summer", "Summer", "sunset_coral", "sun", "#fb923c"),
        ("autumn", "Autumn", "amber_harvest", "leaf", "#d97706"),
        ("winter", "Winter", "frost_blue", "snowflake", "#38bdf8"),
    ];
    themes
        .into_iter()
        .enumerate()
        .map(|(index, (id, name, palette, icon, accent))| SeasonDef {
            id: id.to_owned(),
            name: name.to_owned(),
            order: u32::try_from(index + 1).expect("season order fits u32"),
            theme: SeasonTheme {
                palette: palette.to_owned(),
                icon: icon.to_owned(),
                accent: accent.to_owned(),
            },
        })
        .collect()
}

type ProgressionDefs = (
    Vec<GameTitleDef>,
    Vec<PassTierDef>,
    Vec<GameMissionDef>,
    Vec<GameAchievementDef>,
);

#[allow(clippy::too_many_lines)]
fn valid_progression() -> ProgressionDefs {
    let mut titles = Vec::new();
    let mut pass_tiers = Vec::new();
    let thresholds = [
        100_u64, 250, 450, 700, 1_000, 1_400, 1_900, 2_500, 3_200, 4_000,
    ];
    for (index, xp_required) in thresholds.into_iter().enumerate() {
        let tier = u8::try_from(index + 1).expect("tier fits u8");
        let title_id = format!("game_tier_{tier}");
        titles.push(GameTitleDef {
            id: title_id.clone(),
            name: format!("Arcade Tier {tier}"),
            description: format!("Arcade Pass tier {tier} cosmetic title."),
            kind: GameTitleKind::Title,
            season_id: None,
        });
        pass_tiers.push(PassTierDef {
            tier,
            xp_required,
            title_id,
        });
    }

    let mission_bank = [
        (MissionCounter::CasesOpened, 25_u64, 200_u64),
        (MissionCounter::KnifeOnlyCasesOpened, 3, 300),
        (MissionCounter::UpgradeWins, 3, 300),
        (MissionCounter::BattleWins, 3, 400),
        (MissionCounter::UnderdogWins, 1, 500),
    ];
    let mut missions = Vec::new();
    for season in SEASON_IDS {
        for (counter, target, xp_reward) in mission_bank {
            let counter_slug = counter.as_str();
            let title_id = format!("game_mission_title_{season}_{counter_slug}");
            titles.push(GameTitleDef {
                id: title_id.clone(),
                name: format!("{season} {counter_slug} badge"),
                description: format!("Season mission badge for {season} {counter_slug}."),
                kind: GameTitleKind::Badge,
                season_id: Some(season.to_owned()),
            });
            missions.push(GameMissionDef {
                id: format!("game_mission_{season}_{counter_slug}"),
                season_id: season.to_owned(),
                counter,
                target,
                xp_reward,
                title_id,
            });
        }
    }

    let achievement_bank = [
        (
            "games_first_case",
            "first_case",
            "First Case",
            "Open your first game case.",
            AchievementCounter::CasesOpened,
            1_i64,
        ),
        (
            "games_cases_100",
            "cases_100",
            "Century Opener",
            "Open 100 game cases.",
            AchievementCounter::CasesOpened,
            100,
        ),
        (
            "games_cases_1000",
            "cases_1000",
            "Thousand Cases",
            "Open 1,000 game cases.",
            AchievementCounter::CasesOpened,
            1_000,
        ),
        (
            "games_knife_pull",
            "knife_pull",
            "Blade Runner",
            "Open a knife-only case.",
            AchievementCounter::KnifeOnlyCasesOpened,
            1,
        ),
        (
            "games_upgrade_first_win",
            "upgrade_first_win",
            "First Upgrade",
            "Win your first Upgrader roll.",
            AchievementCounter::UpgradeWins,
            1,
        ),
        (
            "games_upgrade_10_wins",
            "upgrade_10_wins",
            "Upgrade Veteran",
            "Win 10 Upgrader rolls.",
            AchievementCounter::UpgradeWins,
            10,
        ),
        (
            "games_plan_win",
            "plan_win",
            "Plan Master",
            "Complete an Upgrader plan.",
            AchievementCounter::UpgradePlanWins,
            1,
        ),
        (
            "games_battle_first_win",
            "battle_first_win",
            "Battle Rookie",
            "Win your first case battle.",
            AchievementCounter::BattleWins,
            1,
        ),
        (
            "games_battle_10_wins",
            "battle_10_wins",
            "Battle Contender",
            "Win 10 case battles.",
            AchievementCounter::BattleWins,
            10,
        ),
        (
            "games_battle_25_wins",
            "battle_25_wins",
            "Battle Champion",
            "Win 25 case battles.",
            AchievementCounter::BattleWins,
            25,
        ),
        (
            "games_underdog_first_win",
            "underdog_first_win",
            "Underdog",
            "Win an underdog case battle.",
            AchievementCounter::UnderdogWins,
            1,
        ),
        (
            "games_high_value_pull",
            "high_value_pull",
            "Big Pull",
            "Pull an outcome worth at least 100,000 cents.",
            AchievementCounter::LargestPullValueCents,
            100_000,
        ),
    ];
    assert_eq!(achievement_bank.len(), GAME_ACHIEVEMENT_COUNT);
    let mut achievements = Vec::new();
    for (id, slug, name, description, counter, threshold) in achievement_bank {
        let title_id = format!("game_ach_title_{slug}");
        titles.push(GameTitleDef {
            id: title_id.clone(),
            name: name.to_owned(),
            description: description.to_owned(),
            kind: GameTitleKind::Badge,
            season_id: None,
        });
        achievements.push(GameAchievementDef {
            id: id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            title_id,
            counter,
            threshold,
        });
    }
    assert!(titles.len() <= GAME_MAX_TITLES);
    (titles, pass_tiers, missions, achievements)
}

fn standard_top_chance(rarity: GameCaseRarity) -> i64 {
    GAME_STANDARD_TOP_CHANCE_BPS
        .iter()
        .find(|(tier, _)| *tier == rarity)
        .map(|(_, bps)| *bps)
        .expect("rarity has a standard top chance")
}

#[allow(clippy::too_many_arguments)]
fn make_case(
    index: usize,
    family: GameCaseFamily,
    rarity: GameCaseRarity,
    pool_type: PoolType,
    season_id: Option<&str>,
    top_chance_bps: i64,
) -> GameCaseDef {
    let sequence = index + 1;
    let id = format!("gcase_{sequence:04}");
    let sku_a = format!("sku_{sequence:04}_a");
    let sku_b = format!("sku_{sequence:04}_b");
    let drop_table = if family == GameCaseFamily::Coinflip50_50 {
        vec![
            GameDropEntry {
                sku: sku_a.clone(),
                probability_bps: 5_000,
                is_top_tier: false,
            },
            GameDropEntry {
                sku: sku_b.clone(),
                probability_bps: 5_000,
                is_top_tier: true,
            },
        ]
    } else {
        vec![
            GameDropEntry {
                sku: sku_a.clone(),
                probability_bps: 10_000 - top_chance_bps,
                is_top_tier: false,
            },
            GameDropEntry {
                sku: sku_b.clone(),
                probability_bps: top_chance_bps,
                is_top_tier: true,
            },
        ]
    };
    let targets = [8_950_i64, 9_000, 9_050, 9_100, 9_150, 9_200];
    let target_rtp_bps = targets[index % targets.len()];
    let reference_ev_cents = 1_000_i128 + i128::try_from(index).expect("index fits i128");
    let numerator = reference_ev_cents * 10_000;
    let price_cents = (numerator + i128::from(target_rtp_bps) - 1) / i128::from(target_rtp_bps);
    let computed_rtp_bps = numerator / price_cents;
    GameCaseDef {
        id,
        name: format!("Test Case {sequence:04}"),
        description: format!(
            "Synthetic valid game case {sequence:04} for domain validation tests."
        ),
        family,
        rarity,
        pool_type,
        season_id: season_id.map(str::to_owned),
        event_tag: None,
        price_cents: i64::try_from(price_cents).expect("price fits i64"),
        reference_ev_cents: i64::try_from(reference_ev_cents).expect("EV fits i64"),
        target_rtp_bps,
        computed_rtp_bps: i64::try_from(computed_rtp_bps).expect("RTP fits i64"),
        top_chance_bps,
        theme: GameCaseTheme {
            palette: format!("palette_{}", family.as_str()),
            icon: format!("icon_{}", pool_type.as_str()),
            accent: "#123456".to_owned(),
            hero_skus: vec![sku_a, sku_b],
        },
        tags: vec![family.as_str().to_owned(), pool_type.as_str().to_owned()],
        drop_table,
        price_basis: PRICE_BASIS_LIVE_MEDIAN.to_owned(),
    }
}

fn valid_cases() -> Vec<GameCaseDef> {
    let mut cases = Vec::new();
    let mut index = 0_usize;

    let standard_pools = [
        PoolType::KnifeOnly,
        PoolType::KnifeOnly,
        PoolType::KnifeOnly,
        PoolType::KnifeOnly,
        PoolType::GloveOnly,
        PoolType::GloveOnly,
        PoolType::GloveOnly,
        PoolType::StickerOnly,
        PoolType::StickerOnly,
        PoolType::StickerOnly,
        PoolType::AgentOnly,
        PoolType::AgentOnly,
        PoolType::CharmOnly,
        PoolType::WeaponOnly,
        PoolType::WeaponOnly,
        PoolType::WeaponOnly,
        PoolType::WeaponOnly,
        PoolType::WeaponOnly,
        PoolType::WeaponOnly,
        PoolType::Mixed,
        PoolType::Mixed,
        PoolType::Mixed,
        PoolType::Mixed,
        PoolType::Mixed,
    ];
    assert_eq!(standard_pools.len(), 24);
    for (offset, pool_type) in standard_pools.into_iter().enumerate() {
        let rarity = GAME_RARITY_TIERS[offset % GAME_RARITY_TIERS.len()];
        cases.push(make_case(
            index,
            GameCaseFamily::Standard,
            rarity,
            pool_type,
            None,
            standard_top_chance(rarity),
        ));
        index += 1;
    }

    for offset in 0..20 {
        let rarity = GAME_RARITY_TIERS[offset % GAME_RARITY_TIERS.len()];
        let season_id = SEASON_IDS[(offset / GAME_MISSIONS_PER_SEASON) % SEASON_IDS.len()];
        cases.push(make_case(
            index,
            GameCaseFamily::Seasonal,
            rarity,
            PoolType::Mixed,
            Some(season_id),
            standard_top_chance(rarity),
        ));
        index += 1;
    }

    let percentage_families = [
        (GameCaseFamily::Chance1, 14_usize, 100_i64),
        (GameCaseFamily::Chance5, 12, 500),
        (GameCaseFamily::Chance10, 12, 1_000),
        (GameCaseFamily::Coinflip50_50, 8, 5_000),
        (GameCaseFamily::Ultra0_1, 10, 10),
    ];
    for (family, count, top_chance) in percentage_families {
        for offset in 0..count {
            let rarity = GAME_RARITY_TIERS[offset % GAME_RARITY_TIERS.len()];
            cases.push(make_case(
                index,
                family,
                rarity,
                PoolType::Mixed,
                None,
                top_chance,
            ));
            index += 1;
        }
    }
    assert_eq!(cases.len(), 100);
    cases
}

fn valid_artifact() -> GamesArtifact {
    let (game_titles, pass_tiers, missions, achievements) = valid_progression();
    GamesArtifact {
        schema_version: 1,
        games_version: "1.0.0".to_owned(),
        generated_at: "2026-12-24T00:00:00Z".to_owned(),
        seasons: valid_seasons(),
        game_titles,
        pass_tiers,
        missions,
        achievements,
        cases: valid_cases(),
    }
}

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
fn parse_games_artifact_rejects_malformed_and_unknown_fields() {
    let artifact = valid_artifact();
    let text = serde_json::to_string(&artifact).expect("artifact serializes");
    let parsed = parse_games_artifact(&text).expect("valid artifact parses");
    assert_eq!(parsed, artifact);

    assert!(parse_games_artifact("{").is_err());
    assert!(parse_games_artifact("[]").is_err());

    let mut missing: Value = serde_json::from_str(&text).expect("artifact JSON value");
    missing.as_object_mut().expect("object").remove("cases");
    assert!(parse_games_artifact(&missing.to_string()).is_err());

    let mut unknown_top: Value = serde_json::from_str(&text).expect("artifact JSON value");
    unknown_top["unexpected"] = json!(true);
    assert!(parse_games_artifact(&unknown_top.to_string()).is_err());

    let mut unknown_case: Value = serde_json::from_str(&text).expect("artifact JSON value");
    unknown_case["cases"][0]["unexpected"] = json!(1);
    assert!(parse_games_artifact(&unknown_case.to_string()).is_err());

    let mut unknown_drop: Value = serde_json::from_str(&text).expect("artifact JSON value");
    unknown_drop["cases"][0]["drop_table"][0]["unexpected"] = json!(1);
    assert!(parse_games_artifact(&unknown_drop.to_string()).is_err());

    let mut bad_family: Value = serde_json::from_str(&text).expect("artifact JSON value");
    bad_family["cases"][0]["family"] = json!("chance-1");
    assert!(parse_games_artifact(&bad_family.to_string()).is_err());
}

#[test]
fn game_case_family_serde_roundtrips_exact_blueprint_strings() {
    let expected = [
        (GameCaseFamily::Standard, "standard"),
        (GameCaseFamily::Seasonal, "seasonal"),
        (GameCaseFamily::Chance1, "chance_1"),
        (GameCaseFamily::Chance5, "chance_5"),
        (GameCaseFamily::Chance10, "chance_10"),
        (GameCaseFamily::Coinflip50_50, "coinflip_50_50"),
        (GameCaseFamily::Ultra0_1, "ultra_0_1"),
    ];
    for (index, (family, wire)) in expected.into_iter().enumerate() {
        assert_eq!(family.as_str(), wire);
        assert_eq!(family.index(), index);
        assert_eq!(GameCaseFamily::from_index(index), Some(family));
        let serialized = serde_json::to_string(&family).expect("serialize family");
        assert_eq!(serialized, format!("\"{wire}\""));
        let decoded: GameCaseFamily =
            serde_json::from_str(&format!("\"{wire}\"")).expect("deserialize family");
        assert_eq!(decoded, family);
    }

    let blueprint_text = std::fs::read_to_string(blueprint_path()).expect("read blueprint");
    let blueprint: Value = serde_json::from_str(&blueprint_text).expect("blueprint JSON");
    let families: BTreeSet<String> = blueprint["cases"]
        .as_array()
        .expect("cases array")
        .iter()
        .map(|case| case["family"].as_str().expect("family string").to_owned())
        .collect();
    let expected_wires: BTreeSet<String> = expected
        .iter()
        .map(|(_, wire)| (*wire).to_owned())
        .collect();
    assert_eq!(families, expected_wires);
    for wire in &families {
        let decoded: GameCaseFamily = serde_json::from_value(json!(wire)).expect("decode family");
        assert_eq!(decoded.as_str(), wire);
        let encoded = serde_json::to_value(decoded).expect("encode family");
        assert_eq!(encoded, json!(wire));
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn all_game_enum_wire_strings_are_pinned() {
    let rarities = [
        (GameCaseRarity::Common, "common"),
        (GameCaseRarity::Uncommon, "uncommon"),
        (GameCaseRarity::Rare, "rare"),
        (GameCaseRarity::Epic, "epic"),
        (GameCaseRarity::Legendary, "legendary"),
        (GameCaseRarity::Mythic, "mythic"),
    ];
    for (index, (value, wire)) in rarities.into_iter().enumerate() {
        assert_eq!(value.as_str(), wire);
        assert_eq!(value.index(), index);
        assert_eq!(GAME_RARITY_TIERS[index], value);
        assert_eq!(
            serde_json::to_string(&value).expect("serialize rarity"),
            format!("\"{wire}\"")
        );
        let decoded: GameCaseRarity =
            serde_json::from_str(&format!("\"{wire}\"")).expect("deserialize rarity");
        assert_eq!(decoded, value);
    }

    let pools = [
        (PoolType::KnifeOnly, "knife_only"),
        (PoolType::GloveOnly, "glove_only"),
        (PoolType::StickerOnly, "sticker_only"),
        (PoolType::AgentOnly, "agent_only"),
        (PoolType::CharmOnly, "charm_only"),
        (PoolType::WeaponOnly, "weapon_only"),
        (PoolType::Mixed, "mixed"),
    ];
    for (index, (value, wire)) in pools.into_iter().enumerate() {
        assert_eq!(value.as_str(), wire);
        assert_eq!(value.index(), index);
        let decoded: PoolType =
            serde_json::from_str(&format!("\"{wire}\"")).expect("deserialize pool type");
        assert_eq!(decoded, value);
    }

    assert_eq!(BattleMode::default(), BattleMode::Highest);
    for (mode, wire) in [
        (BattleMode::Highest, "highest"),
        (BattleMode::Underdog, "underdog"),
    ] {
        assert_eq!(mode.as_str(), wire);
        let decoded: BattleMode =
            serde_json::from_str(&format!("\"{wire}\"")).expect("deserialize battle mode");
        assert_eq!(decoded, mode);
    }

    for (kind, wire) in [
        (GameTitleKind::Title, "title"),
        (GameTitleKind::Badge, "badge"),
    ] {
        assert_eq!(kind.as_str(), wire);
        let decoded: GameTitleKind =
            serde_json::from_str(&format!("\"{wire}\"")).expect("deserialize title kind");
        assert_eq!(decoded, kind);
    }

    let mission_counters = [
        (MissionCounter::CasesOpened, "cases_opened"),
        (
            MissionCounter::KnifeOnlyCasesOpened,
            "knife_only_cases_opened",
        ),
        (MissionCounter::UpgradeWins, "upgrade_wins"),
        (MissionCounter::BattleWins, "battle_wins"),
        (MissionCounter::UnderdogWins, "underdog_wins"),
    ];
    for (index, (counter, wire)) in mission_counters.into_iter().enumerate() {
        assert_eq!(counter.as_str(), wire);
        assert_eq!(counter.index(), index);
        let decoded: MissionCounter =
            serde_json::from_str(&format!("\"{wire}\"")).expect("deserialize mission counter");
        assert_eq!(decoded, counter);
    }

    let achievement_counters = [
        (AchievementCounter::CasesOpened, "cases_opened"),
        (
            AchievementCounter::KnifeOnlyCasesOpened,
            "knife_only_cases_opened",
        ),
        (AchievementCounter::UpgradeWins, "upgrade_wins"),
        (AchievementCounter::UpgradePlanWins, "upgrade_plan_wins"),
        (AchievementCounter::BattleWins, "battle_wins"),
        (AchievementCounter::UnderdogWins, "underdog_wins"),
        (
            AchievementCounter::LargestPullValueCents,
            "largest_pull_value_cents",
        ),
    ];
    for (index, (counter, wire)) in achievement_counters.into_iter().enumerate() {
        assert_eq!(counter.as_str(), wire);
        assert_eq!(counter.index(), index);
        let decoded: AchievementCounter =
            serde_json::from_str(&format!("\"{wire}\"")).expect("deserialize achievement counter");
        assert_eq!(decoded, counter);
    }

    assert_eq!(ELIGIBLE_GAME_CATEGORIES.len(), 15);
    assert_eq!(
        GAME_STANDARD_TOP_CHANCE_BPS,
        [
            (GameCaseRarity::Common, 250),
            (GameCaseRarity::Uncommon, 300),
            (GameCaseRarity::Rare, 400),
            (GameCaseRarity::Epic, 500),
            (GameCaseRarity::Legendary, 650),
            (GameCaseRarity::Mythic, 800),
        ]
    );
    assert_eq!(GAME_SEASON_COUNT, 4);
    assert_eq!(GAME_PASS_TIER_COUNT, 10);
    assert_eq!(GAME_MISSIONS_PER_SEASON, 5);
    assert_eq!(GAME_ACHIEVEMENT_COUNT, 12);
    assert_eq!(GAME_MIN_ALWAYS_PURCHASABLE, 80);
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
fn usable_pricebook_entry_requires_live_listing_positive_median() {
    let entry = |availability: Availability, quantity: i64, median: Option<i64>| PriceBookEntry {
        market_hash_name: "Test Item".to_owned(),
        version: None,
        currency: "USD".to_owned(),
        quantity,
        availability,
        suggested_price_cents: None,
        min_price_cents: None,
        median_price_cents: median,
        mean_price_cents: None,
        max_price_cents: None,
        updated_at: "2026-12-24T00:00:00Z".to_owned(),
        history: None,
    };

    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::LiveListing, 5, Some(100))),
        Some(100)
    );
    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::SuggestedOnly, 5, Some(100))),
        None
    );
    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::Unavailable, 5, Some(100))),
        None
    );
    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::LiveListing, 0, Some(100))),
        None
    );
    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::LiveListing, -1, Some(100))),
        None
    );
    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::LiveListing, 5, None)),
        None
    );
    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::LiveListing, 5, Some(0))),
        None
    );
    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::LiveListing, 5, Some(-5))),
        None
    );
    assert_eq!(
        is_usable_pricebook_entry(&entry(Availability::SuggestedOnly, 0, None)),
        None
    );

    assert_eq!(pricebook_version_for(None), None);
    assert_eq!(pricebook_version_for(Some("Ruby")), Some("Ruby"));
    assert_eq!(pricebook_version_for(Some("Phase 1")), Some("Phase 1"));
    assert_eq!(pricebook_version_for(Some("phase 1")), None);
    assert_eq!(pricebook_version_for(Some("")), None);
    assert_eq!(
        ALLOWED_VERSIONS,
        [
            "Phase 1",
            "Phase 2",
            "Phase 3",
            "Phase 4",
            "Ruby",
            "Sapphire",
            "Black Pearl",
            "Emerald",
        ]
    );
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
