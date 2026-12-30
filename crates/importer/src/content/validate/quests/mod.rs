//! Validation for `data/content/quests.json`.
//!
//! Rule groups live in focused submodules: campaign/path/coverage context in
//! [`shared`], quest structure and scope in [`structure`], objectives and
//! filters in [`objectives`], reward shape/references in [`rewards`], loot
//! specs in [`loot`], branching choices in [`choices`], and cross-quest
//! references in [`references`].

mod choices;
mod loot;
mod objectives;
mod references;
mod rewards;
mod shared;
mod structure;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;

use crate::content::ContentEnvelope;
use crate::content::quests::Quests;
use crate::model::Catalog;

use super::QuestCounts;
use super::common::{check_envelope, check_text, unique_ids};
use super::events::EventsContext;
use references::validate_quest_refs;
use shared::{check_coverage, check_flags, check_minimums, check_paths, validate_campaign_meta};
use structure::validate_quest_structure;

pub use loot::validate_loot_value_bounds;
pub(crate) use shared::QuestContext;

/// Validates the quests payload against the catalog, contacts and events.
pub(crate) fn validate(
    catalog: &Catalog,
    envelope: &ContentEnvelope<Quests>,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<QuestContext> {
    check_envelope(envelope, "quests.json")?;
    let quests = &envelope.payload;
    check_text(&quests.campaign.title, "campaign title", 120)?;
    check_text(&quests.campaign.description, "campaign description", 320)?;
    validate_campaign_meta(&quests.campaign)?;
    let capstones = check_paths(quests, contact_ids, events)?;
    let flag_ids = check_flags(quests)?;
    let quest_ids = unique_ids(quests.quests.iter().map(|quest| quest.id.as_str()), "quest")?;
    let mut counts = QuestCounts {
        total: quests.quests.len(),
        campaign: 0,
        contact: 0,
        weekly: 0,
        daily: 0,
        job: 0,
        armory: 0,
        legacy: 0,
    };
    let mut campaign_choices = 0_usize;
    let mut chapter_paths: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();
    let mut contact_milestones: BTreeMap<String, BTreeSet<u8>> = BTreeMap::new();
    for quest in &quests.quests {
        validate_quest_structure(quest)?;
        *match quest.category.as_str() {
            "campaign" => &mut counts.campaign,
            "contact" => &mut counts.contact,
            "weekly" => &mut counts.weekly,
            "daily" => &mut counts.daily,
            "job" => &mut counts.job,
            "armory" => &mut counts.armory,
            "legacy" => &mut counts.legacy,
            _ => unreachable!("category vocabulary checked in validate_quest_structure"),
        } += 1;
        if quest.category == "campaign" && quest.choices.len() >= 2 {
            campaign_choices += 1;
        }
        if quest.category == "campaign" {
            let chapter = quest.chapter.expect("campaign chapter checked");
            if let Some(path) = &quest.path {
                chapter_paths
                    .entry(chapter)
                    .or_default()
                    .insert(path.clone());
            }
        }
        validate_quest_refs(catalog, quest, &quest_ids, &flag_ids, contact_ids, events)?;
        if let Some((contact, milestone)) = quest.contact_questline.as_deref().zip(quest.milestone)
        {
            contact_milestones
                .entry(contact.to_owned())
                .or_default()
                .insert(milestone);
        }
    }
    check_minimums(&counts, campaign_choices)?;
    check_coverage(quests, &chapter_paths, &contact_milestones, &capstones)?;
    Ok(QuestContext {
        counts,
        campaign_quests_with_choices: campaign_choices,
    })
}
