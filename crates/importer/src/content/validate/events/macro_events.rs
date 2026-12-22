//! Macro-event validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::MACRO_EVENT_KINDS;
use crate::content::events::Events;

use super::super::common::unique_ids;
use super::shared::{check_channels, check_event_text, check_param_keys};

pub(super) fn check_macro_events(
    events: &Events,
    event_kinds: BTreeSet<String>,
) -> Result<BTreeSet<String>> {
    let macro_kinds = unique_ids(
        events.macro_events.iter().map(|event| event.kind.as_str()),
        "macro event kind",
    )?;
    for kind in MACRO_EVENT_KINDS {
        if !macro_kinds.contains(kind) {
            bail!("missing macro event kind `{kind}`");
        }
    }
    for event in &events.macro_events {
        check_event_text(&event.name, &event.description, "macro event")?;
        if event.duration_range_ms.len() != 2
            || event.duration_range_ms[0] == 0
            || event.duration_range_ms[0] >= event.duration_range_ms[1]
        {
            bail!(
                "macro event `{}` duration range must be [positive min, larger max]",
                event.kind
            );
        }
        check_channels(&event.channels, "macro event")?;
        check_param_keys(&event.params, &event.id)?;
    }
    Ok(event_kinds.into_iter().chain(macro_kinds).collect())
}
