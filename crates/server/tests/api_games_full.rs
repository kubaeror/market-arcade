//! Full-catalog games artifact bootstrap, availability, reset and packaging
//! tests. Curated worlds remain artifact-free and report games unavailable.

mod common;

#[path = "api_games_full/support.rs"]
mod support;

#[path = "api_games_full/bootstrap.rs"]
mod bootstrap;

#[path = "api_games_full/smoke.rs"]
mod smoke;
