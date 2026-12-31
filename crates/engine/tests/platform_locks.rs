//! Phase E1 platform-scoped trade-lock matrix tests.
//!
//! Platform 1 = Market only; Platform 2 = Vault + every other venue. Locks
//! only block cross-platform actions, legacy/generic locks default to Both,
//! acquisitions write a concrete opposite-platform scope, same-platform
//! trades stay unlocked, expired locks are inert and non-tradables remain
//! blocked regardless of lock state.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

#[path = "platform_locks/support.rs"]
mod support;

#[path = "platform_locks/acquisition_and_venues.rs"]
mod acquisition_and_venues;

#[path = "platform_locks/inventory_and_escrow.rs"]
mod inventory_and_escrow;

#[path = "platform_locks/snapshots_and_read_models.rs"]
mod snapshots_and_read_models;
