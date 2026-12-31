//! Large-catalog virtual/lazy VAULT730 stock tests.

#![allow(clippy::too_many_lines)]

mod common;

#[path = "virtual_stock/support.rs"]
mod support;

#[path = "virtual_stock/supply.rs"]
mod supply;

#[path = "virtual_stock/caps.rs"]
mod caps;

#[path = "virtual_stock/pricebook_tiers.rs"]
mod pricebook_tiers;

#[path = "virtual_stock/pricebook_reconcile.rs"]
mod pricebook_reconcile;

#[path = "virtual_stock/promos_events.rs"]
mod promos_events;

#[path = "virtual_stock/lazy_house.rs"]
mod lazy_house;

#[path = "virtual_stock/full_catalog.rs"]
mod full_catalog;
