//! Rumor topic, credibility and event-reference validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::events::Events;

use super::super::common::{MAX_HEADLINE_LEN, check_text};
use super::shared::{CREDIBILITY_TIERS, RUMOR_TOPICS};

pub(super) fn check_rumors(events: &Events, event_kinds: &BTreeSet<String>) -> Result<()> {
    for rumor in &events.rumors {
        if !RUMOR_TOPICS.contains(&rumor.topic.as_str()) {
            bail!("rumor `{}` has unknown topic `{}`", rumor.id, rumor.topic);
        }
        check_text(&rumor.description, "rumor description", 240)?;
        for tier in &rumor.credibility_tiers {
            if !CREDIBILITY_TIERS.contains(&tier.tier.as_str()) {
                bail!("rumor `{}` has unknown credibility tier", rumor.id);
            }
        }
        if !event_kinds.contains(&rumor.confirm_event) || !event_kinds.contains(&rumor.deny_event) {
            bail!(
                "rumor `{}` confirm/deny events must be known flash event kinds",
                rumor.id
            );
        }
        for template in &rumor.headline_templates {
            check_text(template, "rumor headline template", MAX_HEADLINE_LEN)?;
        }
    }
    Ok(())
}
