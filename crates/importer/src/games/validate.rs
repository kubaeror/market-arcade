//! Games artifact validation against catalog, `PriceBook`, content and economic rules.

use std::path::Path;

use anyhow::{Context, Result};

use domain::games::{parse_games_artifact, validate_games_artifact, validate_games_event_tags};

use crate::games::generate::{
    GamesValidationSummary, load_games_content, verify_games_artifact_with_refs,
};
use crate::validate::{load_catalog, load_pricebook_file};

/// Validates `<data_dir>/games.json` against the graph of committed references.
///
/// # Errors
///
/// Returns an error with a clear path/message when loading, decoding or any
/// domain/catalog/`PriceBook`/content/economic rule fails.
pub fn validate_games_dir(data_dir: &Path) -> Result<GamesValidationSummary> {
    validate_games_file(data_dir, &data_dir.join("games.json"))
}

/// Validates an explicit games artifact file against `data_dir` references.
///
/// Structural/event checks run first, then catalog/`PriceBook` loading and full
/// expected-value recomputation. `data_dir` supplies `catalog.json`,
/// `pricebook.json` and `content/`.
///
/// # Errors
///
/// Returns an error naming the input file/field when any invariant fails.
pub fn validate_games_file(data_dir: &Path, input: &Path) -> Result<GamesValidationSummary> {
    let text = std::fs::read_to_string(input)
        .with_context(|| format!("failed to read games artifact `{}`", input.display()))?;
    let artifact = parse_games_artifact(&text)
        .with_context(|| format!("failed to parse games artifact `{}`", input.display()))?;
    validate_games_artifact(&artifact).map_err(|err| {
        anyhow::anyhow!(
            "games artifact `{}` failed domain validation: {err}",
            input.display()
        )
    })?;
    let (content, events_policy) = load_games_content(data_dir)?;
    validate_games_event_tags(&artifact, &events_policy).map_err(|err| {
        anyhow::anyhow!(
            "games artifact `{}` failed event tag validation: {err}",
            input.display()
        )
    })?;
    let catalog = load_catalog(data_dir)?;
    let pricebook = load_pricebook_file(&data_dir.join("pricebook.json"))?;
    let label = format!("games artifact `{}`", input.display());
    verify_games_artifact_with_refs(
        &artifact,
        &catalog,
        &pricebook,
        &content.config,
        &events_policy,
        &label,
    )
}
