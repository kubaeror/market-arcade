use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use domain::pricebook::CURRENCY;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::build::{build_pricebook, sha256_hex};
use super::{
    SKINPORT_CACHE_TTL_SECS, SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL, SKINPORT_MAX_RESPONSE_BYTES,
    SKINPORT_RATE_LIMIT_MAX_REQUESTS, SKINPORT_RATE_LIMIT_WINDOW_SECS, SKINPORT_TIMEOUT_SECS,
    SKINPORT_USER_AGENT, SOURCE_HISTORY_FILE, SOURCE_ITEMS_FILE,
};
use crate::validate::{PriceBookValidationSummary, validate_pricebook};

const CACHE_DIR_NAME: &str = ".cache";
const CACHE_SUBDIR_NAME: &str = "skinport";
const CACHE_STATE_FILE: &str = "state.json";

#[derive(Debug, Serialize, Deserialize, Default)]
struct CacheState {
    #[serde(default)]
    requests_unix: Vec<u64>,
    #[serde(default)]
    endpoints: BTreeMap<String, CachedEndpoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedEndpoint {
    url: String,
    fetched_at_unix: u64,
    sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedEndpointInput {
    key: String,
    file_name: String,
    url: String,
}

fn now_unix_secs() -> Result<u64> {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    u64::try_from(now).context("system clock is before the Unix epoch")
}

fn load_cache_state(path: &Path) -> CacheState {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_cache_state(path: &Path, state: &CacheState) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create `{}`", parent.display()))?;
    }
    let bytes = serde_json::to_vec_pretty(state).context("failed to encode cache state")?;
    std::fs::write(path, bytes).with_context(|| format!("failed to write `{}`", path.display()))
}

fn cached_bytes(
    cache_dir: &Path,
    state: &CacheState,
    endpoint: &CachedEndpointInput,
    now_unix: u64,
) -> Option<Vec<u8>> {
    let meta = state.endpoints.get(&endpoint.key)?;
    if meta.url != endpoint.url || now_unix < meta.fetched_at_unix {
        return None;
    }
    if now_unix.saturating_sub(meta.fetched_at_unix) > SKINPORT_CACHE_TTL_SECS {
        return None;
    }
    let bytes = std::fs::read(cache_dir.join(&endpoint.file_name)).ok()?;
    (sha256_hex(&bytes) == meta.sha256).then_some(bytes)
}

fn fetch_endpoint(
    cache_dir: &Path,
    state_path: &Path,
    state: &mut CacheState,
    endpoint: &CachedEndpointInput,
    refresh: bool,
    now_unix: u64,
) -> Result<Vec<u8>> {
    if !refresh && let Some(bytes) = cached_bytes(cache_dir, state, endpoint, now_unix) {
        return Ok(bytes);
    }
    let cutoff = now_unix.saturating_sub(SKINPORT_RATE_LIMIT_WINDOW_SECS);
    state.requests_unix.retain(|stamp| *stamp > cutoff);
    if state.requests_unix.len() >= SKINPORT_RATE_LIMIT_MAX_REQUESTS {
        bail!(
            "Skinport rate limit budget ({SKINPORT_RATE_LIMIT_MAX_REQUESTS} requests per {SKINPORT_RATE_LIMIT_WINDOW_SECS}s) exhausted; retry later or reuse cached responses"
        );
    }
    state.requests_unix.push(now_unix);
    save_cache_state(state_path, state).context("failed to record rate-limit usage")?;
    eprintln!("fetching {} (Accept-Encoding: br)", endpoint.url);
    let bytes = http_get_brotli(
        &endpoint.url,
        SKINPORT_MAX_RESPONSE_BYTES,
        SKINPORT_TIMEOUT_SECS,
    )
    .with_context(|| format!("failed to fetch `{}`", endpoint.url))?;
    std::fs::create_dir_all(cache_dir)
        .with_context(|| format!("failed to create `{}`", cache_dir.display()))?;
    let cache_path = cache_dir.join(&endpoint.file_name);
    std::fs::write(&cache_path, &bytes)
        .with_context(|| format!("failed to cache `{}`", cache_path.display()))?;
    state.endpoints.insert(
        endpoint.key.clone(),
        CachedEndpoint {
            url: endpoint.url.clone(),
            fetched_at_unix: now_unix,
            sha256: sha256_hex(&bytes),
        },
    );
    save_cache_state(state_path, state).context("failed to save cache metadata")?;
    Ok(bytes)
}

fn skinport_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .user_agent(SKINPORT_USER_AGENT)
            .build()
            .into()
    })
}

/// Performs one bounded GET with explicit Brotli negotiation and decoding.
///
/// # Errors
///
/// Returns an error for transport failures, non-2xx responses, Brotli
/// decompression failures, or bodies exceeding `max_bytes`.
pub(crate) fn http_get_brotli(url: &str, max_bytes: u64, timeout_secs: u64) -> Result<Vec<u8>> {
    let request = skinport_agent()
        .get(url)
        .header("Accept", "application/json")
        .header("Accept-Encoding", "br")
        .config()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build();
    let mut response = request
        .call()
        .with_context(|| format!("request failed for {url}"))?;
    let status = response.status();
    if !(200..300).contains(&status.as_u16()) {
        bail!("request for {url} returned HTTP {}", status.as_u16());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(max_bytes)
        .read_to_vec()
        .with_context(|| format!("failed to read Brotli response body from {url}"))?;
    Ok(bytes)
}

fn fetch_skinport_source(data_dir: &Path, refresh: bool) -> Result<(Vec<u8>, Vec<u8>)> {
    let cache_dir = data_dir.join(CACHE_DIR_NAME).join(CACHE_SUBDIR_NAME);
    let state_path = cache_dir.join(CACHE_STATE_FILE);
    let mut state = load_cache_state(&state_path);
    let now_unix = now_unix_secs()?;
    let items_endpoint = CachedEndpointInput {
        key: "items".to_owned(),
        file_name: SOURCE_ITEMS_FILE.to_owned(),
        url: SKINPORT_ITEMS_URL.to_owned(),
    };
    let history_endpoint = CachedEndpointInput {
        key: "history".to_owned(),
        file_name: SOURCE_HISTORY_FILE.to_owned(),
        url: SKINPORT_HISTORY_URL.to_owned(),
    };
    let items = fetch_endpoint(
        &cache_dir,
        &state_path,
        &mut state,
        &items_endpoint,
        refresh,
        now_unix,
    )?;
    let history = fetch_endpoint(
        &cache_dir,
        &state_path,
        &mut state,
        &history_endpoint,
        refresh,
        now_unix,
    )?;
    Ok((items, history))
}

fn read_local_source(source_dir: &Path, file_name: &str) -> Result<Vec<u8>> {
    let path = source_dir.join(file_name);
    let meta =
        std::fs::metadata(&path).with_context(|| format!("failed to read `{}`", path.display()))?;
    if meta.len() > SKINPORT_MAX_RESPONSE_BYTES {
        bail!(
            "source file `{}` is {} bytes, maximum is {SKINPORT_MAX_RESPONSE_BYTES}",
            path.display(),
            meta.len()
        );
    }
    std::fs::read(&path).with_context(|| format!("failed to read `{}`", path.display()))
}

/// Options for one `import-pricebook` run.
#[derive(Debug, Clone)]
pub struct PriceBookImportOptions {
    /// Data directory used for default output and the `.cache/skinport` cache.
    pub data_dir: PathBuf,
    /// Final artifact path (`<data-dir>/pricebook.json` by default).
    pub output: PathBuf,
    /// Local fixture directory containing `items.json` and `sales_history.json`.
    pub source_dir: Option<PathBuf>,
    /// Ignore fresh cache entries and re-download both endpoints.
    pub refresh: bool,
    /// Requested currency; only `USD` is supported.
    pub currency: String,
    /// Explicit RFC 3339 UTC timestamp for reproducible output.
    pub fetched_at: Option<String>,
}

/// Summary returned by [`import_pricebook`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceBookImportSummary {
    /// Artifact path written.
    pub output: PathBuf,
    /// RFC 3339 UTC timestamp embedded in the artifact.
    pub fetched_at: String,
    /// Validation summary of the written artifact.
    pub validation: PriceBookValidationSummary,
}

/// Imports, validates and writes `pricebook.json`.
///
/// When `source_dir` is set, the two JSON files are read locally and no
/// network or cache access occurs. Otherwise cached responses younger than
/// five minutes are reused unless `refresh` is true, and each network request
/// is counted against the shared eight-requests-per-five-minutes budget.
///
/// # Errors
///
/// Returns an error for unsupported currency, source read/fetch failures,
/// parsing or validation failures, or output write failures.
pub fn import_pricebook(options: &PriceBookImportOptions) -> Result<PriceBookImportSummary> {
    if options.currency != CURRENCY {
        bail!(
            "unsupported currency `{}`; PriceBook supports only {CURRENCY}",
            options.currency
        );
    }
    let (items_json, history_json) = match &options.source_dir {
        Some(dir) => (
            read_local_source(dir, SOURCE_ITEMS_FILE)?,
            read_local_source(dir, SOURCE_HISTORY_FILE)?,
        ),
        None => fetch_skinport_source(&options.data_dir, options.refresh)?,
    };
    let fetched_at = match &options.fetched_at {
        Some(value) => value.clone(),
        None => crate::import::now_utc_rfc3339()?,
    };
    let book = build_pricebook(&items_json, &history_json, &fetched_at)?;
    let validation = validate_pricebook(&book)?;
    let mut json =
        serde_json::to_string_pretty(&book).context("failed to serialize pricebook to JSON")?;
    json.push('\n');
    if let Some(parent) = options.output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create `{}`", parent.display()))?;
    }
    std::fs::write(&options.output, json)
        .with_context(|| format!("failed to write `{}`", options.output.display()))?;
    Ok(PriceBookImportSummary {
        output: options.output.clone(),
        fetched_at,
        validation,
    })
}
