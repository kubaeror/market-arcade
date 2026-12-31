//! Batch P: hero promotion campaigns, deals sections and sticker/category
//! boom lifecycle, lifecycle reversion, determinism and scheduler guarantees.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "promo_booms/support.rs"]
mod support;

#[path = "promo_booms/campaigns_and_promos.rs"]
mod campaigns_and_promos;

#[path = "promo_booms/boom_lifecycle.rs"]
mod boom_lifecycle;

#[path = "promo_booms/campaign_limits.rs"]
mod campaign_limits;

#[path = "promo_booms/hydration_legacy.rs"]
mod hydration_legacy;
