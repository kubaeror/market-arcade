use std::collections::BTreeSet;

use domain::games::{
    AchievementCounter, BattleMode, ELIGIBLE_GAME_CATEGORIES, GAME_ACHIEVEMENT_COUNT,
    GAME_MIN_ALWAYS_PURCHASABLE, GAME_MISSIONS_PER_SEASON, GAME_PASS_TIER_COUNT, GAME_RARITY_TIERS,
    GAME_SEASON_COUNT, GAME_STANDARD_TOP_CHANCE_BPS, GameCaseFamily, GameCaseRarity, GameTitleKind,
    MissionCounter, PoolType, is_usable_pricebook_entry, parse_games_artifact,
    pricebook_version_for,
};
use domain::pricebook::{ALLOWED_VERSIONS, Availability, PriceBookEntry};
use serde_json::{Value, json};

use super::support::*;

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
