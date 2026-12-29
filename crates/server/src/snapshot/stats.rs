//! Lock-free persistence counters and point-in-time metric snapshots.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use crate::perf::{PerfHistogram, PerfHistogramSnapshot};

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Persistence phase latency histograms (millisecond scale).
#[derive(Debug)]
struct PersistenceHistograms {
    save_lock_wait: PerfHistogram,
    serialize: PerfHistogram,
    store_save: PerfHistogram,
    save_total: PerfHistogram,
}

impl Default for PersistenceHistograms {
    fn default() -> Self {
        Self {
            save_lock_wait: PerfHistogram::millis(),
            serialize: PerfHistogram::millis(),
            store_save: PerfHistogram::millis(),
            save_total: PerfHistogram::millis(),
        }
    }
}

/// Lock-free persistence counters shared across request and background paths.
#[derive(Debug, Default)]
pub struct PersistenceStats {
    save_attempted: AtomicU64,
    save_succeeded: AtomicU64,
    save_failed: AtomicU64,
    save_skipped_unchanged: AtomicU64,
    save_skipped_stale: AtomicU64,
    tick_persist_requests: AtomicU64,
    tick_persist_coalesced: AtomicU64,
    tick_persist_flushes: AtomicU64,
    last_save_duration_ms: AtomicU64,
    last_serialize_ms: AtomicU64,
    last_store_save_ms: AtomicU64,
    last_serialized_bytes: AtomicU64,
    last_stored_bytes: AtomicU64,
    last_save_lock_wait_ms: AtomicU64,
    max_save_lock_wait_ms: AtomicU64,
    last_world_lock_wait_ms: AtomicU64,
    max_world_lock_wait_ms: AtomicU64,
    last_world_lock_hold_ms: AtomicU64,
    max_world_lock_hold_ms: AtomicU64,
    last_save_success_ms: AtomicI64,
    last_save_failure_ms: AtomicI64,
    journal_attempted: AtomicU64,
    journal_succeeded: AtomicU64,
    journal_failed: AtomicU64,
    journal_skipped_unchanged: AtomicU64,
    journal_delta_bytes_total: AtomicU64,
    last_journal_delta_bytes: AtomicU64,
    last_journal_stored_bytes: AtomicU64,
    last_journal_serialize_ms: AtomicU64,
    last_commit_latency_ms: AtomicU64,
    max_commit_latency_ms: AtomicU64,
    last_commit_header_bytes: AtomicU64,
    last_commit_cow_partition_copy_bytes: AtomicU64,
    last_commit_changed_cow_partitions: AtomicU64,
    last_commit_raw_fields_written: AtomicU64,
    full_snapshot_serializes: AtomicU64,
    histograms: PersistenceHistograms,
}

/// Point-in-time copy of [`PersistenceStats`] for readiness/health/logs and
/// the `/api/metrics` hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PersistenceStatsSnapshot {
    /// Snapshot save attempts that reached serialization (excludes unchanged).
    pub save_attempted: u64,
    /// Successful snapshot store writes.
    pub save_succeeded: u64,
    /// Failed persistence attempts (serialization or store errors).
    pub save_failed: u64,
    /// Attempts skipped because the world matched the last saved fingerprint.
    pub save_skipped_unchanged: u64,
    /// Coalesced tick saves dropped because a newer revision is already stored.
    pub save_skipped_stale: u64,
    /// Tick-boundary coalesced persistence requests.
    pub tick_persist_requests: u64,
    /// Tick requests folded into an already-pending coalesced save.
    pub tick_persist_coalesced: u64,
    /// Coalesced tick save flushes actually attempted.
    pub tick_persist_flushes: u64,
    /// Wall duration of the last persistence attempt in ms.
    pub last_save_duration_ms: u64,
    /// Snapshot serialization duration of the last attempt in ms.
    pub last_serialize_ms: u64,
    /// Store save call duration of the last attempt in ms.
    pub last_store_save_ms: u64,
    /// Serialized uncompressed JSON payload bytes of the last prepared snapshot.
    pub last_serialized_bytes: u64,
    /// Compressed stored envelope bytes of the last prepared snapshot.
    pub last_stored_bytes: u64,
    /// Last wait for the save/commit lock in ms.
    pub last_save_lock_wait_ms: u64,
    /// Maximum observed wait for the save/commit lock in ms.
    pub max_save_lock_wait_ms: u64,
    /// Last wait for the world mutex in persistence paths in ms.
    pub last_world_lock_wait_ms: u64,
    /// Maximum observed wait for the world mutex in persistence paths in ms.
    pub max_world_lock_wait_ms: u64,
    /// Last world mutex hold duration for clone/swap in ms.
    pub last_world_lock_hold_ms: u64,
    /// Maximum observed world mutex hold duration for clone/swap in ms.
    pub max_world_lock_hold_ms: u64,
    /// Real UTC ms of the last successful store save (0 when never).
    pub last_save_success_ms: i64,
    /// Real UTC ms of the last failed persistence attempt (0 when never).
    pub last_save_failure_ms: i64,
    /// Durable journal delta commit attempts.
    pub journal_attempted: u64,
    /// Durable journal delta commits persisted successfully.
    pub journal_succeeded: u64,
    /// Failed journal delta commit attempts (live world rolled back).
    pub journal_failed: u64,
    /// Mutations skipped because the trial world matched the live world.
    pub journal_skipped_unchanged: u64,
    /// Cumulative uncompressed delta payload bytes committed via the journal.
    pub journal_delta_bytes_total: u64,
    /// Uncompressed delta payload bytes of the last journal commit.
    pub last_journal_delta_bytes: u64,
    /// Compressed stored envelope bytes (header + payload) of the last journal
    /// commit.
    pub last_journal_stored_bytes: u64,
    /// Delta serialization duration of the last journal commit in ms.
    pub last_journal_serialize_ms: u64,
    /// Wall duration of the last commit (apply + delta + durable append) in ms.
    pub last_commit_latency_ms: u64,
    /// Maximum observed commit latency in ms.
    pub max_commit_latency_ms: u64,
    /// Size of the shallow `World` header/control block copied as the COW
    /// trial clone (`size_of::<World>()`; persisted partition payloads are
    /// Arc-shared and only copied lazily on mutation).
    pub last_commit_header_bytes: u64,
    /// Inline partition bytes measured as copied by `Arc::make_mut`-style COW
    /// during the last trial apply (`size_of::<T>()` per actually copied
    /// changed partition; nested heap buffers are not included).
    pub last_commit_cow_partition_copy_bytes: u64,
    /// Number of real copy-on-write top-level `World` partitions changed in
    /// the last journal delta (excludes scalar raw header fields).
    pub last_commit_changed_cow_partitions: u64,
    /// Number of scalar raw header patch operations written in the last
    /// journal delta (only changed fields; revision included).
    pub last_commit_raw_fields_written: u64,
    /// Number of full-world snapshot serializations started (checkpoints,
    /// legacy fallback stores, catch-up and operator resets), never hot-path
    /// journal commits.
    pub full_snapshot_serializes: u64,
}

impl PersistenceStats {
    pub(crate) fn record_save_lock_wait(&self, elapsed: Duration) {
        let ms = duration_ms(elapsed);
        self.last_save_lock_wait_ms.store(ms, Ordering::Relaxed);
        self.max_save_lock_wait_ms.fetch_max(ms, Ordering::Relaxed);
        self.histograms.save_lock_wait.record(ms);
    }

    pub(crate) fn record_world_lock_wait(&self, elapsed: Duration) {
        let ms = duration_ms(elapsed);
        self.last_world_lock_wait_ms.store(ms, Ordering::Relaxed);
        self.max_world_lock_wait_ms.fetch_max(ms, Ordering::Relaxed);
    }

    pub(crate) fn record_world_lock_hold(&self, elapsed: Duration) {
        let ms = duration_ms(elapsed);
        self.last_world_lock_hold_ms.store(ms, Ordering::Relaxed);
        self.max_world_lock_hold_ms.fetch_max(ms, Ordering::Relaxed);
    }

    pub(crate) fn record_attempt(&self) {
        self.save_attempted.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_prepared(
        &self,
        serialize_ms: u64,
        serialized_bytes: u64,
        stored_bytes: u64,
    ) {
        self.last_serialize_ms
            .store(serialize_ms, Ordering::Relaxed);
        self.histograms.serialize.record(serialize_ms);
        self.last_serialized_bytes
            .store(serialized_bytes, Ordering::Relaxed);
        self.last_stored_bytes
            .store(stored_bytes, Ordering::Relaxed);
    }

    pub(crate) fn record_store_save(&self, elapsed: Duration) {
        let ms = duration_ms(elapsed);
        self.last_store_save_ms.store(ms, Ordering::Relaxed);
        self.histograms.store_save.record(ms);
    }

    pub(crate) fn record_success(&self, elapsed: Duration, now_ms: i64) {
        self.save_succeeded.fetch_add(1, Ordering::Relaxed);
        let ms = duration_ms(elapsed);
        self.last_save_duration_ms.store(ms, Ordering::Relaxed);
        self.histograms.save_total.record(ms);
        self.last_save_success_ms
            .store(now_ms.max(1), Ordering::Relaxed);
    }

    pub(crate) fn record_failure(&self, elapsed: Duration, now_ms: i64) {
        self.save_failed.fetch_add(1, Ordering::Relaxed);
        let ms = duration_ms(elapsed);
        self.last_save_duration_ms.store(ms, Ordering::Relaxed);
        self.histograms.save_total.record(ms);
        self.last_save_failure_ms
            .store(now_ms.max(1), Ordering::Relaxed);
    }

    pub(crate) fn record_failed_attempt(&self, elapsed: Duration, now_ms: i64) {
        self.save_attempted.fetch_add(1, Ordering::Relaxed);
        self.record_failure(elapsed, now_ms);
    }

    pub(crate) fn record_skipped_unchanged(&self) {
        self.save_skipped_unchanged.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_skipped_stale(&self, elapsed: Duration) {
        self.save_skipped_stale.fetch_add(1, Ordering::Relaxed);
        self.last_save_duration_ms
            .store(duration_ms(elapsed), Ordering::Relaxed);
    }

    pub(crate) fn record_tick_request(&self) {
        self.tick_persist_requests.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_tick_coalesced(&self) {
        self.tick_persist_coalesced.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_tick_flush(&self) {
        self.tick_persist_flushes.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_full_snapshot_serialize(&self) {
        self.full_snapshot_serializes
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_journal_prepared(
        &self,
        serialize_ms: u64,
        delta_bytes: u64,
        stored_bytes: u64,
        changed_cow_partitions: usize,
        raw_fields_written: usize,
        cow_partition_copy_bytes: u64,
    ) {
        self.last_journal_serialize_ms
            .store(serialize_ms, Ordering::Relaxed);
        self.last_journal_delta_bytes
            .store(delta_bytes, Ordering::Relaxed);
        self.last_journal_stored_bytes
            .store(stored_bytes, Ordering::Relaxed);
        self.last_commit_header_bytes.store(
            u64::try_from(std::mem::size_of::<engine::world::World>()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        self.last_commit_cow_partition_copy_bytes
            .store(cow_partition_copy_bytes, Ordering::Relaxed);
        self.last_commit_changed_cow_partitions.store(
            u64::try_from(changed_cow_partitions).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        self.last_commit_raw_fields_written.store(
            u64::try_from(raw_fields_written).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }

    pub(crate) fn record_journal_skipped_unchanged(&self) {
        self.journal_skipped_unchanged
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_journal_success(&self, elapsed: Duration, delta_bytes: u64) {
        self.journal_attempted.fetch_add(1, Ordering::Relaxed);
        self.journal_succeeded.fetch_add(1, Ordering::Relaxed);
        self.journal_delta_bytes_total
            .fetch_add(delta_bytes, Ordering::Relaxed);
        let ms = duration_ms(elapsed);
        self.last_commit_latency_ms.store(ms, Ordering::Relaxed);
        self.max_commit_latency_ms.fetch_max(ms, Ordering::Relaxed);
    }

    pub(crate) fn record_journal_failure(&self, elapsed: Duration) {
        self.journal_attempted.fetch_add(1, Ordering::Relaxed);
        self.journal_failed.fetch_add(1, Ordering::Relaxed);
        let ms = duration_ms(elapsed);
        self.last_commit_latency_ms.store(ms, Ordering::Relaxed);
        self.max_commit_latency_ms.fetch_max(ms, Ordering::Relaxed);
    }

    /// Histogram of save/commit lock wait times in ms.
    #[must_use]
    pub fn save_lock_wait_histogram(&self) -> PerfHistogramSnapshot {
        self.histograms.save_lock_wait.snapshot()
    }

    /// Histogram of snapshot serialization durations in ms.
    #[must_use]
    pub fn serialize_histogram(&self) -> PerfHistogramSnapshot {
        self.histograms.serialize.snapshot()
    }

    /// Histogram of store save call durations in ms.
    #[must_use]
    pub fn store_save_histogram(&self) -> PerfHistogramSnapshot {
        self.histograms.store_save.snapshot()
    }

    /// Histogram of total save attempt durations (success/failure) in ms.
    #[must_use]
    pub fn save_total_histogram(&self) -> PerfHistogramSnapshot {
        self.histograms.save_total.snapshot()
    }

    /// Returns a consistent-enough point-in-time snapshot of all counters for
    /// `/api/ready` extensions, logs and the `/api/metrics` hook.
    #[must_use]
    pub fn snapshot(&self) -> PersistenceStatsSnapshot {
        PersistenceStatsSnapshot {
            save_attempted: self.save_attempted.load(Ordering::Relaxed),
            save_succeeded: self.save_succeeded.load(Ordering::Relaxed),
            save_failed: self.save_failed.load(Ordering::Relaxed),
            save_skipped_unchanged: self.save_skipped_unchanged.load(Ordering::Relaxed),
            save_skipped_stale: self.save_skipped_stale.load(Ordering::Relaxed),
            tick_persist_requests: self.tick_persist_requests.load(Ordering::Relaxed),
            tick_persist_coalesced: self.tick_persist_coalesced.load(Ordering::Relaxed),
            tick_persist_flushes: self.tick_persist_flushes.load(Ordering::Relaxed),
            last_save_duration_ms: self.last_save_duration_ms.load(Ordering::Relaxed),
            last_serialize_ms: self.last_serialize_ms.load(Ordering::Relaxed),
            last_store_save_ms: self.last_store_save_ms.load(Ordering::Relaxed),
            last_serialized_bytes: self.last_serialized_bytes.load(Ordering::Relaxed),
            last_stored_bytes: self.last_stored_bytes.load(Ordering::Relaxed),
            last_save_lock_wait_ms: self.last_save_lock_wait_ms.load(Ordering::Relaxed),
            max_save_lock_wait_ms: self.max_save_lock_wait_ms.load(Ordering::Relaxed),
            last_world_lock_wait_ms: self.last_world_lock_wait_ms.load(Ordering::Relaxed),
            max_world_lock_wait_ms: self.max_world_lock_wait_ms.load(Ordering::Relaxed),
            last_world_lock_hold_ms: self.last_world_lock_hold_ms.load(Ordering::Relaxed),
            max_world_lock_hold_ms: self.max_world_lock_hold_ms.load(Ordering::Relaxed),
            last_save_success_ms: self.last_save_success_ms.load(Ordering::Relaxed),
            last_save_failure_ms: self.last_save_failure_ms.load(Ordering::Relaxed),
            journal_attempted: self.journal_attempted.load(Ordering::Relaxed),
            journal_succeeded: self.journal_succeeded.load(Ordering::Relaxed),
            journal_failed: self.journal_failed.load(Ordering::Relaxed),
            journal_skipped_unchanged: self.journal_skipped_unchanged.load(Ordering::Relaxed),
            journal_delta_bytes_total: self.journal_delta_bytes_total.load(Ordering::Relaxed),
            last_journal_delta_bytes: self.last_journal_delta_bytes.load(Ordering::Relaxed),
            last_journal_stored_bytes: self.last_journal_stored_bytes.load(Ordering::Relaxed),
            last_journal_serialize_ms: self.last_journal_serialize_ms.load(Ordering::Relaxed),
            last_commit_latency_ms: self.last_commit_latency_ms.load(Ordering::Relaxed),
            max_commit_latency_ms: self.max_commit_latency_ms.load(Ordering::Relaxed),
            last_commit_header_bytes: self.last_commit_header_bytes.load(Ordering::Relaxed),
            last_commit_cow_partition_copy_bytes: self
                .last_commit_cow_partition_copy_bytes
                .load(Ordering::Relaxed),
            last_commit_changed_cow_partitions: self
                .last_commit_changed_cow_partitions
                .load(Ordering::Relaxed),
            last_commit_raw_fields_written: self
                .last_commit_raw_fields_written
                .load(Ordering::Relaxed),
            full_snapshot_serializes: self.full_snapshot_serializes.load(Ordering::Relaxed),
        }
    }
}
