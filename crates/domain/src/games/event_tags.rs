//! Event-tag policy extraction and validation for seasonal game cases.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::content::ContentBundle;
use crate::error::DomainError;

use super::types::{
    EventTagPolicy, GAME_EVENT_MIN_DURATION_MS, GAME_EVENT_TAG_MAX, GAME_EVENT_TAGS_PER_SEASON_MAX,
    GAME_MAX_ID_CHARS, GameCaseFamily, GamesArtifact,
};

/// Extracts the long-lived event/boom tags from the content `events` document.
///
/// World events use `duration_ms` and boom templates use the first entry of
/// `duration_range_ms`; only tags with at least [`GAME_EVENT_MIN_DURATION_MS`]
/// are allowed. Flash, macro and promo templates are ignored.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the events document, arrays or
/// required `kind`/duration fields are missing or malformed.
pub fn event_tag_policy(content: &ContentBundle) -> Result<EventTagPolicy, DomainError> {
    let events = content.raw("events").ok_or_else(|| {
        DomainError::Validation("content is missing `events` for game event tags".to_owned())
    })?;
    let world_events = events
        .get("world_events")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DomainError::Validation("events content must contain a `world_events` array".to_owned())
        })?;
    let boom_events = events
        .get("boom_events")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DomainError::Validation("events content must contain a `boom_events` array".to_owned())
        })?;

    let mut allowed = BTreeMap::new();
    for event in world_events {
        let kind = event
            .get("kind")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                DomainError::Validation(
                    "world_events entry is missing a non-empty `kind`".to_owned(),
                )
            })?;
        let duration_ms = event
            .get("duration_ms")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                DomainError::Validation(format!(
                    "world_events kind `{kind}` is missing integer `duration_ms`"
                ))
            })?;
        if duration_ms < 0 {
            return Err(DomainError::Validation(format!(
                "world_events kind `{kind}` has negative duration_ms {duration_ms}"
            )));
        }
        if duration_ms >= GAME_EVENT_MIN_DURATION_MS {
            allowed.insert(format!("world_event:{kind}"), duration_ms);
        }
    }
    for boom in boom_events {
        let kind = boom
            .get("kind")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                DomainError::Validation(
                    "boom_events entry is missing a non-empty `kind`".to_owned(),
                )
            })?;
        let minimum_ms = boom
            .get("duration_range_ms")
            .and_then(Value::as_array)
            .and_then(|range| range.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                DomainError::Validation(format!(
                    "boom_events kind `{kind}` must declare a non-empty `duration_range_ms` array with an integer minimum"
                ))
            })?;
        if minimum_ms < 0 {
            return Err(DomainError::Validation(format!(
                "boom_events kind `{kind}` has negative duration_range_ms minimum {minimum_ms}"
            )));
        }
        if minimum_ms >= GAME_EVENT_MIN_DURATION_MS {
            allowed.insert(format!("boom:{kind}"), minimum_ms);
        }
    }
    Ok(EventTagPolicy { allowed })
}

/// Validates that every event-tagged case references an allowed long-lived
/// event/boom tag, is seasonal-only, and respects total/per-season caps.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] naming the failing case/tag/count.
pub fn validate_games_event_tags(
    artifact: &GamesArtifact,
    policy: &EventTagPolicy,
) -> Result<(), DomainError> {
    let season_ids: BTreeSet<&str> = artifact
        .seasons
        .iter()
        .map(|season| season.id.as_str())
        .collect();
    let mut total = 0_usize;
    let mut per_season: BTreeMap<&str, usize> = BTreeMap::new();
    for case in &artifact.cases {
        let Some(event_tag) = case.event_tag.as_deref() else {
            continue;
        };
        let context = format!("games artifact case `{}`", case.id);
        if case.family != GameCaseFamily::Seasonal || case.season_id.is_none() {
            return Err(DomainError::Validation(format!(
                "{context} event_tag `{event_tag}` is only allowed on seasonal cases"
            )));
        }
        validate_event_tag_grammar(event_tag, &context)?;
        let season_id = case.season_id.as_deref().ok_or_else(|| {
            DomainError::Validation(format!(
                "{context} event_tag `{event_tag}` requires season_id"
            ))
        })?;
        if !season_ids.contains(season_id) {
            return Err(DomainError::Validation(format!(
                "{context} event_tag `{event_tag}` references unknown season_id `{season_id}`"
            )));
        }
        match policy.allowed.get(event_tag) {
            Some(duration_ms) if *duration_ms >= GAME_EVENT_MIN_DURATION_MS => {}
            Some(duration_ms) => {
                return Err(DomainError::Validation(format!(
                    "{context} event_tag `{event_tag}` duration {duration_ms}ms is shorter than {GAME_EVENT_MIN_DURATION_MS}ms"
                )));
            }
            None => {
                return Err(DomainError::Validation(format!(
                    "{context} event_tag `{event_tag}` is not an allowed long-lived event tag"
                )));
            }
        }
        total += 1;
        *per_season.entry(season_id).or_insert(0) += 1;
    }
    if total > GAME_EVENT_TAG_MAX {
        return Err(DomainError::Validation(format!(
            "games artifact event_tag count is {total}, max {GAME_EVENT_TAG_MAX}"
        )));
    }
    for season in &artifact.seasons {
        let count = per_season.get(season.id.as_str()).copied().unwrap_or(0);
        if count > GAME_EVENT_TAGS_PER_SEASON_MAX {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` has {count} event_tag cases, max {GAME_EVENT_TAGS_PER_SEASON_MAX}",
                season.id
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_event_tag_grammar(tag: &str, context: &str) -> Result<(), DomainError> {
    let malformed = || {
        DomainError::Validation(format!(
            "{context} event_tag `{tag}` is malformed (expected world_event:<kind> or boom:<kind>)"
        ))
    };
    if tag.chars().count() > GAME_MAX_ID_CHARS {
        return Err(malformed());
    }
    let Some((prefix, kind)) = tag.split_once(':') else {
        return Err(malformed());
    };
    let prefix_ok = prefix == "world_event" || prefix == "boom";
    let kind_ok = !kind.is_empty()
        && kind
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'));
    if !prefix_ok || !kind_ok {
        return Err(malformed());
    }
    Ok(())
}
