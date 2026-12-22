//! `import-catalog` command orchestration: source → catalog → images → docs.

use std::path::PathBuf;

use anyhow::{Context, Result};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::builder::{build_catalog, build_full_catalog};
use crate::docs::write_catalog_docs;
use crate::fetch::load_source;
use crate::images::{ImageReport, ensure_images_online};
use crate::selection::curated_selection;
use crate::validate::{ValidationSummary, validate_catalog};

/// Options for the `import-catalog` command.
#[derive(Debug, Clone)]
pub struct ImportOptions {
    /// Directory for `catalog.json` and `images/`.
    pub data_dir: PathBuf,
    /// Directory for generated `CATALOG.md`.
    pub docs_dir: PathBuf,
    /// Optional local source directory (bypasses network and cache).
    pub source_dir: Option<PathBuf>,
    /// Base URL of the English CSGO-API dataset directory.
    pub source_base_url: String,
    /// Transient source download cache directory.
    pub cache_dir: PathBuf,
    /// Re-download source files and images even when cached.
    pub refresh: bool,
    /// Never touch the network (requires cached source and existing images).
    pub offline: bool,
    /// Explicit RFC 3339 UTC timestamp for reproducible output.
    pub generated_at: Option<String>,
    /// Build the full source catalog instead of the curated selection.
    pub full: bool,
}

/// Result of one import run.
#[derive(Debug, Clone)]
pub struct ImportSummary {
    /// Validated counts after building and caching images.
    pub validation: ValidationSummary,
    /// Image cache report.
    pub images: ImageReport,
    /// Timestamp embedded in the catalog.
    pub generated_at: String,
}

/// Current UTC timestamp in RFC 3339 form.
///
/// # Errors
///
/// Returns an error if formatting the system clock fails.
pub fn now_utc_rfc3339() -> Result<String> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .context("failed to format current UTC timestamp")
}

/// Runs the catalog import end to end.
///
/// # Errors
///
/// Fails on download/parse errors, builder errors, filesystem errors, or if
/// the resulting catalog does not pass validation.
pub fn run_import(options: &ImportOptions) -> Result<ImportSummary> {
    let generated_at = match &options.generated_at {
        Some(value) => value.clone(),
        None => now_utc_rfc3339()?,
    };
    let source = load_source(
        options.source_dir.as_deref(),
        &options.cache_dir,
        &options.source_base_url,
        options.refresh,
        options.offline,
    )?;
    let mut built = if options.full {
        build_full_catalog(&source, &generated_at, &options.source_base_url)?
    } else {
        let selection = curated_selection();
        build_catalog(&source, &selection, &generated_at, &options.source_base_url)?
    };
    std::fs::create_dir_all(&options.data_dir).with_context(|| {
        format!(
            "failed to create data directory {}",
            options.data_dir.display()
        )
    })?;
    let images_dir = options.data_dir.join("images");
    let images = ensure_images_online(
        &mut built.catalog,
        &built.image_sources,
        &images_dir,
        options.refresh,
        options.offline,
    )?;
    if !images.failures.is_empty() {
        for failure in images.failures.iter().take(10) {
            eprintln!("image warning: {failure}");
        }
        let remaining = images.failures.len().saturating_sub(10);
        if remaining > 0 {
            eprintln!("image warning: ... and {remaining} more image failures");
        }
    }
    let validation = validate_catalog(&built.catalog, &images_dir)?;
    let mut json = serde_json::to_string_pretty(&built.catalog)
        .context("failed to serialize catalog to JSON")?;
    json.push('\n');
    let catalog_path = options.data_dir.join("catalog.json");
    std::fs::write(&catalog_path, json)
        .with_context(|| format!("failed to write `{}`", catalog_path.display()))?;
    write_catalog_docs(
        &built.catalog,
        &validation,
        &options.data_dir,
        &options.docs_dir,
    )?;
    Ok(ImportSummary {
        validation,
        images,
        generated_at,
    })
}
