//! Progression content snapshot stored in the world snapshot.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use domain::content::{CampaignMeta, ContentBundle, FlagDef, PathDef, QuestDef, Title};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProgressionContent {
    /// Campaign metadata.
    #[serde(default)]
    pub campaign: CampaignMeta,
    /// Four path definitions.
    #[serde(default)]
    pub paths: Vec<PathDef>,
    /// Flag vocabulary.
    #[serde(default)]
    pub flags: Vec<FlagDef>,
    /// Quest definitions keyed by id.
    #[serde(default)]
    pub quests: BTreeMap<String, QuestDef>,
    /// Title definitions from `events.json`.
    #[serde(default)]
    pub titles: Vec<Title>,
}

impl ProgressionContent {
    /// Builds the content snapshot from a parsed content bundle.
    #[must_use]
    pub fn from_bundle(content: &ContentBundle) -> Self {
        let quests = content
            .quests
            .quests
            .iter()
            .map(|quest| (quest.id.clone(), quest.clone()))
            .collect();
        Self {
            campaign: content.quests.campaign.clone(),
            paths: content.quests.paths.clone(),
            flags: content.quests.flags.clone(),
            quests,
            titles: content.titles.clone(),
        }
    }

    /// Looks up a quest definition.
    #[must_use]
    pub fn quest(&self, id: &str) -> Option<&QuestDef> {
        self.quests.get(id)
    }

    /// Looks up a path definition.
    #[must_use]
    pub fn path(&self, id: &str) -> Option<&PathDef> {
        self.paths.iter().find(|path| path.id == id)
    }

    /// Whether a title id is declared in `events.json`.
    #[must_use]
    pub fn has_title(&self, id: &str) -> bool {
        self.titles.iter().any(|title| title.id == id)
    }

    /// Player-facing flag description.
    #[must_use]
    pub fn flag_description(&self, id: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|flag| flag.id == id)
            .map(|flag| flag.description.as_str())
    }
}
