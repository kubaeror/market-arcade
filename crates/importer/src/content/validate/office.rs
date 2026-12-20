//! Validation for `data/content/office.json`.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::office::Office;
use crate::content::{ContentEnvelope, PATHS};

use super::common::{check_envelope, check_text, is_hex_color, is_safe_id, unique_ids};
use super::events::EventsContext;

const UNLOCK_KINDS: [&str; 7] = [
    "default",
    "path",
    "achievement",
    "division",
    "award",
    "campaign_chapter",
    "contact_trust",
];
const FURNITURE_SLOTS: [&str; 6] = ["desk", "chair", "shelf", "rug", "window", "lighting"];
const DECOR_SLOTS: [&str; 3] = ["wall", "floor", "display"];
const DIVISIONS: [&str; 6] = [
    "bronze",
    "silver",
    "gold",
    "platinum",
    "diamond",
    "vault_elite",
];

/// Validates the office payload against paths, titles and contacts.
pub(crate) fn validate(
    envelope: &ContentEnvelope<Office>,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<()> {
    check_envelope(envelope, "office.json")?;
    let office = &envelope.payload;
    check_text(&office.note, "office.note", 400)?;
    if office.economic_effect != "none" {
        bail!("office.economic_effect must be `none` (pure cosmetic)");
    }
    if office.slots.display != 12 || office.slots.wall != 4 || office.slots.desk_floor != 4 {
        bail!("office slots must be 12 display, 4 wall, 4 desk/floor");
    }
    let theme_ids = check_themes(office, contact_ids, events)?;
    let item_ids = check_items(office, contact_ids, events)?;
    check_defaults(office, &theme_ids, &item_ids)?;
    for template in &office.guestbook.comment_templates {
        check_text(&template.template, "guestbook template", 160)?;
        check_text(&template.tone, "guestbook tone", 24)?;
    }
    Ok(())
}

fn check_themes(
    office: &Office,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<BTreeSet<String>> {
    if office.themes.len() < 6 {
        bail!("office must define at least six themes");
    }
    let theme_ids = unique_ids(office.themes.iter().map(|theme| theme.id.as_str()), "theme")?;
    for theme in &office.themes {
        check_text(&theme.name, "theme name", 60)?;
        check_text(&theme.description, "theme description", 240)?;
        if !is_hex_color(&theme.wall.primary) || !is_hex_color(&theme.wall.accent) {
            bail!("theme `{}` wall colors must be #rrggbb", theme.id);
        }
        if !is_hex_color(&theme.floor.color) {
            bail!("theme `{}` floor color must be #rrggbb", theme.id);
        }
        check_text(&theme.wall.style, "wall style", 24)?;
        check_text(&theme.floor.style, "floor style", 24)?;
        validate_unlock(&theme.unlocked_by, contact_ids, events, &theme.id)?;
    }
    Ok(theme_ids)
}

fn check_items(
    office: &Office,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<BTreeSet<String>> {
    let item_ids = unique_ids(
        office
            .furniture
            .iter()
            .chain(office.decor.iter())
            .map(|item| item.id.as_str()),
        "office item",
    )?;
    for item in &office.furniture {
        check_text(&item.name, "furniture name", 60)?;
        check_text(&item.description, "furniture description", 240)?;
        if !FURNITURE_SLOTS.contains(&item.slot.as_str()) {
            bail!("furniture `{}` has unknown slot `{}`", item.id, item.slot);
        }
        if !is_hex_color(&item.color) {
            bail!("furniture `{}` color must be #rrggbb", item.id);
        }
        validate_unlock(&item.unlocked_by, contact_ids, events, &item.id)?;
    }
    for item in &office.decor {
        check_text(&item.name, "decor name", 60)?;
        check_text(&item.description, "decor description", 240)?;
        if !DECOR_SLOTS.contains(&item.slot.as_str()) {
            bail!("decor `{}` has unknown slot `{}`", item.id, item.slot);
        }
        if !is_hex_color(&item.color) {
            bail!("decor `{}` color must be #rrggbb", item.id);
        }
        validate_unlock(&item.unlocked_by, contact_ids, events, &item.id)?;
    }
    Ok(item_ids)
}

fn check_defaults(
    office: &Office,
    theme_ids: &BTreeSet<String>,
    item_ids: &BTreeSet<String>,
) -> Result<()> {
    if !theme_ids.contains(&office.default_office.theme) {
        bail!(
            "default office references missing theme `{}`",
            office.default_office.theme
        );
    }
    for default_id in office
        .default_office
        .furniture
        .iter()
        .chain(office.default_office.decor.iter())
    {
        if !item_ids.contains(default_id) {
            bail!("default office references missing item `{default_id}`");
        }
    }
    Ok(())
}

fn validate_unlock(
    rule: &crate::content::office::UnlockRule,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
    owner: &str,
) -> Result<()> {
    if !UNLOCK_KINDS.contains(&rule.kind.as_str()) {
        bail!("`{owner}` unlock rule has unknown kind `{}`", rule.kind);
    }
    check_text(&rule.description, "unlock description", 160)?;
    if !is_safe_id(owner) {
        bail!("office item id `{owner}` is not safe");
    }
    match rule.kind.as_str() {
        "path" => {
            let reference = unlock_reference(owner, rule)?;
            if !PATHS.contains(&reference) {
                bail!("`{owner}` references unknown path `{reference}`");
            }
        }
        "achievement" | "award" => {
            let reference = unlock_reference(owner, rule)?;
            if !events.title_ids.contains(reference) {
                bail!("`{owner}` references missing title `{reference}`");
            }
        }
        "division" => {
            let reference = unlock_reference(owner, rule)?;
            if !DIVISIONS.contains(&reference) {
                bail!("`{owner}` references unknown division `{reference}`");
            }
        }
        "campaign_chapter" => {
            let reference = unlock_reference(owner, rule)?;
            let chapter = reference.parse::<u8>().ok().unwrap_or(0);
            if !(1..=16).contains(&chapter) {
                bail!("`{owner}` references invalid chapter `{reference}`");
            }
        }
        "contact_trust" => {
            let reference = unlock_reference(owner, rule)?;
            let (contact, level) = reference.split_once(':').ok_or_else(|| {
                anyhow::anyhow!("`{owner}` contact_trust reference must be `contact:level`")
            })?;
            if !contact_ids.contains(contact) {
                bail!("`{owner}` references unknown contact `{contact}`");
            }
            if level
                .parse::<u8>()
                .ok()
                .is_none_or(|l| !(1..=5).contains(&l))
            {
                bail!("`{owner}` contact trust level out of range");
            }
        }
        _ => {}
    }
    Ok(())
}

fn unlock_reference<'a>(
    owner: &str,
    rule: &'a crate::content::office::UnlockRule,
) -> Result<&'a str> {
    rule.reference
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("`{owner}` {} unlock needs a reference", rule.kind))
}
