//! Objective shape and objective filter validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::{DIFFICULTIES, NEWS_CHANNELS, OBJECTIVE_KINDS, QUEST_CATEGORIES, VENUES};
use crate::model::{Catalog, FLOAT_MICRO_MAX};

use super::super::common::check_text;
use super::super::events::EventsContext;
use super::shared::{CONTAINER_KINDS, EDITIONS, SOURCES, WEARS};

pub(super) fn validate_objective(
    objective: &crate::content::quests::Objective,
    owner: &str,
) -> Result<()> {
    if !OBJECTIVE_KINDS.contains(&objective.kind.as_str()) {
        bail!(
            "quest `{owner}` has unknown objective kind `{}`",
            objective.kind
        );
    }
    if objective.count == 0 {
        bail!(
            "quest `{owner}` objective `{}` count must be positive",
            objective.kind
        );
    }
    if objective.min_value_cents.is_some_and(|value| value <= 0) {
        bail!("quest `{owner}` objective min_value_cents must be positive");
    }
    if let Some(scaling) = &objective.difficulty_scale_micro {
        for difficulty in DIFFICULTIES {
            if !scaling.contains_key(difficulty) {
                bail!("quest `{owner}` difficulty scale misses `{difficulty}`");
            }
            if scaling[difficulty] == 0 {
                bail!("quest `{owner}` difficulty scale must be positive");
            }
        }
    }
    if let Some(description) = &objective.description {
        check_text(description, "objective description", 200)?;
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
pub(super) fn validate_filters(
    catalog: &Catalog,
    filters: &crate::content::quests::ObjectiveFilters,
    objective_kind: &str,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
    owner: &str,
) -> Result<()> {
    if let Some(venues) = &filters.venue {
        for venue in venues {
            if !VENUES.contains(&venue.as_str()) {
                bail!("quest `{owner}` filter has unknown venue `{venue}`");
            }
        }
    }
    if let Some(category) = filters
        .category
        .as_deref()
        .filter(|category| !catalog.categories.iter().any(|c| c.id == *category))
    {
        bail!("quest `{owner}` filter references missing category `{category}`");
    }
    if let Some(rarity) = filters
        .rarity
        .as_deref()
        .filter(|rarity| !catalog.rarities.iter().any(|r| r.id == *rarity))
    {
        bail!("quest `{owner}` filter references missing rarity `{rarity}`");
    }
    if let Some(base_id) = filters
        .base_id
        .as_deref()
        .filter(|base_id| !catalog.base_items.iter().any(|b| b.id == *base_id))
    {
        bail!("quest `{owner}` filter references missing base item `{base_id}`");
    }
    if let Some(sku) = filters
        .sku
        .as_deref()
        .filter(|sku| !catalog.skus.iter().any(|s| s.id == *sku))
    {
        bail!("quest `{owner}` filter references missing SKU `{sku}`");
    }
    if let Some(wear) = filters.wear.as_deref().filter(|wear| !WEARS.contains(wear)) {
        bail!("quest `{owner}` filter has unknown wear `{wear}`");
    }
    if let Some(edition) = filters
        .edition
        .as_deref()
        .filter(|edition| !EDITIONS.contains(edition))
    {
        bail!("quest `{owner}` filter has unknown edition `{edition}`");
    }
    if let Some(contact) = filters
        .contact
        .as_deref()
        .filter(|contact| !contact_ids.contains(*contact) && *contact != "trade_desk")
    {
        bail!("quest `{owner}` filter references unknown contact `{contact}`");
    }
    if let Some(kinds) = &filters.event_kinds {
        for kind in kinds {
            if !events.event_kinds.contains(kind) {
                bail!("quest `{owner}` filter references unknown event kind `{kind}`");
            }
        }
    }
    if let Some(source) = filters
        .source
        .as_deref()
        .filter(|source| !SOURCES.contains(source))
    {
        bail!("quest `{owner}` filter has unknown source `{source}`");
    }
    if let Some(quest_category) = filters
        .quest_category
        .as_deref()
        .filter(|category| !QUEST_CATEGORIES.contains(category))
    {
        bail!("quest `{owner}` filter has unknown quest category `{quest_category}`");
    }
    if let Some(kind) = filters
        .container_kind
        .as_deref()
        .filter(|kind| !CONTAINER_KINDS.contains(kind))
    {
        bail!("quest `{owner}` filter has unknown container kind `{kind}`");
    }
    if let Some(channel) = filters
        .article_channel
        .as_deref()
        .filter(|channel| !NEWS_CHANNELS.contains(channel))
    {
        bail!("quest `{owner}` filter has unknown article channel `{channel}`");
    }
    if filters.min_sticker_count.is_some_and(|count| count > 4) {
        bail!("quest `{owner}` sticker count filter exceeds four slots");
    }
    let max_float = u64::try_from(FLOAT_MICRO_MAX).unwrap_or(1_000_000);
    if let Some(min) = filters.min_float_micro
        && min > max_float
    {
        bail!("quest `{owner}` min_float_micro must not exceed 1000000 micro");
    }
    if let Some(max) = filters.max_float_micro
        && max > max_float
    {
        bail!("quest `{owner}` max_float_micro must not exceed 1000000 micro");
    }
    if let (Some(min), Some(max)) = (filters.min_float_micro, filters.max_float_micro)
        && min > max
    {
        bail!("quest `{owner}` min_float_micro must not exceed max_float_micro");
    }
    if filters.promo == Some(true) && objective_kind != "vault_purchase" {
        bail!("quest `{owner}` promo filter is only valid on vault_purchase objectives");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_objective;
    use crate::content::quests::{Objective, ObjectiveFilters};

    #[test]
    fn objective_shape_checks_kind_count_scale_and_value() {
        let valid = Objective {
            kind: "trade_count".to_owned(),
            count: 2,
            min_value_cents: Some(100),
            filters: Some(ObjectiveFilters::default()),
            difficulty_scale_micro: None,
            description: Some("Complete two trades.".to_owned()),
        };
        assert!(validate_objective(&valid, "q1").is_ok());

        let mut unknown = valid.clone();
        unknown.kind = "steal_knife".to_owned();
        assert!(
            validate_objective(&unknown, "q1")
                .unwrap_err()
                .to_string()
                .contains("unknown objective kind")
        );

        let mut zero = valid.clone();
        zero.count = 0;
        assert!(
            validate_objective(&zero, "q1")
                .unwrap_err()
                .to_string()
                .contains("count must be positive")
        );

        let mut bad_scale = valid;
        bad_scale.difficulty_scale_micro = Some(std::collections::BTreeMap::from([(
            "casual".to_owned(),
            1_000_000,
        )]));
        assert!(
            validate_objective(&bad_scale, "q1")
                .unwrap_err()
                .to_string()
                .contains("difficulty scale misses")
        );
    }
}
