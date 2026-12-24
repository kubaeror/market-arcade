//! Game-owned cosmetic progression: Arcade Pass tiers, season missions,
//! lifetime achievements, earned titles and atomic claim processing.

use std::collections::BTreeMap;

use domain::games::{
    AchievementCounter, GAME_ACHIEVEMENT_COUNT, GAME_MAX_TITLES, GAME_MISSIONS_PER_SEASON,
    GAME_PASS_TIER_COUNT, GAME_SEASON_DAYS, GameMissionDef, GameTitleDef, GameTitleKind,
    MissionCounter,
};
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

use crate::error::WorldError;
use crate::games::catalog::SeasonInfoView;
use crate::games::state::{ProfileGameStats, ProfileGamesState, SeasonProgress};
use crate::progression::time::day_index;
use crate::world::World;

/// Current zero-based season number (`day_index / 30`) for game time.
#[must_use]
pub(crate) fn current_season_number(world_time_ms: i64) -> u64 {
    day_index(world_time_ms) / GAME_SEASON_DAYS
}

/// Derives the effective current-season progression without mutating the
/// persisted profile state.
///
/// When the stored season differs from the current season, returns a zeroed
/// current-season progress value (counters, XP and claims all cleared).
#[must_use]
pub(crate) fn effective_season_progress(
    profile: &ProfileGamesState,
    world_time_ms: i64,
) -> SeasonProgress {
    let season_number = current_season_number(world_time_ms);
    if profile.season.season_number == season_number {
        profile.season.clone()
    } else {
        SeasonProgress {
            season_number,
            season_index: SeasonProgress::season_index_for(season_number),
            ..SeasonProgress::default()
        }
    }
}

/// Resets the persisted season on a mutating write when the stored season is
/// stale, clearing XP, counters, bests and claims.
pub(crate) fn ensure_current_season_on_write(profile: &mut ProfileGamesState, world_time_ms: i64) {
    let season_number = current_season_number(world_time_ms);
    if profile.season.season_number != season_number {
        profile.season.reset_for(season_number);
    }
}

fn achievement_counter_value(stats: &ProfileGameStats, counter: AchievementCounter) -> i64 {
    let from_u64 = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
    match counter {
        AchievementCounter::CasesOpened => from_u64(stats.cases_opened),
        AchievementCounter::KnifeOnlyCasesOpened => from_u64(stats.knife_only_cases_opened),
        AchievementCounter::UpgradeWins => from_u64(stats.upgrade_wins),
        AchievementCounter::UpgradePlanWins => from_u64(stats.upgrade_plan_wins),
        AchievementCounter::BattleWins => from_u64(
            stats
                .battles_won_highest
                .saturating_add(stats.battles_won_underdog),
        ),
        AchievementCounter::UnderdogWins => from_u64(stats.battles_won_underdog),
        AchievementCounter::LargestPullValueCents => stats.largest_single_pull_value_cents.max(0),
    }
}

/// Evaluates the artifact's lifetime achievements against the profile's
/// lifetime stats, inserting missing achievement/title timestamps once.
///
/// Returns the newly earned achievement ids in artifact order. Grants no
/// currency, items or XP and never overwrites existing timestamps.
pub(crate) fn sync_achievements(
    world: &World,
    profile: &mut ProfileGamesState,
    world_time_ms: i64,
) -> Vec<String> {
    let Some(artifact) = world.games_catalog.artifact() else {
        return Vec::new();
    };
    let mut newly_earned = Vec::new();
    for achievement in &artifact.achievements {
        let progress = achievement_counter_value(&profile.stats, achievement.counter);
        if progress < achievement.threshold {
            continue;
        }
        if !profile.achievements.contains_key(&achievement.id)
            && profile.achievements.len() < GAME_ACHIEVEMENT_COUNT
        {
            profile
                .achievements
                .insert(achievement.id.clone(), world_time_ms);
            newly_earned.push(achievement.id.clone());
        }
        let earned_at_ms = profile
            .achievements
            .get(&achievement.id)
            .copied()
            .unwrap_or(world_time_ms);
        if !profile.titles.contains_key(&achievement.title_id)
            && profile.titles.len() < GAME_MAX_TITLES
        {
            profile
                .titles
                .insert(achievement.title_id.clone(), earned_at_ms);
        }
    }
    newly_earned
}

/// Syncs lifetime achievements and titles for `profile_id` on a mutating world.
pub(crate) fn sync_lifetime_achievements(
    world: &mut World,
    profile_id: &str,
    world_time_ms: i64,
) -> Vec<String> {
    if !world.games.profiles.contains_key(profile_id) {
        return Vec::new();
    }
    let mut profile = world.games.profiles.remove(profile_id).unwrap_or_default();
    let newly_earned = sync_achievements(world, &mut profile, world_time_ms);
    world.games.profiles.insert(profile_id.to_string(), profile);
    newly_earned
}

/// Arcade Pass tier view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassTierView {
    /// One-based tier number.
    pub tier: u8,
    /// Cumulative XP required for the tier.
    pub xp_required: u64,
    /// Cosmetic title granted by the tier.
    pub title_id: String,
    /// Cosmetic title display name.
    pub title_name: String,
    /// Whether the profile's effective season XP reaches the threshold.
    pub unlocked: bool,
    /// Whether the tier reward was claimed this season.
    pub claimed: bool,
}

/// Season mission view with current-season progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissionView {
    /// Stable mission id.
    pub id: String,
    /// Season the mission belongs to.
    pub season_id: String,
    /// Counter tracked by the mission.
    pub counter: MissionCounter,
    /// Required counter target.
    pub target: u64,
    /// Current effective-season counter value.
    pub progress: u64,
    /// XP granted on claim.
    pub xp_reward: u64,
    /// Cosmetic title granted on claim.
    pub title_id: String,
    /// Cosmetic title display name.
    pub title_name: String,
    /// Whether the mission target is met this season.
    pub complete: bool,
    /// Whether the mission reward was claimed this season.
    pub claimed: bool,
}

/// Lifetime achievement view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementView {
    /// Stable achievement id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Cosmetic title granted once.
    pub title_id: String,
    /// Cosmetic title display name.
    pub title_name: String,
    /// Lifetime stat threshold.
    pub threshold: i64,
    /// Current lifetime stat progress.
    pub progress: i64,
    /// Whether the achievement was earned.
    pub earned: bool,
    /// World time (ms) when the achievement was earned.
    pub earned_at_ms: Option<i64>,
}

/// One earned game-owned cosmetic title/badge resolved from the artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EarnedTitleView {
    /// Stable title id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Cosmetic kind (`title` or `badge`).
    pub kind: GameTitleKind,
    /// World time (ms) when earned.
    pub earned_at_ms: i64,
    /// Optional season association for seasonal badges.
    pub season_id: Option<String>,
}

/// Full read-only game progression view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameProgressionView {
    /// Current derived season calendar info.
    pub season: SeasonInfoView,
    /// Effective current-season Arcade Pass XP.
    pub xp: u64,
    /// Highest unlocked tier (0 when tier 1 is not unlocked).
    pub current_tier: u8,
    /// Ten Arcade Pass tiers in artifact order.
    pub tiers: Vec<PassTierView>,
    /// Five current-season missions in artifact order.
    pub missions: Vec<MissionView>,
    /// Twelve lifetime achievements in artifact order.
    pub achievements: Vec<AchievementView>,
    /// Earned game-owned cosmetic titles resolved against artifact definitions.
    pub titles: Vec<EarnedTitleView>,
    /// Unlocked but unclaimed pass tiers forfeiting at season rollover.
    pub forfeiting_unclaimed_tiers: u32,
    /// Completed but unclaimed season missions forfeiting at season rollover.
    pub forfeiting_unclaimed_missions: u32,
    /// Human-readable countdown/forfeit warning.
    pub forfeit_warning: String,
}

/// Claim target for a progression reward.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProgressionClaimTarget {
    /// Claim an unlocked Arcade Pass tier.
    PassTier {
        /// One-based tier number.
        tier: u8,
    },
    /// Claim a completed current-season mission.
    Mission {
        /// Stable mission id.
        mission_id: String,
    },
}

impl<'de> Deserialize<'de> for ProgressionClaimTarget {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct TargetVisitor;

        impl<'de> Visitor<'de> for TargetVisitor {
            type Value = ProgressionClaimTarget;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(
                    "an internally tagged progression claim target with kind `pass_tier` or `mission`",
                )
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut kind: Option<String> = None;
                let mut tier: Option<u8> = None;
                let mut mission_id: Option<String> = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "kind" => {
                            if kind.is_some() {
                                return Err(de::Error::duplicate_field("kind"));
                            }
                            kind = Some(map.next_value()?);
                        }
                        "tier" => {
                            if tier.is_some() {
                                return Err(de::Error::duplicate_field("tier"));
                            }
                            tier = Some(map.next_value()?);
                        }
                        "mission_id" => {
                            if mission_id.is_some() {
                                return Err(de::Error::duplicate_field("mission_id"));
                            }
                            mission_id = Some(map.next_value()?);
                        }
                        other => {
                            return Err(de::Error::unknown_field(
                                other,
                                &["kind", "tier", "mission_id"],
                            ));
                        }
                    }
                }
                let kind = kind.ok_or_else(|| de::Error::missing_field("kind"))?;
                match kind.as_str() {
                    "pass_tier" => {
                        if mission_id.is_some() {
                            return Err(de::Error::unknown_field("mission_id", &["kind", "tier"]));
                        }
                        let tier = tier.ok_or_else(|| de::Error::missing_field("tier"))?;
                        Ok(ProgressionClaimTarget::PassTier { tier })
                    }
                    "mission" => {
                        if tier.is_some() {
                            return Err(de::Error::unknown_field("tier", &["kind", "mission_id"]));
                        }
                        let mission_id =
                            mission_id.ok_or_else(|| de::Error::missing_field("mission_id"))?;
                        Ok(ProgressionClaimTarget::Mission { mission_id })
                    }
                    other => Err(de::Error::unknown_variant(other, &["pass_tier", "mission"])),
                }
            }
        }

        deserializer.deserialize_map(TargetVisitor)
    }
}

/// Progression claim request with expected current season index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimGameProgressionRequest {
    /// Expected current season cycle index (`season_number % 4`).
    pub season_index: u32,
    /// Reward target to claim.
    pub target: ProgressionClaimTarget,
}

/// Successful progression claim result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimGameProgressionResult {
    /// Whether the claim succeeded.
    pub claimed: bool,
    /// Claimed target echoed from the request.
    pub target: ProgressionClaimTarget,
    /// Current season cycle index the claim applied to.
    pub season_index: u32,
    /// Cosmetic title id granted by the claim.
    pub title_id: Option<String>,
    /// XP granted by the claim (mission reward only; 0 for pass tiers).
    pub xp_awarded: u64,
    /// Effective season XP total after the claim.
    pub xp_total: u64,
}

fn mission_counter_value(season: &SeasonProgress, counter: MissionCounter) -> u64 {
    match counter {
        MissionCounter::CasesOpened => season.cases_opened,
        MissionCounter::KnifeOnlyCasesOpened => season.knife_only_cases_opened,
        MissionCounter::UpgradeWins => season.upgrade_wins,
        MissionCounter::BattleWins => season.battle_wins,
        MissionCounter::UnderdogWins => season.underdog_wins,
    }
}

pub(crate) fn mission_view_progress(
    season: &SeasonProgress,
    mission: &GameMissionDef,
) -> (u64, bool) {
    let progress = mission_counter_value(season, mission.counter);
    (progress, progress >= mission.target)
}

fn format_remaining(remaining_ms: i64) -> String {
    let seconds = remaining_ms.max(0) / 1_000;
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    format!("{days}d {hours}h {minutes}m")
}

fn build_forfeit_warning(
    remaining_ms: i64,
    unclaimed_tiers: u32,
    unclaimed_missions: u32,
) -> String {
    format!(
        "{unclaimed_tiers} unlocked tier(s) and {unclaimed_missions} completed mission(s) will forfeit at season rollover (season ends in {}).",
        format_remaining(remaining_ms)
    )
}

fn title_definitions(artifact: &domain::games::GamesArtifact) -> BTreeMap<&str, &GameTitleDef> {
    artifact
        .game_titles
        .iter()
        .map(|title| (title.id.as_str(), title))
        .collect()
}

impl World {
    /// Read-only Arcade Pass, season missions, achievements and earned titles.
    ///
    /// Requires the games artifact/catalog and an existing active profile.
    /// Derives the effective current-season view without mutating state or
    /// bumping the world revision.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] without an attached artifact,
    /// [`WorldError::ProfileNotFound`]/[`WorldError::ProfileRetired`] for an
    /// invalid profile, and catalog season errors.
    #[allow(clippy::too_many_lines)]
    pub fn game_progression(&self, profile_id: &str) -> Result<GameProgressionView, WorldError> {
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let artifact = self
            .games_catalog
            .artifact()
            .ok_or(WorldError::GamesUnavailable)?;
        let season_info = self.games_catalog.current_season(self.world_time_ms)?;
        let default_profile = ProfileGamesState::default();
        let stored = self.games.profile(profile_id).unwrap_or(&default_profile);
        let season = effective_season_progress(stored, self.world_time_ms);
        let titles_by_id = title_definitions(artifact);

        let mut tiers = Vec::with_capacity(artifact.pass_tiers.len());
        let mut current_tier: u8 = 0;
        for tier in &artifact.pass_tiers {
            let unlocked = season.xp >= tier.xp_required;
            if unlocked {
                current_tier = current_tier.max(tier.tier);
            }
            let claimed = tier.tier >= 1
                && tier.tier <= u8::try_from(GAME_PASS_TIER_COUNT).unwrap_or(u8::MAX)
                && (season.claimed_tiers_mask & (1_u16 << (tier.tier - 1))) != 0;
            tiers.push(PassTierView {
                tier: tier.tier,
                xp_required: tier.xp_required,
                title_id: tier.title_id.clone(),
                title_name: titles_by_id
                    .get(tier.title_id.as_str())
                    .map_or_else(|| tier.title_id.clone(), |title| title.name.clone()),
                unlocked,
                claimed,
            });
        }
        let forfeiting_unclaimed_tiers = tiers
            .iter()
            .filter(|tier| tier.unlocked && !tier.claimed)
            .count();
        let forfeiting_unclaimed_tiers =
            u32::try_from(forfeiting_unclaimed_tiers).unwrap_or(u32::MAX);

        let season_missions: Vec<&GameMissionDef> = artifact
            .missions
            .iter()
            .filter(|mission| mission.season_id == season_info.id)
            .collect();
        let mut missions = Vec::with_capacity(season_missions.len());
        let mut forfeiting_unclaimed_missions: u32 = 0;
        for (index, mission) in season_missions.iter().enumerate() {
            let (progress, complete) = mission_view_progress(&season, mission);
            let claimed = index < usize::from(u16::try_from(GAME_MISSIONS_PER_SEASON).unwrap_or(5))
                && (season.claimed_missions_mask & (1_u32 << index)) != 0;
            if complete && !claimed {
                forfeiting_unclaimed_missions = forfeiting_unclaimed_missions.saturating_add(1);
            }
            missions.push(MissionView {
                id: mission.id.clone(),
                season_id: mission.season_id.clone(),
                counter: mission.counter,
                target: mission.target,
                progress,
                xp_reward: mission.xp_reward,
                title_id: mission.title_id.clone(),
                title_name: titles_by_id
                    .get(mission.title_id.as_str())
                    .map_or_else(|| mission.title_id.clone(), |title| title.name.clone()),
                complete,
                claimed,
            });
        }

        let achievements: Vec<AchievementView> = artifact
            .achievements
            .iter()
            .map(|achievement| {
                let progress = achievement_counter_value(&stored.stats, achievement.counter);
                let earned_at_ms = stored.achievements.get(&achievement.id).copied();
                AchievementView {
                    id: achievement.id.clone(),
                    name: achievement.name.clone(),
                    description: achievement.description.clone(),
                    title_id: achievement.title_id.clone(),
                    title_name: titles_by_id
                        .get(achievement.title_id.as_str())
                        .map_or_else(|| achievement.title_id.clone(), |title| title.name.clone()),
                    threshold: achievement.threshold,
                    progress,
                    earned: earned_at_ms.is_some(),
                    earned_at_ms,
                }
            })
            .collect();

        let earned_titles: Vec<EarnedTitleView> = artifact
            .game_titles
            .iter()
            .filter_map(|title| {
                let earned_at_ms = stored.titles.get(&title.id).copied()?;
                Some(EarnedTitleView {
                    id: title.id.clone(),
                    name: title.name.clone(),
                    kind: title.kind,
                    earned_at_ms,
                    season_id: title.season_id.clone(),
                })
            })
            .collect();

        let forfeit_warning = build_forfeit_warning(
            season_info.remaining_ms,
            forfeiting_unclaimed_tiers,
            forfeiting_unclaimed_missions,
        );

        Ok(GameProgressionView {
            season: season_info,
            xp: season.xp,
            current_tier,
            tiers,
            missions,
            achievements,
            titles: earned_titles,
            forfeiting_unclaimed_tiers,
            forfeiting_unclaimed_missions,
            forfeit_warning,
        })
    }

    /// Claims one Arcade Pass tier or completed current-season mission reward
    /// atomically on a trial clone.
    ///
    /// Claims are cosmetic-only (no cash/items/EV), do not consume RNG or the
    /// game serial, bump the world revision by one and grant the target's
    /// cosmetic title once in `ProfileGamesState.titles`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] without an artifact,
    /// [`WorldError::ProfileNotFound`]/[`WorldError::ProfileRetired`] for an
    /// invalid profile, [`WorldError::StaleSeasonClaim`] when `season_index`
    /// does not match the current season, and [`WorldError::InvalidGameRequest`]
    /// for unknown/already-claimed/incomplete/shortfall targets.
    #[allow(clippy::too_many_lines)]
    pub fn claim_game_progression(
        &mut self,
        profile_id: &str,
        request: &ClaimGameProgressionRequest,
        now_ms: i64,
    ) -> Result<ClaimGameProgressionResult, WorldError> {
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let artifact = self
            .games_catalog
            .artifact()
            .ok_or(WorldError::GamesUnavailable)?;
        let current_season = self.games_catalog.current_season(self.world_time_ms)?;
        if request.season_index != current_season.season_index {
            return Err(WorldError::StaleSeasonClaim);
        }
        let world_time_ms = self.world_time_ms;
        let mut trial = self.clone();
        let next_revision = trial.revision.saturating_add(1);
        let (title_id, xp_awarded, xp_total) = {
            let trial_profile = trial.games.profile_mut_or_insert(profile_id);
            ensure_current_season_on_write(trial_profile, world_time_ms);
            match &request.target {
                ProgressionClaimTarget::PassTier { tier } => {
                    let tier_def = artifact
                        .pass_tiers
                        .iter()
                        .find(|tier_def| tier_def.tier == *tier)
                        .ok_or_else(|| {
                            WorldError::InvalidGameRequest(format!(
                                "unknown Arcade Pass tier {tier}"
                            ))
                        })?;
                    let season = &mut trial_profile.season;
                    if season.xp < tier_def.xp_required {
                        return Err(WorldError::InvalidGameRequest(format!(
                            "tier {tier} requires {} XP, current season XP is {}",
                            tier_def.xp_required, season.xp
                        )));
                    }
                    let bit = 1_u16 << (u32::from(tier_def.tier) - 1);
                    if season.claimed_tiers_mask & bit != 0 {
                        return Err(WorldError::InvalidGameRequest(
                            "already claimed".to_string(),
                        ));
                    }
                    season.claimed_tiers_mask |= bit;
                    (tier_def.title_id.clone(), 0_u64, season.xp)
                }
                ProgressionClaimTarget::Mission { mission_id } => {
                    let season_missions: Vec<&GameMissionDef> = artifact
                        .missions
                        .iter()
                        .filter(|mission| mission.season_id == current_season.id)
                        .collect();
                    let (index, mission) = season_missions
                        .iter()
                        .enumerate()
                        .find(|(_, mission)| mission.id == *mission_id)
                        .ok_or_else(|| {
                            WorldError::InvalidGameRequest(format!(
                                "unknown mission `{mission_id}` for current season"
                            ))
                        })?;
                    let season = &mut trial_profile.season;
                    let progress = mission_counter_value(season, mission.counter);
                    let bit = 1_u32 << index;
                    if progress < mission.target || season.claimed_missions_mask & bit != 0 {
                        return Err(WorldError::InvalidGameRequest(
                            "already claimed or incomplete".to_string(),
                        ));
                    }
                    season.claimed_missions_mask |= bit;
                    let xp_reward = mission.xp_reward;
                    season.record_xp(xp_reward, world_time_ms);
                    (mission.title_id.clone(), xp_reward, season.xp)
                }
            }
        };
        // Grant the cosmetic title once without overwriting an earlier grant.
        trial
            .games
            .profile_mut_or_insert(profile_id)
            .titles
            .entry(title_id.clone())
            .or_insert(world_time_ms);
        // Sync any lifetime achievements newly satisfying their thresholds.
        let _ = sync_lifetime_achievements(&mut trial, profile_id, world_time_ms);
        if let Some(profile) = trial.profile_mut(profile_id) {
            let message = if xp_awarded > 0 {
                format!("Claimed cosmetic title {title_id} and {xp_awarded} XP")
            } else {
                format!("Claimed cosmetic title {title_id}")
            };
            profile.push_notification(
                now_ms,
                world_time_ms,
                "game_progression_claim",
                "Arcade Pass reward claimed",
                &message,
            );
            profile.push_journal(now_ms, world_time_ms, "game_progression_claim", &message);
        }
        trial.revision = next_revision;
        *self = trial;

        Ok(ClaimGameProgressionResult {
            claimed: true,
            target: request.target.clone(),
            season_index: current_season.season_index,
            title_id: Some(title_id),
            xp_awarded,
            xp_total,
        })
    }
}
