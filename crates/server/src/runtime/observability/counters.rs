//! Lock-free HTTP/SSE/client-error/tick counters and process observability state.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::runtime::observability::types::{
    ClientErrorMetrics, EconomyTickLatencyMetrics, HttpMetrics, SseMetrics,
};
use crate::runtime::perf::{PerfHistogram, PerfHistogramSnapshot};

pub(crate) fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Per tick lock-slice time breakdown histograms (wait for locks vs engine work).
#[derive(Debug)]
pub struct TickPerfMetrics {
    batch_total_ms: PerfHistogram,
    wait_save_lock_ms: PerfHistogram,
    wait_world_lock_ms: PerfHistogram,
    work_ms: PerfHistogram,
    ticks_per_batch: PerfHistogram,
    backlog_ticks: PerfHistogram,
}

impl Default for TickPerfMetrics {
    fn default() -> Self {
        Self {
            batch_total_ms: PerfHistogram::millis(),
            wait_save_lock_ms: PerfHistogram::millis(),
            wait_world_lock_ms: PerfHistogram::millis(),
            work_ms: PerfHistogram::millis(),
            ticks_per_batch: PerfHistogram::counts(),
            backlog_ticks: PerfHistogram::counts(),
        }
    }
}

/// Point-in-time snapshot of [`TickPerfMetrics`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TickPerfMetricsSnapshot {
    /// Tick lock-slice batch duration histograms in ms.
    pub batch_total_ms: PerfHistogramSnapshot,
    /// Wait for `tick_commit_lock` (trial-commit serialization) histograms in
    /// ms; field name retained for API compatibility.
    pub wait_save_lock_ms: PerfHistogramSnapshot,
    /// Wait for `world` mutex histograms in ms.
    pub wait_world_lock_ms: PerfHistogramSnapshot,
    /// World advance work histograms in ms.
    pub work_ms: PerfHistogramSnapshot,
    /// Ticks per lock slice histograms (count scale).
    pub ticks_per_batch: PerfHistogramSnapshot,
    /// Due ticks pending before each lock slice (count scale).
    pub backlog_ticks: PerfHistogramSnapshot,
}

impl TickPerfMetrics {
    /// Records one tick lock-slice breakdown.
    fn record_batch(
        &self,
        batch_total: Duration,
        wait_save_lock: Duration,
        wait_world_lock: Duration,
        work: Duration,
        ticks: u64,
        backlog_ticks: u64,
    ) {
        self.batch_total_ms.record(duration_ms(batch_total));
        self.wait_save_lock_ms.record(duration_ms(wait_save_lock));
        self.wait_world_lock_ms.record(duration_ms(wait_world_lock));
        self.work_ms.record(duration_ms(work));
        self.ticks_per_batch.record(ticks);
        self.backlog_ticks.record(backlog_ticks);
    }

    /// Returns a point-in-time snapshot of all tick breakdown histograms.
    #[must_use]
    pub fn snapshot(&self) -> TickPerfMetricsSnapshot {
        TickPerfMetricsSnapshot {
            batch_total_ms: self.batch_total_ms.snapshot(),
            wait_save_lock_ms: self.wait_save_lock_ms.snapshot(),
            wait_world_lock_ms: self.wait_world_lock_ms.snapshot(),
            work_ms: self.work_ms.snapshot(),
            ticks_per_batch: self.ticks_per_batch.snapshot(),
            backlog_ticks: self.backlog_ticks.snapshot(),
        }
    }
}

/// Lock-free in-process counters exposed by `GET /api/metrics`.
#[derive(Debug, Default)]
pub struct Metrics {
    http_requests_total: AtomicU64,
    http_responses_4xx_total: AtomicU64,
    http_responses_5xx_total: AtomicU64,
    http_in_flight: AtomicU64,
    http_latency_ms_sum: AtomicU64,
    http_latency_ms_max: AtomicU64,
    sse_events_broadcast_total: AtomicU64,
    client_error_accepted_total: AtomicU64,
    client_error_rate_limited_total: AtomicU64,
    tick_batches_total: AtomicU64,
    tick_ticks_total: AtomicU64,
    tick_latency_ms_last: AtomicU64,
    tick_latency_ms_max: AtomicU64,
    tick_latency_ms_sum: AtomicU64,
    tick_perf: TickPerfMetrics,
}

impl Metrics {
    /// Records the start of an HTTP request (total and in-flight gauges).
    pub fn request_started(&self) {
        self.http_requests_total.fetch_add(1, Ordering::Relaxed);
        self.http_in_flight.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a completed HTTP response and its latency.
    pub fn request_finished(&self, status: u16, elapsed: Duration) {
        let _ = self
            .http_in_flight
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                Some(value.saturating_sub(1))
            });
        let latency_ms = duration_ms(elapsed);
        self.http_latency_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
        self.http_latency_ms_max
            .fetch_max(latency_ms, Ordering::Relaxed);
        if (400..=499).contains(&status) {
            self.http_responses_4xx_total
                .fetch_add(1, Ordering::Relaxed);
        }
        if (500..=599).contains(&status) {
            self.http_responses_5xx_total
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Records one broadcast event emitted to SSE subscribers.
    pub fn record_broadcast(&self) {
        self.sse_events_broadcast_total
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Records one accepted client error report.
    pub fn record_client_error(&self) {
        self.client_error_accepted_total
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Records one client error report rejected by the rate limiter.
    pub fn record_client_error_rate_limited(&self) {
        self.client_error_rate_limited_total
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Records one tick batch latency and the number of ticks advanced.
    pub fn record_tick_latency(&self, elapsed: Duration, ticks: u64) {
        let latency_ms = duration_ms(elapsed);
        self.tick_batches_total.fetch_add(1, Ordering::Relaxed);
        self.tick_ticks_total.fetch_add(ticks, Ordering::Relaxed);
        self.tick_latency_ms_last
            .store(latency_ms, Ordering::Relaxed);
        self.tick_latency_ms_sum
            .fetch_add(latency_ms, Ordering::Relaxed);
        self.tick_latency_ms_max
            .fetch_max(latency_ms, Ordering::Relaxed);
    }

    /// Records one tick lock-slice time breakdown histograms.
    pub fn record_tick_perf(
        &self,
        batch_total: Duration,
        wait_save_lock: Duration,
        wait_world_lock: Duration,
        work: Duration,
        ticks: u64,
        backlog_ticks: u64,
    ) {
        self.tick_perf.record_batch(
            batch_total,
            wait_save_lock,
            wait_world_lock,
            work,
            ticks,
            backlog_ticks,
        );
    }

    /// Snapshot of tick batch time breakdown histograms.
    #[must_use]
    pub fn tick_perf_metrics(&self) -> TickPerfMetricsSnapshot {
        self.tick_perf.snapshot()
    }

    /// Snapshot of tick batch latency counters.
    #[must_use]
    pub fn tick_latency_metrics(&self) -> EconomyTickLatencyMetrics {
        EconomyTickLatencyMetrics {
            batches_total: self.tick_batches_total.load(Ordering::Relaxed),
            ticks_total: self.tick_ticks_total.load(Ordering::Relaxed),
            last_ms: self.tick_latency_ms_last.load(Ordering::Relaxed),
            max_ms: self.tick_latency_ms_max.load(Ordering::Relaxed),
            latency_ms_sum: self.tick_latency_ms_sum.load(Ordering::Relaxed),
        }
    }

    /// Snapshot of HTTP request counters/latency.
    #[must_use]
    pub fn http_metrics(&self) -> HttpMetrics {
        HttpMetrics {
            requests_total: self.http_requests_total.load(Ordering::Relaxed),
            responses_4xx_total: self.http_responses_4xx_total.load(Ordering::Relaxed),
            responses_5xx_total: self.http_responses_5xx_total.load(Ordering::Relaxed),
            in_flight: self.http_in_flight.load(Ordering::Relaxed),
            latency_ms_sum: self.http_latency_ms_sum.load(Ordering::Relaxed),
            latency_ms_max: self.http_latency_ms_max.load(Ordering::Relaxed),
        }
    }

    /// Snapshot of SSE subscriber/hub counters and broadcast total.
    #[must_use]
    pub fn sse_metrics(
        &self,
        subscribers: usize,
        connections_total: u64,
        resyncs_total: u64,
        replayed_events_total: u64,
        coalesced_events_total: u64,
    ) -> SseMetrics {
        SseMetrics {
            subscribers,
            connections_total,
            resyncs_total,
            replayed_events_total,
            coalesced_events_total,
            events_broadcast_total: self.sse_events_broadcast_total.load(Ordering::Relaxed),
        }
    }

    /// Snapshot of client error report counters.
    #[must_use]
    pub fn client_error_metrics(&self) -> ClientErrorMetrics {
        ClientErrorMetrics {
            accepted_total: self.client_error_accepted_total.load(Ordering::Relaxed),
            rate_limited_total: self.client_error_rate_limited_total.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Default)]
struct ClientErrorWindow {
    window_start_ms: i64,
    count: u32,
}

/// Process-wide observability state.
#[derive(Debug)]
pub struct Observability {
    started_at_ms: i64,
    metrics: Metrics,
    client_error_window: Mutex<ClientErrorWindow>,
}

impl Observability {
    /// Creates observability state with the given process start timestamp.
    #[must_use]
    pub fn new(started_at_ms: i64) -> Self {
        Self {
            started_at_ms,
            metrics: Metrics::default(),
            client_error_window: Mutex::new(ClientErrorWindow::default()),
        }
    }

    /// Process start timestamp (UTC milliseconds) used for uptime.
    #[must_use]
    pub fn started_at_ms(&self) -> i64 {
        self.started_at_ms
    }

    /// Shared metrics counters.
    #[must_use]
    pub fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    /// Bounded fixed-window rate limiter for `POST /api/client-errors`.
    /// Returns `true` when the report is allowed.
    #[must_use]
    pub fn allow_client_error(&self, now_ms: i64, limit: u32, window_ms: i64) -> bool {
        let mut window = self
            .client_error_window
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let elapsed = now_ms.saturating_sub(window.window_start_ms);
        if window.window_start_ms == 0 || elapsed < 0 || elapsed >= window_ms {
            window.window_start_ms = now_ms;
            window.count = 0;
        }
        if window.count >= limit {
            return false;
        }
        window.count = window.count.saturating_add(1);
        true
    }
}
