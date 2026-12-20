//! Campaign chapter progression and skill-path declaration/switching.
//!
//! Paths unlock once campaign chapter 8 is reached. Declaring or switching a
//! path is free; trust, completed quests, unlocked contacts and declared flags
//! are never reset, so every path remains completable on one profile.

use domain::enums::ContactId;
use serde::{Deserialize, Serialize};

use serde_json::json;

use super::state::QuestStatus;
use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::world::World;

/// Paths unlock at this campaign chapter.
pub const PATH_UNLOCK_CHAPTER: u8 = 8;
/// Total campaign chapters.
pub const CAMPAIGN_LAST_CHAPTER: u8 = 16;

/// Campaign chapter progress summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignProgress {
    /// First chapter not yet fully completed (1–16; 16 when the campaign is
    /// finished or awaiting a path for chapters 13–16).
    pub current_chapter: u8,
    /// Current act 1–4.
    pub current_act: u8,
    /// Chapters fully completed.
    pub completed_chapters: Vec<u8>,
    /// Whether the chapter 8 path declaration gate is open.
    pub paths_unlocked: bool,
    /// Whether any path finale was completed (Legacy pool active).
    pub legacy_unlocked: bool,
}

/// One skill path view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathView {
    /// Path id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// One-line fantasy.
    pub fantasy: String,
    /// Title awarded by the capstone.
    pub title_reward: String,
    /// Patron contact ids.
    pub patrons: Vec<String>,
    /// Ally contact ids.
    pub allies: Vec<String>,
    /// Capstone quest id.
    pub capstone_quest: String,
    /// Whether the path is currently declared.
    pub active: bool,
    /// Whether the profile has completed the capstone quest.
    pub capstone_completed: bool,
    /// Whether declaration is currently allowed.
    pub unlockable: bool,
}

/// Returns whether a quest record counts as completed for campaign progress.
fn is_completed(status: QuestStatus) -> bool {
    matches!(status, QuestStatus::Completed | QuestStatus::Claimed)
}

/// Computes campaign chapter progress purely from persisted quest records.
#[must_use]
pub fn campaign_progress(world: &World, profile_id: &str) -> CampaignProgress {
    let Some(progression) = world.player_progression(profile_id) else {
        return CampaignProgress {
            current_chapter: 1,
            current_act: 1,
            completed_chapters: Vec::new(),
            paths_unlocked: false,
            legacy_unlocked: false,
        };
    };
    let active_path = progression.active_path.as_deref();
    let mut completed_chapters = Vec::new();
    let mut current_chapter = CAMPAIGN_LAST_CHAPTER;
    let mut found_current = false;
    for chapter in 1..=CAMPAIGN_LAST_CHAPTER {
        let quests: Vec<&domain::content::QuestDef> = world
            .progression
            .content
            .quests
            .values()
            .filter(|quest| {
                quest.category == "campaign"
                    && quest.chapter == Some(chapter)
                    && if chapter >= 13 {
                        active_path.is_some() && quest.path.as_deref() == active_path
                    } else {
                        quest.path.is_none()
                    }
            })
            .collect();
        if quests.is_empty() {
            if chapter >= 13 {
                // Without a declared path (or outside the active path) the
                // path chapters are not part of the current campaign route.
                if !found_current {
                    current_chapter = chapter;
                    found_current = true;
                }
            }
            continue;
        }
        let done = quests.iter().all(|quest| {
            progression
                .quests
                .get(&quest.id)
                .is_some_and(|record| is_completed(record.status))
        });
        if done {
            completed_chapters.push(chapter);
        } else if !found_current {
            current_chapter = chapter;
            found_current = true;
        }
    }
    let current_act = match current_chapter {
        1..=4 => 1,
        5..=8 => 2,
        9..=12 => 3,
        _ => 4,
    };
    let legacy_unlocked = progression.legacy_unlocked
        || world.progression.content.paths.iter().any(|path| {
            progression
                .quests
                .get(&path.capstone_quest)
                .is_some_and(|record| is_completed(record.status))
        });
    CampaignProgress {
        current_chapter,
        current_act,
        completed_chapters,
        paths_unlocked: current_chapter >= PATH_UNLOCK_CHAPTER,
        legacy_unlocked,
    }
}

/// Campaign chapter currently reached (1–16) used by contact unlock rules.
#[must_use]
pub fn campaign_chapter_reached(world: &World, profile_id: &str) -> u8 {
    campaign_progress(world, profile_id).current_chapter
}

/// Whether `path_id` exists in the content pack.
#[must_use]
pub fn path_exists(world: &World, path_id: &str) -> bool {
    world
        .progression
        .content
        .paths
        .iter()
        .any(|path| path.id == path_id)
}

/// Returns all four path views for a profile.
#[must_use]
pub fn path_views(world: &World, profile_id: &str) -> Vec<PathView> {
    let progress = campaign_progress(world, profile_id);
    let active = world
        .player_progression(profile_id)
        .and_then(|state| state.active_path.clone());
    world
        .progression
        .content
        .paths
        .iter()
        .map(|path| {
            let capstone_completed = world
                .player_progression(profile_id)
                .and_then(|state| state.quests.get(&path.capstone_quest))
                .is_some_and(|record| is_completed(record.status));
            PathView {
                id: path.id.clone(),
                name: path.name.clone(),
                description: path.description.clone(),
                fantasy: path.fantasy.clone(),
                title_reward: path.title_reward.clone(),
                patrons: path.patrons.clone(),
                allies: path.allies.clone(),
                capstone_quest: path.capstone_quest.clone(),
                active: active.as_deref() == Some(path.id.as_str()),
                capstone_completed,
                unlockable: progress.paths_unlocked,
            }
        })
        .collect()
}

impl World {
    /// Declares or switches the active skill path. Free and non-destructive:
    /// trust, quests, flags and unlocked contacts are preserved. Requires
    /// campaign chapter 8 to be reached.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidPath`], [`WorldError::PathLocked`], or
    /// [`WorldError::ProfileNotFound`].
    pub fn declare_path(
        &mut self,
        profile_id: &str,
        path_id: &str,
        now_ms: i64,
    ) -> Result<PathView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        if !path_exists(self, path_id) {
            return Err(WorldError::InvalidPath(path_id.to_string()));
        }
        let progress = campaign_progress(self, profile_id);
        let previous = self
            .player_progression(profile_id)
            .and_then(|state| state.active_path.clone());
        if previous.as_deref() != Some(path_id) && !progress.paths_unlocked {
            return Err(WorldError::PathLocked {
                chapter: PATH_UNLOCK_CHAPTER,
            });
        }
        let world_time_ms = self.world_time_ms;
        let path_name = self
            .progression
            .content
            .path(path_id)
            .map_or_else(|| path_id.to_string(), |path| path.name.clone());
        {
            let state = self.ensure_progression_mut(profile_id)?;
            state.active_path = Some(path_id.to_string());
            if previous.as_deref() != Some(path_id) {
                let text = match previous.as_deref() {
                    Some(old) if old != path_id => {
                        format!("Switched active path from {old} to {path_name}")
                    }
                    _ => format!("Declared path: {path_name}"),
                };
                state.push_story(now_ms, world_time_ms, "path", None, None, None, None, &text);
            }
        }
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.push_journal(
                now_ms,
                world_time_ms,
                "path_declared",
                &format!("Active path: {path_name}"),
            );
            profile.push_notification(
                now_ms,
                world_time_ms,
                "path_declared",
                "Path active",
                &format!("{path_name} is now your active path."),
            );
        }
        crate::progression::emit_progression_signal(
            self,
            MibSignal::ReputationSignal {
                profile_id: Some(profile_id.to_string()),
                delta: 1,
                reason: "path_declared".to_string(),
                source: "progression".to_string(),
            },
        );
        self.revision = self.revision.saturating_add(1);
        path_views(self, profile_id)
            .into_iter()
            .find(|view| view.id == path_id)
            .ok_or_else(|| WorldError::InvalidPath(path_id.to_string()))
    }

    /// Active path id for a profile, if declared.
    #[must_use]
    pub fn active_path(&self, profile_id: &str) -> Option<String> {
        self.player_progression(profile_id)
            .and_then(|state| state.active_path.clone())
    }

    /// Patron contact ids for a path (useful for job/tracker UI).
    #[must_use]
    pub fn path_patrons(&self, path_id: &str) -> Vec<ContactId> {
        self.progression
            .content
            .path(path_id)
            .map(|path| {
                path.patrons
                    .iter()
                    .chain(path.allies.iter())
                    .filter_map(|id| ContactId::parse(id).ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Serializes a campaign progress summary for the journal endpoint.
    #[must_use]
    pub fn campaign_progress_json(&self, profile_id: &str) -> serde_json::Value {
        let progress = campaign_progress(self, profile_id);
        json!({
            "campaign_id": self.progression.content.campaign.id,
            "title": self.progression.content.campaign.title,
            "current_chapter": progress.current_chapter,
            "current_act": progress.current_act,
            "completed_chapters": progress.completed_chapters,
            "paths_unlocked": progress.paths_unlocked,
            "legacy_unlocked": progress.legacy_unlocked,
        })
    }
}
