//! Content validator tests: the committed content pack passes, deliberate
//! corruptions fail loudly, and generation is byte-for-byte deterministic.

#[path = "content_validation/support.rs"]
mod support;

#[path = "content_validation/config.rs"]
mod config;

#[path = "content_validation/pack.rs"]
mod pack;

#[path = "content_validation/quests.rs"]
mod quests;

#[path = "content_validation/events.rs"]
mod events;
