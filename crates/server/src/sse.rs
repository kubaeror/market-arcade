//! Server-Sent Events at `GET /api/events`.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::{Stream, StreamExt, stream};
use serde_json::json;
use tokio_stream::wrappers::BroadcastStream;

use crate::state::AppState;
use crate::views::{session_info, value_or_null};

/// SSE endpoint: sends an initial `revision` snapshot then live broadcast
/// events (`tick`, `session`, `notification`, `revision`) with keepalive
/// comments.
pub async fn events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let receiver = state.events.subscribe();
    state.observability.metrics().record_sse_connection();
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
    Sse::new(initial_event.chain(live)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    )
}
