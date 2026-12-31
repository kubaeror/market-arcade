//! Harness boom-cycle scenarios: a deterministic Sticker Boom lifecycle and a
//! promo purchase → lock → market/buyback round-trip probe. Pure engine only.

mod metrics;
mod promo_loop;
mod sticker_boom;

pub use metrics::{BoomMetrics, PromoLoopMetrics};
pub use promo_loop::run_promo_loop_scenario;
pub use sticker_boom::run_boom_scenario;
