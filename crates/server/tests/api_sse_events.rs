//! SSE integration tests: epoch-qualified monotonic `id:` frames, bounded
//! `Last-Event-ID` replay within an epoch, restart/epoch isolation, explicit
//! `resync_required` on malformed/evicted/future/other-epoch ids and slow
//! client lag, header edge cases and unrelated payload preservation.

mod common;

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use common::{create_profile, select_profile, test_app, test_app_with_store};
use futures_util::{Stream, StreamExt};
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use tower::ServiceExt;

type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, axum::Error>> + Send>>;

struct SseFrame {
    id: Option<String>,
    event: Option<String>,
    data: Value,
}

impl SseFrame {
    fn id_str(&self) -> &str {
        self.id.as_deref().expect("SSE frame id")
    }

    fn split_id(&self) -> (&str, u64) {
        let (epoch, seq) = self.id_str().split_once('-').expect("epoch-seq id");
        (epoch, seq.parse::<u64>().expect("numeric seq"))
    }

    fn epoch(&self) -> String {
        self.split_id().0.to_string()
    }

    fn seq(&self) -> u64 {
        self.split_id().1
    }
}

struct SseReader {
    stream: ByteStream,
    buffer: String,
}

impl SseReader {
    async fn open(app: &Router, last_event_id: Option<&str>) -> Self {
        match last_event_id {
            Some(last_event_id) => {
                Self::open_with_headers(app, &[("Last-Event-ID", last_event_id)]).await
            }
            None => Self::open_with_headers(app, &[]).await,
        }
    }

    async fn open_with_headers(app: &Router, headers: &[(&str, &str)]) -> Self {
        let mut builder = Request::builder().method(Method::GET).uri("/api/events");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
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
async fn sse_stream_sends_initial_snapshot_and_epoch_monotonic_ids() {
    let (app, state) = test_app(201).await;
    let revision = state.world.lock().await.revision;
    let mut reader = SseReader::open(&app, None).await;
    let initial = reader.next_frame().await;
    let epoch = initial.epoch();
    assert_eq!(initial.id_str(), format!("{epoch}-0"));
    assert_eq!(initial.event, None);
    assert_eq!(initial.data["type"], "revision");
    assert_eq!(initial.data["revision"], revision);
    assert!(state.event_hub.connections_total() >= 1);
    assert!(state.event_hub.subscriber_count() >= 1);

    state.broadcast(json!({
        "type": "revision",
        "revision": revision + 1,
        "reason": "test_one"
    }));
    let one = reader.next_frame().await;
    assert_eq!(one.id_str(), format!("{epoch}-1"));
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
    assert_eq!(two.id_str(), format!("{epoch}-2"));
    assert_eq!(two.data["type"], "tick");
    assert_eq!(two.data["ticks"], 1);
}

#[tokio::test]
async fn sse_last_event_id_replays_without_gaps_or_duplicates() {
    let (app, state) = test_app(202).await;
    let mut reader = SseReader::open(&app, None).await;
    let initial = reader.next_frame().await;
    let epoch = initial.epoch();
    assert_eq!(initial.seq(), 0);

    state.broadcast(json!({"type": "revision", "revision": 2, "reason": "a"}));
    let first = reader.next_frame().await;
    assert_eq!(first.id_str(), format!("{epoch}-1"));
    assert_eq!(first.data["reason"], "a");
    let first_id = first.id_str().to_string();
    drop(reader);

    // Missed while disconnected: notification + catch-up + generic revision.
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

    let mut resumed = SseReader::open(&app, Some(&first_id)).await;
    let replay_one = resumed.next_frame().await;
    assert_eq!(replay_one.id_str(), format!("{epoch}-2"));
    assert_eq!(replay_one.data["type"], "notification");
    assert_eq!(replay_one.data["notification"]["id"], 7);
    let replay_two = resumed.next_frame().await;
    assert_eq!(replay_two.id_str(), format!("{epoch}-3"));
    assert_eq!(replay_two.data["type"], "catchup_progress");
    let replay_three = resumed.next_frame().await;
    assert_eq!(replay_three.id_str(), format!("{epoch}-4"));
    assert_eq!(replay_three.data["reason"], "c");

    // Live events continue after replay exactly once.
    state.broadcast(json!({"type": "revision", "revision": 5, "reason": "live"}));
    let live = resumed.next_frame().await;
    assert_eq!(live.id_str(), format!("{epoch}-5"));
    assert_eq!(live.data["reason"], "live");
    state.broadcast(json!({"type": "revision", "revision": 6, "reason": "live2"}));
    let live_two = resumed.next_frame().await;
    assert_eq!(live_two.id_str(), format!("{epoch}-6"));
    assert_eq!(live_two.data["reason"], "live2");
    assert!(state.event_hub.replayed_events_total() >= 3);

    // Caught-up reconnect (Last-Event-ID == latest) does not resend the old
    // event or an initial snapshot; the next event is only the new one.
    state.broadcast(json!({"type": "revision", "revision": 7, "reason": "after"}));
    let mut caught_up = SseReader::open(&app, Some(&format!("{epoch}-6"))).await;
    let next = caught_up.next_frame().await;
    assert_eq!(next.id_str(), format!("{epoch}-7"));
    assert_eq!(next.data["reason"], "after");

    // Last-Event-ID: <epoch>-0 replays every retained event from the start.
    let mut from_zero = SseReader::open(&app, Some(&format!("{epoch}-0"))).await;
    for expected in 1..=7_u64 {
        let frame = from_zero.next_frame().await;
        assert_eq!(frame.id_str(), format!("{epoch}-{expected}"));
    }
}

#[tokio::test]
async fn sse_duplicate_last_event_id_headers_identical_ok_conflicting_resync() {
    let (app, state) = test_app(208).await;
    let mut initial = SseReader::open(&app, None).await;
    let epoch = initial.next_frame().await.epoch();
    for index in 1..=3_u64 {
        state.broadcast(json!({"type": "revision", "revision": index, "reason": "dup"}));
    }
    drop(initial);

    let header_one = format!("{epoch}-1");
    let identical = SseReader::open_with_headers(
        &app,
        &[
            ("Last-Event-ID", header_one.as_str()),
            ("Last-Event-ID", header_one.as_str()),
        ],
    )
    .await;
    let mut identical = identical;
    let first = identical.next_frame().await;
    assert_eq!(first.id_str(), format!("{epoch}-2"));
    let second = identical.next_frame().await;
    assert_eq!(second.id_str(), format!("{epoch}-3"));

    let header_two = format!("{epoch}-2");
    let mut conflicting = SseReader::open_with_headers(
        &app,
        &[
            ("Last-Event-ID", header_one.as_str()),
            ("Last-Event-ID", header_two.as_str()),
        ],
    )
    .await;
    let frame = conflicting.next_frame().await;
    assert_eq!(frame.event.as_deref(), Some("resync_required"));
    assert_eq!(frame.id_str(), format!("{epoch}-3"));
    assert_eq!(frame.data["reason"], "malformed_last_event_id");
}

#[tokio::test]
async fn sse_malformed_evicted_future_and_other_epoch_ids_resync() {
    let (app, state) = test_app(203).await;
    let revision = {
        let world = state.world.lock().await;
        world.revision
    };
    let mut initial = SseReader::open(&app, None).await;
    let epoch = initial.next_frame().await.epoch();
    for index in 1..=300_u64 {
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "reason": format!("evt_{index}")
        }));
    }
    assert_eq!(state.event_hub.latest_seq(), 300);
    drop(initial);

    let mut evicted = SseReader::open(&app, Some(&format!("{epoch}-1"))).await;
    let frame = evicted.next_frame().await;
    assert_eq!(frame.event.as_deref(), Some("resync_required"));
    assert_eq!(frame.id_str(), format!("{epoch}-300"));
    assert_eq!(frame.data["type"], "resync_required");
    assert_eq!(frame.data["reason"], "last_event_id_evicted");
    assert_eq!(frame.data["current_event_id"], format!("{epoch}-300"));
    assert_eq!(frame.data["revision"], revision);
    assert_eq!(frame.data["speed"], 1);
    assert_eq!(frame.data["active_session"], Value::Null);
    assert!(frame.data["world_time_ms"].is_i64());
    assert!(state.event_hub.resyncs_total() >= 1);
    state.broadcast(json!({"type": "revision", "revision": revision, "reason": "after_resync"}));
    let live = evicted.next_frame().await;
    assert_eq!(live.id_str(), format!("{epoch}-301"));
    assert_eq!(live.event, None);
    assert_eq!(live.data["reason"], "after_resync");

    let future_header = format!("{epoch}-999999");
    for (header_value, expected_reason) in [
        ("not-a-number".to_string(), "malformed_last_event_id"),
        ("-5".to_string(), "malformed_last_event_id"),
        ("1.5".to_string(), "malformed_last_event_id"),
        (String::new(), "malformed_last_event_id"),
        ("1".to_string(), "malformed_last_event_id"),
        ("abc-".to_string(), "malformed_last_event_id"),
        ("abc-1x".to_string(), "malformed_last_event_id"),
        (future_header.clone(), "last_event_id_future"),
        ("abcdef01-50".to_string(), "last_event_id_epoch_mismatch"),
    ] {
        let mut reader = SseReader::open(&app, Some(&header_value)).await;
        let frame = reader.next_frame().await;
        assert_eq!(
            frame.event.as_deref(),
            Some("resync_required"),
            "header {header_value:?}"
        );
        assert_eq!(
            frame.id_str(),
            format!("{epoch}-301"),
            "header {header_value:?}"
        );
        assert_eq!(frame.data["type"], "resync_required");
        assert_eq!(
            frame.data["reason"], expected_reason,
            "header {header_value:?}"
        );
        assert_eq!(
            frame.data["current_event_id"],
            format!("{epoch}-301"),
            "header {header_value:?}"
        );
        assert!(frame.data["world_time_ms"].is_i64());
        assert_eq!(frame.data["speed"], 1);
        assert_eq!(frame.data["active_session"], Value::Null);
    }
}

#[tokio::test]
async fn sse_resync_payload_includes_active_session_status() {
    let (app, state) = test_app(209).await;
    let profile_id = create_profile(&app, "SSE Session", "standard").await;
    let (cookie, _) = select_profile(&app, &profile_id, false).await;
    let session = {
        let world = state.world.lock().await;
        let active = world.active_session.as_ref().expect("active session");
        (
            active.id.clone(),
            active.profile_id.clone(),
            world.world_time_ms,
        )
    };
    let _ = cookie;
    let mut reader = SseReader::open(&app, Some("malformed-id")).await;
    let frame = reader.next_frame().await;
    assert_eq!(frame.event.as_deref(), Some("resync_required"));
    assert_eq!(frame.data["type"], "resync_required");
    assert_eq!(frame.data["reason"], "malformed_last_event_id");
    assert_eq!(frame.data["revision"], {
        let world = state.world.lock().await;
        world.revision
    });
    assert_eq!(frame.data["world_time_ms"], session.2);
    assert_eq!(frame.data["speed"], 1);
    assert_eq!(frame.data["active_session"]["session_id"], session.0);
    assert_eq!(frame.data["active_session"]["profile_id"], session.1);
}

#[tokio::test]
async fn sse_restart_epoch_isolates_stale_last_event_id_in_new_sequence_range() {
    let (app_a, state_a) = test_app(210).await;
    let mut reader_a = SseReader::open(&app_a, None).await;
    let epoch_a = reader_a.next_frame().await.epoch();
    let revision_a = state_a.world.lock().await.revision;
    for index in 1..=5_u64 {
        state_a.broadcast(json!({
            "type": "revision",
            "revision": revision_a,
            "reason": format!("old_{index}")
        }));
    }
    let mut stale_id = String::new();
    for expected in 1..=5_u64 {
        let frame = reader_a.next_frame().await;
        assert_eq!(frame.id_str(), format!("{epoch_a}-{expected}"));
        if expected == 5 {
            stale_id = frame.id_str().to_string();
        }
    }
    drop(reader_a);

    // Simulate a fresh API process that has already published past seq 5, so
    // the stale sequence from process A falls inside process B's range.
    let (app_b, state_b) = test_app(211).await;
    let revision_b = state_b.world.lock().await.revision;
    let mut reader_b = SseReader::open(&app_b, None).await;
    let epoch_b = reader_b.next_frame().await.epoch();
    assert_ne!(epoch_a, epoch_b, "each boot must get a distinct epoch");
    for index in 1..=10_u64 {
        state_b.broadcast(json!({
            "type": "revision",
            "revision": revision_b,
            "reason": format!("new_{index}")
        }));
    }
    for expected in 1..=10_u64 {
        let frame = reader_b.next_frame().await;
        assert_eq!(frame.id_str(), format!("{epoch_b}-{expected}"));
    }
    drop(reader_b);

    // A stale ID from the old process (seq 5 is inside 1..=10) must resync.
    let mut stale = SseReader::open(&app_b, Some(&stale_id)).await;
    let resync = stale.next_frame().await;
    assert_eq!(resync.event.as_deref(), Some("resync_required"));
    assert_eq!(resync.id_str(), format!("{epoch_b}-10"));
    assert_eq!(resync.data["type"], "resync_required");
    assert_eq!(resync.data["reason"], "last_event_id_epoch_mismatch");
    assert_eq!(resync.data["current_event_id"], format!("{epoch_b}-10"));

    // Current-epoch replay remains exact-once.
    let mut valid = SseReader::open(&app_b, Some(&format!("{epoch_b}-8"))).await;
    let replay_one = valid.next_frame().await;
    assert_eq!(replay_one.id_str(), format!("{epoch_b}-9"));
    let replay_two = valid.next_frame().await;
    assert_eq!(replay_two.id_str(), format!("{epoch_b}-10"));
    state_b.broadcast(json!({"type": "revision", "revision": revision_b, "reason": "new_11"}));
    let live = valid.next_frame().await;
    assert_eq!(live.id_str(), format!("{epoch_b}-11"));
}

#[tokio::test]
async fn sse_slow_lagged_client_receives_resync_required() {
    let (app, state) = test_app(204).await;
    let revision = state.world.lock().await.revision;
    let mut reader = SseReader::open(&app, None).await;
    let initial = reader.next_frame().await;
    let epoch = initial.epoch();
    // Do not poll the live stream while publishing enough events to exceed the
    // bounded broadcast backlog (512 by default).
    for index in 1..=800_u64 {
        state.broadcast(json!({
            "type": "revision",
            "revision": revision,
            "reason": format!("burst_{index}")
        }));
    }
    let resync = reader.next_frame().await;
    assert_eq!(resync.event.as_deref(), Some("resync_required"));
    assert_eq!(resync.id_str(), format!("{epoch}-800"));
    assert_eq!(resync.data["type"], "resync_required");
    assert_eq!(resync.data["reason"], "client_lagged");
    assert_eq!(resync.data["current_event_id"], format!("{epoch}-800"));
    assert_eq!(resync.data["revision"], revision);
    assert!(state.event_hub.resyncs_total() >= 1);

    state.broadcast(json!({"type": "revision", "revision": revision, "reason": "post_lag"}));
    let next = reader.next_frame().await;
    assert_eq!(next.id_str(), format!("{epoch}-801"));
    assert_eq!(next.data["reason"], "post_lag");
}

#[tokio::test]
async fn sse_coalesces_revision_burst_delivers_final_revision_and_resumes_without_loss() {
    let (app, state) = test_app(206).await;
    let revision = state.world.lock().await.revision;
    let mut reader = SseReader::open(&app, None).await;
    let initial = reader.next_frame().await;
    let epoch = initial.epoch();

    // Burst of 100 coalescible revision events buffered before the subscriber reads.
    for index in 1..=100_u64 {
        state.broadcast(json!({
            "type": "revision",
            "revision": revision + index,
            "reason": format!("burst_{index}"),
            "coalesce": true
        }));
    }
    let coalesced = reader.next_frame().await;
    assert_eq!(coalesced.id_str(), format!("{epoch}-100"));
    assert_eq!(coalesced.data["revision"], revision + 100);
    assert_eq!(coalesced.data["reason"], "burst_100");
    let coalesced_total = state.event_hub.coalesced_events_total();
    assert!(coalesced_total >= 99, "coalesced {coalesced_total}");

    // Resume from the final delivered revision: no duplicate, next event exact.
    drop(reader);
    let mut resumed = SseReader::open(&app, Some(&format!("{epoch}-100"))).await;
    state.broadcast(json!({
        "type": "revision",
        "revision": revision + 101,
        "reason": "after_burst",
        "coalesce": true
    }));
    let next = resumed.next_frame().await;
    assert_eq!(next.id_str(), format!("{epoch}-101"));
    assert_eq!(next.data["reason"], "after_burst");
    assert_eq!(next.data["revision"], revision + 101);

    // Non-coalescible events between revisions are never dropped/reordered.
    drop(resumed);
    let mut mixed = SseReader::open(&app, None).await;
    let mixed_epoch = mixed.next_frame().await.epoch();
    state.broadcast(json!({
        "type": "revision",
        "revision": revision + 102,
        "reason": "mixed_first",
        "coalesce": true
    }));
    state.broadcast(json!({
        "type": "notification",
        "revision": revision + 102,
        "profile_id": "p_0001",
        "notification": {"id": 9, "kind": "test", "title": "T", "message": "M"}
    }));
    state.broadcast(json!({
        "type": "revision",
        "revision": revision + 103,
        "reason": "mixed_mid",
        "coalesce": true
    }));
    state.broadcast(json!({
        "type": "revision",
        "revision": revision + 104,
        "reason": "mixed_last",
        "coalesce": true
    }));
    let first = mixed.next_frame().await;
    assert_eq!(first.id_str(), format!("{mixed_epoch}-102"));
    assert_eq!(first.data["reason"], "mixed_first");
    let notification = mixed.next_frame().await;
    assert_eq!(notification.id_str(), format!("{mixed_epoch}-103"));
    assert_eq!(notification.data["type"], "notification");
    assert_eq!(notification.data["notification"]["id"], 9);
    let last = mixed.next_frame().await;
    assert_eq!(last.id_str(), format!("{mixed_epoch}-105"));
    assert_eq!(last.data["reason"], "mixed_last");
    assert_eq!(last.data["revision"], revision + 104);

    // Replay ring still contains every published event (resume from before burst).
    let mut replay = SseReader::open(&app, Some(&format!("{mixed_epoch}-102"))).await;
    let replayed_notification = replay.next_frame().await;
    assert_eq!(replayed_notification.id_str(), format!("{mixed_epoch}-103"));
    assert_eq!(replayed_notification.data["type"], "notification");
    let replayed_mid = replay.next_frame().await;
    assert_eq!(replayed_mid.id_str(), format!("{mixed_epoch}-104"));
    assert_eq!(replayed_mid.data["reason"], "mixed_mid");
    let replayed_last = replay.next_frame().await;
    assert_eq!(replayed_last.id_str(), format!("{mixed_epoch}-105"));
    assert_eq!(replayed_last.data["reason"], "mixed_last");
}

#[tokio::test]
async fn sse_replay_ring_is_bounded_and_eviction_resyncs() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(205, Arc::clone(&store)).await;
    let capacity = state.event_hub.replay_capacity();
    assert!(capacity <= 4096);
    let mut initial = SseReader::open(&app, None).await;
    let epoch = initial.next_frame().await.epoch();
    drop(initial);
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
        let latest = state.event_hub.latest_seq();
        let evicted = latest - u64::try_from(capacity).unwrap_or(u64::MAX) - 1;
        let mut reader = SseReader::open(&app, Some(&format!("{epoch}-{evicted}"))).await;
        let frame = reader.next_frame().await;
        assert_eq!(frame.event.as_deref(), Some("resync_required"));
        assert_eq!(frame.data["reason"], "last_event_id_evicted");
    }
}
