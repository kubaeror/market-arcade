//! VAULT730 pure domain layer.
//!
//! This crate owns pure types, integer money math, deterministic randomness,
//! shared vocabulary enums, and the JSON schemas for the catalog, content and
//! configuration. It performs no async, no HTTP and no database access; file
//! loading only reads paths the caller passes explicitly, so every rule built
//! on top of it stays deterministic and trivially testable.

pub mod catalog;
pub mod config;
pub mod content;
pub mod enums;
pub mod error;
pub mod money;
pub mod rng;

pub use enums::{
    ContactId, Difficulty, LockKind, ObjectiveKind, RewardKind, SkillPath, Venue, Wallet,
};
pub use error::DomainError;
pub use money::{Bps, Micro, Money};
