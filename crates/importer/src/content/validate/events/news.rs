//! Newsroom channels, wire/headline templates, Gazette sections and
//! placeholder vocabulary validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::NEWS_CHANNELS;
use crate::content::events::Events;

use super::super::common::{MAX_HEADLINE_LEN, MAX_TEMPLATE_LEN, check_text, unique_ids};
use super::shared::{HEADLINE_SECTIONS, WIRE_TRIGGERS};

pub(super) fn check_news(events: &Events, event_kinds: &BTreeSet<String>) -> Result<()> {
    let channel_ids = unique_ids(
        events
            .news
            .channels
            .iter()
            .map(|channel| channel.id.as_str()),
        "news channel",
    )?;
    for channel in NEWS_CHANNELS {
        if !channel_ids.contains(channel) {
            bail!("missing news channel `{channel}`");
        }
    }
    for channel in &events.news.channels {
        check_text(&channel.name, "news channel name", 60)?;
        check_text(&channel.cadence, "news channel cadence", 24)?;
        check_text(&channel.tone, "news channel tone", 24)?;
    }
    for template in &events.news.wire_templates {
        if !channel_ids.contains(&template.channel) {
            bail!(
                "wire template `{}` references unknown channel `{}`",
                template.id,
                template.channel
            );
        }
        let trigger = template.trigger.as_str();
        if !WIRE_TRIGGERS.contains(&trigger) && !event_kinds.contains(trigger) {
            bail!(
                "wire template `{}` has unknown trigger `{trigger}`",
                template.id
            );
        }
        check_text(&template.template, "wire template", MAX_TEMPLATE_LEN)?;
    }
    for template in &events.news.headline_templates {
        if !HEADLINE_SECTIONS.contains(&template.section.as_str()) {
            bail!(
                "headline template `{}` has unknown section `{}`",
                template.id,
                template.section
            );
        }
        check_text(&template.template, "headline template", MAX_HEADLINE_LEN)?;
    }
    if events.news.gazette_sections.len() < 6 {
        bail!("the Gazette must define at least six sections");
    }
    for section in &events.news.gazette_sections {
        check_text(&section.name, "gazette section name", 60)?;
        check_text(&section.description, "gazette section description", 240)?;
    }
    for (placeholder, note) in &events.news.placeholder_vocabulary {
        if !placeholder.starts_with('{') || !placeholder.ends_with('}') {
            bail!("placeholder key `{placeholder}` must use curly-brace syntax");
        }
        check_text(note, "placeholder note", 160)?;
    }
    Ok(())
}
