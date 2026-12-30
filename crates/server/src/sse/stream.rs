//! Live SSE stream: event framing, coalescing, lag resync and permit-guarded
//! stream wrapper.

use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::response::sse::Event;
use futures_util::stream::{self, Stream};
use serde_json::Value;
use tokio::sync::broadcast;

use super::StampedEvent;
use super::handler::resync_snapshot;
use crate::hardening::SsePermit;
use crate::state::AppState;

pub(super) fn stamped_event(event: &StampedEvent) -> Event {
    Event::default()
        .id(event.id.as_str())
        .data(event.payload.to_string())
}

pub(super) fn revision_event(id: &str, snapshot: &Value) -> Event {
    Event::default().id(id).data(snapshot.to_string())
}

pub(super) fn resync_event(id: &str, snapshot: &Value) -> Event {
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

pub(super) fn live_stream(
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
pub(super) struct GuardedStream<S> {
    pub(super) inner: Pin<Box<S>>,
    pub(super) _permit: SsePermit,
}

impl<S: Stream> Stream for GuardedStream<S> {
    type Item = S::Item;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.get_mut().inner.as_mut().poll_next(cx)
    }
}
