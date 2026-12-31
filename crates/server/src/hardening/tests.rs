use std::time::Duration;

use axum::extract::ConnectInfo;
use axum::http::{Extensions, HeaderMap, HeaderValue, header};

use super::{
    FixedWindowLimiter, HardeningConfig, HardeningState, LimitDecision, client_key,
    is_lazy_mutating_get_path, is_sse_stream_path,
};

#[test]
fn mutation_limiter_allows_budget_denies_next_and_resets_window() {
    let limiter = FixedWindowLimiter::new(2, Duration::from_secs(60), 16);
    assert_eq!(limiter.try_acquire("a", 1_000), LimitDecision::allowed());
    assert_eq!(limiter.try_acquire("a", 2_000), LimitDecision::allowed());
    let denied = limiter.try_acquire("a", 3_000);
    assert!(!denied.allowed);
    assert_eq!(denied.retry_after_secs, 58);
    assert_eq!(limiter.try_acquire("b", 3_000), LimitDecision::allowed());
    // Window started at 1_000ms and expires at 61_000ms.
    assert_eq!(limiter.try_acquire("a", 61_000), LimitDecision::allowed());
}

#[test]
fn failure_limiter_allows_initial_failures_then_throttles_until_expiry() {
    let limiter = FixedWindowLimiter::new(2, Duration::from_secs(60), 16);
    assert_eq!(limiter.record_failure("a", 1_000), LimitDecision::allowed());
    assert_eq!(limiter.record_failure("a", 2_000), LimitDecision::allowed());
    let denied = limiter.record_failure("a", 3_000);
    assert!(!denied.allowed);
    assert_eq!(denied.retry_after_secs, 58);
    let still_denied = limiter.record_failure("a", 10_000);
    assert!(!still_denied.allowed);
    assert_eq!(still_denied.retry_after_secs, 51);
    assert_eq!(
        limiter.record_failure("a", 61_000),
        LimitDecision::allowed()
    );
}

#[test]
fn failure_reset_clears_client_history() {
    let limiter = FixedWindowLimiter::new(1, Duration::from_secs(60), 16);
    assert_eq!(limiter.record_failure("a", 1_000), LimitDecision::allowed());
    assert!(!limiter.record_failure("a", 2_000).allowed);
    limiter.reset("a");
    assert_eq!(limiter.record_failure("a", 3_000), LimitDecision::allowed());
}

#[test]
fn limiter_evicts_oldest_key_when_bounded_capacity_is_full() {
    let limiter = FixedWindowLimiter::new(1, Duration::from_secs(60), 2);
    assert_eq!(limiter.try_acquire("a", 1_000), LimitDecision::allowed());
    assert_eq!(limiter.try_acquire("b", 2_000), LimitDecision::allowed());
    assert_eq!(limiter.try_acquire("c", 3_000), LimitDecision::allowed());
    // "a" was the oldest entry and got evicted, so it has a fresh budget.
    assert_eq!(limiter.try_acquire("a", 4_000), LimitDecision::allowed());
}

#[test]
fn operator_failures_combine_client_and_global_throttles() {
    let mut config = HardeningConfig::permissive_for_tests();
    config.operator_auth_max_failures = 1;
    config.operator_auth_global_max_failures = 2;
    config.operator_auth_window = Duration::from_secs(60);
    let state = HardeningState::new(config.limits);
    assert_eq!(
        state.record_operator_failure("a", 1_000),
        LimitDecision::allowed()
    );
    let second = state.record_operator_failure("b", 2_000);
    assert_eq!(second, LimitDecision::allowed());
    // Client "b" exhausts its own budget; client "c" hits the global cap.
    let client_denied = state.record_operator_failure("b", 3_000);
    assert!(!client_denied.allowed);
    let global_denied = state.record_operator_failure("c", 3_000);
    assert!(!global_denied.allowed);
    // Resetting client "a" does not reset the global failure window.
    state.reset_operator_failures("a");
    assert!(!state.record_operator_failure("a", 4_000).allowed);
}

#[test]
fn client_key_uses_rightmost_forwarded_ip_only_when_trusted() {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::HeaderName::from_static("x-forwarded-for"),
        HeaderValue::from_static("198.51.100.7, 203.0.113.9"),
    );
    let mut extensions = Extensions::new();
    extensions.insert(ConnectInfo(std::net::SocketAddr::from((
        [127, 0, 0, 1],
        8080,
    ))));
    // Rightmost entry is the address appended by the nearest edge proxy;
    // a client-supplied leftmost value cannot override it.
    assert_eq!(client_key(true, &headers, &extensions), "203.0.113.9");
    assert_eq!(client_key(false, &headers, &extensions), "127.0.0.1");

    headers.insert(
        header::HeaderName::from_static("x-forwarded-for"),
        HeaderValue::from_static(" 2001:db8::1 "),
    );
    assert_eq!(client_key(true, &headers, &extensions), "2001:db8::1");

    headers.insert(
        header::HeaderName::from_static("x-forwarded-for"),
        HeaderValue::from_static("203.0.113.9, not-an-ip"),
    );
    assert_eq!(client_key(true, &headers, &extensions), "127.0.0.1");
    headers.insert(
        header::HeaderName::from_static("x-forwarded-for"),
        HeaderValue::from_static(""),
    );
    assert_eq!(client_key(true, &headers, &extensions), "127.0.0.1");
    assert_eq!(
        client_key(true, &HeaderMap::new(), &Extensions::new()),
        "unknown"
    );
}

#[test]
fn failure_outcome_marks_only_first_throttled_attempt() {
    let mut config = HardeningConfig::permissive_for_tests();
    config.operator_auth_max_failures = 1;
    config.operator_auth_global_max_failures = 10;
    config.operator_auth_window = Duration::from_secs(60);
    let state = HardeningState::new(config.limits);
    let first = state.record_operator_failure_outcome("a", 1_000);
    assert!(first.decision.allowed);
    assert!(!first.newly_throttled);
    let throttled = state.record_operator_failure_outcome("a", 2_000);
    assert!(!throttled.decision.allowed);
    assert!(throttled.newly_throttled);
    let repeat = state.record_operator_failure_outcome("a", 3_000);
    assert!(!repeat.decision.allowed);
    assert!(!repeat.newly_throttled);
}

#[test]
fn read_limiter_is_separate_from_mutation_budget() {
    let mut config = HardeningConfig::permissive_for_tests();
    config.read_rate_limit_per_minute = 1;
    config.mutation_rate_limit_per_minute = 1;
    config.mutation_rate_limit_window = Duration::from_secs(60);
    let state = HardeningState::new(config.limits);
    assert!(state.check_read("a", 1_000).allowed);
    assert!(!state.check_read("a", 2_000).allowed);
    assert!(state.check_mutation("a", 2_000).allowed);
    assert!(!state.check_mutation("a", 3_000).allowed);
}

#[test]
fn lazy_mutating_get_path_matches_only_pedigree() {
    assert!(is_lazy_mutating_get_path("/api/items/inst_1/pedigree"));
    assert!(is_lazy_mutating_get_path("/items/inst_1/pedigree"));
    assert!(!is_lazy_mutating_get_path("/api/items/inst_1/pedigree/"));
    assert!(!is_lazy_mutating_get_path("/api/items//pedigree"));
    assert!(!is_lazy_mutating_get_path(
        "/api/items/inst_1/stickers/apply"
    ));
    assert!(!is_lazy_mutating_get_path("/api/world/status"));
}

#[test]
fn sse_path_matcher_covers_events_and_book_stream_only() {
    assert!(is_sse_stream_path("/api/events"));
    assert!(is_sse_stream_path("/events"));
    assert!(is_sse_stream_path(
        "/api/market/items/sticker-34_stack/book/stream"
    ));
    assert!(is_sse_stream_path("/market/items/sku/book/stream"));
    assert!(!is_sse_stream_path("/api/market/items//book/stream"));
    assert!(!is_sse_stream_path(
        "/api/market/items/sku/book/stream/extra"
    ));
    assert!(!is_sse_stream_path("/api/market/items/sku/book"));
    assert!(!is_sse_stream_path("/api/world/status"));
}

#[test]
fn sse_permits_are_capped_and_released_on_drop() {
    let mut config = HardeningConfig::permissive_for_tests();
    config.sse_max_subscribers = 2;
    let state = std::sync::Arc::new(HardeningState::new(config.limits));
    let first = state.try_acquire_sse().expect("first subscriber");
    assert_eq!(state.active_sse_subscribers(), 1);
    let second = state.try_acquire_sse().expect("second subscriber");
    assert_eq!(state.active_sse_subscribers(), 2);
    assert!(state.try_acquire_sse().is_none());
    drop(first);
    assert_eq!(state.active_sse_subscribers(), 1);
    let replacement = state.try_acquire_sse().expect("slot after drop");
    assert_eq!(state.active_sse_subscribers(), 2);
    drop(second);
    drop(replacement);
    assert_eq!(state.active_sse_subscribers(), 0);
}

#[test]
fn permissive_test_config_keeps_production_lifetimes_but_high_budgets() {
    let config = HardeningConfig::permissive_for_tests();
    assert_eq!(config.session_max_age_secs, 168 * 3_600);
    assert!(config.trust_proxy_headers);
    assert_eq!(config.mutation_rate_limit_per_minute, u32::MAX);
    assert_eq!(config.read_rate_limit_per_minute, u32::MAX);
    assert_eq!(config.operator_auth_max_failures, u32::MAX);
    assert_eq!(config.sse_max_subscribers, 1_024);
}
