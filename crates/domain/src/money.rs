//! Integer money and rate arithmetic.
//!
//! Every monetary value in VAULT730 is an integer count of USD cents wrapped
//! in [`Money`]; rates are integer basis points ([`Bps`], 1% = 100) or
//! micro-units ([`Micro`], 1.0 = 1 000 000). No floating-point arithmetic is
//! ever used in an economic rule. All operations are checked and return
//! `None` on overflow.

use serde::{Deserialize, Serialize};

/// Basis-point denominator (100% = 10 000 bps).
pub const BPS_DENOMINATOR: i64 = 10_000;
/// Micro-unit denominator (1.0 = 1 000 000 micro).
pub const MICRO_DENOMINATOR: i64 = 1_000_000;

/// Integer USD cents. Negative values are allowed only for signed ledger
/// deltas and P&L; wallet balances are enforced non-negative by the engine.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Money(i64);

impl Money {
    /// Zero cents.
    pub const ZERO: Self = Self(0);

    /// Wraps an integer amount of USD cents.
    #[must_use]
    pub const fn from_cents(cents: i64) -> Self {
        Self(cents)
    }

    /// The amount in integer USD cents.
    #[must_use]
    pub const fn cents(self) -> i64 {
        self.0
    }

    /// Checked addition.
    #[must_use]
    pub const fn checked_add(self, rhs: Self) -> Option<Self> {
        match self.0.checked_add(rhs.0) {
            Some(sum) => Some(Self(sum)),
            None => None,
        }
    }

    /// Checked subtraction.
    #[must_use]
    pub const fn checked_sub(self, rhs: Self) -> Option<Self> {
        match self.0.checked_sub(rhs.0) {
            Some(diff) => Some(Self(diff)),
            None => None,
        }
    }

    /// Checked negation.
    #[must_use]
    pub const fn checked_neg(self) -> Option<Self> {
        match self.0.checked_neg() {
            Some(neg) => Some(Self(neg)),
            None => None,
        }
    }

    /// Checked multiplication by an integer quantity.
    #[must_use]
    pub const fn checked_mul_qty(self, qty: i64) -> Option<Self> {
        match self.0.checked_mul(qty) {
            Some(total) => Some(Self(total)),
            None => None,
        }
    }

    /// Applies a basis-point rate with integer half-up rounding.
    ///
    /// `round_half_up(amount × bps / 10 000)`, for example `999¢ × 50 bps`
    /// is `4.995¢` and rounds to `5¢`.
    #[must_use]
    pub fn apply_bps(self, rate: Bps) -> Option<Self> {
        mul_div_half_up(self.0, rate.0, BPS_DENOMINATOR).map(Self)
    }

    /// Applies a micro-unit multiplier with integer half-up rounding.
    #[must_use]
    pub fn apply_micro(self, factor: Micro) -> Option<Self> {
        mul_div_half_up(self.0, factor.0, MICRO_DENOMINATOR).map(Self)
    }

    /// Whether the amount is exactly zero.
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Whether the amount is strictly negative.
    #[must_use]
    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    /// Clamps negative values to zero (wallet guard helper).
    #[must_use]
    pub const fn clamp_non_negative(self) -> Self {
        if self.0 < 0 { Self::ZERO } else { self }
    }
}

/// Formats integer USD cents as a player-facing USD string (`$1,234.56`,
/// `-$2.50`). Matches the web `formatUsd` helper's thousands grouping and two
/// decimals; negative values carry a leading minus.
#[must_use]
pub fn format_usd_cents(cents: i64) -> String {
    let negative = cents < 0;
    let abs = i128::from(cents).abs();
    let dollars = abs / 100;
    let rest = abs % 100;
    let raw = dollars.to_string();
    let mut grouped = String::new();
    for (index, ch) in raw.chars().enumerate() {
        if index > 0 && (raw.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!(
        "{}${}.{:02}",
        if negative { "-" } else { "" },
        grouped,
        rest
    )
}

/// Integer basis points (1% = 100 bps, 100% = 10 000 bps).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Bps(i64);

impl Bps {
    /// Zero basis points.
    pub const ZERO: Self = Self(0);
    /// 100% in basis points.
    pub const ONE_HUNDRED_PERCENT: Self = Self(BPS_DENOMINATOR);

    /// Wraps a raw basis-point value.
    #[must_use]
    pub const fn from_bps(bps: i64) -> Self {
        Self(bps)
    }

    /// The raw basis-point value.
    #[must_use]
    pub const fn bps(self) -> i64 {
        self.0
    }

    /// Checked addition.
    #[must_use]
    pub const fn checked_add(self, rhs: Self) -> Option<Self> {
        match self.0.checked_add(rhs.0) {
            Some(sum) => Some(Self(sum)),
            None => None,
        }
    }

    /// Checked subtraction.
    #[must_use]
    pub const fn checked_sub(self, rhs: Self) -> Option<Self> {
        match self.0.checked_sub(rhs.0) {
            Some(diff) => Some(Self(diff)),
            None => None,
        }
    }

    /// The complementary rate `10 000 - bps` (for example a fee's remainder).
    #[must_use]
    pub const fn complement(self) -> Option<Self> {
        match BPS_DENOMINATOR.checked_sub(self.0) {
            Some(rest) => Some(Self(rest)),
            None => None,
        }
    }

    /// Applies the rate to an integer amount with half-up rounding.
    #[must_use]
    pub fn apply_i64(self, amount: i64) -> Option<i64> {
        mul_div_half_up(amount, self.0, BPS_DENOMINATOR)
    }

    /// Applies the rate to a money amount with half-up rounding.
    #[must_use]
    pub fn apply_money(self, amount: Money) -> Option<Money> {
        amount.apply_bps(self)
    }
}

/// Integer micro-units (1.0 = 1 000 000 micro), used for multipliers and
/// float bounds.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Micro(i64);

impl Micro {
    /// 1.0 in micro-units.
    pub const ONE: Self = Self(MICRO_DENOMINATOR);

    /// Wraps a raw micro value.
    #[must_use]
    pub const fn from_micro(micro: i64) -> Self {
        Self(micro)
    }

    /// The raw micro value.
    #[must_use]
    pub const fn micro(self) -> i64 {
        self.0
    }

    /// Checked multiplication of two micro factors (`a × b / 1 000 000`,
    /// half-up rounding).
    #[must_use]
    pub fn checked_mul(self, rhs: Self) -> Option<Self> {
        mul_div_half_up(self.0, rhs.0, MICRO_DENOMINATOR).map(Self)
    }

    /// Applies the multiplier to an integer amount with half-up rounding.
    #[must_use]
    pub fn apply_i64(self, amount: i64) -> Option<i64> {
        mul_div_half_up(amount, self.0, MICRO_DENOMINATOR)
    }

    /// Applies the multiplier to a money amount with half-up rounding.
    #[must_use]
    pub fn apply_money(self, amount: Money) -> Option<Money> {
        amount.apply_micro(self)
    }
}

/// Computes `round_half_up(value × numerator / denominator)` using `i128`
/// intermediates. Negative values round symmetrically (half away from zero).
///
/// Returns `None` when `denominator` is zero or the result does not fit in an
/// `i64`.
#[must_use]
#[inline]
pub fn mul_div_half_up(value: i64, numerator: i64, denominator: i64) -> Option<i64> {
    if denominator <= 0 {
        return None;
    }
    let half = denominator / 2;
    // Fast i64 path: handles the overwhelming majority of calls without a
    // software i128 division; overflow falls back to the exact i128 path.
    if let Some(product) = value.checked_mul(numerator) {
        let rounded = if product >= 0 {
            product.checked_add(half).map(|sum| sum / denominator)
        } else {
            product.checked_sub(half).map(|diff| diff / denominator)
        };
        if let Some(result) = rounded {
            return Some(result);
        }
    }
    let product = i128::from(value) * i128::from(numerator);
    let den = i128::from(denominator);
    let half = den / 2;
    let rounded = if product >= 0 {
        (product + half) / den
    } else {
        (product - half) / den
    };
    i64::try_from(rounded).ok()
}

#[cfg(test)]
mod tests {
    use super::{Bps, Micro, Money, format_usd_cents, mul_div_half_up};

    #[test]
    fn format_usd_cents_groups_dollars_and_handles_signs_and_bounds() {
        assert_eq!(format_usd_cents(0), "$0.00");
        assert_eq!(format_usd_cents(5), "$0.05");
        assert_eq!(format_usd_cents(1234), "$12.34");
        assert_eq!(format_usd_cents(123_456), "$1,234.56");
        assert_eq!(format_usd_cents(-250), "-$2.50");
        assert_eq!(format_usd_cents(1_000_000), "$10,000.00");
        assert_eq!(format_usd_cents(i64::MIN), "-$92,233,720,368,547,758.08");
    }

    #[test]
    fn money_add_sub_and_overflow_are_checked() {
        let a = Money::from_cents(120);
        let b = Money::from_cents(45);
        assert_eq!(a.checked_add(b), Some(Money::from_cents(165)));
        assert_eq!(a.checked_sub(b), Some(Money::from_cents(75)));
        assert_eq!(
            Money::from_cents(i64::MAX).checked_add(Money::from_cents(1)),
            None
        );
        assert_eq!(Money::from_cents(i64::MIN).checked_neg(), None);
        assert_eq!(
            Money::from_cents(100).checked_mul_qty(3),
            Some(Money::from_cents(300))
        );
        assert_eq!(Money::from_cents(i64::MAX).checked_mul_qty(2), None);
    }

    #[test]
    fn bps_rounds_half_up_to_full_cents() {
        let rate = Bps::from_bps(50); // 0.5%
        assert_eq!(
            Money::from_cents(999).apply_bps(rate),
            Some(Money::from_cents(5))
        );
        assert_eq!(
            Money::from_cents(100).apply_bps(rate),
            Some(Money::from_cents(1))
        );
        assert_eq!(
            Money::from_cents(99).apply_bps(rate),
            Some(Money::from_cents(0))
        );
        assert_eq!(
            Money::from_cents(300).apply_bps(rate),
            Some(Money::from_cents(2))
        );
        // 1 cent × 1 bps = 0.0001 -> 0
        assert_eq!(
            Money::from_cents(1).apply_bps(Bps::from_bps(1)),
            Some(Money::ZERO)
        );
        // 3 cents × 1667 bps = 0.50001 -> 1
        assert_eq!(
            Money::from_cents(3).apply_bps(Bps::from_bps(1667)),
            Some(Money::from_cents(1))
        );
    }

    #[test]
    fn bps_rounds_negative_values_symmetrically() {
        let rate = Bps::from_bps(50);
        assert_eq!(
            Money::from_cents(-999).apply_bps(rate),
            Some(Money::from_cents(-5))
        );
        assert_eq!(
            Money::from_cents(-100).apply_bps(rate),
            Some(Money::from_cents(-1))
        );
        assert_eq!(
            Money::from_cents(-99).apply_bps(rate),
            Some(Money::from_cents(0))
        );
    }

    #[test]
    fn bps_helpers_and_overflow() {
        let fee = Bps::from_bps(300);
        assert_eq!(fee.complement(), Some(Bps::from_bps(9700)));
        assert_eq!(fee.apply_i64(100_000), Some(3_000));
        assert_eq!(
            fee.checked_add(Bps::from_bps(200)),
            Some(Bps::from_bps(500))
        );
        assert_eq!(Bps::from_bps(i64::MAX).checked_add(Bps::from_bps(1)), None);
        assert_eq!(Bps::from_bps(i64::MAX).apply_i64(i64::MAX), None);
        assert_eq!(mul_div_half_up(10, 1, 0), None);
    }

    #[test]
    fn mul_div_half_up_matches_i128_reference_for_edges() {
        let reference = |value: i64, numerator: i64, denominator: i64| -> Option<i64> {
            if denominator <= 0 {
                return None;
            }
            let product = i128::from(value) * i128::from(numerator);
            let den = i128::from(denominator);
            let half = den / 2;
            let rounded = if product >= 0 {
                (product + half) / den
            } else {
                (product - half) / den
            };
            i64::try_from(rounded).ok()
        };
        for &(value, numerator, denominator) in &[
            (999, 50, 10_000),
            (-999, 50, 10_000),
            (3, 1667, 10_000),
            (-3, 1667, 10_000),
            (i64::MAX, 10_000, 10_000),
            (i64::MAX, 1, 2),
            (i64::MIN, 1, 2),
            (i64::MIN, 3, 7),
            (i64::MAX - 1, 10_000, 10_000),
            (42, 0, 10_000),
            (0, -5, 10_000),
        ] {
            assert_eq!(
                mul_div_half_up(value, numerator, denominator),
                reference(value, numerator, denominator),
                "mismatch for ({value}, {numerator}, {denominator})"
            );
        }
    }

    #[test]
    fn micro_multiplier_rounds_half_up() {
        let x125 = Micro::from_micro(1_250_000);
        assert_eq!(
            Money::from_cents(101).apply_micro(x125),
            Some(Money::from_cents(126))
        );
        assert_eq!(Micro::ONE.apply_i64(777), Some(777));
        assert_eq!(x125.apply_i64(3), Some(4)); // 3.75 -> 4
        assert_eq!(
            Micro::from_micro(1_500_000).checked_mul(Micro::from_micro(1_500_000)),
            Some(Micro::from_micro(2_250_000))
        );
        assert_eq!(Micro::from_micro(i64::MAX).apply_i64(i64::MAX), None);
    }

    #[test]
    fn clamp_and_predicates() {
        assert!(Money::from_cents(-5).is_negative());
        assert!(Money::from_cents(0).is_zero());
        assert_eq!(Money::from_cents(-5).clamp_non_negative(), Money::ZERO);
        assert_eq!(
            Money::from_cents(7).clamp_non_negative(),
            Money::from_cents(7)
        );
    }
}
