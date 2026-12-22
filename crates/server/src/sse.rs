//! Server-Sent Events at `GET /api/events`.

use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::{Stream, StreamExt, stream};
use serde_json::json;
use tokio_stream::wrappers::BroadcastStream;

use crate::error::ApiError;
use crate::hardening::SsePermit;
use crate::state::AppState;
use crate::views::{session_info, value_or_null};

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

/// SSE endpoint: sends an initial `revision` snapshot then live broadcast
/// events (`tick`, `session`, `notification`, `revision`) with keepalive
/// comments. Concurrent subscribers are capped
/// (`SSE_MAX_SUBSCRIBERS`, default 64); excess connections are rejected with
/// `503 sse_unavailable` JSON before the stream starts.
///
/// # Errors
///
/// Returns `503 sse_unavailable` when the subscriber cap is reached.
pub async fn events(
    State(state): State<AppState>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let Some(permit) = state.hardening.try_acquire_sse() else {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "sse_unavailable",
            "Maximum concurrent event subscribers reached",
        ));
    };
    let receiver = state.events.subscribe();
    let initial = {
        let world = state.world.lock().await;
        let session = session_info(&world);
        json!({
            "type": "revision",
            "revision": world.revision,
            "world_time_ms": world.world_time_ms,
            "speed": world.active_session.as_ref().map_or(1, |s| s.speed),
            "active_session": value_or_null(&session),
        })
    };
    let initial_json = initial.to_string();
    let live = BroadcastStream::new(receiver).filter_map(|item| async move {
        item.ok()
            .map(|value| Ok::<Event, Infallible>(Event::default().data(value.to_string())))
    });
    let initial_event =
        stream::once(async move { Ok::<Event, Infallible>(Event::default().data(initial_json)) });
    let guarded = GuardedStream {
        inner: Box::pin(initial_event.chain(live)),
        _permit: permit,
    };
    Ok(Sse::new(guarded).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    ))
}
