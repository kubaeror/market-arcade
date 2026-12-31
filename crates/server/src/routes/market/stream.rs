//! Config-gated bounded order-book SSE stream (T39): snapshot + delta frames
//! reusing the global SSE boot epoch, monotonic event ids, `Last-Event-ID`
//! replay/resync semantics, coalescing and bounded payloads/backpressure.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::{self, Stream, StreamExt};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use engine::market::stream::{BookStreamDelta, BookStreamSnapshot, MAX_BOOK_STREAM_LEVELS};
use engine::world::World;

use crate::error::ApiError;
use crate::extract::ApiQuery;
use crate::hardening::SsePermit;
use crate::routes::market::{DepthQuery, query_u64, sku_not_found};
use crate::sse::{EventId, StampedEvent, SubscriptionPlan, parse_event_id};
use crate::state::AppState;

fn snapshot_payload(snapshot: &BookStreamSnapshot, resync: bool, resumed: bool) -> Value {
    let value = serde_json::to_value(snapshot).unwrap_or(Value::Null);
    let mut object = value.as_object().cloned().unwrap_or_default();
    object.insert(
        "type".to_string(),
        Value::String("book_snapshot".to_string()),
    );
    object.insert("resync".to_string(), Value::Bool(resync));
    object.insert("resumed".to_string(), Value::Bool(resumed));
    Value::Object(object)
}

fn delta_payload(delta: &BookStreamDelta) -> Value {
    let value = serde_json::to_value(delta).unwrap_or(Value::Null);
    let mut object = value.as_object().cloned().unwrap_or_default();
    object.insert("type".to_string(), Value::String("book_delta".to_string()));
    Value::Object(object)
}

fn snapshot_event(id: &str, snapshot: &BookStreamSnapshot, resync: bool, resumed: bool) -> Event {
    Event::default()
        .event("book_snapshot")
        .id(id)
        .data(snapshot_payload(snapshot, resync, resumed).to_string())
}

fn parse_last_event_id(headers: &HeaderMap) -> (Option<EventId>, bool) {
    let mut parsed: Option<EventId> = None;
    let mut malformed = false;
    for value in headers.get_all("last-event-id") {
        let Ok(text) = value.to_str() else {
            malformed = true;
            continue;
        };
        let Some(id) = parse_event_id(text) else {
            malformed = true;
            continue;
        };
        if let Some(previous) = &parsed
            && previous != &id
        {
            malformed = true;
        }
        parsed = Some(id);
    }
    (parsed, malformed)
}

struct BookStreamState {
    app: AppState,
    sku: String,
    depth: usize,
    receiver: broadcast::Receiver<StampedEvent>,
    last_snapshot: BookStreamSnapshot,
    last_sent_seq: u64,
    max_delta_changes: usize,
    pending: VecDeque<Event>,
}

impl BookStreamState {
    async fn capture_snapshot(&self) -> Option<BookStreamSnapshot> {
        let world = self.app.world.lock().await;
        world.book_stream_snapshot(&self.sku, self.depth).ok()
    }

    async fn resync_frame(&mut self, reason: &str) -> Option<Event> {
        let (fresh_receiver, latest_seq) = self.app.event_hub.subscribe_live();
        let boundary = self.app.event_hub.event_id(latest_seq);
        self.app.event_hub.record_resync();
        let snapshot = self.capture_snapshot().await?;
        self.receiver = fresh_receiver;
        self.last_sent_seq = latest_seq;
        self.last_snapshot = snapshot.clone();
        self.pending.clear();
        self.pending
            .push_back(snapshot_event(&boundary, &snapshot, true, false));
        let payload = json!({
            "type": "resync_required",
            "reason": reason,
            "current_event_id": boundary,
            "revision": snapshot.revision,
            "world_time_ms": snapshot.world_time_ms,
            "sku": snapshot.sku,
        });
        Some(
            Event::default()
                .event("resync_required")
                .id(boundary)
                .data(payload.to_string()),
        )
    }

    async fn next_frame(&mut self) -> Option<Result<Event, Infallible>> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Some(Ok(event));
            }
            let mut latest = match self.receiver.recv().await {
                Ok(event) => event,
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    return self.resync_frame("client_lagged").await.map(Ok);
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            };
            if latest.seq <= self.last_sent_seq {
                continue;
            }
            // Coalesce any burst already buffered for this subscriber: deliver
            // one final delta for the latest revision (T49 semantics).
            let mut coalesced = 0usize;
            loop {
                match self.receiver.try_recv() {
                    Ok(next) => {
                        if next.seq > latest.seq {
                            latest = next;
                        }
                        coalesced = coalesced.saturating_add(1);
                    }
                    Err(
                        broadcast::error::TryRecvError::Empty
                        | broadcast::error::TryRecvError::Closed,
                    ) => break,
                    Err(broadcast::error::TryRecvError::Lagged(_)) => {
                        return self.resync_frame("client_lagged").await.map(Ok);
                    }
                }
            }
            for _ in 0..coalesced {
                self.app.event_hub.record_coalesced_event();
            }
            let next_snapshot = self.capture_snapshot().await?;
            let delta = World::book_stream_delta(
                &self.last_snapshot,
                &next_snapshot,
                self.max_delta_changes,
            );
            self.last_snapshot = next_snapshot.clone();
            self.last_sent_seq = latest.seq;
            if delta.resync_required {
                return Some(Ok(snapshot_event(&latest.id, &next_snapshot, true, false)));
            }
            if delta.bids_changed.is_empty()
                && delta.bids_removed.is_empty()
                && delta.asks_changed.is_empty()
                && delta.asks_removed.is_empty()
            {
                continue;
            }
            return Some(Ok(Event::default()
                .event("book_delta")
                .id(latest.id)
                .data(delta_payload(&delta).to_string())));
        }
    }
}

/// Holds the SSE subscriber permit for the full lifetime of the book stream.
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

fn live_stream(state: BookStreamState) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold(state, |mut state| async move {
        let frame = state.next_frame().await;
        frame.map(|frame| (frame, state))
    })
}

/// `GET /api/market/items/{sku}/book/stream` — bounded order-book snapshot +
/// delta SSE stream. Disabled config returns `404 stream_disabled`.
///
/// # Errors
///
/// Returns structured disabled/SKU/query errors.
#[allow(clippy::too_many_lines)]
pub async fn book_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(sku_id): Path<String>,
    ApiQuery(query): ApiQuery<DepthQuery>,
) -> Result<Response, ApiError> {
    {
        let world = state.world.lock().await;
        if !world.rules.simulation.stream.enabled {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "stream_disabled",
                "Order-book streaming is disabled in world configuration",
            ));
        }
        if state.catalog_lookup().sku(&sku_id).is_none() || !world.is_sku_tradable(&sku_id) {
            return Err(sku_not_found(&sku_id));
        }
    }
    let max_depth = u64::try_from(MAX_BOOK_STREAM_LEVELS).unwrap_or(20);
    let depth = usize::try_from(
        query_u64(&query, "depth")?
            .unwrap_or(max_depth)
            .clamp(1, max_depth),
    )
    .unwrap_or(1);
    let Some(permit) = state.hardening.try_acquire_sse() else {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "sse_unavailable",
            "Maximum concurrent event subscribers reached",
        ));
    };
    state.event_hub.record_connection();
    let (last_event_id, malformed) = parse_last_event_id(&headers);
    let had_last_event_id = last_event_id.is_some();
    let plan = state.event_hub.subscribe_plan(last_event_id, malformed);
    let (receiver, latest_seq, resync_reason, replayed_count) = match plan {
        SubscriptionPlan::Initial {
            receiver,
            latest_seq,
        } => (receiver, latest_seq, None, 0usize),
        SubscriptionPlan::Replay {
            receiver,
            latest_seq,
            events,
        } => {
            let count = events.len();
            state.event_hub.record_replayed_events(count);
            (receiver, latest_seq, None, count)
        }
        SubscriptionPlan::Resync {
            receiver,
            latest_seq,
            reason,
        } => {
            state.event_hub.record_resync();
            (receiver, latest_seq, Some(reason), 0usize)
        }
    };
    let snapshot = {
        let world = state.world.lock().await;
        world
            .book_stream_snapshot(&sku_id, depth)
            .map_err(ApiError::from)?
    };
    let boundary = state.event_hub.event_id(latest_seq);
    let mut initial = Vec::new();
    if let Some(reason) = resync_reason {
        let payload = json!({
            "type": "resync_required",
            "reason": reason,
            "current_event_id": boundary,
            "revision": snapshot.revision,
            "world_time_ms": snapshot.world_time_ms,
            "sku": snapshot.sku,
        });
        initial.push(Ok::<Event, Infallible>(
            Event::default()
                .event("resync_required")
                .id(boundary.clone())
                .data(payload.to_string()),
        ));
    }
    let resumed = replayed_count > 0 || had_last_event_id;
    initial.push(Ok(snapshot_event(
        &boundary,
        &snapshot,
        resync_reason.is_some(),
        resumed,
    )));
    let max_queue_events = {
        let world = state.world.lock().await;
        usize::try_from(world.rules.simulation.stream.max_queue_events)
            .unwrap_or(usize::MAX)
            .max(1)
    };
    let stream_state = BookStreamState {
        app: state.clone(),
        sku: sku_id,
        depth,
        receiver,
        last_snapshot: snapshot,
        last_sent_seq: latest_seq,
        max_delta_changes: depth.saturating_mul(2).min(max_queue_events).max(1),
        pending: VecDeque::new(),
    };
    let stream = stream::iter(initial).chain(live_stream(stream_state));
    let guarded = GuardedStream {
        inner: Box::pin(stream),
        _permit: permit,
    };
    Ok(Sse::new(guarded)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(10))
                .text("keep-alive"),
        )
        .into_response())
}
