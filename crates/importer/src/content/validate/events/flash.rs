//! Flash-event validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::FLASH_EVENT_KINDS;
use crate::content::REGIMES;
use crate::content::events::Events;

use super::super::common::unique_ids;
use super::shared::{check_channels, check_event_text, check_param_keys};

pub(super) fn check_flash_events(
    events: &Events,
    event_kinds: BTreeSet<String>,
) -> Result<BTreeSet<String>> {
    let flash_kinds = unique_ids(
        events.flash_events.iter().map(|event| event.kind.as_str()),
        "flash event kind",
    )?;
    for kind in FLASH_EVENT_KINDS {
        if !flash_kinds.contains(kind) {
            bail!("missing flash event kind `{kind}`");
        }
    }
    for event in &events.flash_events {
        check_event_text(&event.name, &event.description, "flash event")?;
        if event.weight_bps == 0 {
            bail!("flash event `{}` must have a positive weight", event.kind);
        }
        if event.cooldown_ms == 0 {
            bail!("flash event `{}` must have a positive cooldown", event.kind);
        }
        if event.duration_range_ms.len() != 2
            || event.duration_range_ms[0] == 0
            || event.duration_range_ms[0] >= event.duration_range_ms[1]
        {
            bail!(
                "flash event `{}` duration range must be [positive min, larger max]",
                event.kind
            );
        }
        for regime in &event.favored_regimes {
            if !REGIMES.contains(&regime.as_str()) {
                bail!("flash event `{}` has unknown regime `{regime}`", event.kind);
            }
        }
        check_channels(&event.channels, "flash event")?;
        check_param_keys(&event.params, &event.id)?;
    }
    Ok(event_kinds.into_iter().chain(flash_kinds).collect())
}
