//! Promo campaign and boom event template validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::config::Config;
use crate::content::events::Events;
use crate::content::{BOOM_EVENT_KINDS, PROMO_CAMPAIGN_KINDS, REGIMES};
use crate::model::Catalog;

use super::super::common::{check_text, is_safe_id, unique_ids};
use super::shared::{check_channels, check_event_text};

#[allow(clippy::too_many_lines)]
pub(super) fn check_promo_campaigns(
    catalog: &Catalog,
    events: &Events,
    config: &Config,
) -> Result<()> {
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

pub(super) fn check_boom_events(catalog: &Catalog, events: &Events, config: &Config) -> Result<()> {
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

pub(super) fn check_range(values: &[u64], max: u64, field: &str, owner: &str) -> Result<()> {
    if values.len() != 2 || values[0] == 0 || values[0] > values[1] || values[1] > max {
        bail!("`{owner}` {field} must be [positive min <= max] within {max}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check_range;

    #[test]
    fn range_requires_two_ordered_positive_bounds() {
        assert!(check_range(&[1, 10], 10, "duration_range_ms", "boom-1").is_ok());
        for invalid in [&[0, 10][..], &[5, 4][..], &[1][..], &[1, 11][..]] {
            assert!(
                check_range(invalid, 10, "duration_range_ms", "boom-1")
                    .unwrap_err()
                    .to_string()
                    .contains("duration_range_ms must be [positive min <= max]")
            );
        }
    }
}
