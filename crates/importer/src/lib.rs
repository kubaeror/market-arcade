//! VAULT730 catalog importer, image cache, documentation generator, and validator.
//!
//! The crate is split into focused modules:
//! - [`source`]: ByMykel/CSGO-API dataset deserialization (integer micro-floats)
//! - [`fetch`]: bounded HTTP downloads, cache, and snapshot hashing
//! - [`selection`]: curated launch selection and catalog categories
//! - [`pricing`]: deterministic integer seed-price heuristics and tiers
//! - [`drop_tables`]: realistic container odds (bps summing to 10 000)
//! - [`builder`]: source + selection → catalog model
//! - [`images`]: verified image caching and original SVG placeholder
//! - [`validate`]: catalog/image invariant validator
//! - [`audit`]: offline deterministic catalog audit and drift report
//! - [`docs`]: `docs/CATALOG.md` generator
//! - [`import`]: `import-catalog` orchestration
//! - [`content`]: content data pack generation and validation (config,
//!   contacts, quests, events, office, firms)
//! - [`games`]: games case artifact generation/validation and `docs/GAMES.md`

pub mod audit;
pub mod builder;
pub mod content;
pub mod docs;
pub mod drop_tables;
pub mod fetch;
pub mod games;
pub mod harness;
pub mod images;
pub mod import;
pub mod model;
pub mod pricebook;
pub mod pricing;
pub mod scenario;
pub mod selection;
pub mod source;
pub mod text;
pub mod validate;
