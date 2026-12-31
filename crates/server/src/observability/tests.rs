use std::time::Duration;

use super::{
    CLIENT_ERROR_MESSAGE_CHARS, CLIENT_ERROR_STACK_CHARS, Metrics, Observability,
    sanitize_client_error,
};
use crate::dto::ClientErrorReport;

#[test]
fn metrics_count_requests_statuses_and_latency() {
    let metrics = Metrics::default();
    metrics.request_started();
    metrics.request_finished(200, Duration::from_millis(10));
    metrics.request_started();
    metrics.request_finished(404, Duration::from_millis(3));
    metrics.request_started();
    metrics.request_finished(500, Duration::from_millis(25));
    let http = metrics.http_metrics();
    assert_eq!(http.requests_total, 3);
    assert_eq!(http.responses_4xx_total, 1);
    assert_eq!(http.responses_5xx_total, 1);
    assert_eq!(http.in_flight, 0);
    assert_eq!(http.latency_ms_sum, 38);
    assert_eq!(http.latency_ms_max, 25);
}

#[test]
fn metrics_track_tick_latency_and_ticks() {
    let metrics = Metrics::default();
    metrics.record_tick_latency(Duration::from_millis(7), 3);
    metrics.record_tick_latency(Duration::from_millis(2), 1);
    let tick = metrics.tick_latency_metrics();
    assert_eq!(tick.batches_total, 2);
    assert_eq!(tick.ticks_total, 4);
    assert_eq!(tick.last_ms, 2);
    assert_eq!(tick.max_ms, 7);
    assert_eq!(tick.latency_ms_sum, 9);
}

#[test]
fn tick_perf_metrics_record_breakdown_histograms() {
    let metrics = Metrics::default();
    metrics.record_tick_perf(
        Duration::from_millis(120),
        Duration::from_millis(30),
        Duration::from_millis(20),
        Duration::from_millis(70),
        3,
        6,
    );
    metrics.record_tick_perf(
        Duration::from_millis(260),
        Duration::from_millis(80),
        Duration::from_millis(15),
        Duration::from_millis(165),
        1,
        1,
    );
    let perf = metrics.tick_perf_metrics();
    assert_eq!(perf.batch_total_ms.count, 2);
    assert_eq!(perf.batch_total_ms.sum, 380);
    assert_eq!(perf.batch_total_ms.min, 120);
    assert_eq!(perf.batch_total_ms.max, 260);
    assert_eq!(perf.batch_total_ms.p50, 150);
    assert_eq!(perf.batch_total_ms.p95, 500);
    assert_eq!(perf.wait_save_lock_ms.count, 2);
    assert_eq!(perf.wait_save_lock_ms.sum, 110);
    assert_eq!(perf.wait_save_lock_ms.min, 30);
    assert_eq!(perf.wait_save_lock_ms.max, 80);
    assert_eq!(perf.wait_save_lock_ms.p50, 50);
    assert_eq!(perf.wait_world_lock_ms.count, 2);
    assert_eq!(perf.wait_world_lock_ms.sum, 35);
    assert_eq!(perf.work_ms.count, 2);
    assert_eq!(perf.work_ms.sum, 235);
    assert_eq!(perf.ticks_per_batch.count, 2);
    assert_eq!(perf.ticks_per_batch.sum, 4);
    assert_eq!(perf.ticks_per_batch.min, 1);
    assert_eq!(perf.ticks_per_batch.max, 3);
    assert_eq!(perf.ticks_per_batch.p50, 1);
    assert_eq!(perf.ticks_per_batch.p95, 3);
    assert_eq!(perf.ticks_per_batch.p99, 3);
    assert_eq!(perf.backlog_ticks.count, 2);
    assert_eq!(perf.backlog_ticks.sum, 7);
    assert_eq!(perf.backlog_ticks.min, 1);
    assert_eq!(perf.backlog_ticks.max, 6);
    assert_eq!(perf.backlog_ticks.p50, 1);
    assert_eq!(perf.backlog_ticks.p95, 8);
}

#[test]
fn tick_perf_metrics_empty_snapshot_is_zeroed() {
    let metrics = Metrics::default();
    let perf = metrics.tick_perf_metrics();
    assert_eq!(perf.batch_total_ms.count, 0);
    assert_eq!(perf.batch_total_ms.p99, 0);
    assert_eq!(perf.wait_save_lock_ms.sum, 0);
    assert_eq!(perf.wait_world_lock_ms.max, 0);
    assert_eq!(perf.work_ms.min, 0);
    assert_eq!(perf.ticks_per_batch.p50, 0);
    assert_eq!(perf.backlog_ticks.p50, 0);
}

#[test]
fn metrics_track_sse_broadcast_and_client_error_counters() {
    let metrics = Metrics::default();
    metrics.record_broadcast();
    metrics.record_client_error();
    metrics.record_client_error_rate_limited();
    let sse = metrics.sse_metrics(2, 7, 1, 4, 3);
    assert_eq!(sse.coalesced_events_total, 3);
    assert_eq!(sse.subscribers, 2);
    assert_eq!(sse.connections_total, 7);
    assert_eq!(sse.resyncs_total, 1);
    assert_eq!(sse.replayed_events_total, 4);
    assert_eq!(sse.events_broadcast_total, 1);
    let client_errors = metrics.client_error_metrics();
    assert_eq!(client_errors.accepted_total, 1);
    assert_eq!(client_errors.rate_limited_total, 1);
}

#[test]
fn client_error_rate_limit_resets_per_window() {
    let observability = Observability::new(1);
    assert!(observability.allow_client_error(1_000, 2, 100));
    assert!(observability.allow_client_error(1_050, 2, 100));
    assert!(!observability.allow_client_error(1_099, 2, 100));
    assert!(observability.allow_client_error(1_100, 2, 100));
    assert!(observability.allow_client_error(1_150, 2, 100));
    assert!(!observability.allow_client_error(1_199, 2, 100));
    assert!(!observability.allow_client_error(1_200, 0, 100));
}

#[test]
fn sanitize_client_error_truncates_strips_controls_and_query() {
    let long_message = format!(
        "\u{1}hello\n{}",
        "x".repeat(CLIENT_ERROR_MESSAGE_CHARS + 50)
    );
    let long_stack = format!("stack\n{}", "y".repeat(CLIENT_ERROR_STACK_CHARS + 50));
    let report = ClientErrorReport {
        message: long_message,
        stack: Some(long_stack),
        component_stack: Some("  at Component  ".to_string()),
        path: Some("/market?code=SECRET#fragment".to_string()),
    };
    let sanitized = sanitize_client_error(&report).expect("valid report");
    assert_eq!(
        sanitized.message.chars().count(),
        CLIENT_ERROR_MESSAGE_CHARS
    );
    assert!(!sanitized.message.contains('\n'));
    assert_eq!(
        sanitized.stack.unwrap().chars().count(),
        CLIENT_ERROR_STACK_CHARS
    );
    assert_eq!(
        sanitized.component_stack.as_deref(),
        Some("  at Component  ")
    );
    assert_eq!(sanitized.path.as_deref(), Some("/market"));
}

#[test]
fn sanitize_client_error_rejects_empty_message_and_redacts_code_paths() {
    let empty = ClientErrorReport {
        message: " \n\t ".to_string(),
        stack: None,
        component_stack: None,
        path: None,
    };
    assert!(sanitize_client_error(&empty).is_err());
    let report = ClientErrorReport {
        message: "boom".to_string(),
        stack: None,
        component_stack: None,
        path: Some("/api/codes/SECRET-VOUCHER?token=SECRET".to_string()),
    };
    let sanitized = sanitize_client_error(&report).expect("valid report");
    assert_eq!(sanitized.path.as_deref(), Some("/api/codes/<redacted>"));
}
