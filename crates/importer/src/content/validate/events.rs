//! Validation for `data/content/events.json`.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::config::Config;
use crate::content::events::Events;
use crate::content::{
    BOOM_EVENT_KINDS, ContentEnvelope, FLASH_EVENT_KINDS, MACRO_EVENT_KINDS, NEWS_CHANNELS,
    OBJECTIVE_KINDS, PROMO_CAMPAIGN_KINDS, REGIMES, WORLD_EVENT_KINDS,
};
use crate::model::Catalog;

use super::common::{
    MAX_HEADLINE_LEN, MAX_TEMPLATE_LEN, check_envelope, check_text, is_safe_id, unique_ids,
};

/// Context shared with the other domain validators.
#[derive(Debug, Clone)]
pub(crate) struct EventsContext {
    pub title_ids: BTreeSet<String>,
    pub event_kinds: BTreeSet<String>,
}

const CHANNELS: [&str; 6] = [
    "supply",
    "demand",
    "attention",
    "capital",
    "volatility",
    "info",
];
const WIRE_TRIGGERS: [&str; 10] = [
    "container_open",
    "container_open_batch",
    "armory_pass",
    "armory_redeem",
    "armory_rotation",
    "lot_sold",
    "big_print",
    "market_comment",
    "firm_bankrupt",
    "record_break",
];
const HEADLINE_SECTIONS: [&str; 6] = [
    "movers",
    "whale_watch",
    "calendar",
    "rumor_mill",
    "in_the_vault",
    "market_pulse",
];
const RUMOR_TOPICS: [&str; 6] = [
    "new_collection",
    "case_discontinued",
    "balance_change",
    "armory_rotation",
    "price_target",
    "whale_move",
];
const CREDIBILITY_TIERS: [&str; 4] = ["unverified", "low", "medium", "high"];
const TITLE_KINDS: [&str; 7] = [
    "achievement",
    "path_title",
    "campaign",
    "league",
    "legacy",
    "award",
    "certificate",
];
const RESOLVE_KINDS: [&str; 9] = [
    "category_intake_state",
    "reference_price_above",
    "market_mid_above",
    "event_resolved",
    "league_rank_top",
    "armory_rotation_contains",
    "intake_reopen_before",
    "profile_upper_half",
    "regime_equals",
];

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
    check_challenges(catalog, events, contact_ids, &title_ids)?;
    Ok(EventsContext {
        title_ids,
        event_kinds,
    })
}

fn check_world_events(events: &Events) -> Result<BTreeSet<String>> {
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

fn check_flash_events(events: &Events, event_kinds: BTreeSet<String>) -> Result<BTreeSet<String>> {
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

fn check_macro_events(events: &Events, event_kinds: BTreeSet<String>) -> Result<BTreeSet<String>> {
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

#[allow(clippy::too_many_lines)]
fn check_promo_campaigns(catalog: &Catalog, events: &Events, config: &Config) -> Result<()> {
    unique_ids(
        events.promo_campaigns.iter().map(|c| c.id.as_str()),
        "promo campaign id",
    )?;
    let kinds = unique_ids(
        events.promo_campaigns.iter().map(|c| c.kind.as_str()),
        "promo campaign kind",
    )?;
    if events.promo_campaigns.len() < 6 {
        bail!("events must define at least six promo campaign templates");
    }
    for kind in PROMO_CAMPAIGN_KINDS {
        if !kinds.contains(kind) {
            bail!("missing promo campaign kind `{kind}`");
        }
    }
    let collection_ids: BTreeSet<&str> =
        catalog.collections.iter().map(|c| c.id.as_str()).collect();
    let category_ids: BTreeSet<&str> = catalog.categories.iter().map(|c| c.id.as_str()).collect();
    for campaign in &events.promo_campaigns {
        if !is_safe_id(&campaign.id) || !is_safe_id(&campaign.kind) {
            bail!("promo campaign id/kind must be safe ids");
        }
        check_text(&campaign.title, "promo campaign title", 80)?;
        check_text(&campaign.subtitle, "promo campaign subtitle", 200)?;
        check_text(&campaign.eyebrow, "promo campaign eyebrow", 40)?;
        check_text(&campaign.badge, "promo campaign badge", 40)?;
        check_text(&campaign.cta_label, "promo campaign cta_label", 40)?;
        check_text(&campaign.theme, "promo campaign theme", 40)?;
        check_text(&campaign.banner_art, "promo campaign banner_art", 120)?;
        if !campaign.accent.starts_with('#') || campaign.accent.len() != 7 {
            bail!("promo campaign `{}` accent must be #rrggbb", campaign.id);
        }
        if !campaign.gradient.starts_with("linear-gradient(") {
            bail!(
                "promo campaign `{}` gradient must be a linear-gradient token",
                campaign.id
            );
        }
        for category in &campaign.categories {
            if !category_ids.contains(category.as_str()) {
                bail!(
                    "promo campaign `{}` references unknown category `{category}`",
                    campaign.id
                );
            }
        }
        for collection in &campaign.collections {
            if !collection_ids.contains(collection.as_str()) {
                bail!(
                    "promo campaign `{}` references unknown collection `{collection}`",
                    campaign.id
                );
            }
        }
        if campaign.max_price_cents.is_some_and(|price| price <= 0)
            || campaign.min_price_cents.is_some_and(|price| price <= 0)
        {
            bail!(
                "promo campaign `{}` price bounds must be positive",
                campaign.id
            );
        }
        if let (Some(min), Some(max)) = (campaign.min_price_cents, campaign.max_price_cents)
            && min > max
        {
            bail!(
                "promo campaign `{}` min_price_cents must be <= max_price_cents",
                campaign.id
            );
        }
        check_range(
            &campaign.discount_range_bps,
            9_500,
            "discount_range_bps",
            &campaign.id,
        )?;
        if campaign.discount_range_bps.first().copied().unwrap_or(0) == 0 {
            bail!("promo campaign `{}` discount must be positive", campaign.id);
        }
        check_range(
            &campaign.duration_range_ms,
            u64::MAX,
            "duration_range_ms",
            &campaign.id,
        )?;
        check_range(
            &campaign.featured_skus_range,
            24,
            "featured_skus_range",
            &campaign.id,
        )?;
        let discounts = [
            campaign.discount_range_bps[0].max(config.promos.min_discount_bps),
            campaign.discount_range_bps[1].min(config.promos.max_discount_bps),
        ];
        if discounts[0] > discounts[1] {
            bail!(
                "promo campaign `{}` discount_range_bps does not intersect promos config min/max",
                campaign.id
            );
        }
        let durations = [
            campaign.duration_range_ms[0].max(config.promos.campaign_duration_range_ms[0]),
            campaign.duration_range_ms[1].min(config.promos.campaign_duration_range_ms[1]),
        ];
        if durations[0] > durations[1] {
            bail!(
                "promo campaign `{}` duration_range_ms does not intersect campaign config range",
                campaign.id
            );
        }
        let featured = [
            campaign.featured_skus_range[0].max(config.promos.featured_skus_range[0]),
            campaign.featured_skus_range[1].min(config.promos.featured_skus_range[1]),
        ];
        if featured[0] > featured[1] {
            bail!(
                "promo campaign `{}` featured_skus_range does not intersect promos config range",
                campaign.id
            );
        }
        if campaign.weight_bps == 0 {
            bail!("promo campaign `{}` weight must be positive", campaign.id);
        }
        if !matches!(
            campaign.sort.as_str(),
            "discount" | "price_asc" | "price_desc" | "demand" | "name"
        ) {
            bail!(
                "promo campaign `{}` has unknown sort `{}`",
                campaign.id,
                campaign.sort
            );
        }
        for boom_kind in &campaign.boom_kinds {
            if !BOOM_EVENT_KINDS.contains(&boom_kind.as_str()) {
                bail!(
                    "promo campaign `{}` references unknown boom kind `{boom_kind}`",
                    campaign.id
                );
            }
        }
    }
    Ok(())
}

fn check_boom_events(catalog: &Catalog, events: &Events, config: &Config) -> Result<()> {
    unique_ids(
        events.boom_events.iter().map(|b| b.id.as_str()),
        "boom event id",
    )?;
    let kinds = unique_ids(
        events.boom_events.iter().map(|b| b.kind.as_str()),
        "boom event kind",
    )?;
    for kind in BOOM_EVENT_KINDS {
        if !kinds.contains(kind) {
            bail!("missing boom event kind `{kind}`");
        }
    }
    let campaign_ids: BTreeSet<&str> = events
        .promo_campaigns
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    let collection_ids: BTreeSet<&str> =
        catalog.collections.iter().map(|c| c.id.as_str()).collect();
    let category_ids: BTreeSet<&str> = catalog.categories.iter().map(|c| c.id.as_str()).collect();
    let mut saw_boom = false;
    let mut saw_bust = false;
    for boom in &events.boom_events {
        if !is_safe_id(&boom.id) || !is_safe_id(&boom.kind) {
            bail!("boom event id/kind must be safe ids");
        }
        check_event_text(&boom.name, &boom.description, "boom event")?;
        if !matches!(boom.target_mode.as_str(), "category" | "collection") {
            bail!("boom event `{}` has unknown target_mode", boom.id);
        }
        if boom.reference_rise_bps == 0 || boom.demand_rise_bps == 0 {
            bail!("boom event `{}` must move reference and demand", boom.id);
        }
        if boom.weight_bps == 0 || boom.cooldown_ms == 0 {
            bail!(
                "boom event `{}` needs positive weight and cooldown",
                boom.id
            );
        }
        check_range(
            &boom.duration_range_ms,
            u64::MAX,
            "duration_range_ms",
            &boom.id,
        )?;
        let boom_durations = [
            boom.duration_range_ms[0].max(config.booms.duration_range_ms[0]),
            boom.duration_range_ms[1].min(config.booms.duration_range_ms[1]),
        ];
        if boom_durations[0] > boom_durations[1] {
            bail!(
                "boom event `{}` duration_range_ms does not intersect booms config range",
                boom.id
            );
        }
        for category in &boom.categories {
            if !category_ids.contains(category.as_str()) {
                bail!(
                    "boom event `{}` references unknown category `{category}`",
                    boom.id
                );
            }
        }
        for collection in &boom.collections {
            if !collection_ids.contains(collection.as_str()) {
                bail!(
                    "boom event `{}` references unknown collection `{collection}`",
                    boom.id
                );
            }
        }
        if boom.target_mode == "collection" && catalog.collections.is_empty() {
            bail!("collection boom `{}` requires catalog collections", boom.id);
        }
        for regime in &boom.favored_regimes {
            if !REGIMES.contains(&regime.as_str()) {
                bail!("boom event `{}` has unknown regime `{regime}`", boom.id);
            }
        }
        check_channels(&boom.channels, "boom event")?;
        for campaign_kind in &boom.promo_campaign_kinds {
            if !campaign_ids.contains(campaign_kind.as_str()) {
                bail!(
                    "boom event `{}` references unknown promo campaign `{campaign_kind}`",
                    boom.id
                );
            }
        }
        saw_bust |= boom.is_bust;
        saw_boom |= !boom.is_bust;
    }
    if !saw_boom || !saw_bust {
        bail!("boom events must include both booms and bust/correction templates");
    }
    Ok(())
}

fn check_range(values: &[u64], max: u64, field: &str, owner: &str) -> Result<()> {
    if values.len() != 2 || values[0] == 0 || values[0] > values[1] || values[1] > max {
        bail!("`{owner}` {field} must be [positive min <= max] within {max}");
    }
    Ok(())
}

fn check_news(events: &Events, event_kinds: &BTreeSet<String>) -> Result<()> {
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

fn check_rumors(events: &Events, event_kinds: &BTreeSet<String>) -> Result<()> {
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

fn check_titles(events: &Events) -> Result<BTreeSet<String>> {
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

fn check_predictions(events: &Events) -> Result<()> {
    for template in &events.predictions {
        if !RESOLVE_KINDS.contains(&template.resolve_kind.as_str()) {
            bail!(
                "prediction template `{}` has unknown resolver `{}`",
                template.id,
                template.resolve_kind
            );
        }
        check_text(&template.question_template, "prediction question", 240)?;
        check_text(&template.rules, "prediction rules", 240)?;
        if template.close_before_resolve_ms == 0 {
            bail!(
                "prediction template `{}` close_before_resolve_ms must be positive",
                template.id
            );
        }
        if template.duration_range_days.len() != 2
            || template.duration_range_days[0] == 0
            || template.duration_range_days[0] > template.duration_range_days[1]
            || template.duration_range_days[1] > 7
        {
            bail!(
                "prediction template `{}` duration_range_days must be [min, max] within 1..=7",
                template.id
            );
        }
        let min_window_ms = u64::from(template.duration_range_days[0]) * 86_400_000;
        if template.close_before_resolve_ms >= min_window_ms {
            bail!(
                "prediction template `{}` close_before_resolve_ms must be shorter than the minimum window",
                template.id
            );
        }
        check_param_keys(&template.resolve_params, &template.id)?;
    }
    Ok(())
}

fn check_challenges(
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

fn check_event_text(name: &str, description: &str, label: &str) -> Result<()> {
    check_text(name, &format!("{label} name"), 80)?;
    check_text(description, &format!("{label} description"), 320)
}

fn check_channels(channels: &[String], label: &str) -> Result<()> {
    for channel in channels {
        if !CHANNELS.contains(&channel.as_str()) {
            bail!("{label} has unknown channel `{channel}`");
        }
    }
    Ok(())
}

fn check_param_keys(
    params: &std::collections::BTreeMap<String, crate::content::Param>,
    owner: &str,
) -> Result<()> {
    for key in params.keys() {
        if !is_safe_id(key) {
            bail!("`{owner}` param key `{key}` is not a safe id");
        }
    }
    Ok(())
}
