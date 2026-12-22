//! Server-Sent Events at `GET /api/events`.
//!
//! Every SSE frame carries a monotonic process-local event id (`id:`) and
//! publishable events are retained in a bounded in-memory ring so reconnecting
//! clients can resume with `Last-Event-ID`. When the requested id is malformed,
//! evicted or from the future, or a slow client lags the broadcast channel, the
//! stream emits an explicit named `resync_required` event (JSON `type:
//! "resync_required"`) with the current revision/status so the client
//! invalidates all cached data instead of silently missing updates.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderName};
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::state::AppState;
use crate::views::{session_info, value_or_null};

/// Default number of broadcast events retained for `Last-Event-ID` replay.
pub const DEFAULT_SSE_REPLAY_EVENTS: usize = 256;
/// Hard upper bound for the replay ring (and broadcast backlog sizing).
pub const MAX_SSE_REPLAY_EVENTS: usize = 4096;
const MIN_BROADCAST_CAPACITY: usize = 256;
const MAX_BROADCAST_CAPACITY: usize = 8192;

static LAST_EVENT_ID: HeaderName = HeaderName::from_static("last-event-id");

/// One published SSE event stamped with a monotonic sequence id.
#[derive(Debug, Clone)]
pub struct StampedEvent {
    /// Monotonic hub sequence id (starts at 1 for published events).
    pub id: u64,
    /// Public JSON payload.
    pub payload: Value,
}

struct HubInner {
    next_id: u64,
    ring: VecDeque<StampedEvent>,
    sender: broadcast::Sender<StampedEvent>,
}

/// Bounded replay ring + broadcast fan-out for SSE events.
///
/// Ids are process-local decimal counters starting at 1 for published events;
/// the initial revision snapshot uses the hub's current latest id (`0` before
/// any event) as its id so reconnect resumption starts after everything the
/// snapshot already covers. Ids reset when the API process restarts: a
/// reconnect carrying an old id that is greater than the current latest or
/// below the retained ring receives `resync_required`.
pub struct SseHub {
    replay_capacity: usize,
    inner: Mutex<HubInner>,
}

/// What the hub should send immediately for a new SSE connection.
pub enum SubscriptionPlan {
    /// No `Last-Event-ID` header: send an initial revision snapshot.
    Initial {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_id: u64,
    },
    /// Valid id with all subsequently published events retained: replay them.
    Replay {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_id: u64,
        events: Vec<StampedEvent>,
    },
    /// Id cannot be resumed: send an explicit `resync_required` event.
    Resync {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_id: u64,
        reason: &'static str,
    },
}

impl SseHub {
    /// Creates a hub with a bounded replay ring (clamped to
    /// [`MAX_SSE_REPLAY_EVENTS`]).
    #[must_use]
    pub fn new(replay_capacity: usize) -> Self {
        let replay_capacity = replay_capacity.min(MAX_SSE_REPLAY_EVENTS);
        let broadcast_capacity = replay_capacity
            .saturating_mul(2)
            .clamp(MIN_BROADCAST_CAPACITY, MAX_BROADCAST_CAPACITY);
        let (sender, _) = broadcast::channel(broadcast_capacity);
        Self {
            replay_capacity,
            inner: Mutex::new(HubInner {
                next_id: 0,
                ring: VecDeque::with_capacity(replay_capacity),
                sender,
            }),
        }
    }

    /// Configured replay ring capacity.
    #[must_use]
    pub fn replay_capacity(&self) -> usize {
        self.replay_capacity
    }

    /// Current number of retained replay events.
    #[must_use]
    pub fn ring_len(&self) -> usize {
        self.lock_inner().ring.len()
    }

    /// Latest assigned sequence id (`0` before any event is published).
    #[must_use]
    pub fn latest_id(&self) -> u64 {
        self.lock_inner().next_id
    }

    fn lock_inner(&self) -> std::sync::MutexGuard<'_, HubInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Assigns the next monotonic id, appends to the bounded ring and
    /// broadcasts to live subscribers. Returns the event id.
    pub fn publish(&self, payload: Value) -> u64 {
        let mut inner = self.lock_inner();
        inner.next_id = inner.next_id.saturating_add(1);
        let event = StampedEvent {
            id: inner.next_id,
            payload,
        };
        if self.replay_capacity > 0 {
            while inner.ring.len() >= self.replay_capacity {
                inner.ring.pop_front();
            }
            inner.ring.push_back(event.clone());
        }
        let _ = inner.sender.send(event.clone());
        event.id
    }

    /// Atomically subscribes to live events starting after the current latest
    /// id. Used after a subscriber lags to drop buffered history and resume
    /// from the resync boundary without a gap.
    #[must_use]
    pub fn subscribe_live(&self) -> (broadcast::Receiver<StampedEvent>, u64) {
        let inner = self.lock_inner();
        let receiver = inner.sender.subscribe();
        (receiver, inner.next_id)
    }

    /// Atomically subscribes to live events and decides the replay/resync plan
    /// under the same lock so no event can fall between ring snapshot and
    /// live subscription.
    #[must_use]
    pub fn subscribe_plan(
        &self,
        last_event_id: Option<u64>,
        malformed_last_event_id: bool,
    ) -> SubscriptionPlan {
        let inner = self.lock_inner();
        let receiver = inner.sender.subscribe();
        let latest_id = inner.next_id;
        if malformed_last_event_id {
            return SubscriptionPlan::Resync {
                receiver,
                latest_id,
                reason: "malformed_last_event_id",
            };
        }
        let Some(last_event_id) = last_event_id else {
            return SubscriptionPlan::Initial {
                receiver,
                latest_id,
            };
        };
        if last_event_id > latest_id {
            return SubscriptionPlan::Resync {
                receiver,
                latest_id,
                reason: "last_event_id_future",
            };
        }
        if last_event_id == latest_id {
            return SubscriptionPlan::Replay {
                receiver,
                latest_id,
                events: Vec::new(),
            };
        }
        let needed_start = last_event_id.saturating_add(1);
        let retained_from = inner.ring.front().map(|event| event.id);
        match retained_from {
            Some(oldest) if oldest <= needed_start => {
                let events = inner
                    .ring
                    .iter()
                    .filter(|event| event.id > last_event_id)
                    .cloned()
                    .collect();
                SubscriptionPlan::Replay {
                    receiver,
                    latest_id,
                    events,
                }
            }
            _ => SubscriptionPlan::Resync {
                receiver,
                latest_id,
                reason: "last_event_id_evicted",
            },
        }
    }
}

enum ParsedLastEventId {
    Absent,
    Valid(u64),
    Malformed,
}

fn parse_last_event_id(headers: &HeaderMap) -> ParsedLastEventId {
    let mut parsed: Option<u64> = None;
    let mut seen = false;
    for value in headers.get_all(&LAST_EVENT_ID) {
        seen = true;
        let Ok(text) = value.to_str() else {
            return ParsedLastEventId::Malformed;
        };
        let Ok(id) = text.trim().parse::<u64>() else {
            return ParsedLastEventId::Malformed;
        };
        if let Some(previous) = parsed
            && previous != id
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

async fn resync_snapshot(state: &AppState, reason: &str, event_id: u64) -> Value {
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

fn stamped_event(event: &StampedEvent) -> Event {
    Event::default()
        .id(event.id.to_string())
        .data(event.payload.to_string())
}

fn revision_event(id: u64, snapshot: &Value) -> Event {
    Event::default()
        .id(id.to_string())
        .data(snapshot.to_string())
}

fn resync_event(id: u64, snapshot: &Value) -> Event {
    Event::default()
        .event("resync_required")
        .id(id.to_string())
        .data(snapshot.to_string())
}

struct LiveState {
    receiver: broadcast::Receiver<StampedEvent>,
    state: AppState,
    last_sent_id: u64,
    skip_until_id: u64,
}

fn live_stream(
    state: AppState,
    receiver: broadcast::Receiver<StampedEvent>,
    start_after_id: u64,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let initial_state = LiveState {
        receiver,
        state,
        last_sent_id: start_after_id,
        skip_until_id: start_after_id,
    };
    stream::unfold(initial_state, |mut live| async move {
        loop {
            match live.receiver.recv().await {
                Ok(event) => {
                    if event.id <= live.skip_until_id || event.id <= live.last_sent_id {
                        continue;
                    }
                    live.last_sent_id = event.id;
                    return Some((Ok(stamped_event(&event)), live));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let (fresh_receiver, latest) = live.state.event_hub.subscribe_live();
                    let target = latest.max(live.last_sent_id);
                    let snapshot = resync_snapshot(&live.state, "client_lagged", target).await;
                    live.receiver = fresh_receiver;
                    live.skip_until_id = target;
                    live.last_sent_id = target;
                    return Some((Ok(resync_event(target, &snapshot)), live));
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
}

/// SSE endpoint: initial `revision` snapshot (or `Last-Event-ID` replay /
/// `resync_required`) followed by live broadcast events with monotonic ids.
pub async fn events(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (last_event_id, malformed) = match parse_last_event_id(&headers) {
        ParsedLastEventId::Absent => (None, false),
        ParsedLastEventId::Valid(id) => (Some(id), false),
        ParsedLastEventId::Malformed => (None, true),
    };
    let plan = state.event_hub.subscribe_plan(last_event_id, malformed);
    let (initial_events, receiver, start_after_id) = match plan {
        SubscriptionPlan::Initial {
            receiver,
            latest_id,
        } => {
            let snapshot = revision_snapshot(&state).await;
            (
                vec![revision_event(latest_id, &snapshot)],
                receiver,
                latest_id,
            )
        }
        SubscriptionPlan::Replay {
            receiver,
            latest_id,
            events,
        } => {
            let frames = events.iter().map(stamped_event).collect();
            (frames, receiver, latest_id)
        }
        SubscriptionPlan::Resync {
            receiver,
            latest_id,
            reason,
        } => {
            let snapshot = resync_snapshot(&state, reason, latest_id).await;
            (
                vec![resync_event(latest_id, &snapshot)],
                receiver,
                latest_id,
            )
        }
    };
    let initial = stream::iter(initial_events.into_iter().map(Ok::<Event, Infallible>));
    let live = live_stream(state, receiver, start_after_id);
    Sse::new(initial.chain(live)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    )
}

/// Parses `SSE_REPLAY_EVENTS` from the environment (default 256, clamped to
/// the hub's hard maximum). Invalid values log a warning and use the default.
#[must_use]
pub fn replay_events_from_env() -> usize {
    let Ok(raw) = std::env::var("SSE_REPLAY_EVENTS") else {
        return DEFAULT_SSE_REPLAY_EVENTS;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return DEFAULT_SSE_REPLAY_EVENTS;
    }
    match trimmed.parse::<usize>() {
        Ok(value) if value <= MAX_SSE_REPLAY_EVENTS => value,
        Ok(value) => {
            tracing::warn!(
                configured = value,
                max = MAX_SSE_REPLAY_EVENTS,
                "SSE_REPLAY_EVENTS exceeds maximum; clamping"
            );
            MAX_SSE_REPLAY_EVENTS
        }
        Err(_) => {
            tracing::warn!(
                value = %raw,
                default = DEFAULT_SSE_REPLAY_EVENTS,
                "invalid SSE_REPLAY_EVENTS; using default"
            );
            DEFAULT_SSE_REPLAY_EVENTS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_SSE_REPLAY_EVENTS, SseHub, SubscriptionPlan};
    use serde_json::json;

    #[test]
    fn hub_ids_are_monotonic_and_ring_is_bounded() {
        let hub = SseHub::new(4);
        for index in 1..=10_u64 {
            assert_eq!(hub.publish(json!({ "n": index })), index);
        }
        assert_eq!(hub.latest_id(), 10);
        assert_eq!(hub.ring_len(), 4);
        assert_eq!(hub.replay_capacity(), 4);

        match hub.subscribe_plan(Some(6), false) {
            SubscriptionPlan::Replay {
                events, latest_id, ..
            } => {
                assert_eq!(latest_id, 10);
                let ids: Vec<u64> = events.iter().map(|event| event.id).collect();
                assert_eq!(ids, vec![7, 8, 9, 10]);
                assert_eq!(events[0].payload["n"], 7);
            }
            _ => panic!("expected replay"),
        }
        match hub.subscribe_plan(Some(5), false) {
            SubscriptionPlan::Resync {
                latest_id, reason, ..
            } => {
                assert_eq!(latest_id, 10);
                assert_eq!(reason, "last_event_id_evicted");
            }
            _ => panic!("expected resync when event 6 was evicted"),
        }
        match hub.subscribe_plan(Some(11), false) {
            SubscriptionPlan::Resync { reason, .. } => {
                assert_eq!(reason, "last_event_id_future");
            }
            _ => panic!("expected resync for future id"),
        }
        match hub.subscribe_plan(None, true) {
            SubscriptionPlan::Resync { reason, .. } => {
                assert_eq!(reason, "malformed_last_event_id");
            }
            _ => panic!("expected resync for malformed id"),
        }
        assert_eq!(DEFAULT_SSE_REPLAY_EVENTS, 256);
        assert!(hub.replay_capacity() <= 4096);
    }

    #[test]
    fn hub_capacity_is_clamped_and_replay_after_latest_is_empty() {
        let hub = SseHub::new(100_000);
        assert_eq!(hub.replay_capacity(), 4096);
        match hub.subscribe_plan(Some(0), false) {
            SubscriptionPlan::Replay { events, .. } => assert!(events.is_empty()),
            SubscriptionPlan::Initial { .. } => panic!("expected replay empty"),
            SubscriptionPlan::Resync { reason, .. } => panic!("unexpected resync: {reason}"),
        }
        assert_eq!(hub.publish(json!({"type":"revision"})), 1);
        match hub.subscribe_plan(Some(1), false) {
            SubscriptionPlan::Replay {
                events, latest_id, ..
            } => {
                assert!(events.is_empty());
                assert_eq!(latest_id, 1);
            }
            _ => panic!("expected caught-up replay"),
        }
    }

    #[test]
    fn zero_replay_capacity_requires_resync_when_behind() {
        let hub = SseHub::new(0);
        assert_eq!(hub.ring_len(), 0);
        hub.publish(json!({"type":"revision"}));
        match hub.subscribe_plan(Some(0), false) {
            SubscriptionPlan::Resync { reason, .. } => {
                assert_eq!(reason, "last_event_id_evicted");
            }
            _ => panic!("expected resync"),
        }
    }
}
