//! VAULT730 pure domain layer.
//!
//! This crate owns pure types, integer money math, deterministic randomness,
//! shared vocabulary enums, and the JSON schemas for the catalog, content and
//! configuration. It performs zero I/O (no filesystem, async, HTTP or
//! database access): callers read data files and pass JSON text or decoded
//! values to the parse functions, so every rule built on top of it stays
//! deterministic and trivially testable.

pub mod catalog;
pub mod config;
pub mod content;
pub mod enums;
pub mod error;
pub mod games;
pub mod money;
pub mod pricebook;
pub mod rng;

pub use enums::{
    ContactId, Difficulty, LockKind, LockScope, ObjectiveKind, RewardKind, SkillPath,
    TradePlatform, Venue, Wallet,
};
pub use error::DomainError;
pub use money::{Bps, Micro, Money, format_usd_cents};
