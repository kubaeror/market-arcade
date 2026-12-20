//! Content generation orchestration: builds all six content envelopes,
//! validates them against the catalog, then writes `data/content/*.json`.
//!
//! Output is fully deterministic for the fixed committed timestamp; the
//! determinism test in `tests/content_validation.rs` regenerates to a temp
//! directory and compares bytes against the committed files.

use std::path::Path;

use anyhow::{Context, Result};

use crate::content::{config, contacts, events, firms, office, quests};
use crate::model::Catalog;

/// Names of the six generated content files.
pub const CONTENT_FILES: [&str; 6] = [
    "config.json",
    "contacts.json",
    "quests.json",
    "events.json",
    "office.json",
    "firms.json",
];

/// The six content documents as typed envelopes.
#[derive(Debug, Clone)]
pub struct ContentBundle {
    pub config: crate::content::ContentEnvelope<config::Config>,
    pub contacts: crate::content::ContentEnvelope<contacts::Contacts>,
    pub quests: crate::content::ContentEnvelope<quests::Quests>,
    pub events: crate::content::ContentEnvelope<events::Events>,
    pub office: crate::content::ContentEnvelope<office::Office>,
    pub firms: crate::content::ContentEnvelope<firms::Firms>,
}

impl ContentBundle {
    /// Builds the bundle from the deterministic generators.
    #[must_use]
    pub fn build() -> Self {
        Self {
            config: config::build(),
            contacts: contacts::build(),
            quests: quests::build(),
            events: events::build(),
            office: office::build(),
            firms: firms::build(),
        }
    }

    /// Returns the pretty-printed JSON for each file in canonical order.
    #[must_use]
    pub fn json_files(&self) -> Vec<(&'static str, String)> {
        vec![
            ("config.json", config::to_json()),
            ("contacts.json", contacts::to_json()),
            ("quests.json", quests::to_json()),
            ("events.json", events::to_json()),
            ("office.json", office::to_json()),
            ("firms.json", firms::to_json()),
        ]
    }
}

/// Validates the generated bundle against the catalog before writing.
///
/// # Errors
///
/// Returns an error when the catalog fails to load or any content invariant
/// fails, leaving the target directory untouched.
pub fn generate_content(data_dir: &Path, content_dir: &Path) -> Result<()> {
    let catalog = crate::validate::load_catalog(data_dir)?;
    let bundle = ContentBundle::build();
    crate::content::validate::validate_bundle(&catalog, &bundle)
        .context("generated content failed validation; refusing to write")?;
    std::fs::create_dir_all(content_dir)
        .with_context(|| format!("failed to create content dir `{}`", content_dir.display()))?;
    for (name, json) in bundle.json_files() {
        let path = content_dir.join(name);
        std::fs::write(&path, format!("{json}\n"))
            .with_context(|| format!("failed to write `{}`", path.display()))?;
    }
    Ok(())
}

/// Convenience for tests: validates a fresh bundle against an already loaded
/// catalog without touching the filesystem.
#[allow(dead_code)]
pub(crate) fn validate_generated(catalog: &Catalog) -> crate::content::validate::ContentSummary {
    crate::content::validate::validate_bundle(catalog, &ContentBundle::build())
        .expect("generated content must validate against the catalog")
}
