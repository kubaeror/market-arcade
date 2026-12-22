//! Scheduled world-event validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::WORLD_EVENT_KINDS;
use crate::content::events::Events;

use super::super::common::{is_safe_id, unique_ids};
use super::shared::{check_channels, check_event_text, check_param_keys};

pub(super) fn check_world_events(events: &Events) -> Result<BTreeSet<String>> {
    let world_kinds = unique_ids(
        events.world_events.iter().map(|event| event.kind.as_str()),
        "world event kind",
    )?;
    for kind in WORLD_EVENT_KINDS {
        if !world_kinds.contains(kind) {
            bail!("missing scheduled world event kind `{kind}`");
        }
    }
    for event in &events.world_events {
        check_event_text(&event.name, &event.description, "world event")?;
        if !is_safe_id(&event.id) {
            bail!("world event id `{}` is not safe", event.id);
        }
        if event.duration_ms == 0 {
            bail!("world event `{}` duration_ms must be positive", event.id);
        }
        check_channels(&event.channels, "world event")?;
        check_param_keys(&event.params, &event.id)?;
    }
    Ok(world_kinds)
}
