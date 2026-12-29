//! Shared deterministic helpers used across engine subsystems.

use std::hash::{BuildHasherDefault, Hasher};

use domain::rng::StreamRng;

/// Fast deterministic non-cryptographic FNV-1a hasher for transient lookup
/// tables keyed by already-bounded internal ids/SKU strings.
#[derive(Clone, Copy)]
pub(crate) struct FastHasher(u64);

impl Default for FastHasher {
    fn default() -> Self {
        Self(0xCBF2_9CE4_8422_2325)
    }
}

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut hash = self.0;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        self.0 = hash;
    }
}

pub(crate) type FastBuildHasher = BuildHasherDefault<FastHasher>;
pub(crate) type FastHashMap<K, V> = std::collections::HashMap<K, V, FastBuildHasher>;
pub(crate) type FastHashSet<T> = std::collections::HashSet<T, FastBuildHasher>;

/// FNV-1a 64-bit hash used to salt deterministic RNG streams.
#[must_use]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Rolls an inclusive `[lo, hi]` integer range from a deterministic RNG.
#[must_use]
pub fn roll_range(rng: &mut StreamRng, lo: u64, hi: u64) -> u64 {
    if hi <= lo {
        return lo;
    }
    let span = i64::try_from(hi.saturating_sub(lo).saturating_add(1)).unwrap_or(i64::MAX);
    lo.saturating_add(u64::try_from(rng.range_i64(0, span.max(1))).unwrap_or(0))
}

/// Normalizes an inclusive range pair `[min, max]` (falling back to defaults).
#[must_use]
pub fn range_bounds(values: &[u64], fallback: (u64, u64)) -> (u64, u64) {
    let lo = values.first().copied().unwrap_or(fallback.0);
    let hi = values.get(1).copied().unwrap_or(fallback.1);
    if lo <= hi { (lo, hi) } else { (hi, lo) }
}
