//! Fixed game-owned cosmetic progression definitions for `data/games.json`.
//!
//! Arcade Pass tiers, deterministic season missions, lifetime achievements and
//! their cosmetic title/badge definitions are fixed in code so every
//! regeneration produces the exact same artifact.

use domain::games::{
    AchievementCounter, GameAchievementDef, GameMissionDef, GameTitleDef, GameTitleKind,
    MissionCounter, PassTierDef, SeasonDef,
};

/// Fixed season cycle ids used by the progression bank.
pub const SEASON_IDS: [&str; 4] = ["spring", "summer", "autumn", "winter"];

/// Arcade Pass cumulative XP thresholds for the ten tiers.
pub const PASS_TIER_THRESHOLDS: [u64; 10] =
    [100, 250, 450, 700, 1_000, 1_400, 1_900, 2_500, 3_200, 4_000];

/// Fixed `(counter, target, xp_reward)` mission bank for every season.
pub const MISSION_BANK: [(MissionCounter, u64, u64); 5] = [
    (MissionCounter::CasesOpened, 25, 200),
    (MissionCounter::KnifeOnlyCasesOpened, 3, 300),
    (MissionCounter::UpgradeWins, 3, 300),
    (MissionCounter::BattleWins, 3, 400),
    (MissionCounter::UnderdogWins, 1, 500),
];

/// Fixed lifetime achievement bank:
/// `(id, title_slug, name, description, counter, threshold)`.
pub const ACHIEVEMENT_BANK: [(&str, &str, &str, &str, AchievementCounter, i64); 12] = [
    (
        "games_first_case",
        "first_case",
        "First Case",
        "Open your first game case.",
        AchievementCounter::CasesOpened,
        1,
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

/// `(titles, pass_tiers, missions, achievements)` progression tuple.
pub type ProgressionDefs = (
    Vec<GameTitleDef>,
    Vec<PassTierDef>,
    Vec<GameMissionDef>,
    Vec<GameAchievementDef>,
);

/// Builds the fixed progression definitions ordered by `seasons`.
#[must_use]
pub fn progression_definitions(seasons: &[SeasonDef]) -> ProgressionDefs {
    let season_ids: Vec<&str> = seasons.iter().map(|season| season.id.as_str()).collect();
    progression_for_season_ids(&season_ids)
}

/// Builds the fixed progression definitions for the canonical season order.
#[must_use]
pub fn fixed_progression_definitions() -> ProgressionDefs {
    progression_for_season_ids(&SEASON_IDS)
}

#[allow(clippy::too_many_lines)]
fn progression_for_season_ids(season_ids: &[&str]) -> ProgressionDefs {
    let mut titles = Vec::new();
    let mut pass_tiers = Vec::new();
    for (index, xp_required) in PASS_TIER_THRESHOLDS.into_iter().enumerate() {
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

    let mut missions = Vec::new();
    for season in season_ids {
        for (counter, target, xp_reward) in MISSION_BANK {
            let counter_slug = counter.as_str();
            let title_id = format!("game_mission_title_{season}_{counter_slug}");
            titles.push(GameTitleDef {
                id: title_id.clone(),
                name: format!("{season} {counter_slug} badge"),
                description: format!("Season mission badge for {season} {counter_slug}."),
                kind: GameTitleKind::Badge,
                season_id: Some((*season).to_owned()),
            });
            missions.push(GameMissionDef {
                id: format!("game_mission_{season}_{counter_slug}"),
                season_id: (*season).to_owned(),
                counter,
                target,
                xp_reward,
                title_id,
            });
        }
    }

    let mut achievements = Vec::new();
    for (id, slug, name, description, counter, threshold) in ACHIEVEMENT_BANK {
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
    (titles, pass_tiers, missions, achievements)
}
