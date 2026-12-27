//! Server-Sent Events at `GET /api/events`.
//!
//! Every SSE frame carries an event id of the form `<boot-epoch>-<seq>`, where
//! the epoch uniquely identifies the API process/boot and `<seq>` is a
//! process-local monotonic sequence. Publishable events are retained in a
//! bounded in-memory ring so reconnecting clients can resume with
//! `Last-Event-ID` within the same epoch. When the requested id is malformed,
//! from another epoch (e.g. a previous process), evicted or from the future, or
//! a slow client lags the broadcast channel, the stream emits an explicit named
//! `resync_required` event (JSON `type: "resync_required"`) with the current
//! revision/status so the client invalidates all cached data instead of
//! silently missing updates.
//!
//! Observability: the hub tracks `connections_total`, `resyncs_total`,
//! `replayed_events_total` and `subscriber_count`, exposed through
//! `GET /api/metrics`; `AppState::broadcast` also counts emitted broadcasts.
//! Hardening subscriber permits are held for the stream lifetime, so the
//! subscriber cap and replay ring are independent knobs.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream, StreamExt};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::error::ApiError;
use crate::hardening::SsePermit;
use crate::state::AppState;
use crate::views::{session_info, value_or_null};

/// Default number of broadcast events retained for `Last-Event-ID` replay.
pub const DEFAULT_SSE_REPLAY_EVENTS: usize = 256;
/// Hard upper bound for the replay ring (and broadcast backlog sizing).
pub const MAX_SSE_REPLAY_EVENTS: usize = 4096;
const MIN_BROADCAST_CAPACITY: usize = 256;
const MAX_BROADCAST_CAPACITY: usize = 8192;

static LAST_EVENT_ID: HeaderName = HeaderName::from_static("last-event-id");

/// Parsed SSE resume key: `<epoch>-<seq>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventId {
    /// Boot/process epoch identifying the sequence space.
    pub epoch: String,
    /// Monotonic sequence within the epoch (0 = initial snapshot boundary).
    pub seq: u64,
}

/// Parses an event id of the form `<hex-epoch>-<decimal-seq>`.
#[must_use]
pub fn parse_event_id(raw: &str) -> Option<EventId> {
    let trimmed = raw.trim();
    let (epoch, seq) = trimmed.split_once('-')?;
    if epoch.is_empty()
        || seq.is_empty()
        || !epoch.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !seq.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let seq = seq.parse::<u64>().ok()?;
    Some(EventId {
        epoch: epoch.to_string(),
        seq,
    })
}

/// One published SSE event stamped with a monotonic sequence id.
#[derive(Debug, Clone)]
pub struct StampedEvent {
    /// Full `<epoch>-<seq>` event id sent in the SSE `id:` field.
    pub id: String,
    /// Monotonic sequence within the hub epoch (starts at 1 for published events).
    pub seq: u64,
    /// Public JSON payload.
    pub payload: Value,
}

struct HubInner {
    next_seq: u64,
    ring: VecDeque<StampedEvent>,
    sender: broadcast::Sender<StampedEvent>,
}

/// Bounded replay ring + broadcast fan-out for SSE events.
///
/// Event ids include a per-process boot epoch (`<epoch>-<seq>`) so a stale
/// `Last-Event-ID` from a previous API process can never alias a sequence in
/// the new process even if the new process has already published more events
/// than the old sequence number. Within one epoch, sequence 0 is the initial
/// snapshot boundary and published events start at 1.
pub struct SseHub {
    epoch: String,
    replay_capacity: usize,
    inner: Mutex<HubInner>,
    connections_total: AtomicU64,
    resyncs_total: AtomicU64,
    replayed_events_total: AtomicU64,
    coalesced_events_total: AtomicU64,
}

/// What the hub should send immediately for a new SSE connection.
pub enum SubscriptionPlan {
    /// No `Last-Event-ID` header: send an initial revision snapshot.
    Initial {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_seq: u64,
    },
    /// Valid id in this epoch with all subsequently published events retained.
    Replay {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_seq: u64,
        events: Vec<StampedEvent>,
    },
    /// Id cannot be resumed: send an explicit `resync_required` event.
    Resync {
        receiver: broadcast::Receiver<StampedEvent>,
        latest_seq: u64,
        reason: &'static str,
    },
}

fn generate_epoch() -> String {
    static EPOCH_COUNTER: AtomicU64 = AtomicU64::new(1);
    let counter = EPOCH_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_nanos() & u128::from(u64::MAX)).ok())
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let seed = nanos ^ pid.wrapping_shl(32) ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("{seed:016x}", seed = domain::rng::splitmix64(seed))
}

impl SseHub {
    /// Creates a hub with a fresh boot epoch and bounded replay ring (clamped
    /// to [`MAX_SSE_REPLAY_EVENTS`]).
    #[must_use]
    pub fn new(replay_capacity: usize) -> Self {
        Self::with_epoch(replay_capacity, generate_epoch())
    }

    /// Creates a hub with an explicit epoch (tests/tools).
    #[must_use]
    pub fn with_epoch(replay_capacity: usize, epoch: String) -> Self {
        let replay_capacity = replay_capacity.min(MAX_SSE_REPLAY_EVENTS);
        let broadcast_capacity = replay_capacity
            .saturating_mul(2)
            .clamp(MIN_BROADCAST_CAPACITY, MAX_BROADCAST_CAPACITY);
        let (sender, _) = broadcast::channel(broadcast_capacity);
        Self {
            epoch,
            replay_capacity,
            inner: Mutex::new(HubInner {
                next_seq: 0,
                ring: VecDeque::with_capacity(replay_capacity),
                sender,
            }),
            connections_total: AtomicU64::new(0),
            resyncs_total: AtomicU64::new(0),
            replayed_events_total: AtomicU64::new(0),
            coalesced_events_total: AtomicU64::new(0),
        }
    }

    /// Boot epoch embedded in every event id from this hub.
    #[must_use]
    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    /// Formats the SSE event id for a sequence in this hub's epoch.
    #[must_use]
    pub fn event_id(&self, seq: u64) -> String {
        format!("{}-{seq}", self.epoch)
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

    /// Latest assigned sequence (`0` before any event is published).
    #[must_use]
    pub fn latest_seq(&self) -> u64 {
        self.lock_inner().next_seq
    }

    /// Latest event id (`<epoch>-<latest_seq>`); `<epoch>-0` before any event.
    #[must_use]
    pub fn latest_event_id(&self) -> String {
        self.event_id(self.latest_seq())
    }

    /// Number of live broadcast receivers, i.e. active SSE stream subscribers
    /// (also includes short-lived receivers created while building a plan).
    ///
    /// `GET /api/metrics` reports this instead of the legacy raw
    /// `state.events.receiver_count()` channel.
    #[must_use]
    pub fn subscriber_count(&self) -> usize {
        self.lock_inner().sender.receiver_count()
    }

    /// Total SSE connections accepted by [`events`] since process start.
    #[must_use]
    pub fn connections_total(&self) -> u64 {
        self.connections_total.load(Ordering::Relaxed)
    }

    /// Total `resync_required` events emitted (eviction/malformed/future/
    /// epoch mismatch/slow-client lag).
    #[must_use]
    pub fn resyncs_total(&self) -> u64 {
        self.resyncs_total.load(Ordering::Relaxed)
    }

    /// Total replayed events sent to reconnecting clients.
    #[must_use]
    pub fn replayed_events_total(&self) -> u64 {
        self.replayed_events_total.load(Ordering::Relaxed)
    }

    /// Records one accepted SSE connection (called from the `/api/events` handler).
    pub fn record_connection(&self) {
        self.connections_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records one emitted `resync_required` event.
    pub fn record_resync(&self) {
        self.resyncs_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records replayed events emitted to a reconnecting client.
    pub fn record_replayed_events(&self, count: usize) {
        if count > 0 {
            self.replayed_events_total
                .fetch_add(u64::try_from(count).unwrap_or(u64::MAX), Ordering::Relaxed);
        }
    }

    /// Records one buffered coalescible event dropped in favour of a newer one
    /// for a live subscriber (the final revision is always delivered).
    pub fn record_coalesced_event(&self) {
        self.coalesced_events_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Total buffered coalescible events merged for live subscribers.
    #[must_use]
    pub fn coalesced_events_total(&self) -> u64 {
        self.coalesced_events_total.load(Ordering::Relaxed)
    }

    fn lock_inner(&self) -> std::sync::MutexGuard<'_, HubInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Assigns the next monotonic sequence, stamps `<epoch>-<seq>`, appends to
    /// the bounded ring and broadcasts to live subscribers. Returns the event id.
    pub fn publish(&self, payload: Value) -> String {
        let mut inner = self.lock_inner();
        inner.next_seq = inner.next_seq.saturating_add(1);
        let seq = inner.next_seq;
        let event = StampedEvent {
            id: self.event_id(seq),
            seq,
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
    /// sequence. Used after a subscriber lags to drop buffered history and
    /// resume from the resync boundary without a gap.
    #[must_use]
    pub fn subscribe_live(&self) -> (broadcast::Receiver<StampedEvent>, u64) {
        let inner = self.lock_inner();
        let receiver = inner.sender.subscribe();
        (receiver, inner.next_seq)
    }

    /// Atomically subscribes to live events and decides the replay/resync plan
    /// under the same lock so no event can fall between ring snapshot and
    /// live subscription.
    #[must_use]
    pub fn subscribe_plan(
        &self,
        last_event_id: Option<EventId>,
        malformed_last_event_id: bool,
    ) -> SubscriptionPlan {
        let inner = self.lock_inner();
        let receiver = inner.sender.subscribe();
        let latest_seq = inner.next_seq;
        if malformed_last_event_id {
            return SubscriptionPlan::Resync {
                receiver,
                latest_seq,
                reason: "malformed_last_event_id",
            };
        }
        let Some(last_event_id) = last_event_id else {
            return SubscriptionPlan::Initial {
                receiver,
                latest_seq,
            };
        };
        if last_event_id.epoch != self.epoch {
            return SubscriptionPlan::Resync {
                receiver,
                latest_seq,
                reason: "last_event_id_epoch_mismatch",
            };
        }
        if last_event_id.seq > latest_seq {
            return SubscriptionPlan::Resync {
                receiver,
                latest_seq,
                reason: "last_event_id_future",
            };
        }
        if last_event_id.seq == latest_seq {
            return SubscriptionPlan::Replay {
                receiver,
                latest_seq,
                events: Vec::new(),
            };
        }
        let needed_start = last_event_id.seq.saturating_add(1);
        let retained_from = inner.ring.front().map(|event| event.seq);
        match retained_from {
            Some(oldest) if oldest <= needed_start => {
                let events = inner
                    .ring
                    .iter()
                    .filter(|event| event.seq > last_event_id.seq)
                    .cloned()
                    .collect();
                SubscriptionPlan::Replay {
                    receiver,
                    latest_seq,
                    events,
                }
            }
            _ => SubscriptionPlan::Resync {
                receiver,
                latest_seq,
                reason: "last_event_id_evicted",
            },
        }
    }
}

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

async fn resync_snapshot(state: &AppState, reason: &str, event_id: &str) -> Value {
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
        .id(event.id.as_str())
        .data(event.payload.to_string())
}

fn revision_event(id: &str, snapshot: &Value) -> Event {
    Event::default().id(id).data(snapshot.to_string())
}

fn resync_event(id: &str, snapshot: &Value) -> Event {
    Event::default()
        .event("resync_required")
        .id(id)
        .data(snapshot.to_string())
}

struct LiveState {
    receiver: broadcast::Receiver<StampedEvent>,
    state: AppState,
    last_sent_seq: u64,
    skip_until_seq: u64,
    pending: Option<StampedEvent>,
}

/// Revision/tick events explicitly marked `"coalesce": true` may be collapsed
/// for a live subscriber when a burst is already buffered in its receiver.
/// Non-revision events and unmarked legacy events are always delivered
/// individually, and the replay ring keeps every published event.
fn is_coalescible(event: &StampedEvent) -> bool {
    event
        .payload
        .get("coalesce")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && matches!(
            event.payload.get("type").and_then(Value::as_str),
            Some("revision" | "tick")
        )
}

async fn lag_resync(live: &mut LiveState, reason: &str) -> Event {
    let (fresh_receiver, latest_seq) = live.state.event_hub.subscribe_live();
    let target_seq = latest_seq.max(live.last_sent_seq);
    let boundary_id = live.state.event_hub.event_id(target_seq);
    live.state.event_hub.record_resync();
    tracing::debug!(
        reason,
        latest_event_id = %boundary_id,
        "sse resync_required"
    );
    let snapshot = resync_snapshot(&live.state, reason, &boundary_id).await;
    live.receiver = fresh_receiver;
    live.skip_until_seq = target_seq;
    live.last_sent_seq = target_seq;
    live.pending = None;
    resync_event(&boundary_id, &snapshot)
}

fn live_stream(
    state: AppState,
    receiver: broadcast::Receiver<StampedEvent>,
    start_after_seq: u64,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let initial_state = LiveState {
        receiver,
        state,
        last_sent_seq: start_after_seq,
        skip_until_seq: start_after_seq,
        pending: None,
    };
    stream::unfold(initial_state, |mut live| async move {
        loop {
            let mut current = if let Some(event) = live.pending.take() {
                event
            } else {
                match live.receiver.recv().await {
                    Ok(event) => event,
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let resync = lag_resync(&mut live, "client_lagged").await;
                        return Some((Ok(resync), live));
                    }
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            };
            if current.seq <= live.skip_until_seq || current.seq <= live.last_sent_seq {
                continue;
            }
            if is_coalescible(&current) {
                loop {
                    match live.receiver.try_recv() {
                        Ok(next) => {
                            if next.seq <= live.skip_until_seq || next.seq <= live.last_sent_seq {
                                continue;
                            }
                            if is_coalescible(&next) {
                                live.state.event_hub.record_coalesced_event();
                                current = next;
                                continue;
                            }
                            live.pending = Some(next);
                            break;
                        }
                        Err(
                            broadcast::error::TryRecvError::Empty
                            | broadcast::error::TryRecvError::Closed,
                        ) => break,
                        Err(broadcast::error::TryRecvError::Lagged(_)) => {
                            let resync = lag_resync(&mut live, "client_lagged").await;
                            return Some((Ok(resync), live));
                        }
                    }
                }
            }
            live.last_sent_seq = current.seq;
            return Some((Ok(stamped_event(&current)), live));
        }
    })
}

/// Holds the subscriber permit for as long as the response stream lives
/// (including disconnect/drop).
struct GuardedStream<S> {
    inner: Pin<Box<S>>,
    _permit: SsePermit,
}

impl<S: Stream> Stream for GuardedStream<S> {
    type Item = S::Item;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.get_mut().inner.as_mut().poll_next(cx)
    }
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

fn parse_replay_events(raw: Option<&str>) -> usize {
    let Some(raw) = raw else {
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

/// Parses `SSE_REPLAY_EVENTS` from the environment (default 256, clamped to the
/// hub's hard maximum). Invalid values log a warning and use the default.
#[must_use]
pub fn replay_events_from_env() -> usize {
    parse_replay_events(std::env::var("SSE_REPLAY_EVENTS").ok().as_deref())
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_SSE_REPLAY_EVENTS, MAX_SSE_REPLAY_EVENTS, SseHub, SubscriptionPlan, parse_event_id,
        parse_replay_events,
    };
    use serde_json::json;

    fn id(epoch: &str, seq: u64) -> super::EventId {
        super::EventId {
            epoch: epoch.to_string(),
            seq,
        }
    }

    #[test]
    fn hub_ids_are_epoch_qualified_monotonic_and_ring_is_bounded() {
        let hub = SseHub::with_epoch(4, "a1b2".to_string());
        for index in 1..=10_u64 {
            assert_eq!(hub.publish(json!({ "n": index })), format!("a1b2-{index}"));
        }
        assert_eq!(hub.latest_seq(), 10);
        assert_eq!(hub.latest_event_id(), "a1b2-10");
        assert_eq!(hub.ring_len(), 4);
        assert_eq!(hub.replay_capacity(), 4);

        match hub.subscribe_plan(Some(id("a1b2", 6)), false) {
            SubscriptionPlan::Replay {
                events, latest_seq, ..
            } => {
                assert_eq!(latest_seq, 10);
                let ids: Vec<String> = events.iter().map(|event| event.id.clone()).collect();
                assert_eq!(ids, vec!["a1b2-7", "a1b2-8", "a1b2-9", "a1b2-10"]);
                assert_eq!(events[0].payload["n"], 7);
            }
            _ => panic!("expected replay"),
        }
        match hub.subscribe_plan(Some(id("a1b2", 5)), false) {
            SubscriptionPlan::Resync {
                latest_seq, reason, ..
            } => {
                assert_eq!(latest_seq, 10);
                assert_eq!(reason, "last_event_id_evicted");
            }
            _ => panic!("expected resync when event 6 was evicted"),
        }
        match hub.subscribe_plan(Some(id("a1b2", 11)), false) {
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
    fn hub_epoch_mismatch_forces_resync_even_when_sequence_is_in_range() {
        let old_hub = SseHub::with_epoch(8, "01d0".to_string());
        for _ in 0..10 {
            old_hub.publish(json!({"type": "revision", "reason": "old"}));
        }
        let new_hub = SseHub::with_epoch(8, "0e2f".to_string());
        for _ in 0..10 {
            new_hub.publish(json!({"type": "revision", "reason": "new"}));
        }
        let stale = parse_event_id("01d0-5").expect("old id");
        match new_hub.subscribe_plan(Some(stale), false) {
            SubscriptionPlan::Resync {
                latest_seq, reason, ..
            } => {
                assert_eq!(latest_seq, 10);
                assert_eq!(reason, "last_event_id_epoch_mismatch");
            }
            _ => panic!("stale epoch must resync even when seq is inside new range"),
        }
        match new_hub.subscribe_plan(Some(id("0e2f", 6)), false) {
            SubscriptionPlan::Replay {
                events, latest_seq, ..
            } => {
                assert_eq!(latest_seq, 10);
                assert_eq!(events.len(), 4);
                assert_eq!(events[0].id, "0e2f-7");
                assert_eq!(events[3].id, "0e2f-10");
            }
            _ => panic!("current-epoch replay must work"),
        }
    }

    #[test]
    fn hub_capacity_is_clamped_and_replay_after_latest_is_empty() {
        let hub = SseHub::new(100_000);
        assert_eq!(hub.replay_capacity(), MAX_SSE_REPLAY_EVENTS);
        let epoch = hub.epoch().to_string();
        assert_eq!(hub.latest_event_id(), format!("{epoch}-0"));
        match hub.subscribe_plan(Some(id(&epoch, 0)), false) {
            SubscriptionPlan::Replay { events, .. } => assert!(events.is_empty()),
            SubscriptionPlan::Initial { .. } => panic!("expected replay empty"),
            SubscriptionPlan::Resync { reason, .. } => panic!("unexpected resync: {reason}"),
        }
        assert_eq!(
            hub.publish(json!({"type":"revision"})),
            format!("{epoch}-1")
        );
        match hub.subscribe_plan(Some(id(&epoch, 1)), false) {
            SubscriptionPlan::Replay {
                events, latest_seq, ..
            } => {
                assert!(events.is_empty());
                assert_eq!(latest_seq, 1);
            }
            _ => panic!("expected caught-up replay"),
        }
    }

    #[test]
    fn zero_replay_capacity_requires_resync_when_behind() {
        let hub = SseHub::with_epoch(0, "0abc".to_string());
        assert_eq!(hub.ring_len(), 0);
        hub.publish(json!({"type":"revision"}));
        match hub.subscribe_plan(Some(id("0abc", 0)), false) {
            SubscriptionPlan::Resync { reason, .. } => {
                assert_eq!(reason, "last_event_id_evicted");
            }
            _ => panic!("expected resync"),
        }
    }

    #[test]
    fn event_id_parser_rejects_malformed_and_identifies_epoch() {
        assert_eq!(parse_event_id("abc-12"), Some(id("abc", 12)));
        assert_eq!(parse_event_id("  abc-0  "), Some(id("abc", 0)));
        for bad in [
            "", "5", "abc", "-5", "abc-", "abc--1", "abc-1x", "ab c-1", "abc-+1",
        ] {
            assert_eq!(parse_event_id(bad), None, "bad id {bad:?}");
        }
    }

    #[test]
    fn replay_events_env_parser_defaults_clamps_and_rejects_invalid() {
        assert_eq!(parse_replay_events(None), DEFAULT_SSE_REPLAY_EVENTS);
        assert_eq!(parse_replay_events(Some("")), DEFAULT_SSE_REPLAY_EVENTS);
        assert_eq!(parse_replay_events(Some("  ")), DEFAULT_SSE_REPLAY_EVENTS);
        assert_eq!(parse_replay_events(Some("0")), 0);
        assert_eq!(parse_replay_events(Some("2")), 2);
        assert_eq!(parse_replay_events(Some(" 300 ")), 300);
        assert_eq!(parse_replay_events(Some("999999")), MAX_SSE_REPLAY_EVENTS);
        assert_eq!(parse_replay_events(Some("nope")), DEFAULT_SSE_REPLAY_EVENTS);
        assert_eq!(parse_replay_events(Some("-1")), DEFAULT_SSE_REPLAY_EVENTS);
    }

    #[test]
    fn hub_stats_track_subscribers_connections_resyncs_and_replays() {
        let hub = SseHub::with_epoch(4, "stats".to_string());
        assert_eq!(hub.subscriber_count(), 0);
        assert_eq!(hub.connections_total(), 0);
        hub.record_connection();
        assert_eq!(hub.connections_total(), 1);
        let plan = hub.subscribe_plan(None, false);
        assert_eq!(hub.subscriber_count(), 1);
        drop(plan);
        assert_eq!(hub.subscriber_count(), 0);
        hub.record_resync();
        hub.record_replayed_events(3);
        assert_eq!(hub.resyncs_total(), 1);
        assert_eq!(hub.replayed_events_total(), 3);
    }
}
