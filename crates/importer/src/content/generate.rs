//! Content generation orchestration: builds all seven content envelopes,
//! validates them against the catalog, then writes `data/content/*.json`.
//!
//! Output is fully deterministic for the fixed committed timestamp; the
//! determinism test in `tests/content_validation.rs` regenerates to a temp
//! directory and compares bytes against the committed files.

use std::path::Path;

use anyhow::{Context, Result};

use crate::content::{agent_identities, config, contacts, events, firms, office, quests};

/// Names of the seven generated content files.
pub const CONTENT_FILES: [&str; 7] = [
    "config.json",
    "contacts.json",
    "quests.json",
    "events.json",
    "office.json",
    "firms.json",
    "agent_identities.json",
];

/// The seven content documents as typed envelopes.
#[derive(Debug, Clone)]
pub struct ContentBundle {
    pub config: crate::content::ContentEnvelope<config::Config>,
    pub contacts: crate::content::ContentEnvelope<contacts::Contacts>,
    pub quests: crate::content::ContentEnvelope<quests::Quests>,
    pub events: crate::content::ContentEnvelope<events::Events>,
    pub office: crate::content::ContentEnvelope<office::Office>,
    pub firms: crate::content::ContentEnvelope<firms::Firms>,
    pub agent_identities: crate::content::ContentEnvelope<domain::content::AgentIdentityConfig>,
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
            agent_identities: agent_identities::build(),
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
            ("agent_identities.json", agent_identities::to_json()),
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
