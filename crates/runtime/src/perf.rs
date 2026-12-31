//! Bounded lock-free latency histograms for tick and persistence telemetry.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Maximum number of fixed atomic bucket counters (bounds + overflow).
const MAX_BUCKETS: usize = 18;

/// Millisecond latency bucket upper bounds (inclusive).
const MILLIS_BOUNDS: [u64; 17] = [
    1, 2, 5, 10, 25, 50, 100, 150, 250, 500, 1_000, 2_000, 5_000, 10_000, 20_000, 30_000, 60_000,
];

/// Integer count bucket upper bounds (e.g. ticks per batch).
const COUNT_BOUNDS: [u64; 15] = [1, 2, 3, 4, 5, 8, 12, 16, 24, 32, 48, 64, 96, 128, 256];

/// Point-in-time snapshot of one [`PerfHistogram`].
///
/// Percentiles are nearest-rank bucket upper bounds (except overflow, where
/// `max` is returned); `min` and `max` are exact observed values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PerfHistogramSnapshot {
    /// Number of recorded observations.
    pub count: u64,
    /// Sum of recorded observations.
    pub sum: u64,
    /// Exact minimum observation (0 when empty).
    pub min: u64,
    /// Exact maximum observation (0 when empty).
    pub max: u64,
    /// 50th percentile (nearest-rank bucket upper bound).
    pub p50: u64,
    /// 95th percentile (nearest-rank bucket upper bound).
    pub p95: u64,
    /// 99th percentile (nearest-rank bucket upper bound).
    pub p99: u64,
}

/// Lock-free bounded histogram backed by fixed-size atomic bucket counters.
///
/// Memory usage is bounded by [`MAX_BUCKETS`] atomic counters regardless of
/// how many observations are recorded.
#[derive(Debug)]
pub struct PerfHistogram {
    bounds: &'static [u64],
    buckets: [AtomicU64; MAX_BUCKETS],
    count: AtomicU64,
    sum: AtomicU64,
    min: AtomicU64,
    max: AtomicU64,
}

impl PerfHistogram {
    /// Creates a histogram with millisecond bucket bounds.
    #[must_use]
    pub fn millis() -> Self {
        Self::new(&MILLIS_BOUNDS)
    }

    /// Creates a histogram with integer count bucket bounds (ticks/batch).
    #[must_use]
    pub fn counts() -> Self {
        Self::new(&COUNT_BOUNDS)
    }

    fn new(bounds: &'static [u64]) -> Self {
        assert!(
            bounds.len() < MAX_BUCKETS,
            "histogram requires at most {} bounds, got {}",
            MAX_BUCKETS - 1,
            bounds.len()
        );
        assert!(
            bounds.windows(2).all(|pair| pair[0] < pair[1]),
            "histogram bounds must be strictly ascending"
        );
        Self {
            bounds,
            buckets: std::array::from_fn(|_| AtomicU64::new(0)),
            count: AtomicU64::new(0),
            sum: AtomicU64::new(0),
            min: AtomicU64::new(u64::MAX),
            max: AtomicU64::new(0),
        }
    }

    /// Records one observation into its bucket and aggregate counters.
    pub fn record(&self, value: u64) {
        let bucket = self.bounds.partition_point(|&bound| bound < value);
        self.buckets[bucket].fetch_add(1, Ordering::Relaxed);
        self.sum.fetch_add(value, Ordering::Relaxed);
        self.min.fetch_min(value, Ordering::Relaxed);
        self.max.fetch_max(value, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
    }

    /// Returns a point-in-time snapshot (zeros when empty).
    #[must_use]
    pub fn snapshot(&self) -> PerfHistogramSnapshot {
        let count = self.count.load(Ordering::Relaxed);
        if count == 0 {
            return PerfHistogramSnapshot::default();
        }
        let max = self.max.load(Ordering::Relaxed);
        let raw_min = self.min.load(Ordering::Relaxed);
        let min = if raw_min == u64::MAX { max } else { raw_min };
        PerfHistogramSnapshot {
            count,
            sum: self.sum.load(Ordering::Relaxed),
            min,
            max,
            p50: self.percentile(count, 50),
            p95: self.percentile(count, 95),
            p99: self.percentile(count, 99),
        }
    }

    fn percentile(&self, count: u64, pct: u64) -> u64 {
        if count == 0 {
            return 0;
        }
        let rank = (u128::from(count) * u128::from(pct)).div_ceil(100).max(1);
        let mut cumulative = 0u128;
        for (index, bound) in self.bounds.iter().enumerate() {
            cumulative += u128::from(self.buckets[index].load(Ordering::Relaxed));
            if cumulative >= rank {
                return *bound;
            }
        }
        self.max.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::PerfHistogram;

    fn assert_empty(snapshot: super::PerfHistogramSnapshot) {
        assert_eq!(snapshot.count, 0);
        assert_eq!(snapshot.sum, 0);
        assert_eq!(snapshot.min, 0);
        assert_eq!(snapshot.max, 0);
        assert_eq!(snapshot.p50, 0);
        assert_eq!(snapshot.p95, 0);
        assert_eq!(snapshot.p99, 0);
    }

    #[test]
    fn empty_histogram_snapshots_zeros() {
        assert_empty(PerfHistogram::millis().snapshot());
        assert_empty(PerfHistogram::counts().snapshot());
    }

    #[test]
    fn single_value_reports_exact_stats_and_bucket_upper_bound() {
        let millis = PerfHistogram::millis();
        millis.record(7);
        let snapshot = millis.snapshot();
        assert_eq!(snapshot.count, 1);
        assert_eq!(snapshot.sum, 7);
        assert_eq!(snapshot.min, 7);
        assert_eq!(snapshot.max, 7);
        // 7 ms falls into the bucket with upper bound 10 ms.
        assert_eq!(snapshot.p50, 10);
        assert_eq!(snapshot.p95, 10);
        assert_eq!(snapshot.p99, 10);

        let counts = PerfHistogram::counts();
        counts.record(1);
        let snapshot = counts.snapshot();
        assert_eq!(snapshot.count, 1);
        assert_eq!(snapshot.sum, 1);
        assert_eq!(snapshot.min, 1);
        assert_eq!(snapshot.max, 1);
        assert_eq!(snapshot.p50, 1);
        assert_eq!(snapshot.p95, 1);
        assert_eq!(snapshot.p99, 1);
    }

    #[test]
    fn bucket_boundaries_are_upper_inclusive() {
        for &(value, expected_percentile) in &[
            (0u64, 1u64),
            (1, 1),
            (2, 2),
            (3, 5),
            (5, 5),
            (6, 10),
            (10, 10),
            (25, 25),
            (26, 50),
            (50, 50),
            (100, 100),
            (101, 150),
            (150, 150),
            (250, 250),
            (500, 500),
            (1_000, 1_000),
            (2_000, 2_000),
            (5_000, 5_000),
            (10_000, 10_000),
            (20_000, 20_000),
            (30_000, 30_000),
            (60_000, 60_000),
        ] {
            let histogram = PerfHistogram::millis();
            histogram.record(value);
            let snapshot = histogram.snapshot();
            assert_eq!(snapshot.count, 1, "value {value}");
            assert_eq!(snapshot.sum, value, "value {value}");
            assert_eq!(snapshot.min, value, "value {value}");
            assert_eq!(snapshot.max, value, "value {value}");
            assert_eq!(snapshot.p50, expected_percentile, "value {value}");
            assert_eq!(snapshot.p95, expected_percentile, "value {value}");
            assert_eq!(snapshot.p99, expected_percentile, "value {value}");
        }

        for &(value, expected_percentile) in &[
            (1u64, 1u64),
            (2, 2),
            (3, 3),
            (4, 4),
            (5, 5),
            (6, 8),
            (8, 8),
            (9, 12),
            (12, 12),
            (16, 16),
            (24, 24),
            (32, 32),
            (48, 48),
            (64, 64),
            (96, 96),
            (128, 128),
            (256, 256),
        ] {
            let histogram = PerfHistogram::counts();
            histogram.record(value);
            let snapshot = histogram.snapshot();
            assert_eq!(snapshot.min, value);
            assert_eq!(snapshot.max, value);
            assert_eq!(snapshot.p50, expected_percentile, "value {value}");
        }
    }

    #[test]
    fn percentiles_p50_p95_p99_use_nearest_rank() {
        let histogram = PerfHistogram::counts();
        for value in 1..=100 {
            histogram.record(value);
        }
        let snapshot = histogram.snapshot();
        assert_eq!(snapshot.count, 100);
        assert_eq!(snapshot.sum, 5_050);
        assert_eq!(snapshot.min, 1);
        assert_eq!(snapshot.max, 100);
        // rank 50 -> value 50 -> bucket upper bound 64
        assert_eq!(snapshot.p50, 64);
        // rank 95 -> value 95 -> bucket upper bound 96
        assert_eq!(snapshot.p95, 96);
        // rank 99 -> value 99 -> bucket upper bound 128
        assert_eq!(snapshot.p99, 128);
    }

    #[test]
    fn overflow_bucket_preserves_exact_max_and_percentile_falls_back_to_max() {
        let millis = PerfHistogram::millis();
        for value in [10, 100, 70_000, 90_000] {
            millis.record(value);
        }
        let snapshot = millis.snapshot();
        assert_eq!(snapshot.count, 4);
        assert_eq!(snapshot.sum, 160_110);
        assert_eq!(snapshot.min, 10);
        assert_eq!(snapshot.max, 90_000);
        assert_eq!(snapshot.p50, 100);
        assert_eq!(snapshot.p95, 90_000);
        assert_eq!(snapshot.p99, 90_000);

        let counts = PerfHistogram::counts();
        counts.record(1_000);
        let snapshot = counts.snapshot();
        assert_eq!(snapshot.count, 1);
        assert_eq!(snapshot.min, 1_000);
        assert_eq!(snapshot.max, 1_000);
        assert_eq!(snapshot.p50, 1_000);
        assert_eq!(snapshot.p95, 1_000);
        assert_eq!(snapshot.p99, 1_000);
    }

    #[test]
    fn concurrent_records_do_not_lose_count_or_sum() {
        let histogram = Arc::new(PerfHistogram::millis());
        let threads = 4usize;
        let per_thread = 2_500u64;
        std::thread::scope(|scope| {
            for thread_index in 0..threads {
                let histogram = Arc::clone(&histogram);
                scope.spawn(move || {
                    let base = u64::try_from(thread_index).unwrap_or(0);
                    for offset in 0..per_thread {
                        histogram.record(base * 10 + (offset % 10) + 1);
                    }
                });
            }
        });
        let snapshot = histogram.snapshot();
        let expected_count = u64::try_from(threads).unwrap_or(0) * per_thread;
        assert_eq!(snapshot.count, expected_count);
        let mut expected_sum = 0u64;
        for thread_index in 0..u64::try_from(threads).unwrap_or(0) {
            for offset in 0..per_thread {
                expected_sum += thread_index * 10 + (offset % 10) + 1;
            }
        }
        assert_eq!(snapshot.sum, expected_sum);
        assert_eq!(snapshot.min, 1);
        assert_eq!(snapshot.max, 40);
    }
}
