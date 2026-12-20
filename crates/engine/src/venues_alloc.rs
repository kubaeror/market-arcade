//! Shared venue settlement printing and proportional allocation.

use domain::enums::Venue;
use domain::money::mul_div_half_up;

use crate::error::WorldError;
use crate::market::OrderSide;
use crate::mib::MibSignal;

impl crate::world::World {
    /// Records one public secondary-venue fill plus its tape print, supply
    /// and demand MIB signals. `gross_cents` is the allocated line value.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    #[allow(clippy::too_many_arguments)]
    pub fn print_secondary_fill(
        &mut self,
        sku: &str,
        qty: u64,
        gross_cents: i64,
        venue: Venue,
        buyer_id: &str,
        seller_id: &str,
        side: OrderSide,
        related_ids: Vec<String>,
        fee_cents: i64,
        now_ms: i64,
    ) -> Result<crate::tape::TapeEntry, WorldError> {
        let unit_price = if qty > 0 {
            mul_div_half_up(gross_cents.max(0), 1, i64::try_from(qty).unwrap_or(1))
                .unwrap_or(0)
                .max(1)
        } else {
            gross_cents.max(1)
        };
        let entry = self.record_venue_print(
            sku,
            qty,
            unit_price,
            gross_cents.max(0),
            venue,
            buyer_id,
            seller_id,
            side,
            related_ids,
            fee_cents,
            now_ms,
        )?;
        self.emit_mib(MibSignal::SupplyChange {
            sku: sku.to_string(),
            delta_qty: -i64::try_from(qty).unwrap_or(i64::MAX),
            source: format!("venue_{}", venue.as_str()),
            related_id: Some(entry.id.to_string()),
        });
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(sku.to_string()),
            qty,
            gross_cents: gross_cents.max(0),
            side: Some(side),
            source: venue.as_str().to_string(),
            strength_bps: i64::from(entry.big_print) * 5_000,
        });
        Ok(entry)
    }
}

/// Allocates `total_cents` across `weights` proportionally with largest
/// remainder rounding so the allocations sum exactly to `total_cents`.
/// Negative or zero total returns zeros; all-zero weights fall back to equal
/// weights or the full amount on the first line.
#[must_use]
pub fn allocate_proportional(total_cents: i64, weights: &[i64]) -> Vec<i64> {
    let count = weights.len();
    if count == 0 || total_cents <= 0 {
        return vec![0; count];
    }
    let positive: Vec<i64> = weights.iter().map(|weight| (*weight).max(0)).collect();
    let sum: i64 = positive
        .iter()
        .fold(0i64, |acc, value| acc.saturating_add(*value));
    let effective: Vec<i64> = if sum > 0 { positive } else { vec![1; count] };
    let effective_sum: i64 = effective
        .iter()
        .fold(0i64, |acc, value| acc.saturating_add(*value))
        .max(1);
    let mut allocations = Vec::with_capacity(count);
    let mut remainders = Vec::with_capacity(count);
    let mut allocated = 0i64;
    for (index, weight) in effective.iter().enumerate() {
        let product = i128::from(total_cents) * i128::from(*weight);
        let floor = i64::try_from(product / i128::from(effective_sum)).unwrap_or(0);
        let remainder = i64::try_from(product % i128::from(effective_sum)).unwrap_or(0);
        allocations.push(floor);
        remainders.push((index, remainder));
        allocated = allocated.saturating_add(floor);
    }
    let mut leftover = total_cents.saturating_sub(allocated);
    remainders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut cursor = 0usize;
    while leftover > 0 && !remainders.is_empty() {
        let index = remainders[cursor % remainders.len()].0;
        allocations[index] = allocations[index].saturating_add(1);
        leftover -= 1;
        cursor += 1;
    }
    allocations
}
