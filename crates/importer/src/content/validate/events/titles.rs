//! Title metadata and vocabulary validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::events::Events;

use super::super::common::{check_text, unique_ids};
use super::shared::TITLE_KINDS;

pub(super) fn check_titles(events: &Events) -> Result<BTreeSet<String>> {
    let title_ids = unique_ids(events.titles.iter().map(|title| title.id.as_str()), "title")?;
    for title in &events.titles {
        check_text(&title.name, "title name", 80)?;
        check_text(&title.description, "title description", 240)?;
        check_text(&title.condition_hint, "title condition hint", 240)?;
        check_text(&title.reward_text, "title reward text", 200)?;
        if !TITLE_KINDS.contains(&title.kind.as_str()) {
            bail!("title `{}` has unknown kind `{}`", title.id, title.kind);
        }
    }
    Ok(title_ids)
}
