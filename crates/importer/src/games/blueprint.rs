//! Committed 100-case games blueprint model and loader.
//!
//! The blueprint lives next to this module (`blueprint.json`) and is embedded
//! with `include_str!`. Its SHA-256 is pinned so accidental edits to the
//! blueprint copy fail loudly before any artifact regeneration.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use domain::games::{GameCaseDef, SeasonDef};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Embedded blueprint JSON text.
pub const BLUEPRINT_JSON: &str = include_str!("blueprint.json");

/// Pinned SHA-256 of the committed blueprint copy.
pub const BLUEPRINT_SHA256: &str =
    "316e439b0b6895501a8ee57c8fecb7124580e39408754490e7e383b6903f1efd";

/// Blueprint schema consumed by the games artifact generator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GamesBlueprint {
    /// Artifact schema version.
    pub schema_version: u32,
    /// Artifact semantic version.
    pub games_version: String,
    /// Fixed artifact generation timestamp.
    pub generated_at: String,
    /// Ordered season calendar.
    pub seasons: Vec<SeasonDef>,
    /// 100 case definitions without progression arrays.
    pub cases: Vec<GameCaseDef>,
}

/// Loads the embedded blueprint or an explicit blueprint JSON file.
///
/// When `path` is `None`, the embedded copy's SHA-256 is verified against
/// [`BLUEPRINT_SHA256`] before decoding.
///
/// # Errors
///
/// Returns an error when the embedded hash drifted, the file cannot be read,
/// or the blueprint JSON is malformed/contains unknown fields.
pub fn load_blueprint(path: Option<&Path>) -> Result<GamesBlueprint> {
    match path {
        None => {
            let actual = sha256_hex(BLUEPRINT_JSON.as_bytes());
            if actual != BLUEPRINT_SHA256 {
                bail!("embedded games blueprint SHA-256 is {actual}, expected {BLUEPRINT_SHA256}");
            }
            serde_json::from_str(BLUEPRINT_JSON)
                .context("failed to decode embedded games blueprint JSON")
        }
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("failed to read games blueprint `{}`", path.display()))?;
            serde_json::from_str(&text)
                .with_context(|| format!("failed to decode games blueprint `{}`", path.display()))
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}
