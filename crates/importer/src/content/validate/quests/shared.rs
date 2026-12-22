//! Shared quest validation context, vocabularies, campaign metadata, path/flag
//! checks, minimum counts and coverage rules.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};

use crate::content::PATHS;
use crate::content::quests::Quests;

use super::super::common::{check_text, is_safe_id, unique_ids};
use super::super::events::EventsContext;
use super::super::{
    MIN_ARMORY, MIN_CAMPAIGN_CHOICES, MIN_CAMPAIGN_QUESTS, MIN_CONTACT_QUESTS, MIN_DAILY,
    MIN_JOBS_PER_PATH, MIN_LEGACY, MIN_TOTAL_QUESTS, MIN_WEEKLY, QuestCounts, REQUIRED_CONTACTS,
};

pub(super) const BOARDS: [&str; 9] = [
    "campaign",
    "newsroom",
    "weekly_board",
    "daily_board",
    "job_board",
    "armory_board",
    "legacy_board",
    "trade_desk",
    "house",
];
pub(super) const SOURCES: [&str; 8] = [
    "quiet",
    "container",
    "armory",
    "liquidation",
    "trade_up",
    "craft",
    "wanted",
    "lot",
];
pub(super) const WEARS: [&str; 5] = ["fn", "mw", "ft", "ww", "bs"];
pub(super) const EDITIONS: [&str; 3] = ["normal", "stattrak", "souvenir"];
pub(super) const CONTAINER_KINDS: [&str; 4] = [
    "case",
    "sticker_capsule",
    "souvenir_package",
    "pins_capsule",
];
pub(super) const VISIBILITIES: [&str; 2] = ["auto", "board"];

/// Result context: quest counts plus the number of campaign quests with
/// branching choices (two or more options).
#[derive(Debug, Clone)]
pub(crate) struct QuestContext {
    pub counts: QuestCounts,
    pub campaign_quests_with_choices: usize,
}

pub(super) fn check_paths(
    quests: &Quests,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<BTreeMap<String, String>> {
    let path_ids = unique_ids(quests.paths.iter().map(|path| path.id.as_str()), "path")?;
    if path_ids.len() != 4 || !PATHS.iter().all(|path| path_ids.contains(*path)) {
        bail!("paths must define exactly the four skill paths");
    }
    let mut capstones = BTreeMap::new();
    for path in &quests.paths {
        check_text(&path.name, "path name", 60)?;
        check_text(&path.description, "path description", 240)?;
        check_text(&path.fantasy, "path fantasy", 240)?;
        for patron in path.patrons.iter().chain(path.allies.iter()) {
            if !contact_ids.contains(patron) {
                bail!("path `{}` references unknown contact `{patron}`", path.id);
            }
        }
        if !events.title_ids.contains(&path.title_reward) {
            bail!(
                "path `{}` references missing title `{}`",
                path.id,
                path.title_reward
            );
        }
        if !is_safe_id(&path.capstone_quest) {
            bail!("path `{}` capstone quest id is not safe", path.id);
        }
        capstones.insert(path.id.clone(), path.capstone_quest.clone());
    }
    Ok(capstones)
}

pub(super) fn check_flags(quests: &Quests) -> Result<BTreeSet<String>> {
    let flag_ids = unique_ids(quests.flags.iter().map(|flag| flag.id.as_str()), "flag")?;
    for flag in &quests.flags {
        check_text(&flag.description, "flag description", 240)?;
    }
    Ok(flag_ids)
}

pub(super) fn check_minimums(counts: &QuestCounts, campaign_choices: usize) -> Result<()> {
    if counts.total < MIN_TOTAL_QUESTS {
        bail!(
            "total quest definitions {} below minimum {MIN_TOTAL_QUESTS}",
            counts.total
        );
    }
    if counts.campaign < MIN_CAMPAIGN_QUESTS {
        bail!(
            "campaign definitions {} below minimum {MIN_CAMPAIGN_QUESTS}",
            counts.campaign
        );
    }
    if counts.contact < MIN_CONTACT_QUESTS {
        bail!(
            "contact definitions {} below minimum {MIN_CONTACT_QUESTS}",
            counts.contact
        );
    }
    if counts.weekly < MIN_WEEKLY {
        bail!(
            "weekly templates {} below minimum {MIN_WEEKLY}",
            counts.weekly
        );
    }
    if counts.daily < MIN_DAILY {
        bail!("daily templates {} below minimum {MIN_DAILY}", counts.daily);
    }
    if counts.armory < MIN_ARMORY {
        bail!(
            "armory challenges {} below minimum {MIN_ARMORY}",
            counts.armory
        );
    }
    if counts.legacy < MIN_LEGACY {
        bail!(
            "legacy contracts {} below minimum {MIN_LEGACY}",
            counts.legacy
        );
    }
    if campaign_choices < MIN_CAMPAIGN_CHOICES {
        bail!(
            "campaign quests with branching choices {campaign_choices} below minimum {MIN_CAMPAIGN_CHOICES}"
        );
    }
    Ok(())
}

pub(super) fn check_coverage(
    quests: &Quests,
    chapter_paths: &BTreeMap<u8, BTreeSet<String>>,
    contact_milestones: &BTreeMap<String, BTreeSet<u8>>,
    capstones: &BTreeMap<String, String>,
) -> Result<()> {
    for chapter in 1..=16_u8 {
        if chapter <= 12 {
            if !quests
                .quests
                .iter()
                .any(|quest| quest.chapter == Some(chapter))
            {
                bail!("campaign chapter {chapter} has no quests");
            }
        } else if chapter_paths
            .get(&chapter)
            .is_none_or(|paths| paths.len() != 4)
        {
            bail!("campaign chapter {chapter} must have quests for all four paths");
        }
    }
    for path in PATHS {
        let jobs = quests
            .quests
            .iter()
            .filter(|quest| quest.category == "job" && quest.path.as_deref() == Some(path))
            .count();
        if jobs < MIN_JOBS_PER_PATH {
            bail!("path `{path}` has {jobs} jobs, minimum {MIN_JOBS_PER_PATH}");
        }
    }
    for contact in REQUIRED_CONTACTS {
        let milestones = contact_milestones.get(contact).cloned().unwrap_or_default();
        for milestone in 0..=5_u8 {
            if !milestones.contains(&milestone) {
                bail!("contact `{contact}` is missing questline milestone {milestone}");
            }
        }
    }
    for (path_id, capstone_id) in capstones {
        let capstone = quests
            .quests
            .iter()
            .find(|quest| quest.id == *capstone_id)
            .ok_or_else(|| {
                anyhow::anyhow!("path `{path_id}` capstone `{capstone_id}` does not exist")
            })?;
        if capstone.path.as_deref() != Some(path_id.as_str()) || capstone.chapter != Some(16) {
            bail!("path `{path_id}` capstone must be a chapter-16 quest of that path");
        }
    }
    Ok(())
}

pub(super) fn validate_campaign_meta(
    campaign: &crate::content::quests::CampaignMeta,
) -> Result<()> {
    if campaign.id != "vault_files" {
        bail!("campaign id must be `vault_files`");
    }
    if campaign.acts.len() != 4 {
        bail!("campaign must define four acts");
    }
    let mut chapter_numbers = BTreeSet::new();
    for (act_index, act) in campaign.acts.iter().enumerate() {
        let expected_act = u8::try_from(act_index)
            .with_context(|| format!("act index {act_index} out of range"))?
            + 1;
        if act.number != expected_act {
            bail!("campaign act {} out of order", act.number);
        }
        check_text(&act.title, "act title", 60)?;
        for chapter in &act.chapters {
            check_text(&chapter.title, "chapter title", 60)?;
            check_text(&chapter.summary, "chapter summary", 240)?;
            if !chapter_numbers.insert(chapter.number) || chapter.number > 16 {
                bail!("campaign chapter {} invalid or duplicated", chapter.number);
            }
            if chapter.number >= 13 && chapter.path_titles.len() != 4 {
                bail!("chapter {} must carry four path titles", chapter.number);
            }
            if chapter.number <= 12 && !chapter.path_titles.is_empty() {
                bail!(
                    "shared chapter {} must not carry path titles",
                    chapter.number
                );
            }
            for path in chapter.path_titles.keys() {
                if !PATHS.contains(&path.as_str()) {
                    bail!(
                        "chapter {} path title for unknown path `{path}`",
                        chapter.number
                    );
                }
            }
        }
    }
    if chapter_numbers.len() != 16 {
        bail!("campaign must define chapters 1..=16 exactly");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check_minimums;
    use crate::content::validate::{
        MIN_ARMORY, MIN_CAMPAIGN_CHOICES, MIN_CAMPAIGN_QUESTS, MIN_CONTACT_QUESTS, MIN_DAILY,
        MIN_LEGACY, MIN_TOTAL_QUESTS, MIN_WEEKLY, QuestCounts,
    };

    #[test]
    fn minimum_counts_enforce_documented_floors() {
        let mut counts = QuestCounts {
            total: 0,
            campaign: 0,
            contact: 0,
            weekly: 0,
            daily: 0,
            job: 0,
            armory: 0,
            legacy: 0,
        };
        assert!(
            check_minimums(&counts, 0)
                .unwrap_err()
                .to_string()
                .contains("total quest definitions 0 below minimum")
        );
        counts.total = MIN_TOTAL_QUESTS;
        counts.campaign = MIN_CAMPAIGN_QUESTS;
        counts.contact = MIN_CONTACT_QUESTS;
        counts.weekly = MIN_WEEKLY;
        counts.daily = MIN_DAILY;
        counts.armory = MIN_ARMORY;
        counts.legacy = MIN_LEGACY;
        assert!(
            check_minimums(&counts, 0)
                .unwrap_err()
                .to_string()
                .contains("branching choices")
        );
        assert!(check_minimums(&counts, MIN_CAMPAIGN_CHOICES).is_ok());
    }
}
