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
