//! Axum `/api/events` handler: subscriber cap, `Last-Event-ID` planning,
//! initial snapshot/replay/resync frames and live stream wiring.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use serde_json::{Value, json};

use super::stream::{GuardedStream, live_stream, resync_event, revision_event, stamped_event};
use super::{EventId, SubscriptionPlan, parse_event_id};
use crate::error::ApiError;
use crate::state::AppState;
use crate::views::{session_info, value_or_null};

static LAST_EVENT_ID: HeaderName = HeaderName::from_static("last-event-id");

enum ParsedLastEventId {
    Absent,
    Valid(EventId),
    Malformed,
}

fn parse_last_event_id(headers: &HeaderMap) -> ParsedLastEventId {
    let mut parsed: Option<EventId> = None;
    let mut seen = false;
    for value in headers.get_all(&LAST_EVENT_ID) {
        seen = true;
        let Ok(text) = value.to_str() else {
            return ParsedLastEventId::Malformed;
        };
        let Some(id) = parse_event_id(text) else {
            return ParsedLastEventId::Malformed;
        };
        if let Some(previous) = &parsed
            && previous != &id
        {
            return ParsedLastEventId::Malformed;
        }
        parsed = Some(id);
    }
    if seen {
        parsed.map_or(ParsedLastEventId::Malformed, ParsedLastEventId::Valid)
    } else {
        ParsedLastEventId::Absent
    }
}

async fn revision_snapshot(state: &AppState) -> Value {
    let world = state.world.lock().await;
    let session = session_info(&world);
    json!({
        "type": "revision",
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "speed": world.active_session.as_ref().map_or(1, |s| s.speed),
        "active_session": value_or_null(&session),
    })
}

pub(super) async fn resync_snapshot(state: &AppState, reason: &str, event_id: &str) -> Value {
    let world = state.world.lock().await;
    let session = session_info(&world);
    json!({
        "type": "resync_required",
        "revision": world.revision,
        "world_time_ms": world.world_time_ms,
        "speed": world.active_session.as_ref().map_or(1, |s| s.speed),
        "active_session": value_or_null(&session),
        "reason": reason,
        "current_event_id": event_id,
    })
}

/// SSE endpoint: initial `revision` snapshot (or `Last-Event-ID` replay /
/// `resync_required`) followed by live broadcast events with epoch-qualified
/// monotonic ids. Concurrent subscribers are capped (`SSE_MAX_SUBSCRIBERS`,
/// default 64); excess connections are rejected with `503 sse_unavailable`
/// JSON before the stream starts.
///
/// # Errors
///
/// Returns `503 sse_unavailable` when the subscriber cap is reached.
pub async fn events(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let Some(permit) = state.hardening.try_acquire_sse() else {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "sse_unavailable",
            "Maximum concurrent event subscribers reached",
        ));
    };
    state.event_hub.record_connection();
    let (last_event_id, malformed) = match parse_last_event_id(&headers) {
        ParsedLastEventId::Absent => (None, false),
        ParsedLastEventId::Valid(id) => (Some(id), false),
        ParsedLastEventId::Malformed => (None, true),
    };
    let plan = state.event_hub.subscribe_plan(last_event_id, malformed);
    let (initial_events, receiver, start_after_seq) = match plan {
        SubscriptionPlan::Initial {
            receiver,
            latest_seq,
        } => {
            let boundary_id = state.event_hub.event_id(latest_seq);
            let snapshot = revision_snapshot(&state).await;
            (
                vec![revision_event(&boundary_id, &snapshot)],
                receiver,
                latest_seq,
            )
        }
        SubscriptionPlan::Replay {
            receiver,
            latest_seq,
            events,
        } => {
            state.event_hub.record_replayed_events(events.len());
            let frames = events.iter().map(stamped_event).collect();
            (frames, receiver, latest_seq)
        }
        SubscriptionPlan::Resync {
            receiver,
            latest_seq,
            reason,
        } => {
            let boundary_id = state.event_hub.event_id(latest_seq);
            state.event_hub.record_resync();
            tracing::debug!(
                reason,
                latest_event_id = %boundary_id,
                "sse resync_required"
            );
            let snapshot = resync_snapshot(&state, reason, &boundary_id).await;
            (
                vec![resync_event(&boundary_id, &snapshot)],
                receiver,
                latest_seq,
            )
        }
    };
    let initial = stream::iter(initial_events.into_iter().map(Ok::<Event, Infallible>));
    let live = live_stream(state, receiver, start_after_seq);
    let guarded = GuardedStream {
        inner: Box::pin(initial.chain(live)),
        _permit: permit,
    };
    Ok(Sse::new(guarded).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    ))
}
