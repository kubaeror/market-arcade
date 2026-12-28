//! Validation for `data/content/events.json`.
//!
//! Rule groups live in focused submodules: event-kind families in [`world`],
//! [`flash`] and [`macro_events`], promo/boom templates in [`boom`], news and
//! rumors in [`news`]/[`rumors`], titles/predictions/challenges in their own
//! modules, and shared vocabulary helpers in [`shared`].

mod boom;
mod challenges;
mod flash;
mod macro_events;
mod market_events;
mod news;
mod predictions;
mod rumors;
mod shared;
mod titles;
mod world;

use std::collections::BTreeSet;

use anyhow::Result;

use crate::content::ContentEnvelope;
use crate::content::config::Config;
use crate::content::events::Events;
use crate::model::Catalog;

use super::common::{check_envelope, check_text};
use boom::{check_boom_events, check_promo_campaigns};
use challenges::check_challenges;
use flash::check_flash_events;
use macro_events::check_macro_events;
use market_events::check_market_events;
use news::check_news;
use predictions::check_predictions;
use rumors::check_rumors;
use titles::check_titles;
use world::check_world_events;

/// Context shared with the other domain validators.
#[derive(Debug, Clone)]
pub(crate) struct EventsContext {
    pub title_ids: BTreeSet<String>,
    pub event_kinds: BTreeSet<String>,
}

/// Validates the events payload and returns title/event-kind contexts.
pub(crate) fn validate(
    catalog: &Catalog,
    envelope: &ContentEnvelope<Events>,
    contact_ids: &BTreeSet<String>,
    config: &Config,
) -> Result<EventsContext> {
    check_envelope(envelope, "events.json")?;
    let events = &envelope.payload;
    check_text(&events.note, "events.note", 500)?;
    let event_kinds = check_world_events(events)?;
    let event_kinds = check_flash_events(events, event_kinds)?;
    let event_kinds = check_macro_events(events, event_kinds)?;
    check_promo_campaigns(catalog, events, config)?;
    check_boom_events(catalog, events, config)?;
    check_news(events, &event_kinds)?;
    check_rumors(events, &event_kinds)?;
    let title_ids = check_titles(events)?;
    check_predictions(events)?;
    check_market_events(catalog, events, config)?;
    check_challenges(catalog, events, contact_ids, &title_ids)?;
    Ok(EventsContext {
        title_ids,
        event_kinds,
    })
}
