//! Promotions: scheduled/config promos, dynamic clearance selection from
//! overstock, active promo queries and deterministic tick maintenance.
//!
//! Split into shared types (`types`), active queries/views (`queries`),
//! post-promo overhang bookkeeping (`overhang`), promo-aware buy-price caps
//! (`cap`), pure regime weighting (`regime`) and promo lifecycle (`lifecycle`),
//! with this module re-exporting the public surface.

mod cap;
mod lifecycle;
mod overhang;
mod queries;
mod regime;
mod types;

pub(crate) use cap::PromoBuyCap;
pub(crate) use queries::ActivePromoDiscountIndex;
pub use types::{MAX_PROMO_RECORDS, PromoView};
