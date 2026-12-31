//! Offline `PriceBook` source fetch, parsing, deterministic build and import.
//!
//! Network access is confined to [`import_pricebook`] when no local
//! `--source-dir` is given. Runtime servers consume the committed JSON only.
//! Raw Skinport responses are validated and converted into integer USD cents
//! without floating-point arithmetic in the build path.
//!
//! Module layout:
//! - [`build`]: raw response parsing, validation and deterministic `PriceBook`
//!   construction (no I/O except hashing source bytes).
//! - [`fetch`]: cache state, bounded HTTP fetch, local source reads and
//!   `import-pricebook` orchestration.
//! - [`tests`]: unit tests for price parsing and Brotli transport.

mod build;
mod fetch;
#[cfg(test)]
mod tests;

pub use domain::pricebook::{SKINPORT_API_BASE, SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL};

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

pub use build::{build_pricebook, decimal_to_cents};
#[allow(unused_imports)]
pub(crate) use fetch::http_get_brotli;
pub use fetch::{PriceBookImportOptions, PriceBookImportSummary, import_pricebook};
