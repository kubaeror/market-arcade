//! Complete profile retirement cleanup, purge/quiescence and retention tests.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

#[path = "retire_cleanup/support.rs"]
mod support;

#[path = "retire_cleanup/retire.rs"]
mod retire;

#[path = "retire_cleanup/purge.rs"]
mod purge;

#[path = "retire_cleanup/delete.rs"]
mod delete;
