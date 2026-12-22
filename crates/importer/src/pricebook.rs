//! Offline `PriceBook` source fetch, parsing, deterministic build and import.
//!
//! Network access is confined to [`import_pricebook`] when no local
//! `--source-dir` is given. Runtime servers consume the committed JSON only.
//! Raw Skinport responses are validated and converted into integer USD cents
//! without floating-point arithmetic in the build path.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use domain::pricebook::{
    APP_ID, CURRENCY, GAME, HistoryWindow, PRICEBOOK_VERSION, PriceBook, PriceBookCoverage,
    PriceBookEntry, PriceBookSource, PriceHistory, SCHEMA_VERSION, SourceEndpoint,
    classify_availability,
};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::validate::{PriceBookValidationSummary, validate_pricebook};

/// Skinport public API base URL.
pub const SKINPORT_API_BASE: &str = "https://api.skinport.com/v1";
/// Skinport items endpoint (`app_id=730`, `currency=USD`, `tradable=0`).
pub const SKINPORT_ITEMS_URL: &str =
    "https://api.skinport.com/v1/items?app_id=730&currency=USD&tradable=0";
/// Skinport sales history endpoint (`app_id=730`, `currency=USD`).
pub const SKINPORT_HISTORY_URL: &str =
    "https://api.skinport.com/v1/sales/history?app_id=730&currency=USD";
/// User-Agent sent on the two public API requests.
pub const SKINPORT_USER_AGENT: &str = "VAULT730-importer/0.1 (+https://github.com/kubaeror/market-arcade; non-commercial pricebook snapshot)";
/// Local fixture / cache filename for the items response.
pub const SOURCE_ITEMS_FILE: &str = "items.json";
/// Local fixture / cache filename for the sales history response.
pub const SOURCE_HISTORY_FILE: &str = "sales_history.json";
/// Fresh cache lifetime for downloaded responses, in seconds (5 minutes).
pub const SKINPORT_CACHE_TTL_SECS: u64 = 300;
/// Shared public API rate-limit window, in seconds (5 minutes).
pub const SKINPORT_RATE_LIMIT_WINDOW_SECS: u64 = 300;
/// Maximum requests allowed in one rate-limit window.
pub const SKINPORT_RATE_LIMIT_MAX_REQUESTS: usize = 8;
/// Upper bound for each decompressed response body (256 MiB).
pub const SKINPORT_MAX_RESPONSE_BYTES: u64 = 256 * 1024 * 1024;
/// Network timeout for a single request, in seconds.
pub const SKINPORT_TIMEOUT_SECS: u64 = 120;
/// Attribution embedded in the artifact.
pub const PRICEBOOK_ATTRIBUTION: &str = "Market snapshot from the public Skinport API (https://skinport.com). Item names and market data remain the property of their respective owners; this is a private, non-commercial fan project and is not affiliated with Skinport or Valve.";
/// Caveats embedded in the artifact.
pub const PRICEBOOK_CAVEATS: &str = "suggested_price_cents is a non-live reference and is never a live listing price; live aggregates are present only when quantity > 0. History windows include only recorded sales volume. The artifact is an offline snapshot, not a live quote.";

const CACHE_DIR_NAME: &str = ".cache";
const CACHE_SUBDIR_NAME: &str = "skinport";
const CACHE_STATE_FILE: &str = "state.json";

/// Raw price parsed from source JSON numbers into integer cents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PriceCents(i64);

impl<'de> Deserialize<'de> for PriceCents {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct CentsVisitor;

        impl Visitor<'_> for CentsVisitor {
            type Value = PriceCents;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a non-negative decimal price within the PriceBook limit")
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                let whole = i64::try_from(value).map_err(|_| E::custom("price out of range"))?;
                whole_to_cents(whole)
                    .map(PriceCents)
                    .ok_or_else(|| E::custom("price out of range"))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                if value < 0 {
                    return Err(E::custom("negative price is not allowed"));
                }
                whole_to_cents(value)
                    .map(PriceCents)
                    .ok_or_else(|| E::custom("price out of range"))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
                if !value.is_finite() {
                    return Err(E::custom("price must be a finite number"));
                }
                let text = value.to_string();
                decimal_to_cents(&text)
                    .map(PriceCents)
                    .ok_or_else(|| E::custom(format!("invalid price `{text}`")))
            }
        }

        deserializer.deserialize_any(CentsVisitor)
    }
}

fn whole_to_cents(whole: i64) -> Option<i64> {
    if whole < 0 {
        return None;
    }
    let cents = whole.checked_mul(100)?;
    (cents <= domain::pricebook::MAX_PRICE_CENTS).then_some(cents)
}

/// Converts a non-negative decimal price string to integer cents.
///
/// Accepts only unsigned decimal digits with an optional fractional part;
/// values with more than two fractional digits are rounded half-up on the
/// third digit. Returns `None` for empty/malformed/negative input, values
/// above [`domain::pricebook::MAX_PRICE_CENTS`], or arithmetic overflow.
#[must_use]
pub fn decimal_to_cents(input: &str) -> Option<i64> {
    let input = input.trim();
    if input.is_empty()
        || input.starts_with('-')
        || input.starts_with('+')
        || input.starts_with('.')
        || input.ends_with('.')
    {
        return None;
    }
    let (whole_str, frac_str) = input.split_once('.').unwrap_or((input, ""));
    if whole_str.is_empty()
        || !whole_str.chars().all(|ch| ch.is_ascii_digit())
        || !frac_str.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    let mut whole = 0_i64;
    for ch in whole_str.chars() {
        let digit = i64::from(ch.to_digit(10)?);
        whole = whole.checked_mul(10)?.checked_add(digit)?;
        if whole > domain::pricebook::MAX_PRICE_CENTS / 100 {
            return None;
        }
    }
    let mut cents = whole.checked_mul(100)?;
    let mut digits = frac_str.chars();
    let d1 = digits.next().and_then(|ch| ch.to_digit(10)).unwrap_or(0);
    let d2 = digits.next().and_then(|ch| ch.to_digit(10)).unwrap_or(0);
    let d3 = digits.next().and_then(|ch| ch.to_digit(10)).unwrap_or(0);
    cents = cents.checked_add(i64::from(d1) * 10 + i64::from(d2))?;
    if d3 >= 5 {
        cents = cents.checked_add(1)?;
    }
    (cents <= domain::pricebook::MAX_PRICE_CENTS).then_some(cents)
}

#[derive(Debug, Deserialize)]
struct RawItem {
    market_hash_name: String,
    #[serde(default)]
    version: Option<String>,
    currency: String,
    #[serde(default)]
    suggested_price: Option<PriceCents>,
    #[serde(default)]
    min_price: Option<PriceCents>,
    #[serde(default)]
    max_price: Option<PriceCents>,
    #[serde(default)]
    mean_price: Option<PriceCents>,
    #[serde(default)]
    median_price: Option<PriceCents>,
    quantity: i64,
    updated_at: i64,
}

#[derive(Debug, Deserialize)]
struct RawHistory {
    market_hash_name: String,
    #[serde(default)]
    version: Option<String>,
    currency: String,
    last_24_hours: RawWindow,
    last_7_days: RawWindow,
    last_30_days: RawWindow,
    last_90_days: RawWindow,
}

#[derive(Debug, Deserialize)]
struct RawWindow {
    #[serde(default)]
    min: Option<PriceCents>,
    #[serde(default)]
    max: Option<PriceCents>,
    #[serde(default)]
    avg: Option<PriceCents>,
    #[serde(default)]
    median: Option<PriceCents>,
    #[serde(default)]
    volume: i64,
}

type CompositeKey = (String, Option<String>);

fn into_map<T>(
    label: &str,
    rows: Vec<T>,
    key_of: impl Fn(&T) -> CompositeKey,
) -> Result<BTreeMap<CompositeKey, T>> {
    let mut map = BTreeMap::new();
    for row in rows {
        let key = key_of(&row);
        if map.contains_key(&key) {
            bail!(
                "duplicate {label} row for composite key `{}`",
                domain::pricebook::composite_key(&key.0, key.1.as_deref())
            );
        }
        map.insert(key, row);
    }
    Ok(map)
}

fn raw_items_map(items_json: &[u8]) -> Result<BTreeMap<CompositeKey, RawItem>> {
    let rows: Vec<RawItem> = parse_rows("items", items_json)?;
    let rows = rows
        .into_iter()
        .map(|row| {
            if row.currency != CURRENCY {
                bail!(
                    "items row `{}` has currency `{}`, expected {CURRENCY}",
                    row.market_hash_name,
                    row.currency
                );
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    into_map("items", rows, |row| {
        (row.market_hash_name.clone(), row.version.clone())
    })
}

fn raw_history_map(history_json: &[u8]) -> Result<BTreeMap<CompositeKey, RawHistory>> {
    let rows: Vec<RawHistory> = parse_rows("sales history", history_json)?;
    let rows = rows
        .into_iter()
        .map(|row| {
            if row.currency != CURRENCY {
                bail!(
                    "sales history row `{}` has currency `{}`, expected {CURRENCY}",
                    row.market_hash_name,
                    row.currency
                );
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    into_map("sales history", rows, |row| {
        (row.market_hash_name.clone(), row.version.clone())
    })
}

fn parse_rows<T: serde::de::DeserializeOwned>(label: &str, bytes: &[u8]) -> Result<Vec<T>> {
    serde_json::from_slice(bytes).with_context(|| format!("failed to parse {label} JSON"))
}

fn unix_to_rfc3339(seconds: i64) -> Option<String> {
    OffsetDateTime::from_unix_timestamp(seconds)
        .ok()?
        .format(&Rfc3339)
        .ok()
}

fn window_from_raw(raw: &RawWindow, key: &str, label: &str) -> Result<Option<HistoryWindow>> {
    if raw.volume < 0 {
        bail!(
            "history `{label}` for `{key}` has negative volume {}",
            raw.volume
        );
    }
    let volume = u64::try_from(raw.volume).context("history volume exceeds u64")?;
    let prices = [raw.min, raw.max, raw.avg, raw.median];
    if volume == 0 {
        if prices.iter().any(Option::is_some) {
            bail!("history `{label}` for `{key}` has volume 0 but carries prices");
        }
        return Ok(None);
    }
    let min = raw
        .min
        .with_context(|| format!("history `{label}` for `{key}` is missing min"))?
        .0;
    let max = raw
        .max
        .with_context(|| format!("history `{label}` for `{key}` is missing max"))?
        .0;
    let avg = raw
        .avg
        .with_context(|| format!("history `{label}` for `{key}` is missing avg"))?
        .0;
    let median = raw
        .median
        .with_context(|| format!("history `{label}` for `{key}` is missing median"))?
        .0;
    Ok(Some(HistoryWindow {
        min_cents: min,
        max_cents: max,
        avg_cents: avg,
        median_cents: median,
        volume,
    }))
}

fn history_from_raw(raw: &RawHistory, key: &str) -> Result<Option<PriceHistory>> {
    let last_24_hours = window_from_raw(&raw.last_24_hours, key, "last_24_hours")?;
    let last_7_days = window_from_raw(&raw.last_7_days, key, "last_7_days")?;
    let last_30_days = window_from_raw(&raw.last_30_days, key, "last_30_days")?;
    let last_90_days = window_from_raw(&raw.last_90_days, key, "last_90_days")?;
    let history = PriceHistory {
        last_24_hours,
        last_7_days,
        last_30_days,
        last_90_days,
    };
    if history.has_any_window() {
        Ok(Some(history))
    } else {
        Ok(None)
    }
}

fn entry_from_raw(
    raw: &RawItem,
    history: Option<&RawHistory>,
    key: &str,
) -> Result<PriceBookEntry> {
    let updated_at = unix_to_rfc3339(raw.updated_at).with_context(|| {
        format!(
            "items row `{key}` has invalid updated_at {}",
            raw.updated_at
        )
    })?;
    let suggested_price_cents = raw.suggested_price.map(|price| price.0);
    let availability = classify_availability(raw.quantity, suggested_price_cents);
    let history = match history {
        Some(row) => history_from_raw(row, key)?,
        None => None,
    };
    Ok(PriceBookEntry {
        market_hash_name: raw.market_hash_name.clone(),
        version: raw.version.clone(),
        currency: raw.currency.clone(),
        quantity: raw.quantity,
        availability,
        suggested_price_cents,
        min_price_cents: raw.min_price.map(|price| price.0),
        median_price_cents: raw.median_price.map(|price| price.0),
        mean_price_cents: raw.mean_price.map(|price| price.0),
        max_price_cents: raw.max_price.map(|price| price.0),
        updated_at,
        history,
    })
}

/// Builds a deterministic validated `PriceBook` from raw Skinport JSON bytes.
///
/// Rows are keyed by `(market_hash_name, version)`; duplicate composite keys
/// in either endpoint are rejected. Entries are sorted by that composite key.
///
/// # Errors
///
/// Returns an error for malformed JSON, duplicate rows, unsupported currency,
/// invalid timestamps/prices/history, or any validation invariant failure.
pub fn build_pricebook(
    items_json: &[u8],
    history_json: &[u8],
    fetched_at: &str,
) -> Result<PriceBook> {
    let items = raw_items_map(items_json)?;
    let history = raw_history_map(history_json)?;
    let mut entries = Vec::with_capacity(items.len());
    for (key, raw) in &items {
        let label = domain::pricebook::composite_key(&key.0, key.1.as_deref());
        let history_row = history.get(key);
        entries.push(entry_from_raw(raw, history_row, &label)?);
    }
    let coverage = PriceBookCoverage::compute(&entries);
    let items_sha256 = sha256_hex(items_json);
    let history_sha256 = sha256_hex(history_json);
    let snapshot_sha256 = crate::fetch::snapshot_sha256(&[
        (SOURCE_ITEMS_FILE.to_owned(), items_json.to_vec()),
        (SOURCE_HISTORY_FILE.to_owned(), history_json.to_vec()),
    ]);
    let book = PriceBook {
        schema_version: SCHEMA_VERSION,
        pricebook_version: PRICEBOOK_VERSION.to_owned(),
        game: GAME.to_owned(),
        app_id: APP_ID,
        currency: CURRENCY.to_owned(),
        price_unit: domain::pricebook::PRICE_UNIT.to_owned(),
        fetched_at: fetched_at.to_owned(),
        source: PriceBookSource {
            name: "Skinport public API".to_owned(),
            base_url: SKINPORT_API_BASE.to_owned(),
            items: SourceEndpoint {
                url: SKINPORT_ITEMS_URL.to_owned(),
                sha256: items_sha256,
                row_count: u64::try_from(items.len()).context("items row count exceeds u64")?,
            },
            history: SourceEndpoint {
                url: SKINPORT_HISTORY_URL.to_owned(),
                sha256: history_sha256,
                row_count: u64::try_from(history.len()).context("history row count exceeds u64")?,
            },
            snapshot_sha256,
            attribution: PRICEBOOK_ATTRIBUTION.to_owned(),
            caveats: PRICEBOOK_CAVEATS.to_owned(),
        },
        coverage,
        entries,
    };
    validate_pricebook(&book).context("built pricebook failed validation")?;
    Ok(book)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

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

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::thread;

    use super::{PriceCents, decimal_to_cents, http_get_brotli, parse_rows};

    #[test]
    fn decimal_to_cents_is_exact_and_rounds_half_up() {
        assert_eq!(decimal_to_cents("0"), Some(0));
        assert_eq!(decimal_to_cents("0.02"), Some(2));
        assert_eq!(decimal_to_cents("2.45"), Some(245));
        assert_eq!(decimal_to_cents("12.3"), Some(1_230));
        assert_eq!(decimal_to_cents("175016.36"), Some(17_501_636));
        assert_eq!(decimal_to_cents("0.004"), Some(0));
        assert_eq!(decimal_to_cents("0.005"), Some(1));
        assert_eq!(decimal_to_cents("1.234"), Some(123));
        assert_eq!(decimal_to_cents("10000000"), Some(1_000_000_000));
    }

    #[test]
    fn decimal_to_cents_rejects_negative_malformed_and_oversized() {
        assert_eq!(decimal_to_cents(""), None);
        assert_eq!(decimal_to_cents("-0.01"), None);
        assert_eq!(decimal_to_cents("+1.00"), None);
        assert_eq!(decimal_to_cents(".5"), None);
        assert_eq!(decimal_to_cents("5."), None);
        assert_eq!(decimal_to_cents("1e2"), None);
        assert_eq!(decimal_to_cents("abc"), None);
        assert_eq!(decimal_to_cents("10000000.01"), None);
        assert_eq!(decimal_to_cents("999999999999999999999"), None);
    }

    #[test]
    fn raw_price_json_handles_null_integer_and_decimal_values() {
        let none: Option<PriceCents> = serde_json::from_str("null").unwrap();
        assert!(none.is_none());
        let integer: Option<PriceCents> = serde_json::from_str("12").unwrap();
        assert_eq!(integer, Some(PriceCents(1_200)));
        let decimal: Option<PriceCents> = serde_json::from_str("2.45").unwrap();
        assert_eq!(decimal, Some(PriceCents(245)));
        assert!(serde_json::from_str::<PriceCents>("-1").is_err());
        assert!(serde_json::from_str::<PriceCents>("10000000.01").is_err());
        assert!(serde_json::from_str::<PriceCents>("\"2.45\"").is_err());
    }

    #[test]
    fn raw_row_parser_rejects_negative_price_and_accepts_null_prices() {
        let ok: Vec<super::RawItem> = parse_rows(
            "items",
            br#"[{"market_hash_name":"A","version":null,"currency":"USD",
                 "suggested_price":1.5,"min_price":null,"max_price":null,
                 "mean_price":null,"median_price":null,"quantity":0,
                 "updated_at":1700000000}]"#,
        )
        .unwrap();
        assert_eq!(ok.len(), 1);
        assert!(ok[0].min_price.is_none());
        assert_eq!(ok[0].suggested_price, Some(PriceCents(150)));
        assert!(
            parse_rows::<super::RawItem>(
                "items",
                br#"[{"market_hash_name":"A","version":null,"currency":"USD",
                     "suggested_price":-1,"quantity":0,"updated_at":1700000000}]"#,
            )
            .is_err()
        );
    }

    #[test]
    fn http_get_brotli_sends_accept_encoding_br_and_decodes_body() {
        let compressed = include_bytes!("../tests/fixtures/pricebook/items.json.br");
        let expected = include_bytes!("../tests/fixtures/pricebook/items.json");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local listener");
        let addr = listener.local_addr().expect("listener address");
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut buf = [0_u8; 1024];
            loop {
                let read = stream.read(&mut buf).unwrap_or(0);
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            let header = String::from_utf8_lossy(&request).to_lowercase();
            assert!(header.contains("accept-encoding: br"), "headers: {header}");
            let response_head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Encoding: br\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                compressed.len()
            );
            stream.write_all(response_head.as_bytes()).unwrap();
            stream.write_all(compressed).unwrap();
            stream.flush().unwrap();
        });
        let url = format!("http://{addr}/items");
        let bytes = http_get_brotli(&url, 4 * 1024 * 1024, 10).expect("brotli fetch");
        handle.join().expect("server thread");
        assert_eq!(bytes, expected);
    }
}
