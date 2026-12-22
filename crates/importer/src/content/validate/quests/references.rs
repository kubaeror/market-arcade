//! Cross-quest reference validation for prerequisites, filters, choices,
//! reward references and contact questlines.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::quests::Quest;
use crate::model::Catalog;

use super::super::events::EventsContext;
use super::objectives::validate_filters;
use super::rewards::validate_reward_refs;

pub(super) fn validate_quest_refs(
    catalog: &Catalog,
    quest: &Quest,
    quest_ids: &BTreeSet<String>,
    flag_ids: &BTreeSet<String>,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<()> {
    for prerequisite in &quest.prerequisites.quests {
        if !quest_ids.contains(prerequisite) {
            bail!(
                "quest `{}` prerequisite quest `{prerequisite}` does not exist",
                quest.id
            );
        }
    }
    for flag in &quest.prerequisites.flags {
        if !flag_ids.contains(flag) {
            bail!(
                "quest `{}` prerequisite flag `{flag}` is not declared",
                quest.id
            );
        }
    }
    for trust in &quest.prerequisites.trust {
        if !contact_ids.contains(&trust.contact) {
            bail!("quest `{}` trust prerequisite contact unknown", quest.id);
        }
        if trust.min_level == 0 || trust.min_level > 5 {
            bail!("quest `{}` trust prerequisite level out of range", quest.id);
        }
    }
    for objective in quest
        .objectives
        .iter()
        .chain(quest.optional_objectives.iter())
    {
        if let Some(filters) = &objective.filters {
            validate_filters(
                catalog,
                filters,
                &objective.kind,
                contact_ids,
                events,
                &quest.id,
            )?;
        }
    }
    for choice in &quest.choices {
        for effect in &choice.effects {
            if let Some(contact) = effect
                .contact
                .as_deref()
                .filter(|contact| !contact_ids.contains(*contact))
            {
                bail!(
                    "quest `{}` choice references unknown contact `{contact}`",
                    quest.id
                );
            }
            if let Some(flag) = effect
                .flag
                .as_deref()
                .filter(|flag| !flag_ids.contains(*flag))
            {
                bail!("quest `{}` choice sets undeclared flag `{flag}`", quest.id);
            }
            if let Some(reward) = &effect.reward {
                validate_reward_refs(catalog, reward, contact_ids, events, &quest.id)?;
            }
        }
    }
    if let Some(contact) = quest
        .contact_questline
        .as_deref()
        .filter(|contact| !contact_ids.contains(*contact))
    {
        bail!(
            "quest `{}` contact questline for unknown contact `{contact}`",
            quest.id
        );
    }
    for reward in &quest.rewards {
        validate_reward_refs(catalog, reward, contact_ids, events, &quest.id)?;
    }
    Ok(())
}
