//! SSE integration tests: monotonic `id:` frames, bounded `Last-Event-ID`
//! replay, explicit `resync_required` on malformed/evicted/future ids and slow
//! client lag, plus unrelated event payload preservation.

mod common;

use std::pin::Pin;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use common::{test_app, test_app_with_store};
use futures_util::{Stream, StreamExt};
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, axum::Error>> + Send>>;

struct SseFrame {
    id: Option<String>,
    event: Option<String>,
    data: Value,
}

struct SseReader {
    stream: ByteStream,
    buffer: String,
}

impl SseReader {
    async fn open(app: &Router, last_event_id: Option<&str>) -> Self {
        let mut builder = Request::builder().method(Method::GET).uri("/api/events");
        if let Some(last_event_id) = last_event_id {
            builder = builder.header("Last-Event-ID", last_event_id);
        }
        let response = app
            .clone()
            .oneshot(builder.body(Body::empty()).expect("request"))
            .await
            .expect("sse response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("text/event-stream")
        );
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-cache")
        );
        Self {
            stream: Box::pin(response.into_body().into_data_stream()),
            buffer: String::new(),
        }
    }

    async fn next_frame(&mut self) -> SseFrame {
        loop {
            if let Some(index) = self.buffer.find("\n\n") {
                let raw = self.buffer[..index].to_string();
                self.buffer.drain(..index + 2);
                if raw.trim().is_empty() {
                    continue;
                }
                let mut id = None;
                let mut event = None;
                let mut data_lines = Vec::new();
                for line in raw.lines() {
                    if line.starts_with(':') {
                        continue;
                    }
                    if let Some(value) = line.strip_prefix("id:") {
                        id = Some(value.trim().to_string());
                    } else if let Some(value) = line.strip_prefix("event:") {
                        event = Some(value.trim().to_string());
                    } else if let Some(value) = line.strip_prefix("data:") {
                        data_lines.push(value.strip_prefix(' ').unwrap_or(value).to_string());
                    }
                }
                if data_lines.is_empty() {
                    continue;
                }
                let joined = data_lines.join("\n");
                let data = serde_json::from_str(&joined).unwrap_or(Value::Null);
                return SseFrame { id, event, data };
            }
            let chunk = tokio::time::timeout(Duration::from_secs(5), self.stream.next())
                .await
                .expect("SSE frame timed out")
                .expect("SSE stream ended unexpectedly")
                .expect("SSE chunk error");
            self.buffer.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
}

#[tokio::test]
async fn sse_stream_sends_initial_snapshot_and_monotonic_ids() {
    let (app, state) = test_app(201).await;
    let revision = state.world.lock().await.revision;
    let mut reader = SseReader::open(&app, None).await;
    let initial = reader.next_frame().await;
    assert_eq!(initial.id.as_deref(), Some("0"));
    assert_eq!(initial.event, None);
    assert_eq!(initial.data["type"], "revision");
    assert_eq!(initial.data["revision"], revision);

    state.broadcast(json!({
        "type": "revision",
        "revision": revision + 1,
        "reason": "test_one"
    }));
    let one = reader.next_frame().await;
    assert_eq!(one.id.as_deref(), Some("1"));
    assert_eq!(one.event, None);
    assert_eq!(one.data["reason"], "test_one");

    state.broadcast(json!({
        "type": "tick",
        "revision": revision + 2,
        "world_time_ms": 1234,
        "ticks": 1,
        "speed": 1
    }));
    let two = reader.next_frame().await;
    assert_eq!(two.id.as_deref(), Some("2"));
    assert_eq!(two.data["type"], "tick");
    assert_eq!(two.data["ticks"], 1);
}

#[tokio::test]
async fn sse_last_event_id_replays_without_gaps_or_duplicates() {
    let (app, state) = test_app(202).await;
    let mut reader = SseReader::open(&app, None).await;
    let initial = reader.next_frame().await;
    assert_eq!(initial.id.as_deref(), Some("0"));

    state.broadcast(json!({"type": "revision", "revision": 2, "reason": "a"}));
    let first = reader.next_frame().await;
    assert_eq!(first.id.as_deref(), Some("1"));
    assert_eq!(first.data["reason"], "a");
    drop(reader);

    // Missed while disconnected: notification + generic payload + catch-up.
    state.broadcast(json!({
        "type": "notification",
        "revision": 3,
        "profile_id": "p_0001",
        "notification": {"id": 7, "kind": "code", "title": "T", "message": "M"},
        "world_time_ms": 100
    }));
    state.broadcast(json!({
        "type": "catchup_progress",
        "revision": 3,
        "processed_ticks": 5,
        "total_ticks": 10,
        "progress_bps": 5000,
        "world_time_ms": 100,
        "target_world_time_ms": 200
    }));
    state.broadcast(json!({"type": "revision", "revision": 4, "reason": "c"}));

    let mut resumed = SseReader::open(&app, Some("1")).await;
    let replay_one = resumed.next_frame().await;
    assert_eq!(replay_one.id.as_deref(), Some("2"));
    assert_eq!(replay_one.data["type"], "notification");
    assert_eq!(replay_one.data["notification"]["id"], 7);
    let replay_two = resumed.next_frame().await;
    assert_eq!(replay_two.id.as_deref(), Some("3"));
    assert_eq!(replay_two.data["type"], "catchup_progress");
    let replay_three = resumed.next_frame().await;
    assert_eq!(replay_three.id.as_deref(), Some("4"));
    assert_eq!(replay_three.data["reason"], "c");

    // Live events continue after replay exactly once.
    state.broadcast(json!({"type": "revision", "revision": 5, "reason": "live"}));
    let live = resumed.next_frame().await;
    assert_eq!(live.id.as_deref(), Some("5"));
    assert_eq!(live.data["reason"], "live");
    state.broadcast(json!({"type": "revision", "revision": 6, "reason": "live2"}));
    let live_two = resumed.next_frame().await;
    assert_eq!(live_two.id.as_deref(), Some("6"));
    assert_eq!(live_two.data["reason"], "live2");

    // Caught-up reconnect (Last-Event-ID == latest) does not resend the old
    // event or an initial snapshot; the next event is only the new one.
    state.broadcast(json!({"type": "revision", "revision": 7, "reason": "after"}));
    let mut caught_up = SseReader::open(&app, Some("6")).await;
    let next = caught_up.next_frame().await;
    assert_eq!(next.id.as_deref(), Some("7"));
    assert_eq!(next.data["reason"], "after");

    // Last-Event-ID: 0 replays every retained event from the start.
    let mut from_zero = SseReader::open(&app, Some("0")).await;
    for expected in 1..=7 {
        let frame = from_zero.next_frame().await;
        assert_eq!(frame.id.as_deref(), Some(expected.to_string().as_str()));
    }
}

#[tokio::test]
async fn sse_malformed_evicted_and_future_ids_resync() {
    let (app, state) = test_app(203).await;
    let revision = {
        let world = state.world.lock().await;
        world.revision
    };
    for index in 1..=300_u64 {
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "reason": format!("evt_{index}")
        }));
    }
    assert_eq!(state.event_hub.latest_id(), 300);

    let mut evicted = SseReader::open(&app, Some("1")).await;
    let frame = evicted.next_frame().await;
    assert_eq!(frame.event.as_deref(), Some("resync_required"));
    assert_eq!(frame.id.as_deref(), Some("300"));
    assert_eq!(frame.data["type"], "resync_required");
    assert_eq!(frame.data["reason"], "last_event_id_evicted");
    assert_eq!(frame.data["current_event_id"], 300);
    assert_eq!(frame.data["revision"], revision);
    state.broadcast(json!({"type": "revision", "revision": revision, "reason": "after_resync"}));
    let live = evicted.next_frame().await;
    assert_eq!(live.id.as_deref(), Some("301"));
    assert_eq!(live.event, None);
    assert_eq!(live.data["reason"], "after_resync");

    for (header_value, expected_reason) in [
        ("not-a-number", "malformed_last_event_id"),
        ("-5", "malformed_last_event_id"),
        ("1.5", "malformed_last_event_id"),
        ("", "malformed_last_event_id"),
        ("999999", "last_event_id_future"),
    ] {
        let mut reader = SseReader::open(&app, Some(header_value)).await;
        let frame = reader.next_frame().await;
        assert_eq!(
            frame.event.as_deref(),
            Some("resync_required"),
            "header {header_value:?}"
        );
        assert_eq!(frame.id.as_deref(), Some("301"), "header {header_value:?}");
        assert_eq!(frame.data["type"], "resync_required");
        assert_eq!(
            frame.data["reason"], expected_reason,
            "header {header_value:?}"
        );
        assert_eq!(frame.data["current_event_id"], 301);
    }
}

#[tokio::test]
async fn sse_slow_lagged_client_receives_resync_required() {
    let (app, state) = test_app(204).await;
    let revision = state.world.lock().await.revision;
    let mut reader = SseReader::open(&app, None).await;
    // Do not poll the live stream while publishing enough events to exceed the
    // bounded broadcast backlog (512 by default).
    for index in 1..=800_u64 {
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "reason": format!("burst_{index}")
        }));
    }
    let initial = reader.next_frame().await;
    assert_eq!(initial.id.as_deref(), Some("0"));
    let resync = reader.next_frame().await;
    assert_eq!(resync.event.as_deref(), Some("resync_required"));
    assert_eq!(resync.id.as_deref(), Some("800"));
    assert_eq!(resync.data["type"], "resync_required");
    assert_eq!(resync.data["reason"], "client_lagged");
    assert_eq!(resync.data["current_event_id"], 800);
    assert_eq!(resync.data["revision"], revision);

    state.broadcast(json!({"type": "revision", "revision": revision, "reason": "post_lag"}));
    let next = reader.next_frame().await;
    assert_eq!(next.id.as_deref(), Some("801"));
    assert_eq!(next.data["reason"], "post_lag");
}

#[tokio::test]
async fn sse_replay_ring_is_bounded_and_eviction_resyncs() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(205, Arc::clone(&store)).await;
    let capacity = state.event_hub.replay_capacity();
    assert!(capacity <= 4096);
    let total = capacity + 37;
    for index in 1..=total {
        state.broadcast(json!({
            "type": "revision",
            "revision": index,
            "reason": "ring"
        }));
    }
    assert_eq!(state.event_hub.ring_len(), capacity.min(total));
    if capacity > 0 {
        let latest = state.event_hub.latest_id();
        let evicted_id = latest - u64::try_from(capacity).unwrap_or(u64::MAX) - 1;
        let mut reader = SseReader::open(&app, Some(&evicted_id.to_string())).await;
        let frame = reader.next_frame().await;
        assert_eq!(frame.event.as_deref(), Some("resync_required"));
        assert_eq!(frame.data["reason"], "last_event_id_evicted");
    }
}
