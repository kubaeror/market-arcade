//! Deterministic, stream-separated random number generation.
//!
//! All game randomness comes from `ChaCha20Rng` seeded from the world seed and
//! a stream label (`(subsystem, tick, purpose)`). Streams are independent: a
//! draw in one subsystem never shifts the sequence of another, and the same
//! `(seed, label, salt)` always yields the same sequence. No wall clock or
//! OS entropy is consulted here.

use rand_chacha::ChaCha20Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

/// Serializable RNG state persisted inside the world snapshot.
///
/// Subsystems derive fresh streams from the seed on demand, so the state only
/// needs the seed (and a monotonically increasing `draws` counter for
/// diagnostics/audit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RngState {
    /// Master world seed.
    pub seed: u64,
    /// Total number of draws requested through [`StreamRng::derive`] streams.
    pub draws: u64,
}

impl RngState {
    /// Creates a fresh RNG state for `seed`.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { seed, draws: 0 }
    }

    /// Derives a named stream without a salt (for example `"world"`).
    #[must_use]
    pub fn stream(&self, label: &str) -> StreamRng {
        StreamRng::derive(self.seed, label, 0)
    }

    /// Derives a stream bound to a tick index and subsystem label.
    #[must_use]
    pub fn tick_stream(&self, tick_index: u64, subsystem: &str) -> StreamRng {
        let label = format!("tick:{subsystem}");
        StreamRng::derive(self.seed, &label, tick_index)
    }
}

/// A seeded `ChaCha20` stream.
#[derive(Debug, Clone)]
pub struct StreamRng {
    inner: ChaCha20Rng,
}

impl StreamRng {
    /// Creates a stream directly from a seed.
    #[must_use]
    pub fn from_seed(seed: u64) -> Self {
        Self {
            inner: ChaCha20Rng::seed_from_u64(seed),
        }
    }

    /// Derives a stream from `(seed, label, salt)` using deterministic mixing.
    #[must_use]
    pub fn derive(seed: u64, label: &str, salt: u64) -> Self {
        let mut hash = FNV_OFFSET;
        for byte in label.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        let mixed = splitmix64(seed ^ hash ^ splitmix64(salt.wrapping_add(0x9E37_79B9_7F4A_7C15)));
        Self::from_seed(mixed)
    }

    /// Next raw 64-bit value.
    pub fn next_u64(&mut self) -> u64 {
        Rng::next_u64(&mut self.inner)
    }

    /// Next raw 32-bit value.
    pub fn next_u32(&mut self) -> u32 {
        Rng::next_u32(&mut self.inner)
    }

    /// Fills `dst` with random bytes.
    pub fn fill_bytes(&mut self, dst: &mut [u8]) {
        Rng::fill_bytes(&mut self.inner, dst);
    }

    /// Uniform integer in `[0, upper)`; returns `0` when `upper == 0`.
    ///
    /// Uses rejection sampling so the distribution is exactly uniform.
    pub fn below(&mut self, upper: u64) -> u64 {
        if upper <= 1 {
            return 0;
        }
        let threshold = upper.wrapping_neg() % upper;
        loop {
            let draw = self.next_u64();
            if draw >= threshold {
                return draw % upper;
            }
        }
    }

    /// Uniform integer in `[min, max_exclusive)`.
    ///
    /// Returns `min` when the range is empty or inverted.
    pub fn range_i64(&mut self, min: i64, max_exclusive: i64) -> i64 {
        if max_exclusive <= min {
            return min;
        }
        let span = (i128::from(max_exclusive) - i128::from(min)).unsigned_abs();
        let span = u64::try_from(span).unwrap_or(u64::MAX);
        let offset = self.below(span);
        i64::try_from(i128::from(min) + i128::from(offset)).unwrap_or(min)
    }

    /// Returns `true` with probability `bps / 10 000`.
    pub fn chance_bps(&mut self, bps: i64) -> bool {
        if bps <= 0 {
            return false;
        }
        if bps >= 10_000 {
            return true;
        }
        let roll = self.below(10_000);
        i64::try_from(roll).is_ok_and(|value| value < bps)
    }

    /// Picks a uniformly random index in `[0, len)`, or `None` for empty
    /// slices.
    pub fn pick_index(&mut self, len: usize) -> Option<usize> {
        if len == 0 {
            return None;
        }
        usize::try_from(self.below(len as u64)).ok()
    }

    /// Fisher-Yates shuffle.
    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = usize::try_from(self.below((i + 1) as u64)).unwrap_or(0);
            slice.swap(i, j);
        }
    }

    /// Generates a code-like string of `len` characters from `alphabet`.
    pub fn string_from(&mut self, alphabet: &[u8], len: usize) -> String {
        let mut out = String::with_capacity(len);
        for _ in 0..len {
            let idx = self.pick_index(alphabet.len()).unwrap_or(0);
            out.push(char::from(alphabet[idx]));
        }
        out
    }
}

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

/// `SplitMix64` finalizer: strong avalanche mixing of a single word.
#[must_use]
#[inline]
pub const fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::{RngState, StreamRng};

    #[test]
    fn same_seed_same_sequence() {
        let mut a = StreamRng::derive(42, "market", 7);
        let mut b = StreamRng::derive(42, "market", 7);
        let seq_a: Vec<u64> = (0..16).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..16).map(|_| b.next_u64()).collect();
        assert_eq!(seq_a, seq_b);
    }

    #[test]
    fn different_labels_and_salts_are_independent() {
        let mut a = StreamRng::derive(42, "market", 0);
        let mut b = StreamRng::derive(42, "vault", 0);
        let mut c = StreamRng::derive(42, "market", 1);
        let mut d = StreamRng::derive(43, "market", 0);
        let first: Vec<u64> = (0..8).map(|_| a.next_u64()).collect();
        let second: Vec<u64> = (0..8).map(|_| b.next_u64()).collect();
        let third: Vec<u64> = (0..8).map(|_| c.next_u64()).collect();
        let fourth: Vec<u64> = (0..8).map(|_| d.next_u64()).collect();
        assert_ne!(first, second);
        assert_ne!(first, third);
        assert_ne!(first, fourth);
    }

    #[test]
    fn tick_streams_depend_on_tick_and_subsystem() {
        let state = RngState::new(99);
        let mut a = state.tick_stream(5, "bots");
        let mut b = state.tick_stream(5, "bots");
        let mut c = state.tick_stream(6, "bots");
        let mut d = state.tick_stream(5, "events");
        assert_eq!(a.next_u64(), b.next_u64());
        assert_ne!(a.next_u64(), c.next_u64());
        assert_ne!(a.next_u64(), d.next_u64());
    }

    #[test]
    fn bounded_draws_stay_in_range_and_cover_space() {
        let mut rng = StreamRng::from_seed(1234);
        let mut seen = [0u32; 4];
        for _ in 0..1000 {
            let value = rng.below(4);
            assert!(value < 4);
            seen[usize::try_from(value).unwrap()] += 1;
        }
        assert!(seen.iter().all(|&count| count > 150));
        assert_eq!(rng.below(0), 0);
        assert_eq!(rng.below(1), 0);
    }

    #[test]
    fn range_chance_and_pick_behave_at_boundaries() {
        let mut rng = StreamRng::from_seed(5);
        for _ in 0..100 {
            let value = rng.range_i64(-3, 4);
            assert!((-3..4).contains(&value));
        }
        assert_eq!(rng.range_i64(5, 5), 5);
        assert!(!rng.chance_bps(0));
        assert!(rng.chance_bps(10_000));
        assert_eq!(rng.pick_index(0), None);
        let mut ones = 0;
        for _ in 0..1000 {
            if rng.chance_bps(5000) {
                ones += 1;
            }
        }
        assert!((350..650).contains(&ones));
    }

    #[test]
    fn shuffle_is_a_permutation() {
        let mut rng = StreamRng::from_seed(77);
        let mut items: Vec<u8> = (0..32).collect();
        let original = items.clone();
        rng.shuffle(&mut items);
        assert_ne!(items, original);
        items.sort_unstable();
        assert_eq!(items, original);
    }

    #[test]
    fn string_from_uses_alphabet() {
        let mut rng = StreamRng::from_seed(11);
        let s = rng.string_from(b"AB", 12);
        assert_eq!(s.len(), 12);
        assert!(s.bytes().all(|b| b == b'A' || b == b'B'));
    }
}
