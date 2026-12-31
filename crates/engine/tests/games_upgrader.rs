//! Engine Upgrader validation, stake planning, preview, target search/presets
//! and exploit resistance tests.
#![allow(clippy::too_many_lines)]

mod common;

#[path = "games_upgrader/support.rs"]
mod support;

#[path = "games_upgrader/preview_rules.rs"]
mod preview_rules;

#[path = "games_upgrader/target_search.rs"]
mod target_search;

#[path = "games_upgrader/execute.rs"]
mod execute;

#[path = "games_upgrader/ladder.rs"]
mod ladder;
