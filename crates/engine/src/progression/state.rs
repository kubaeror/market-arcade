//! Persistent progression state: per-profile quest/path/journal/Armory state
//! and world-level reset markers.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

pub use super::armory_state::{
    ArmoryPass, ArmoryRedemption, ArmoryRotationPlayerStats, ArmoryRotationRecord,
    ArmoryWorldState, PlayerArmoryState,
};
pub use super::content::ProgressionContent;
use crate::error::WorldError;
use domain::content::ContentBundle;

/// Maximum stored history entries per profile.
pub const MAX_PROGRESSION_HISTORY: usize = 1_000;
/// Maximum stored story journal entries per profile.
pub const MAX_STORY_ENTRIES: usize = 500;
/// Maximum stored contact inbox messages per contact.
pub const MAX_CONTACT_MESSAGES_PER_CONTACT: usize = 50;
/// Maximum tracked quests pinned to the tracker.
pub const MAX_TRACKED_QUESTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProgressionState {
    /// Content definitions loaded from `data/content/*.json`.
    #[serde(default)]
    pub content: super::content::ProgressionContent,
    /// Per-profile progression keyed by profile id.
    #[serde(default)]
    pub players: BTreeMap<String, PlayerProgression>,
    /// World-level Armory state (rotation tracking / history).
    #[serde(default)]
    pub armory: ArmoryWorldState,
    /// Currently active world/flash/macro event kinds (populated by Task 9
    /// event director; empty by default). Used by quest `event_kinds` filters.
    #[serde(default)]
    pub active_event_kinds: Vec<String>,
    /// Armory wallet/pass state for non-profile actors (bots/venues), keyed
    /// by actor id. Profiles keep their state in `players[id].armory`.
    #[serde(default)]
    pub actor_armory: BTreeMap<String, PlayerArmoryState>,
    /// Last processed tick index (idempotency guard).
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    /// Last processed week index (weekly reset boundary).
    #[serde(default)]
    pub last_week_index: Option<u64>,
    /// Last processed day index (daily reset boundary).
    #[serde(default)]
    pub last_day_index: Option<u64>,
    /// Last processed Armory rotation index.
    #[serde(default)]
    pub last_rotation_index: Option<u32>,
}

/// Quest lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum QuestStatus {
    /// Board quest offered and not yet accepted.
    #[default]
    Available,
    /// Accepted or auto-activated; objectives in progress.
    Active,
    /// Objectives complete; a branching choice must be made.
    ChoiceRequired,
    /// Objectives complete and rewards are ready to claim.
    Completed,
    /// Rewards claimed.
    Claimed,
    /// Reset boundary or time limit passed before completion/claim.
    Expired,
    /// Player declined a board offer for the current cycle.
    Declined,
}

impl QuestStatus {
    /// Canonical `snake_case` key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Active => "active",
            Self::ChoiceRequired => "choice_required",
            Self::Completed => "completed",
            Self::Claimed => "claimed",
            Self::Expired => "expired",
            Self::Declined => "declined",
        }
    }

    /// Whether the quest is in an open (in-progress or awaiting claim) state.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Active | Self::ChoiceRequired | Self::Completed)
    }
}

/// Per-objective accumulated progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ObjectiveProgress {
    /// Accumulated count (or final live-evaluated count snapshot).
    #[serde(default)]
    pub count: u64,
    /// Accumulated cents value (or bps snapshot for float objectives).
    #[serde(default)]
    pub value_cents: i64,
}

/// Stored state for one quest for one profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct QuestRecord {
    /// Current lifecycle status.
    #[serde(default = "default_status")]
    pub status: QuestStatus,
    /// Reset period key (`week:…`, `day:…`, `rotation:…`).
    #[serde(default)]
    pub period_key: Option<String>,
    /// World time when the quest was activated/accepted.
    #[serde(default)]
    pub accepted_at_ms: Option<i64>,
    /// World time when objectives first completed.
    #[serde(default)]
    pub completed_at_ms: Option<i64>,
    /// World time when rewards were claimed.
    #[serde(default)]
    pub claimed_at_ms: Option<i64>,
    /// World time when declined.
    #[serde(default)]
    pub declined_at_ms: Option<i64>,
    /// Expiry timestamp in game time (`accepted_at + time_limit_ms`).
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    /// Selected branching choice id.
    #[serde(default)]
    pub chosen_choice: Option<String>,
    /// Progress for required objectives (aligned with the definition).
    #[serde(default)]
    pub objectives: Vec<ObjectiveProgress>,
    /// Progress for optional bonus objectives.
    #[serde(default)]
    pub optional_objectives: Vec<ObjectiveProgress>,
    /// Whether required objectives were complete at the last refresh.
    #[serde(default)]
    pub objectives_done: bool,
    /// Whether all optional objectives are complete.
    #[serde(default)]
    pub optional_done: bool,
}

fn default_status() -> QuestStatus {
    QuestStatus::Available
}

impl QuestRecord {
    /// Creates a new record for `status`.
    #[must_use]
    pub fn new(status: QuestStatus, period_key: Option<String>) -> Self {
        Self {
            status,
            period_key,
            ..Self::default()
        }
    }
}

/// History row for completed/claimed/expired/declined quests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestHistoryEntry {
    /// Quest id.
    pub quest_id: String,
    /// Quest category.
    pub category: String,
    /// Reset period key at the time.
    #[serde(default)]
    pub period_key: Option<String>,
    /// Outcome (`completed`, `claimed`, `expired`, `declined`).
    pub outcome: String,
    /// World time of the outcome.
    pub at_ms: i64,
}

/// One entry in `The Vault Files` story journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryEntry {
    /// Monotonic id.
    pub id: u64,
    /// Real UTC timestamp.
    pub at_ms: i64,
    /// World time.
    pub world_time_ms: i64,
    /// Entry kind (`quest`, `choice`, `flag`, `title`, `contact`, `path`).
    pub kind: String,
    /// Related quest id when applicable.
    #[serde(default)]
    pub quest_id: Option<String>,
    /// Related choice id when applicable.
    #[serde(default)]
    pub choice_id: Option<String>,
    /// Related flag id when applicable.
    #[serde(default)]
    pub flag: Option<String>,
    /// Related title id when applicable.
    #[serde(default)]
    pub title_id: Option<String>,
    /// Plain-text journal text.
    pub text: String,
}

/// Contact inbox message stored per profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactMessage {
    /// Monotonic message id.
    pub id: u64,
    /// Real UTC timestamp.
    pub at_ms: i64,
    /// World time.
    pub world_time_ms: i64,
    /// Contact id.
    pub contact: String,
    /// Subject line.
    pub subject: String,
    /// Plain-text body.
    pub body: String,
    /// Whether the profile read it.
    pub read: bool,
}

/// Per-profile lifetime progression counters used by unlock conditions and
pub use super::player_stats::PlayerStats;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlayerProgression {
    /// Total profile XP earned from quests and contracts.
    #[serde(default)]
    pub xp: u64,
    /// Active declared path id, if any.
    #[serde(default)]
    pub active_path: Option<String>,
    /// Quest states keyed by quest id (current cycle).
    #[serde(default)]
    pub quests: BTreeMap<String, QuestRecord>,
    /// Completed/claimed/expired/declined history (bounded).
    #[serde(default)]
    pub history: Vec<QuestHistoryEntry>,
    /// `The Vault Files` story journal.
    #[serde(default)]
    pub story: Vec<StoryEntry>,
    /// Lifetime counters.
    #[serde(default)]
    pub stats: PlayerStats,
    /// Contact inbox messages keyed by contact id.
    #[serde(default)]
    pub contact_messages: BTreeMap<String, Vec<ContactMessage>>,
    /// Tracked quest ids (max 5).
    #[serde(default)]
    pub tracked: Vec<String>,
    /// Armory wallet/pass state.
    #[serde(default)]
    pub armory: PlayerArmoryState,
    /// Whether Legacy contracts are unlocked (finale completed).
    #[serde(default)]
    pub legacy_unlocked: bool,
    /// Next story entry/message id.
    #[serde(default = "one_u64")]
    pub next_story_id: u64,
    /// Legacy contract best completions keyed by quest id.
    #[serde(default)]
    pub legacy_records: BTreeMap<String, u64>,
}

const fn one_u64() -> u64 {
    1
}

impl PlayerProgression {
    /// Appends a story journal entry (bounded).
    #[allow(clippy::too_many_arguments)]
    pub fn push_story(
        &mut self,
        at_ms: i64,
        world_time_ms: i64,
        kind: &str,
        quest_id: Option<&str>,
        choice_id: Option<&str>,
        flag: Option<&str>,
        title_id: Option<&str>,
        text: &str,
    ) -> u64 {
        let id = self.next_story_id;
        self.next_story_id = self.next_story_id.saturating_add(1);
        self.story.push(StoryEntry {
            id,
            at_ms,
            world_time_ms,
            kind: kind.to_string(),
            quest_id: quest_id.map(str::to_string),
            choice_id: choice_id.map(str::to_string),
            flag: flag.map(str::to_string),
            title_id: title_id.map(str::to_string),
            text: text.to_string(),
        });
        if self.story.len() > MAX_STORY_ENTRIES {
            let overflow = self.story.len() - MAX_STORY_ENTRIES;
            self.story.drain(0..overflow);
        }
        id
    }

    /// Pushes a history row and trims the bounded buffer.
    pub fn push_history(&mut self, entry: QuestHistoryEntry) {
        self.history.push(entry);
        if self.history.len() > MAX_PROGRESSION_HISTORY {
            let overflow = self.history.len() - MAX_PROGRESSION_HISTORY;
            self.history.drain(0..overflow);
        }
    }

    /// Records completion/claim outcome in history and category stats.
    pub fn record_history(
        &mut self,
        quest_id: &str,
        category: &str,
        period_key: Option<&str>,
        outcome: &str,
        at_ms: i64,
    ) {
        self.push_history(QuestHistoryEntry {
            quest_id: quest_id.to_string(),
            category: category.to_string(),
            period_key: period_key.map(str::to_string),
            outcome: outcome.to_string(),
            at_ms,
        });
        if outcome == "completed" {
            *self
                .stats
                .completed_quests_by_category
                .entry(category.to_string())
                .or_insert(0) += 1;
        }
    }
}

impl crate::world::World {
    /// Returns a profile's progression state, creating an empty default when
    /// the profile exists but has not progressed yet.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] when the profile is unknown.
    pub fn ensure_progression_mut(
        &mut self,
        profile_id: &str,
    ) -> Result<&mut PlayerProgression, WorldError> {
        if self.profile(profile_id).is_none() {
            return Err(WorldError::ProfileNotFound);
        }
        Ok(self
            .progression
            .players
            .entry(profile_id.to_string())
            .or_default())
    }

    /// Read-only access to a profile's progression state (default empty).
    #[must_use]
    pub fn progression_of(&self, profile_id: &str) -> PlayerProgression {
        self.progression
            .players
            .get(profile_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Borrows a profile's progression state if it exists.
    #[must_use]
    pub fn player_progression(&self, profile_id: &str) -> Option<&PlayerProgression> {
        self.progression.players.get(profile_id)
    }

    /// Mutably borrows a profile's progression state if it exists.
    #[must_use]
    pub fn player_progression_mut(&mut self, profile_id: &str) -> Option<&mut PlayerProgression> {
        self.progression.players.get_mut(profile_id)
    }

    /// Armory state for any actor: profiles resolve to
    /// `PlayerProgression.armory`, non-profile bot/venue actors to
    /// `ProgressionState.actor_armory`.
    #[must_use]
    pub fn armory_state_for(&self, actor_id: &str) -> Option<&PlayerArmoryState> {
        if self.profile(actor_id).is_some() {
            self.player_progression(actor_id).map(|state| &state.armory)
        } else {
            self.progression.actor_armory.get(actor_id)
        }
    }

    /// Armory credits wallet for any actor (0 when unknown).
    #[must_use]
    pub fn armory_credits_for(&self, actor_id: &str) -> i64 {
        self.armory_state_for(actor_id)
            .map_or(0, |state| state.credits)
    }

    /// Cloned/default Armory state snapshot for any actor.
    #[must_use]
    pub fn armory_state_snapshot(&self, actor_id: &str) -> PlayerArmoryState {
        self.armory_state_for(actor_id).cloned().unwrap_or_default()
    }

    /// Returns mutable Armory state for any actor, auto-initializing a
    /// profile's missing progression entry or a non-profile actor's finite
    /// venue account/state.
    ///
    /// # Errors
    ///
    /// Returns a validation error for an empty actor id.
    pub fn ensure_armory_state_mut(
        &mut self,
        actor_id: &str,
    ) -> Result<&mut PlayerArmoryState, WorldError> {
        if actor_id.trim().is_empty() {
            return Err(WorldError::Domain(domain::DomainError::Validation(
                "actor id must not be empty".to_string(),
            )));
        }
        if self.profile(actor_id).is_some() {
            Ok(&mut self.ensure_progression_mut(actor_id)?.armory)
        } else {
            self.ensure_venue_account(actor_id)?;
            Ok(self
                .progression
                .actor_armory
                .entry(actor_id.to_string())
                .or_default())
        }
    }

    /// Populates progression content from a content bundle when the world was
    /// loaded from an older snapshot (or freshly initialized).
    pub fn hydrate_progression(&mut self, content: &ContentBundle) {
        if self.progression.content.quests.is_empty() {
            self.progression.content = ProgressionContent::from_bundle(content);
        } else if !content.titles.is_empty() && self.progression.content.titles != content.titles {
            // Title/achievement definitions are static content: refresh stale
            // legacy snapshots so newly added titles can be awarded.
            self.progression.content.titles.clone_from(&content.titles);
        }
        let rotation_weeks = self.rules.armory.rotation_weeks;
        let current = crate::progression::time::rotation_index(self.world_time_ms, rotation_weeks);
        if !self.progression.armory.initialized {
            self.progression.armory.initialized = true;
            self.progression.armory.current_rotation_index = current;
            self.progression.last_rotation_index = Some(current);
            self.progression
                .armory
                .rotation_history
                .push(ArmoryRotationRecord {
                    rotation_index: current,
                    observed_at_ms: self.world_time_ms,
                    ends_at_ms: crate::progression::time::rotation_end_ms(current, rotation_weeks),
                });
        }
    }

    /// Declared world flags that are set on the profile (for journal view).
    #[must_use]
    pub fn profile_flags(&self, profile_id: &str) -> BTreeSet<String> {
        self.profile(profile_id)
            .map(|profile| profile.flags.clone())
            .unwrap_or_default()
    }
}
