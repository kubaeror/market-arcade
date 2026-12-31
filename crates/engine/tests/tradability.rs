//! B1 tradability, Vault promo exclusion and A-1 promo-purchase guards.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

#[path = "tradability/support.rs"]
mod support;

#[path = "tradability/tradability_flags.rs"]
mod tradability_flags;

#[path = "tradability/venues.rs"]
mod venues;

#[path = "tradability/promo_guards.rs"]
mod promo_guards;

#[path = "tradability/hydration_cleanup.rs"]
mod hydration_cleanup;
