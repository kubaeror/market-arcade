use serde::Deserialize;
use serde_json::json;

use crate::error::ApiError;
use crate::routes::market::query_u64;
use crate::routes::pagination::QueryParamSource;

use super::{
    DEFAULT_PER_PAGE, MAX_CONDITION_VALUE_CHARS, MAX_CONDITIONS, MAX_CONDITIONS_QUERY_BYTES,
    MAX_PER_PAGE, MAX_SCREEN_CONDITIONS, MAX_SCREEN_ID_CHARS, MAX_SCREENS, MAX_SCREENS_QUERY_BYTES,
    TOP_VOLUME,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Logic {
    And,
    Or,
}

impl Logic {
    fn parse(raw: &str, default: Self) -> Result<Self, ApiError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" => Ok(default),
            "and" => Ok(Self::And),
            "or" => Ok(Self::Or),
            _ => Err(ApiError::bad_request(
                "invalid_request",
                "invalid `logic` (expected `and` or `or`)",
            )),
        }
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::And => "and",
            Self::Or => "or",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    PriceCents,
    DiscountVsReferenceBps,
    SpreadBps,
    Change24hBps,
    Change7dBps,
    Volume24hGrossCents,
    DemandScoreBps,
    ConsensusExpectedChangeBps,
    ConsensusBullishBps,
    ConsensusConfidenceBps,
    ConfidenceBps,
    IntakeState,
    DemandLabel,
    Category,
    Rarity,
}

impl Field {
    fn parse(raw: &str) -> Result<Self, ApiError> {
        let parsed = match raw.trim() {
            "price_cents" => Self::PriceCents,
            "discount_vs_reference_bps" => Self::DiscountVsReferenceBps,
            "spread_bps" => Self::SpreadBps,
            "change_24h_bps" => Self::Change24hBps,
            "change_7d_bps" => Self::Change7dBps,
            "volume_24h_gross_cents" => Self::Volume24hGrossCents,
            "demand_score_bps" => Self::DemandScoreBps,
            "consensus_expected_change_bps" => Self::ConsensusExpectedChangeBps,
            "consensus_bullish_bps" => Self::ConsensusBullishBps,
            "consensus_confidence_bps" => Self::ConsensusConfidenceBps,
            "confidence_bps" => Self::ConfidenceBps,
            "intake_state" => Self::IntakeState,
            "demand_label" => Self::DemandLabel,
            "category" => Self::Category,
            "rarity" => Self::Rarity,
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("unknown screener condition field `{raw}`"),
                ));
            }
        };
        Ok(parsed)
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::PriceCents => "price_cents",
            Self::DiscountVsReferenceBps => "discount_vs_reference_bps",
            Self::SpreadBps => "spread_bps",
            Self::Change24hBps => "change_24h_bps",
            Self::Change7dBps => "change_7d_bps",
            Self::Volume24hGrossCents => "volume_24h_gross_cents",
            Self::DemandScoreBps => "demand_score_bps",
            Self::ConsensusExpectedChangeBps => "consensus_expected_change_bps",
            Self::ConsensusBullishBps => "consensus_bullish_bps",
            Self::ConsensusConfidenceBps => "consensus_confidence_bps",
            Self::ConfidenceBps => "confidence_bps",
            Self::IntakeState => "intake_state",
            Self::DemandLabel => "demand_label",
            Self::Category => "category",
            Self::Rarity => "rarity",
        }
    }

    pub(super) const fn is_text(self) -> bool {
        matches!(
            self,
            Self::IntakeState | Self::DemandLabel | Self::Category | Self::Rarity
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Gte,
    Lte,
    Eq,
    Neq,
    Contains,
}

impl Op {
    fn parse(raw: &str) -> Result<Self, ApiError> {
        let parsed = match raw.trim() {
            "gte" => Self::Gte,
            "lte" => Self::Lte,
            "eq" => Self::Eq,
            "neq" => Self::Neq,
            "contains" => Self::Contains,
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("unknown screener condition operator `{raw}`"),
                ));
            }
        };
        Ok(parsed)
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Gte => "gte",
            Self::Lte => "lte",
            Self::Eq => "eq",
            Self::Neq => "neq",
            Self::Contains => "contains",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Condition {
    pub(super) field: Field,
    pub(super) op: Op,
    pub(super) value: String,
}

impl Condition {
    pub(super) fn canonical(&self) -> serde_json::Value {
        json!({
            "field": self.field.as_str(),
            "op": self.op.as_str(),
            "value": self.value,
        })
    }
}

#[derive(Debug, Clone)]
pub(super) struct ScreenQuery {
    pub(super) id: String,
    pub(super) logic: Logic,
    pub(super) conditions: Vec<Condition>,
    pub(super) include_skus: bool,
}

impl ScreenQuery {
    pub(super) fn canonical(&self) -> serde_json::Value {
        json!({
            "id": self.id,
            "logic": self.logic.as_str(),
            "conditions": self.conditions.iter().map(Condition::canonical).collect::<Vec<_>>(),
            "include_skus": self.include_skus,
        })
    }
}

#[derive(Debug)]
pub(super) struct ParsedQuery {
    pub(super) logic: Logic,
    pub(super) conditions: Vec<Condition>,
    pub(super) search: Option<String>,
    pub(super) sort: String,
    pub(super) page: usize,
    pub(super) per_page: usize,
    pub(super) screens: Vec<ScreenQuery>,
}

#[derive(Debug, Deserialize)]
pub struct ScreenerQuery {
    #[serde(default)]
    logic: Option<String>,
    #[serde(default)]
    conditions: Option<String>,
    #[serde(default)]
    screens: Option<String>,
    #[serde(default)]
    search: Option<String>,
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    per_page: Option<String>,
    #[serde(default)]
    sort: Option<String>,
}

impl QueryParamSource for ScreenerQuery {
    fn query_param(&self, key: &str) -> Option<&str> {
        match key {
            "logic" => self.logic.as_deref(),
            "conditions" => self.conditions.as_deref(),
            "screens" => self.screens.as_deref(),
            "search" => self.search.as_deref(),
            "page" => self.page.as_deref(),
            "per_page" => self.per_page.as_deref(),
            "sort" => self.sort.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawCondition {
    field: String,
    op: String,
    value: String,
}

#[derive(Debug, Deserialize)]
struct RawScreen {
    id: String,
    #[serde(default)]
    logic: String,
    #[serde(default)]
    conditions: Vec<RawCondition>,
    #[serde(default)]
    include_skus: bool,
}

fn parse_conditions(
    raw: Vec<RawCondition>,
    max_conditions: usize,
) -> Result<Vec<Condition>, ApiError> {
    if raw.len() > max_conditions {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("at most {max_conditions} conditions are accepted"),
        ));
    }
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let field = Field::parse(&item.field)?;
        let op = Op::parse(&item.op)?;
        let value = item.value.trim().to_string();
        if value.chars().count() > MAX_CONDITION_VALUE_CHARS {
            return Err(ApiError::bad_request(
                "invalid_request",
                format!("condition value exceeds {MAX_CONDITION_VALUE_CHARS} characters"),
            ));
        }
        // Match the client evaluator: empty values are ignored.
        if value.is_empty() {
            continue;
        }
        out.push(Condition { field, op, value });
    }
    Ok(out)
}

fn parse_sort<Q: QueryParamSource + ?Sized>(query: &Q) -> Result<String, ApiError> {
    let sort = query
        .query_param("sort")
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| TOP_VOLUME.to_string());
    let allowed = matches!(
        sort.as_str(),
        "best_price"
            | "price_asc"
            | "price_desc"
            | "biggest_discount"
            | "biggest_spread"
            | "newly_listed"
            | "top_volume"
            | "below_steam"
            | "price_to_steam_asc"
    );
    if !allowed {
        return Err(ApiError::bad_request(
            "invalid_sort",
            format!("unknown sort `{sort}`"),
        ));
    }
    Ok(sort)
}

pub(super) fn parse_query<Q: QueryParamSource + ?Sized>(
    query: &Q,
) -> Result<ParsedQuery, ApiError> {
    let logic = Logic::parse(query.query_param("logic").unwrap_or(""), Logic::And)?;
    let conditions = match query.query_param("conditions") {
        Some(raw) if !raw.trim().is_empty() => {
            if raw.len() > MAX_CONDITIONS_QUERY_BYTES {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("`conditions` exceeds {MAX_CONDITIONS_QUERY_BYTES} bytes"),
                ));
            }
            let raw_conditions: Vec<RawCondition> = serde_json::from_str(raw).map_err(|_| {
                ApiError::bad_request("invalid_request", "invalid `conditions` JSON")
            })?;
            parse_conditions(raw_conditions, MAX_CONDITIONS)?
        }
        _ => Vec::new(),
    };
    let screens = match query.query_param("screens") {
        Some(raw) if !raw.trim().is_empty() => {
            if raw.len() > MAX_SCREENS_QUERY_BYTES {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("`screens` exceeds {MAX_SCREENS_QUERY_BYTES} bytes"),
                ));
            }
            let raw_screens: Vec<RawScreen> = serde_json::from_str(raw)
                .map_err(|_| ApiError::bad_request("invalid_request", "invalid `screens` JSON"))?;
            if raw_screens.len() > MAX_SCREENS {
                return Err(ApiError::bad_request(
                    "invalid_request",
                    format!("at most {MAX_SCREENS} saved screens are accepted"),
                ));
            }
            let mut seen = std::collections::BTreeSet::new();
            let mut parsed = Vec::with_capacity(raw_screens.len());
            for raw_screen in raw_screens {
                let id = raw_screen.id.trim().to_string();
                if id.is_empty() || id.chars().count() > MAX_SCREEN_ID_CHARS {
                    return Err(ApiError::bad_request(
                        "invalid_request",
                        format!("saved screen id must be 1..={MAX_SCREEN_ID_CHARS} characters"),
                    ));
                }
                if !seen.insert(id.clone()) {
                    return Err(ApiError::bad_request(
                        "invalid_request",
                        format!("duplicate saved screen id `{id}`"),
                    ));
                }
                let screen_logic = Logic::parse(&raw_screen.logic, Logic::And)?;
                let screen_conditions =
                    parse_conditions(raw_screen.conditions, MAX_SCREEN_CONDITIONS)?;
                parsed.push(ScreenQuery {
                    id,
                    logic: screen_logic,
                    conditions: screen_conditions,
                    include_skus: raw_screen.include_skus,
                });
            }
            parsed
        }
        _ => Vec::new(),
    };
    let search = query
        .query_param("search")
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty());
    let page = usize::try_from(query_u64(query, "page")?.unwrap_or(1).max(1)).unwrap_or(1);
    let per_page = usize::try_from(
        query_u64(query, "per_page")?
            .unwrap_or(DEFAULT_PER_PAGE as u64)
            .clamp(1, MAX_PER_PAGE as u64),
    )
    .unwrap_or(DEFAULT_PER_PAGE);
    Ok(ParsedQuery {
        logic,
        conditions,
        search,
        sort: parse_sort(query)?,
        page,
        per_page,
        screens,
    })
}
