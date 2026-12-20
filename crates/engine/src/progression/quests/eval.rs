//! Objective evaluators for all 29 vocabulary kinds and filter matching.

use domain::content::{ObjectiveDef, ObjectiveFilters, QuestDef};
use domain::enums::ObjectiveKind;
use serde::{Deserialize, Serialize};

use super::super::contacts::profile_max_float_share_bps;
use super::super::events::ProgressEvent;
use super::super::state::{ObjectiveProgress, QuestRecord};
use super::filters::{acquired_units_matching, filters_match};
use crate::world::World;

fn difficulty_scale(world: &World, profile_id: &str, objective: &ObjectiveDef) -> i64 {
    let difficulty = world
        .profile(profile_id)
        .map_or("standard", |profile| profile.difficulty.as_str());
    objective
        .difficulty_scale_micro
        .as_ref()
        .and_then(|map| map.get(difficulty).copied())
        .and_then(|value| i64::try_from(value).ok())
        .filter(|value| *value > 0)
        .unwrap_or(1_000_000)
}

/// Scaled `(count, min_value_cents)` target for an objective on a profile.
#[must_use]
pub fn scaled_targets(
    world: &World,
    profile_id: &str,
    objective: &ObjectiveDef,
) -> (u64, Option<i64>) {
    let scale = difficulty_scale(world, profile_id, objective);
    let count = if scale == 1_000_000 {
        objective.count
    } else {
        let scaled = crate::valuation::mul_div_sat(
            i64::try_from(objective.count).unwrap_or(i64::MAX),
            scale,
            1_000_000,
        );
        u64::try_from(scaled.max(1)).unwrap_or(1)
    };
    let min_value = objective.min_value_cents.map(|value| {
        if scale == 1_000_000 {
            value
        } else {
            crate::valuation::mul_div_sat(value, scale, 1_000_000).max(1)
        }
    });
    (count.max(1), min_value)
}

/// Whether an objective kind is evaluated from live world state rather than
/// accumulated event progress.
#[must_use]
pub const fn is_live_kind(kind: ObjectiveKind) -> bool {
    matches!(
        kind,
        ObjectiveKind::NetWorth
            | ObjectiveKind::HoldFloatPercent
            | ObjectiveKind::ContactTrust
            | ObjectiveKind::AcquireItem
            | ObjectiveKind::LeagueJoin
    )
}

/// Evaluates a live objective from current world state.
#[must_use]
pub fn live_progress(
    world: &World,
    profile_id: &str,
    objective: &ObjectiveDef,
) -> (ObjectiveProgress, bool) {
    let Ok(kind) = ObjectiveKind::parse(&objective.kind) else {
        return (ObjectiveProgress::default(), false);
    };
    let (target_count, target_value) = scaled_targets(world, profile_id, objective);
    match kind {
        ObjectiveKind::NetWorth => {
            let net = world
                .profile(profile_id)
                .map_or(0, crate::profile::Profile::net_worth_cents);
            let target = target_value.unwrap_or(0);
            let done = net >= target;
            (
                ObjectiveProgress {
                    count: u64::from(done),
                    value_cents: net,
                },
                done,
            )
        }
        ObjectiveKind::HoldFloatPercent => {
            let share_bps = profile_max_float_share_bps(world, profile_id);
            let target_bps = i64::try_from(target_count)
                .unwrap_or(i64::MAX)
                .saturating_mul(100);
            let done = share_bps >= target_bps;
            (
                ObjectiveProgress {
                    count: u64::try_from(share_bps.max(0) / 100).unwrap_or(0),
                    value_cents: share_bps,
                },
                done,
            )
        }
        ObjectiveKind::ContactTrust => {
            let target_level =
                u8::try_from(target_count.min(u64::from(u8::MAX))).unwrap_or(u8::MAX);
            let level = if let Some(contact) = objective
                .filters
                .as_ref()
                .and_then(|filters| filters.contact.as_deref())
                .and_then(|raw| domain::enums::ContactId::parse(raw).ok())
            {
                world.contact_level(profile_id, contact).0
            } else {
                world.profile(profile_id).map_or(0, |profile| {
                    profile
                        .contacts
                        .values()
                        .filter(|state| state.unlocked)
                        .map(|state| state.level)
                        .max()
                        .unwrap_or(0)
                })
            };
            let done = level >= target_level && level > 0;
            (
                ObjectiveProgress {
                    count: u64::from(level),
                    value_cents: i64::from(level),
                },
                done,
            )
        }
        ObjectiveKind::AcquireItem => {
            let units = acquired_units_matching(world, profile_id, objective.filters.as_ref());
            (
                ObjectiveProgress {
                    count: units,
                    value_cents: 0,
                },
                units >= target_count,
            )
        }
        ObjectiveKind::LeagueJoin => {
            let joined = world
                .player_progression(profile_id)
                .is_some_and(|state| state.stats.league_joined);
            (
                ObjectiveProgress {
                    count: u64::from(joined),
                    value_cents: 0,
                },
                joined,
            )
        }
        _ => (ObjectiveProgress::default(), false),
    }
}

/// Whether accumulated progress satisfies target count/value thresholds.
#[must_use]
pub fn progress_meets(
    progress: ObjectiveProgress,
    target_count: u64,
    target_value: Option<i64>,
) -> bool {
    if progress.count < target_count {
        return false;
    }
    match target_value {
        Some(target) => progress.value_cents >= target,
        None => true,
    }
}

/// Applies one event to an objective's accumulated progress; returns whether
/// the event matched and updated it.
pub fn apply_event_to_objective(
    world: &World,
    objective: &ObjectiveDef,
    progress: &mut ObjectiveProgress,
    event: &ProgressEvent,
) -> bool {
    let Ok(kind) = ObjectiveKind::parse(&objective.kind) else {
        return false;
    };
    if kind != event.kind
        || is_live_kind(kind)
        || !filters_match(world, event, objective.filters.as_ref())
    {
        return false;
    }
    match kind {
        ObjectiveKind::TradeCount => {
            progress.count = progress.count.saturating_add(event.quantity.max(1));
        }
        ObjectiveKind::TradeVolume => {
            progress.count = progress.count.saturating_add(1);
            progress.value_cents = progress
                .value_cents
                .saturating_add(event.value_cents.max(0));
        }
        ObjectiveKind::RealizedProfit => {
            if event.realized_cents != 0 {
                progress.count = progress.count.saturating_add(1);
                progress.value_cents = progress.value_cents.saturating_add(event.realized_cents);
            }
        }
        _ => {
            let added = if kind == ObjectiveKind::ApplySticker
                && objective
                    .filters
                    .as_ref()
                    .and_then(|filters| filters.min_sticker_count)
                    .is_some()
            {
                u64::from(event.sticker_count.max(1))
            } else {
                event.quantity.max(1)
            };
            progress.count = progress.count.saturating_add(added);
            progress.value_cents = progress
                .value_cents
                .saturating_add(event.value_cents.max(0));
        }
    }
    true
}

/// Applies an event to a quest record's required and optional objectives.
/// Returns `true` when any objective changed.
pub fn apply_event_to_record(
    world: &World,
    quest: &QuestDef,
    record: &mut QuestRecord,
    event: &ProgressEvent,
) -> bool {
    let mut changed = false;
    for (index, objective) in quest.objectives.iter().enumerate() {
        if let Some(progress) = record.objectives.get_mut(index)
            && apply_event_to_objective(world, objective, progress, event)
        {
            changed = true;
        }
    }
    for (index, objective) in quest.optional_objectives.iter().enumerate() {
        if let Some(progress) = record.optional_objectives.get_mut(index)
            && apply_event_to_objective(world, objective, progress, event)
        {
            changed = true;
        }
    }
    changed
}

/// Resolves the effective progress of a required/optional objective.
#[must_use]
pub fn effective_progress(
    world: &World,
    profile_id: &str,
    objective: &ObjectiveDef,
    stored: ObjectiveProgress,
) -> (ObjectiveProgress, bool) {
    let Ok(kind) = ObjectiveKind::parse(&objective.kind) else {
        return (stored, false);
    };
    if is_live_kind(kind) {
        return live_progress(world, profile_id, objective);
    }
    let (target_count, target_value) = scaled_targets(world, profile_id, objective);
    let mut progress = stored;
    if kind == ObjectiveKind::HoldFloatPercent {
        // Hold-float objectives are tracked from live state even when a stale
        // progress snapshot exists.
        return live_progress(world, profile_id, objective);
    }
    if kind == ObjectiveKind::AcquireItem {
        return live_progress(world, profile_id, objective);
    }
    if matches!(
        kind,
        ObjectiveKind::NetWorth | ObjectiveKind::ContactTrust | ObjectiveKind::LeagueJoin
    ) {
        return live_progress(world, profile_id, objective);
    }
    let done = progress_meets(progress, target_count, target_value);
    if done {
        progress.count = progress.count.max(target_count);
    }
    (progress, done)
}

/// Evaluates whether all required objectives are complete, writing live
/// progress snapshots into the record.
pub fn refresh_objectives(
    world: &World,
    profile_id: &str,
    quest: &QuestDef,
    record: &mut QuestRecord,
) -> (bool, bool) {
    while record.objectives.len() < quest.objectives.len() {
        record.objectives.push(ObjectiveProgress::default());
    }
    while record.optional_objectives.len() < quest.optional_objectives.len() {
        record
            .optional_objectives
            .push(ObjectiveProgress::default());
    }
    let mut required_done = !quest.objectives.is_empty() || quest.objectives.is_empty();
    for (index, objective) in quest.objectives.iter().enumerate() {
        let stored = record.objectives[index];
        let (progress, done) = effective_progress(world, profile_id, objective, stored);
        record.objectives[index] = progress;
        if !done {
            required_done = false;
        }
    }
    let mut optional_done = true;
    for (index, objective) in quest.optional_objectives.iter().enumerate() {
        let stored = record.optional_objectives[index];
        let (progress, done) = effective_progress(world, profile_id, objective, stored);
        record.optional_objectives[index] = progress;
        if !done {
            optional_done = false;
        }
    }
    record.objectives_done = required_done;
    record.optional_done = optional_done;
    (required_done, optional_done)
}

/// One objective view row for API responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectiveView {
    /// Canonical objective kind.
    pub kind: String,
    /// Target count/percent/level.
    pub target_count: u64,
    /// Current count/percent/level/units.
    pub current_count: u64,
    /// Optional cents threshold.
    pub target_value_cents: Option<i64>,
    /// Accumulated/current value in cents (or bps for float).
    pub current_value_cents: i64,
    /// Whether the objective is complete.
    pub completed: bool,
    /// Optional player-facing description from content.
    pub description: Option<String>,
    /// Optional filters echoed for UI.
    pub filters: Option<ObjectiveFilters>,
}

/// Builds a view row for a required or optional objective.
#[must_use]
pub fn objective_view(
    world: &World,
    profile_id: &str,
    objective: &ObjectiveDef,
    stored: ObjectiveProgress,
) -> ObjectiveView {
    let (target_count, target_value) = scaled_targets(world, profile_id, objective);
    let Ok(kind) = ObjectiveKind::parse(&objective.kind) else {
        return ObjectiveView {
            kind: objective.kind.clone(),
            target_count,
            current_count: stored.count,
            target_value_cents: target_value,
            current_value_cents: stored.value_cents,
            completed: false,
            description: objective.description.clone(),
            filters: objective.filters.clone(),
        };
    };
    let (progress, done) = effective_progress(world, profile_id, objective, stored);
    match kind {
        ObjectiveKind::NetWorth => ObjectiveView {
            kind: objective.kind.clone(),
            target_count,
            current_count: u64::from(done),
            target_value_cents: target_value,
            current_value_cents: progress.value_cents,
            completed: done,
            description: objective.description.clone(),
            filters: objective.filters.clone(),
        },
        ObjectiveKind::HoldFloatPercent => ObjectiveView {
            kind: objective.kind.clone(),
            target_count,
            current_count: progress.count,
            target_value_cents: None,
            current_value_cents: progress.value_cents,
            completed: done,
            description: objective.description.clone(),
            filters: objective.filters.clone(),
        },
        _ => ObjectiveView {
            kind: objective.kind.clone(),
            target_count,
            current_count: progress.count,
            target_value_cents: target_value,
            current_value_cents: progress.value_cents,
            completed: done,
            description: objective.description.clone(),
            filters: objective.filters.clone(),
        },
    }
}
