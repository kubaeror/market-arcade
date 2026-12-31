use std::collections::BTreeMap;
use std::fmt::Write as _;

use anyhow::{Context, Result, bail};
use domain::pricebook::{
    APP_ID, CURRENCY, GAME, HistoryWindow, PRICEBOOK_VERSION, PriceBook, PriceBookCoverage,
    PriceBookEntry, PriceBookSource, PriceHistory, SCHEMA_VERSION, SKINPORT_API_BASE,
    SKINPORT_HISTORY_URL, SKINPORT_ITEMS_URL, SourceEndpoint, classify_availability,
};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{PRICEBOOK_ATTRIBUTION, PRICEBOOK_CAVEATS, SOURCE_HISTORY_FILE, SOURCE_ITEMS_FILE};
use crate::validate::validate_pricebook;

/// Raw price parsed from source JSON numbers into integer cents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PriceCents(pub(super) i64);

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
pub(super) struct RawItem {
    market_hash_name: String,
    #[serde(default)]
    version: Option<String>,
    currency: String,
    #[serde(default)]
    pub(super) suggested_price: Option<PriceCents>,
    #[serde(default)]
    pub(super) min_price: Option<PriceCents>,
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

pub(super) fn parse_rows<T: serde::de::DeserializeOwned>(
    label: &str,
    bytes: &[u8],
) -> Result<Vec<T>> {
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

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}
