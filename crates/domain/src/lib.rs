//! VAULT730 pure domain layer.
//!
//! This crate owns pure types, JSON schemas and configuration loading for the
//! game world. It performs **no I/O beyond reading config files given by the
//! caller**, no async, no HTTP and no database access, so every rule built on
//! top of it stays deterministic and trivially testable.
//!
//! Game state types (`Money`, `Bps`, catalog, world and so on) arrive in Task 4;
//! for now the crate provides the config-loading foundations every later crate
//! relies on.

pub mod config;
