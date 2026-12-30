//! Game-owned cosmetic progression validation (titles, pass tiers, missions, achievements).

use std::collections::{BTreeMap, BTreeSet};

use crate::error::DomainError;

use super::types::{
    GAME_ACHIEVEMENT_COUNT, GAME_MAX_DESCRIPTION_CHARS, GAME_MAX_NAME_CHARS, GAME_MAX_TITLES,
    GAME_MISSIONS_PER_SEASON, GAME_PASS_TIER_COUNT, GamesArtifact, MissionCounter,
};
use super::validate::{validate_safe_id, validate_text_field};

#[allow(clippy::too_many_lines)]
pub(super) fn validate_progression(
    artifact: &GamesArtifact,
    season_ids: &BTreeSet<&str>,
) -> Result<(), DomainError> {
    if artifact.game_titles.len() > GAME_MAX_TITLES {
        return Err(DomainError::Validation(format!(
            "games artifact game_titles count is {}, max {GAME_MAX_TITLES}",
            artifact.game_titles.len()
        )));
    }
    let mut titles = BTreeMap::new();
    for title in &artifact.game_titles {
        validate_safe_id(&title.id, "game title id", "games artifact")?;
        if titles.insert(title.id.as_str(), title).is_some() {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate game title id `{}`",
                title.id
            )));
        }
        let context = format!("games artifact game title `{}`", title.id);
        validate_text_field(&title.name, &context, "name", GAME_MAX_NAME_CHARS)?;
        validate_text_field(
            &title.description,
            &context,
            "description",
            GAME_MAX_DESCRIPTION_CHARS,
        )?;
        if let Some(season_id) = title.season_id.as_deref()
            && !season_ids.contains(season_id)
        {
            return Err(DomainError::Validation(format!(
                "{context} references unknown season_id `{season_id}`"
            )));
        }
    }

    if artifact.pass_tiers.len() != GAME_PASS_TIER_COUNT {
        return Err(DomainError::Validation(format!(
            "games artifact pass tiers count is {}, expected {GAME_PASS_TIER_COUNT}",
            artifact.pass_tiers.len()
        )));
    }
    let mut previous_xp: Option<u64> = None;
    for (index, tier) in artifact.pass_tiers.iter().enumerate() {
        let expected_tier = u8::try_from(index + 1)
            .map_err(|_| DomainError::Validation("pass tier exceeds u8".to_owned()))?;
        if tier.tier != expected_tier {
            return Err(DomainError::Validation(format!(
                "games artifact pass tiers entry {} has tier {}, expected {expected_tier}",
                index, tier.tier
            )));
        }
        if tier.xp_required == 0 {
            return Err(DomainError::Validation(format!(
                "games artifact pass tiers entry tier {expected_tier} xp_required must be positive"
            )));
        }
        if let Some(previous) = previous_xp
            && tier.xp_required <= previous
        {
            return Err(DomainError::Validation(format!(
                "games artifact pass tiers xp_required must be strictly ascending at tier {expected_tier}"
            )));
        }
        previous_xp = Some(tier.xp_required);
        if !titles.contains_key(tier.title_id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact pass tier {expected_tier} references unknown title_id `{}`",
                tier.title_id
            )));
        }
    }

    let mut mission_ids = BTreeSet::new();
    let mut mission_counts: BTreeMap<&str, usize> = season_ids
        .iter()
        .map(|season_id| (*season_id, 0_usize))
        .collect();
    for mission in &artifact.missions {
        validate_safe_id(&mission.id, "mission id", "games artifact")?;
        if !mission_ids.insert(mission.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate mission id `{}`",
                mission.id
            )));
        }
        let context = format!("games artifact mission `{}`", mission.id);
        if !season_ids.contains(mission.season_id.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} references unknown season_id `{}`",
                mission.season_id
            )));
        }
        if mission.target == 0 {
            return Err(DomainError::Validation(format!(
                "{context} target must be positive"
            )));
        }
        if mission.xp_reward == 0 {
            return Err(DomainError::Validation(format!(
                "{context} xp_reward must be positive"
            )));
        }
        if !titles.contains_key(mission.title_id.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} references unknown title_id `{}`",
                mission.title_id
            )));
        }
        *mission_counts
            .entry(mission.season_id.as_str())
            .or_insert(0) += 1;
    }
    for season in &artifact.seasons {
        let count = mission_counts.get(season.id.as_str()).copied().unwrap_or(0);
        if count != GAME_MISSIONS_PER_SEASON {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` mission count is {count}, expected {GAME_MISSIONS_PER_SEASON}",
                season.id
            )));
        }
    }
    let mut season_counters: BTreeMap<&str, [bool; MissionCounter::ALL.len()]> = BTreeMap::new();
    for mission in &artifact.missions {
        let counters = season_counters
            .entry(mission.season_id.as_str())
            .or_insert([false; MissionCounter::ALL.len()]);
        let index = mission.counter.index();
        if counters[index] {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` has duplicate mission counter `{}`",
                mission.season_id,
                mission.counter.as_str()
            )));
        }
        counters[index] = true;
    }

    if artifact.achievements.len() != GAME_ACHIEVEMENT_COUNT {
        return Err(DomainError::Validation(format!(
            "games artifact achievements count is {}, expected {GAME_ACHIEVEMENT_COUNT}",
            artifact.achievements.len()
        )));
    }
    let mut achievement_ids = BTreeSet::new();
    for achievement in &artifact.achievements {
        validate_safe_id(&achievement.id, "achievement id", "games artifact")?;
        if !achievement_ids.insert(achievement.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate achievement id `{}`",
                achievement.id
            )));
        }
        let context = format!("games artifact achievement `{}`", achievement.id);
        validate_text_field(&achievement.name, &context, "name", GAME_MAX_NAME_CHARS)?;
        validate_text_field(
            &achievement.description,
            &context,
            "description",
            GAME_MAX_DESCRIPTION_CHARS,
        )?;
        if achievement.threshold <= 0 {
            return Err(DomainError::Validation(format!(
                "{context} threshold must be a positive integer"
            )));
        }
        if !titles.contains_key(achievement.title_id.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} references unknown title_id `{}`",
                achievement.title_id
            )));
        }
    }
    Ok(())
}
