//! Synthetic valid games artifact used by engine state/snapshot tests.
//!
//! Mirrors the pure domain validation fixture: 100 structurally valid cases
//! across the exact family/rarity/pool/economics counts plus fixed progression
//! definitions. Catalog references are intentionally synthetic because
//! `GamesCatalog::from_artifact` only runs domain artifact validation.

#![allow(dead_code)]

use domain::games::{
    GAME_ACHIEVEMENT_COUNT, GAME_MAX_TITLES, GAME_MISSIONS_PER_SEASON, GAME_RARITY_TIERS,
    GAME_STANDARD_TOP_CHANCE_BPS, GameAchievementDef, GameCaseDef, GameCaseFamily, GameCaseRarity,
    GameCaseTheme, GameDropEntry, GameMissionDef, GameTitleDef, GameTitleKind, GamesArtifact,
    MissionCounter, PRICE_BASIS_LIVE_MEDIAN, PassTierDef, PoolType, SeasonDef, SeasonTheme,
};

const SEASON_IDS: [&str; 4] = ["spring", "summer", "autumn", "winter"];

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
            domain::games::AchievementCounter::CasesOpened,
            1_i64,
        ),
        (
            "games_cases_100",
            "cases_100",
            "Century Opener",
            "Open 100 game cases.",
            domain::games::AchievementCounter::CasesOpened,
            100,
        ),
        (
            "games_cases_1000",
            "cases_1000",
            "Thousand Cases",
            "Open 1,000 game cases.",
            domain::games::AchievementCounter::CasesOpened,
            1_000,
        ),
        (
            "games_knife_pull",
            "knife_pull",
            "Blade Runner",
            "Open a knife-only case.",
            domain::games::AchievementCounter::KnifeOnlyCasesOpened,
            1,
        ),
        (
            "games_upgrade_first_win",
            "upgrade_first_win",
            "First Upgrade",
            "Win your first Upgrader roll.",
            domain::games::AchievementCounter::UpgradeWins,
            1,
        ),
        (
            "games_upgrade_10_wins",
            "upgrade_10_wins",
            "Upgrade Veteran",
            "Win 10 Upgrader rolls.",
            domain::games::AchievementCounter::UpgradeWins,
            10,
        ),
        (
            "games_plan_win",
            "plan_win",
            "Plan Master",
            "Complete an Upgrader plan.",
            domain::games::AchievementCounter::UpgradePlanWins,
            1,
        ),
        (
            "games_battle_first_win",
            "battle_first_win",
            "Battle Rookie",
            "Win your first case battle.",
            domain::games::AchievementCounter::BattleWins,
            1,
        ),
        (
            "games_battle_10_wins",
            "battle_10_wins",
            "Battle Contender",
            "Win 10 case battles.",
            domain::games::AchievementCounter::BattleWins,
            10,
        ),
        (
            "games_battle_25_wins",
            "battle_25_wins",
            "Battle Champion",
            "Win 25 case battles.",
            domain::games::AchievementCounter::BattleWins,
            25,
        ),
        (
            "games_underdog_first_win",
            "underdog_first_win",
            "Underdog",
            "Win an underdog case battle.",
            domain::games::AchievementCounter::UnderdogWins,
            1,
        ),
        (
            "games_high_value_pull",
            "high_value_pull",
            "Big Pull",
            "Pull an outcome worth at least 100,000 cents.",
            domain::games::AchievementCounter::LargestPullValueCents,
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
        description: format!("Synthetic valid game case {sequence:04} for engine tests."),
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

/// Builds a structurally valid 100-case games artifact.
pub fn valid_artifact() -> GamesArtifact {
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
