//! Shared speed semantics for all-SKU price dynamics and scheduling (T40/T48).
//!
//! All values are deterministic integer bps (10 000 = 1.0x). Speed changes
//! only affect future volatility/time integration; they never offset the
//! current price phase, so `World::set_speed` is continuous. Multi-tick
//! catch-up batches use `sqrt(ticks)` diffusion via
//! [`SpeedSemantics::diffusion_multiplier_bps`].

use domain::content::config::SimulationVolatilityConfig;

/// Basis points denominator (10 000 = 1.0x).
pub const SPEED_BPS: i64 = 10_000;

/// Bounded monotonic active-speed volatility multiplier curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeedSemantics {
    /// Maximum multiplier in bps (`speed_amplification_max_bps`).
    pub max_multiplier_bps: u64,
}

impl SpeedSemantics {
    /// Creates semantics with an explicit maximum multiplier bound (bps).
    #[must_use]
    pub fn new(max_multiplier_bps: u64) -> Self {
        Self { max_multiplier_bps }
    }

    /// Creates semantics from the T28a volatility config bound.
    #[must_use]
    pub fn from_config(config: &SimulationVolatilityConfig) -> Self {
        Self {
            max_multiplier_bps: config.speed_amplification_max_bps,
        }
    }

    /// Bounded monotonic volatility multiplier in bps for `speed` (x1 = 10 000).
    #[must_use]
    pub fn volatility_multiplier_bps(&self, speed: u64) -> i64 {
        volatility_multiplier_bps(speed, self.max_multiplier_bps)
    }

    /// Modest spread multiplier in bps (half of volatility amplification).
    #[must_use]
    pub fn spread_multiplier_bps(&self, speed: u64) -> i64 {
        let vol = self.volatility_multiplier_bps(speed);
        SPEED_BPS + (vol - SPEED_BPS) / 2
    }

    /// `sqrt(ticks)` diffusion multiplier in bps for a multi-tick batch.
    #[must_use]
    pub fn diffusion_multiplier_bps(ticks: u64) -> i64 {
        diffusion_multiplier_bps(ticks)
    }
}

fn log2_floor(mut value: u64) -> u32 {
    let mut bits = 0u32;
    while value > 1 {
        value >>= 1;
        bits += 1;
    }
    bits
}

fn isqrt_u64(value: u64) -> u64 {
    if value < 2 {
        return value;
    }
    let mut x = 1u64 << (64 - value.leading_zeros()).div_ceil(2);
    loop {
        let y = x.midpoint(value / x);
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Free-function form consumed by T48 and pure dynamics callers.
#[must_use]
pub fn volatility_multiplier_bps(speed: u64, max_multiplier_bps: u64) -> i64 {
    let max_bps = max_multiplier_bps.max(SPEED_BPS as u64);
    let bits = log2_floor(if speed == 0 { 1 } else { speed });
    let capped = bits.min(10);
    let extra = (max_bps - SPEED_BPS as u64) * u64::from(capped) / 10;
    SPEED_BPS + i64::try_from(extra).unwrap_or(i64::MAX - SPEED_BPS)
}

/// Free-function `sqrt(ticks)` diffusion multiplier in bps (capped at 1000x).
/// `ticks = 1` is 10 000 bps (1.0x); `ticks = 100` is 100 000 bps (10x).
#[must_use]
pub fn diffusion_multiplier_bps(ticks: u64) -> i64 {
    let root = isqrt_u64(if ticks == 0 { 1 } else { ticks });
    let capped = root.min(1_000);
    i64::try_from(capped).unwrap_or(1_000) * SPEED_BPS
}

#[cfg(test)]
mod tests {
    use super::{SpeedSemantics, diffusion_multiplier_bps, volatility_multiplier_bps};

    #[test]
    fn speed_multiplier_is_monotonic_bounded_and_anchored() {
        assert_eq!(volatility_multiplier_bps(1, 35_000), 10_000);
        assert_eq!(volatility_multiplier_bps(0, 35_000), 10_000);
        assert_eq!(volatility_multiplier_bps(1000, 35_000), 32_500);
        assert_eq!(volatility_multiplier_bps(1_000_000, 35_000), 35_000);
        assert_eq!(volatility_multiplier_bps(1_000_000, 5_000), 10_000);
        let mut last = 0;
        for speed in [1u64, 5, 10, 25, 100, 250, 1000] {
            let current = volatility_multiplier_bps(speed, 35_000);
            assert!(current >= last);
            last = current;
        }
    }

    #[test]
    fn diffusion_multiplier_is_integer_sqrt() {
        assert_eq!(diffusion_multiplier_bps(1), 10_000);
        assert_eq!(diffusion_multiplier_bps(4), 20_000);
        assert_eq!(diffusion_multiplier_bps(8), 20_000);
        assert_eq!(diffusion_multiplier_bps(9), 30_000);
        assert_eq!(diffusion_multiplier_bps(100), 100_000);
        assert_eq!(SpeedSemantics::diffusion_multiplier_bps(0), 10_000);
    }
}
