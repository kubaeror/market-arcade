//! Optional offline games artifact loading for server bootstrap.
//!
//! The server reads and validates `data/games.json` once at startup (and
//! operator/admin reset reuses the already loaded in-memory catalog). It never
//! hot-reloads the file while running. A missing file is valid and leaves
//! games unavailable; a present malformed, invalid, catalog-reference,
//! event-tag or PriceBook-mismatched artifact fails bootstrap closed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use domain::DomainError;
use domain::catalog::{Catalog, Sku};
use domain::content::ContentBundle;
use domain::games::{
    GamesArtifact, event_tag_policy, is_usable_pricebook_entry, parse_games_artifact,
    pricebook_version_for, validate_games_artifact, validate_games_catalog_refs,
    validate_games_event_tags,
};
use domain::pricebook::PriceBook;
use engine::games::GamesCatalog;
use sha2::{Digest, Sha256};

/// Filename of the optional games artifact beneath `DATA_DIR`.
pub const GAMES_FILENAME: &str = "games.json";

/// Validated games artifact loaded at server bootstrap.
#[derive(Debug, Clone)]
pub struct LoadedGames {
    /// Parsed and fully validated artifact.
    pub artifact: GamesArtifact,
    /// Runtime catalog built from the artifact.
    pub catalog: Arc<GamesCatalog>,
    /// Lowercase SHA-256 of the raw artifact file bytes.
    pub sha256: String,
}

/// Loads and validates `<data_dir>/games.json` when present.
///
/// Returns `Ok(None)` when the file does not exist (even when no `PriceBook` is
/// loaded). Any other filesystem, decoding, validation, catalog-reference,
/// event-tag or `PriceBook` mismatch failure is returned as
/// [`DomainError::Load`] so bootstrap fails closed. When present, every drop
/// and hero SKU must resolve to a positive usable live-listing `PriceBook`
/// reference for its composite `(market_hash_name, version)` key.
///
/// # Errors
///
/// Returns [`DomainError::Load`] when the file cannot be read or fails schema,
/// semantic, catalog-reference, event-tag or `PriceBook` validation.
pub fn load_games_data(
    data_dir: &Path,
    catalog: &Catalog,
    content: &ContentBundle,
    pricebook: Option<&PriceBook>,
) -> Result<Option<LoadedGames>, DomainError> {
    let path = data_dir.join(GAMES_FILENAME);
    let raw = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(load_error(&path, source.to_string())),
    };
    let sha256 = hex_digest(&raw);
    let text = String::from_utf8(raw)
        .map_err(|err| load_error(&path, format!("games artifact is not valid UTF-8: {err}")))?;
    let artifact = parse_games_artifact(&text)
        .map_err(|err| load_error(&path, format!("games artifact parse failed: {err}")))?;
    validate_games_artifact(&artifact)
        .map_err(|err| load_error(&path, format!("games artifact validation failed: {err}")))?;
    validate_games_catalog_refs(&artifact, catalog).map_err(|err| {
        load_error(
            &path,
            format!("games catalog reference validation failed: {err}"),
        )
    })?;
    let policy = event_tag_policy(content)
        .map_err(|err| load_error(&path, format!("games event tag policy failed: {err}")))?;
    validate_games_event_tags(&artifact, &policy)
        .map_err(|err| load_error(&path, format!("games event tag validation failed: {err}")))?;

    validate_games_pricebook_references(&path, &artifact, catalog, pricebook)?;

    let catalog = GamesCatalog::from_artifact(artifact.clone())
        .map_err(|err| load_error(&path, format!("games catalog build failed: {err}")))?;
    Ok(Some(LoadedGames {
        artifact,
        catalog: Arc::new(catalog),
        sha256,
    }))
}

fn validate_games_pricebook_references(
    path: &Path,
    artifact: &GamesArtifact,
    catalog: &Catalog,
    pricebook: Option<&PriceBook>,
) -> Result<(), DomainError> {
    let book = pricebook.ok_or_else(|| {
        load_error(
            path,
            "games artifact requires a loaded pricebook.json to validate drop and hero SKU references",
        )
    })?;
    let skus: BTreeMap<&str, &Sku> = catalog
        .skus
        .iter()
        .map(|sku| (sku.id.as_str(), sku))
        .collect();
    for case in &artifact.cases {
        let mut case_skus: BTreeSet<&str> = case
            .drop_table
            .iter()
            .map(|entry| entry.sku.as_str())
            .collect();
        case_skus.extend(case.theme.hero_skus.iter().map(String::as_str));
        for sku_id in case_skus {
            let sku = skus.get(sku_id).copied().ok_or_else(|| {
                load_error(
                    path,
                    format!(
                        "games artifact case `{}` references unknown sku `{sku_id}`",
                        case.id
                    ),
                )
            })?;
            let market_hash_name = sku
                .market_hash_name
                .as_deref()
                .filter(|name| !name.is_empty())
                .ok_or_else(|| {
                    load_error(
                        path,
                        format!(
                            "games artifact case `{}` sku `{sku_id}` has no market_hash_name for pricebook lookup",
                            case.id
                        ),
                    )
                })?;
            let version = pricebook_version_for(sku.phase.as_deref());
            let entry = book.entry(market_hash_name, version).ok_or_else(|| {
                load_error(
                    path,
                    format!(
                        "games artifact case `{}` sku `{sku_id}` has no pricebook entry for `{market_hash_name}`",
                        case.id
                    ),
                )
            })?;
            if is_usable_pricebook_entry(entry).is_none() {
                return Err(load_error(
                    path,
                    format!(
                        "games artifact case `{}` sku `{sku_id}` lacks a usable live-listing pricebook reference for `{market_hash_name}`",
                        case.id
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn load_error(path: &Path, message: impl Into<String>) -> DomainError {
    DomainError::Load {
        path: path.display().to_string(),
        message: message.into(),
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use domain::DomainError;
    use domain::catalog::Catalog;
    use domain::content::ContentBundle;
    use domain::games::{GamesArtifact, parse_games_artifact};
    use domain::pricebook::{Availability, PriceBook};

    use super::{GAMES_FILENAME, load_games_data};
    use crate::bootstrap::{load_catalog_data, load_content_data};
    use crate::pricebook::load_pricebook_data;

    struct FullInputs {
        catalog: Catalog,
        content: ContentBundle,
        book: PriceBook,
    }

    fn full_data_dir() -> PathBuf {
        crate::bootstrap::default_data_dir()
    }

    fn full_inputs() -> &'static FullInputs {
        static FULL: OnceLock<FullInputs> = OnceLock::new();
        FULL.get_or_init(|| {
            let dir = full_data_dir();
            let catalog = load_catalog_data(&dir).expect("load full catalog");
            let content = load_content_data(&dir.join("content")).expect("load full content");
            let book = load_pricebook_data(&dir)
                .expect("load full pricebook")
                .expect("pricebook present")
                .book;
            FullInputs {
                catalog,
                content,
                book,
            }
        })
    }

    fn full_artifact_text() -> String {
        fs::read_to_string(full_data_dir().join(GAMES_FILENAME)).expect("read games.json")
    }

    fn full_artifact() -> GamesArtifact {
        parse_games_artifact(&full_artifact_text()).expect("parse games.json")
    }

    fn sku_pricebook_key(catalog: &Catalog, sku_id: &str) -> (String, Option<String>) {
        let sku = catalog
            .skus
            .iter()
            .find(|sku| sku.id == sku_id)
            .expect("sku in catalog");
        (
            sku.market_hash_name.clone().expect("sku market hash name"),
            domain::games::pricebook_version_for(sku.phase.as_deref()).map(str::to_string),
        )
    }

    fn entry_index(book: &PriceBook, catalog: &Catalog, sku_id: &str) -> usize {
        let (market_hash_name, version) = sku_pricebook_key(catalog, sku_id);
        book.entries
            .iter()
            .position(|entry| {
                entry.market_hash_name == market_hash_name && entry.version == version
            })
            .expect("pricebook entry")
    }

    #[test]
    fn absent_file_returns_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        let inputs = full_inputs();
        let loaded = load_games_data(
            dir.path(),
            &inputs.catalog,
            &inputs.content,
            Some(&inputs.book),
        )
        .expect("absent games file is valid");
        assert!(loaded.is_none());
    }

    #[test]
    fn malformed_json_error_includes_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join(GAMES_FILENAME), b"{").expect("write malformed");
        let inputs = full_inputs();
        let err = load_games_data(
            dir.path(),
            &inputs.catalog,
            &inputs.content,
            Some(&inputs.book),
        )
        .expect_err("malformed games file fails");
        match &err {
            DomainError::Load { path, message } => {
                assert!(path.ends_with(GAMES_FILENAME), "{path}");
                assert!(
                    message.contains("games") || message.contains("JSON"),
                    "{message}"
                );
            }
            other => panic!("expected DomainError::Load, got {other:?}"),
        }
    }

    #[test]
    fn invalid_artifact_fails_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join(GAMES_FILENAME), b"{}").expect("write invalid");
        let inputs = full_inputs();
        let err = load_games_data(
            dir.path(),
            &inputs.catalog,
            &inputs.content,
            Some(&inputs.book),
        )
        .expect_err("invalid games artifact fails");
        assert!(matches!(err, DomainError::Load { .. }), "{err}");
        assert!(err.to_string().contains(GAMES_FILENAME), "{err}");

        let mut artifact = full_artifact();
        artifact.cases.pop();
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join(GAMES_FILENAME),
            serde_json::to_vec(&artifact).expect("serialize artifact"),
        )
        .expect("write invalid artifact");
        let err = load_games_data(
            dir.path(),
            &inputs.catalog,
            &inputs.content,
            Some(&inputs.book),
        )
        .expect_err("invalid artifact count fails");
        assert!(err.to_string().contains("case count"), "{err}");
    }

    #[test]
    fn invalid_event_tag_fails_closed() {
        let mut artifact = full_artifact();
        let case = artifact
            .cases
            .iter_mut()
            .find(|case| case.event_tag.is_some())
            .expect("event-tagged case");
        case.event_tag = Some("world_event:flash".to_string());
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join(GAMES_FILENAME),
            serde_json::to_vec(&artifact).expect("serialize artifact"),
        )
        .expect("write event-tag artifact");
        let inputs = full_inputs();
        let err = load_games_data(
            dir.path(),
            &inputs.catalog,
            &inputs.content,
            Some(&inputs.book),
        )
        .expect_err("disallowed event tag fails");
        assert!(err.to_string().contains("event_tag"), "{err}");
    }

    #[test]
    fn missing_or_mismatched_pricebook_fails_closed() {
        let inputs = full_inputs();
        let dir = full_data_dir();
        let artifact = full_artifact();
        let hero_sku = artifact
            .cases
            .iter()
            .flat_map(|case| case.theme.hero_skus.iter())
            .next()
            .expect("hero sku")
            .clone();
        let drop_sku = artifact
            .cases
            .iter()
            .flat_map(|case| case.drop_table.iter().map(|entry| entry.sku.clone()))
            .find(|sku| *sku != hero_sku)
            .expect("drop sku");
        let missing = load_games_data(&dir, &inputs.catalog, &inputs.content, None)
            .expect_err("games artifact requires a pricebook");
        assert!(missing.to_string().contains("pricebook"), "{missing}");

        let mut suggested = inputs.book.clone();
        let index = entry_index(&suggested, &inputs.catalog, &drop_sku);
        let entry = &mut suggested.entries[index];
        entry.quantity = 0;
        entry.availability = Availability::SuggestedOnly;
        entry.suggested_price_cents = Some(100);
        entry.min_price_cents = None;
        entry.median_price_cents = None;
        entry.mean_price_cents = None;
        entry.max_price_cents = None;
        let err = load_games_data(&dir, &inputs.catalog, &inputs.content, Some(&suggested))
            .expect_err("suggested-only drop sku fails");
        assert!(err.to_string().contains(&drop_sku), "{err}");

        let mut zero_median = inputs.book.clone();
        let index = entry_index(&zero_median, &inputs.catalog, &hero_sku);
        zero_median.entries[index].median_price_cents = Some(0);
        let err = load_games_data(&dir, &inputs.catalog, &inputs.content, Some(&zero_median))
            .expect_err("zero-median hero sku fails");
        assert!(err.to_string().contains(&hero_sku), "{err}");

        let mut removed = inputs.book.clone();
        let index = entry_index(&removed, &inputs.catalog, &hero_sku);
        removed.entries.remove(index);
        let err = load_games_data(&dir, &inputs.catalog, &inputs.content, Some(&removed))
            .expect_err("removed hero sku fails");
        assert!(err.to_string().contains(&hero_sku), "{err}");
    }

    #[test]
    fn valid_full_pair_succeeds() {
        let inputs = full_inputs();
        let dir = full_data_dir();
        let loaded = load_games_data(&dir, &inputs.catalog, &inputs.content, Some(&inputs.book))
            .expect("full games artifact loads")
            .expect("games present");
        assert_eq!(loaded.artifact.games_version, "1.0.0");
        assert_eq!(loaded.artifact.cases.len(), 100);
        assert_eq!(loaded.sha256.len(), 64);
        assert!(
            loaded
                .sha256
                .chars()
                .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
        );
        assert!(loaded.catalog.is_available());
        assert_eq!(loaded.catalog.version(), Some("1.0.0"));
        assert_eq!(loaded.catalog.case_count(), 100);
        assert_eq!(loaded.catalog.seasons().len(), 4);
        assert_eq!(loaded.artifact, full_artifact());
    }
}
