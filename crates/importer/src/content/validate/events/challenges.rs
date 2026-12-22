//! Rival challenge metadata, objective and reward validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::OBJECTIVE_KINDS;
use crate::content::events::Events;
use crate::model::Catalog;

use super::super::common::check_text;

pub(super) fn check_challenges(
    catalog: &Catalog,
    events: &Events,
    contact_ids: &BTreeSet<String>,
    title_ids: &BTreeSet<String>,
) -> Result<()> {
    for challenge in &events.rival_challenges {
        check_text(&challenge.name, "challenge name", 80)?;
        check_text(&challenge.description, "challenge description", 240)?;
        if !OBJECTIVE_KINDS.contains(&challenge.objective.kind.as_str()) {
            bail!(
                "challenge `{}` has unknown objective kind `{}`",
                challenge.id,
                challenge.objective.kind
            );
        }
        if let Some(category) = &challenge.objective.category
            && category != "any"
            && !catalog.categories.iter().any(|c| c.id == *category)
        {
            bail!(
                "challenge `{}` references unknown category `{category}` (use a catalog category id or \"any\")",
                challenge.id
            );
        }
        if challenge.sponsor != "house" && !contact_ids.contains(&challenge.sponsor) {
            bail!(
                "challenge `{}` has unknown sponsor `{}`",
                challenge.id,
                challenge.sponsor
            );
        }
        for reward in &challenge.rewards {
            match reward.kind.as_str() {
                "cash" => {
                    let wallet_ok = reward
                        .wallet
                        .as_deref()
                        .is_some_and(|wallet| wallet == "market" || wallet == "vault");
                    if !wallet_ok {
                        bail!(
                            "challenge `{}` cash reward needs a valid wallet",
                            challenge.id
                        );
                    }
                    if reward.amount_cents.is_none_or(|amount| amount <= 0) {
                        bail!(
                            "challenge `{}` cash reward amount must be positive",
                            challenge.id
                        );
                    }
                }
                "title" => {
                    let title_ok = reward
                        .title_id
                        .as_deref()
                        .is_some_and(|id| title_ids.contains(id));
                    if !title_ok {
                        bail!("challenge `{}` references missing title", challenge.id);
                    }
                }
                _ => bail!("challenge `{}` has unknown reward kind", challenge.id),
            }
            if let Some(note) = &reward.note {
                check_text(note, "challenge reward note", 160)?;
            }
        }
    }
    Ok(())
}
