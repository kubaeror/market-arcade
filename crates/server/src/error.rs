//! Structured API error envelope.
//!
//! Every error response uses the global contract:
//!
//! ```json
//! { "error": { "code": "snake_case", "message": "human readable" } }
//! ```
//!
//! `session_active` adds an `active_profile` field next to `code`/`message`.

use std::collections::BTreeMap;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::DomainError;
use engine::WorldError;
use serde::Serialize;
use serde_json::Value;

/// Error envelope body shared by every non-2xx API response.
#[derive(Debug, Serialize)]
pub struct ErrorEnvelope {
    /// Machine-readable `snake_case` code, e.g. `not_found`.
    pub error: ErrorBody,
}

/// Inner error payload.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    /// Machine-readable `snake_case` code, e.g. `not_found`.
    pub code: &'static str,
    /// Human-readable, English message for the player or operator.
    pub message: String,
    /// Optional extra fields (for example `active_profile`).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A structured API error: HTTP status plus envelope payload.
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    envelope: ErrorEnvelope,
}

impl ApiError {
    /// Creates an error with the given status, code and message.
    #[must_use]
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            envelope: ErrorEnvelope {
                error: ErrorBody {
                    code,
                    message: message.into(),
                    extra: BTreeMap::new(),
                },
            },
        }
    }

    /// Adds an extra field to the error object (JSON body or `null`).
    #[must_use]
    pub fn with_extra(mut self, key: &str, value: Value) -> Self {
        self.envelope.error.extra.insert(key.to_string(), value);
        self
    }

    /// The standard 404 for unknown routes under `/api/*`.
    #[must_use]
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "Route not found")
    }

    /// Missing or invalid session cookie (HTTP 401).
    #[must_use]
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message)
    }

    /// Wrong operator bearer token (HTTP 403).
    #[must_use]
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message)
    }

    /// Malformed request field (HTTP 400).
    #[must_use]
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    /// Generic client-facing 500 for internal failures (logs full detail).
    #[must_use]
    pub fn internal(detail: impl std::fmt::Display) -> Self {
        tracing::error!(detail = %detail, "internal server error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Internal server error",
        )
    }

    /// Invalid JSON body or extractor rejection.
    #[must_use]
    pub fn from_json_status(status: StatusCode, message: impl Into<String>) -> Self {
        let code = if status == StatusCode::PAYLOAD_TOO_LARGE {
            "payload_too_large"
        } else if status == StatusCode::UNSUPPORTED_MEDIA_TYPE {
            "unsupported_media_type"
        } else {
            "invalid_request"
        };
        Self::new(status, code, message)
    }

    /// The HTTP status for this error.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        self.status
    }
}

impl From<DomainError> for ApiError {
    fn from(err: DomainError) -> Self {
        let message = err.to_string();
        match err {
            DomainError::Arithmetic { .. }
            | DomainError::InvalidConfig(_)
            | DomainError::Load { .. }
            | DomainError::UnsupportedSchema { .. } => Self::internal(&message),
            DomainError::InvalidName(_) => Self::bad_request("invalid_name", message),
            DomainError::InvalidAvatar(_) => Self::bad_request("invalid_avatar", message),
            DomainError::InvalidDifficulty(_) => Self::bad_request("invalid_difficulty", message),
            DomainError::InvalidWallet(_) => Self::bad_request("invalid_wallet", message),
            DomainError::UnknownVocabulary { .. } | DomainError::Validation(_) => {
                Self::bad_request("invalid_request", message)
            }
        }
    }
}

impl From<WorldError> for ApiError {
    #[allow(clippy::too_many_lines)]
    fn from(err: WorldError) -> Self {
        let message = err.to_string();
        match err {
            WorldError::InvalidName(_) => Self::bad_request("invalid_name", message),
            WorldError::NameTaken(_) => {
                Self::new(StatusCode::CONFLICT, "profile_name_taken", message)
            }
            WorldError::InvalidAvatar(_) => Self::bad_request("invalid_avatar", message),
            WorldError::InvalidDifficulty(_) => Self::bad_request("invalid_difficulty", message),
            WorldError::ProfileLimit(_) => {
                Self::new(StatusCode::CONFLICT, "profile_limit", message)
            }
            WorldError::ProfileNotFound => {
                Self::new(StatusCode::NOT_FOUND, "profile_not_found", message)
            }
            WorldError::ProfileRetired => {
                Self::new(StatusCode::CONFLICT, "profile_retired", message)
            }
            WorldError::ProfileAlreadyRetired => {
                Self::new(StatusCode::CONFLICT, "profile_already_retired", message)
            }
            WorldError::SessionActive { .. } => {
                Self::new(StatusCode::CONFLICT, "session_active", message)
            }
            WorldError::NoActiveSession => {
                Self::new(StatusCode::CONFLICT, "no_active_session", message)
            }
            WorldError::SessionMismatch => {
                Self::new(StatusCode::CONFLICT, "session_mismatch", message)
            }
            WorldError::CatchingUp => Self::new(StatusCode::CONFLICT, "catching_up", message),
            WorldError::InvalidSpeed { .. } => Self::bad_request("invalid_speed", message),
            WorldError::InvalidCode => Self::bad_request("invalid", message),
            WorldError::CodeExpired => Self::new(StatusCode::GONE, "expired", message),
            WorldError::CodeAlreadyRedeemed => {
                Self::new(StatusCode::CONFLICT, "already_redeemed", message)
            }
            WorldError::CodeLimitReached => {
                Self::new(StatusCode::CONFLICT, "limit_reached", message)
            }
            WorldError::CodeRevoked => Self::new(StatusCode::GONE, "code_revoked", message),
            WorldError::CodeNotFound => Self::new(StatusCode::NOT_FOUND, "code_not_found", message),
            WorldError::CodeExists => Self::new(StatusCode::CONFLICT, "code_exists", message),
            WorldError::InvalidCodeDefinition(_) => {
                Self::bad_request("invalid_code_definition", message)
            }
            WorldError::InvalidAmount(_) => Self::bad_request("invalid_amount", message),
            WorldError::Snapshot(_) => Self::internal(&message),
            WorldError::InvalidSku(_) => Self::new(StatusCode::NOT_FOUND, "sku_not_found", message),
            WorldError::InvalidPrice(_) => Self::bad_request("invalid_price", message),
            WorldError::InvalidQty(_) => Self::bad_request("invalid_qty", message),
            WorldError::InvalidOrderKind(_) => Self::bad_request("invalid_order_kind", message),
            WorldError::InvalidSide(_) => Self::bad_request("invalid_side", message),
            WorldError::InvalidIceberg(_) => Self::bad_request("invalid_iceberg", message),
            WorldError::InvalidLadder(_) => Self::bad_request("invalid_ladder", message),
            WorldError::InvalidBasket(_) => Self::bad_request("invalid_basket", message),
            WorldError::InvalidDistribution(_) => {
                Self::bad_request("invalid_distribution", message)
            }
            WorldError::InsufficientFunds {
                required_cents,
                available_cents,
            } => Self::bad_request("insufficient_funds", message)
                .with_extra("required_cents", serde_json::json!(required_cents))
                .with_extra("available_cents", serde_json::json!(available_cents)),
            WorldError::InsufficientItems {
                sku,
                requested,
                available,
            } => Self::bad_request("insufficient_items", message)
                .with_extra("sku", serde_json::json!(sku))
                .with_extra("requested", serde_json::json!(requested))
                .with_extra("available", serde_json::json!(available)),
            WorldError::ItemLocked {
                item_id,
                unlock_at_ms,
            } => Self::bad_request("item_locked", message)
                .with_extra("item_id", serde_json::json!(item_id))
                .with_extra("unlock_at_ms", serde_json::json!(unlock_at_ms)),
            WorldError::SelfMatch => Self::bad_request("self_match", message),
            WorldError::NoLiquidity => Self::bad_request("no_liquidity", message),
            WorldError::OrderNotFound => {
                Self::new(StatusCode::NOT_FOUND, "order_not_found", message)
            }
            WorldError::OrderNotOpen => Self::new(StatusCode::CONFLICT, "order_not_open", message),
            WorldError::LadderNotFound => {
                Self::new(StatusCode::NOT_FOUND, "ladder_not_found", message)
            }
            WorldError::OrderLimit { .. } => {
                Self::new(StatusCode::CONFLICT, "order_limit", message)
            }
            WorldError::VaultIntakeFull { sku } => {
                Self::new(StatusCode::CONFLICT, "vault_intake_full", message)
                    .with_extra("sku", serde_json::json!(sku))
            }
            WorldError::VaultQuotaExceeded { scope, remaining } => {
                Self::new(StatusCode::CONFLICT, "vault_quota_exceeded", message)
                    .with_extra("scope", serde_json::json!(scope))
                    .with_extra("remaining", serde_json::json!(remaining))
            }
            WorldError::VaultReserveLow => {
                Self::new(StatusCode::CONFLICT, "vault_reserve_low", message)
            }
            WorldError::VaultBuybackSuspended { sku } => {
                Self::new(StatusCode::CONFLICT, "vault_buyback_suspended", message)
                    .with_extra("sku", serde_json::json!(sku))
            }
            WorldError::VaultOutOfStock {
                sku,
                requested,
                available,
            } => Self::new(StatusCode::CONFLICT, "vault_out_of_stock", message)
                .with_extra("sku", serde_json::json!(sku))
                .with_extra("requested", serde_json::json!(requested))
                .with_extra("available", serde_json::json!(available)),
            WorldError::VaultCheckoutConflict {
                changed_lines,
                new_total_cents,
            } => Self::new(StatusCode::CONFLICT, "vault_checkout_conflict", message)
                .with_extra(
                    "changed_lines",
                    serde_json::to_value(&changed_lines).unwrap_or(Value::Null),
                )
                .with_extra("new_total_cents", serde_json::json!(new_total_cents)),
            WorldError::MissingKeys {
                container_sku,
                key_sku,
                required,
                available,
            } => Self::bad_request("missing_keys", message)
                .with_extra("container_sku", serde_json::json!(container_sku))
                .with_extra("key_sku", serde_json::json!(key_sku))
                .with_extra("required", serde_json::json!(required))
                .with_extra("available", serde_json::json!(available)),
            WorldError::ContainerNotOpenable(_) => {
                Self::new(StatusCode::NOT_FOUND, "container_not_openable", message)
            }
            WorldError::QuestNotFound(_) => {
                Self::new(StatusCode::NOT_FOUND, "quest_not_found", message)
            }
            WorldError::QuestNotAvailable(_) => {
                Self::new(StatusCode::CONFLICT, "quest_not_available", message)
            }
            WorldError::PrerequisitesNotMet(_) => {
                Self::new(StatusCode::FORBIDDEN, "prerequisites_not_met", message)
            }
            WorldError::ChoiceRequired => {
                Self::new(StatusCode::CONFLICT, "choice_required", message)
            }
            WorldError::InvalidChoice(_) => Self::bad_request("invalid_choice", message),
            WorldError::QuestNotCompleted => {
                Self::new(StatusCode::CONFLICT, "quest_not_completed", message)
            }
            WorldError::DailyContractLimit { max } => {
                Self::new(StatusCode::CONFLICT, "daily_contract_limit", message)
                    .with_extra("max", serde_json::json!(max))
            }
            WorldError::JobLimit { max } => Self::new(StatusCode::CONFLICT, "job_limit", message)
                .with_extra("max", serde_json::json!(max)),
            WorldError::TrackerFull { max } => {
                Self::new(StatusCode::CONFLICT, "tracker_full", message)
                    .with_extra("max", serde_json::json!(max))
            }
            WorldError::PathLocked { chapter } => {
                Self::new(StatusCode::FORBIDDEN, "path_locked", message)
                    .with_extra("chapter", serde_json::json!(chapter))
            }
            WorldError::InvalidPath(_) => Self::bad_request("invalid_path", message),
            WorldError::ArmoryOfferNotFound(_) => {
                Self::new(StatusCode::NOT_FOUND, "armory_offer_not_found", message)
            }
            WorldError::ArmoryOfferExpired(_) => {
                Self::new(StatusCode::GONE, "armory_offer_expired", message)
            }
            WorldError::ArmoryInsufficientCredits {
                required,
                available,
            } => Self::new(StatusCode::CONFLICT, "armory_insufficient_credits", message)
                .with_extra("required", serde_json::json!(required))
                .with_extra("available", serde_json::json!(available)),
            WorldError::ArmoryRedeemLimit { offer, max } => {
                Self::new(StatusCode::CONFLICT, "armory_redeem_limit", message)
                    .with_extra("offer", serde_json::json!(offer))
                    .with_extra("max", serde_json::json!(max))
            }
            WorldError::ArmoryPassLimit { max } => {
                Self::new(StatusCode::CONFLICT, "armory_pass_limit", message)
                    .with_extra("max", serde_json::json!(max))
            }
            WorldError::InvalidTradeUp(_) => Self::bad_request("invalid_trade_up", message),
            WorldError::InvalidStickerCraft(_) => {
                Self::bad_request("invalid_sticker_craft", message)
            }
            WorldError::ProvenanceIneligible { sku } => {
                Self::bad_request("provenance_ineligible", message)
                    .with_extra("sku", serde_json::json!(sku))
            }
            WorldError::ContactLocked { contact } => {
                Self::new(StatusCode::FORBIDDEN, "contact_locked", message)
                    .with_extra("contact", serde_json::json!(contact))
            }
            WorldError::TrustTooLow {
                contact,
                required,
                current,
            } => Self::new(StatusCode::FORBIDDEN, "trust_too_low", message)
                .with_extra("contact", serde_json::json!(contact))
                .with_extra("required", serde_json::json!(required))
                .with_extra("current", serde_json::json!(current)),
            WorldError::AlreadyCertified { instance_id } => {
                Self::new(StatusCode::CONFLICT, "already_certified", message)
                    .with_extra("instance_id", serde_json::json!(instance_id))
            }
            WorldError::CertificationLimit { max } => {
                Self::new(StatusCode::CONFLICT, "certification_limit", message)
                    .with_extra("max", serde_json::json!(max))
            }
            WorldError::LockerNotFound => {
                Self::new(StatusCode::NOT_FOUND, "locker_not_found", message)
            }
            WorldError::LockerLimit { max } => {
                Self::new(StatusCode::CONFLICT, "locker_limit", message)
                    .with_extra("max", serde_json::json!(max))
            }
            WorldError::InvalidLocker(_) => Self::bad_request("invalid_locker", message),
            WorldError::InvalidAutoFileRule(_) => {
                Self::bad_request("invalid_auto_file_rule", message)
            }
            WorldError::RuleNotFound => Self::new(StatusCode::NOT_FOUND, "rule_not_found", message),
            WorldError::InstanceNotFound { instance_id } => {
                Self::new(StatusCode::NOT_FOUND, "instance_not_found", message)
                    .with_extra("instance_id", serde_json::json!(instance_id))
            }
            WorldError::PartnerNotFound(partner) => {
                Self::new(StatusCode::NOT_FOUND, "partner_not_found", message)
                    .with_extra("partner", serde_json::json!(partner))
            }
            WorldError::OfferNotFound => {
                Self::new(StatusCode::NOT_FOUND, "offer_not_found", message)
            }
            WorldError::OfferNotPending => {
                Self::new(StatusCode::CONFLICT, "offer_not_pending", message)
            }
            WorldError::InvalidOffer(_) => Self::bad_request("invalid_offer", message),
            WorldError::WantedAdNotFound => {
                Self::new(StatusCode::NOT_FOUND, "wanted_ad_not_found", message)
            }
            WorldError::WantedAdClosed => {
                Self::new(StatusCode::CONFLICT, "wanted_ad_closed", message)
            }
            WorldError::WantedNoMatch => Self::bad_request("wanted_no_match", message),
            WorldError::WantedCriteriaMismatch(_) => {
                Self::bad_request("wanted_criteria_mismatch", message)
            }
            WorldError::InvalidWantedAd(_) => Self::bad_request("invalid_wanted_ad", message),
            WorldError::OtcDeskNotFound(desk) => {
                Self::new(StatusCode::NOT_FOUND, "otc_desk_not_found", message)
                    .with_extra("desk", serde_json::json!(desk))
            }
            WorldError::OtcPriceOutOfRange => Self::bad_request("otc_price_out_of_range", message),
            WorldError::OtcMinTicket => Self::bad_request("otc_min_ticket", message),
            WorldError::OtcLimit(_) => Self::new(StatusCode::CONFLICT, "otc_limit", message),
            WorldError::QuietDealNotFound => {
                Self::new(StatusCode::NOT_FOUND, "quiet_deal_not_found", message)
            }
            WorldError::QuietDealNotPending => {
                Self::new(StatusCode::CONFLICT, "quiet_deal_not_pending", message)
            }
            WorldError::QuietCoolingOff {
                exposure,
                resume_below,
            } => Self::new(StatusCode::CONFLICT, "quiet_cooling_off", message)
                .with_extra("exposure", serde_json::json!(exposure))
                .with_extra("resume_below", serde_json::json!(resume_below)),
            WorldError::QuietLimit(_) => Self::new(StatusCode::CONFLICT, "quiet_limit", message),
            WorldError::InvalidQuietDeal(_) => Self::bad_request("invalid_quiet_deal", message),
            WorldError::LotNotFound => Self::new(StatusCode::NOT_FOUND, "lot_not_found", message),
            WorldError::LotNotOpen => Self::new(StatusCode::CONFLICT, "lot_not_open", message),
            WorldError::LotBidTooLow { minimum_cents } => {
                Self::bad_request("lot_bid_too_low", message)
                    .with_extra("minimum_cents", serde_json::json!(minimum_cents))
            }
            WorldError::LotSelfBid => Self::bad_request("lot_self_bid", message),
            WorldError::LotHasBids => Self::new(StatusCode::CONFLICT, "lot_has_bids", message),
            WorldError::LotLimit { max } => Self::new(StatusCode::CONFLICT, "lot_limit", message)
                .with_extra("max", serde_json::json!(max)),
            WorldError::InvalidLot(_) => Self::bad_request("invalid_lot", message),
            WorldError::EventNotFound(_) => {
                Self::new(StatusCode::NOT_FOUND, "event_not_found", message)
            }
            WorldError::RivalNotFound(_) => {
                Self::new(StatusCode::NOT_FOUND, "rival_not_found", message)
            }
            WorldError::ChallengeNotFound(_) => {
                Self::new(StatusCode::NOT_FOUND, "challenge_not_found", message)
            }
            WorldError::ChallengeNotAvailable(_) => {
                Self::new(StatusCode::CONFLICT, "challenge_not_available", message)
            }
            WorldError::ChallengeLimit { max } => {
                Self::new(StatusCode::CONFLICT, "challenge_limit", message)
                    .with_extra("max", serde_json::json!(max))
            }
            WorldError::AlreadyInLeague => {
                Self::new(StatusCode::CONFLICT, "already_in_league", message)
            }
            WorldError::NotInLeague => Self::new(StatusCode::CONFLICT, "not_in_league", message),
            WorldError::PredictionMarketNotFound(_) => Self::new(
                StatusCode::NOT_FOUND,
                "prediction_market_not_found",
                message,
            ),
            WorldError::MarketClosed => Self::new(StatusCode::CONFLICT, "market_closed", message),
            WorldError::InsufficientShares {
                requested,
                available,
            } => Self::bad_request("insufficient_shares", message)
                .with_extra("requested", serde_json::json!(requested))
                .with_extra("available", serde_json::json!(available)),
            WorldError::PredictionCapExceeded(_) => {
                Self::new(StatusCode::CONFLICT, "prediction_cap_exceeded", message)
            }
            WorldError::InvalidPrediction(_) => Self::bad_request("invalid_prediction", message),
            WorldError::CreditNoLoan => Self::new(StatusCode::CONFLICT, "credit_no_loan", message),
            WorldError::CreditLoanExists => {
                Self::new(StatusCode::CONFLICT, "credit_loan_exists", message)
            }
            WorldError::LtvExceeded {
                ltv_bps,
                max_ltv_bps,
            } => Self::new(StatusCode::CONFLICT, "ltv_exceeded", message)
                .with_extra("ltv_bps", serde_json::json!(ltv_bps))
                .with_extra("max_ltv_bps", serde_json::json!(max_ltv_bps)),
            WorldError::HouseCreditBudgetExceeded {
                requested_cents,
                available_cents,
            } => Self::new(
                StatusCode::CONFLICT,
                "house_credit_budget_exceeded",
                message,
            )
            .with_extra("requested_cents", serde_json::json!(requested_cents))
            .with_extra("available_cents", serde_json::json!(available_cents)),
            WorldError::CollateralLocked { item_id } => {
                Self::new(StatusCode::CONFLICT, "collateral_locked", message)
                    .with_extra("item_id", serde_json::json!(item_id))
            }
            WorldError::InvalidCollateral(_) => Self::bad_request("invalid_collateral", message),
            WorldError::MarginGraceActive { deadline_ms } => {
                Self::new(StatusCode::CONFLICT, "margin_grace_active", message)
                    .with_extra("deadline_ms", serde_json::json!(deadline_ms))
            }
            WorldError::InvalidCreditAmount(_) => {
                Self::bad_request("invalid_credit_amount", message)
            }
            WorldError::OfficeItemLocked { item_id } => {
                Self::new(StatusCode::CONFLICT, "office_item_locked", message)
                    .with_extra("item_id", serde_json::json!(item_id))
            }
            WorldError::InvalidOfficeLayout(_) => {
                Self::bad_request("invalid_office_layout", message)
            }
            WorldError::InvalidTradeJournal(_) => {
                Self::bad_request("invalid_trade_journal", message)
            }
            WorldError::OfficeItemNotOwned { item_id } => {
                Self::bad_request("office_item_not_owned", message)
                    .with_extra("item_id", serde_json::json!(item_id))
            }
            WorldError::Domain(domain_err) => Self::from(domain_err),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.envelope)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::{ApiError, ErrorBody, ErrorEnvelope};
    use axum::http::StatusCode;

    #[test]
    fn not_found_uses_the_standard_envelope() {
        let err = ApiError::not_found();
        assert_eq!(err.status(), StatusCode::NOT_FOUND);
        assert_eq!(err.envelope.error.code, "not_found");
    }

    #[test]
    fn envelope_serializes_to_the_global_contract() {
        let envelope = ErrorEnvelope {
            error: ErrorBody {
                code: "not_found",
                message: "Route not found".to_string(),
                extra: std::collections::BTreeMap::new(),
            },
        };
        let json = serde_json::to_value(&envelope).unwrap();
        assert_eq!(json["error"]["code"], "not_found");
        assert_eq!(json["error"]["message"], "Route not found");
    }

    #[test]
    fn internal_errors_hide_details_and_use_generic_code() {
        let err = ApiError::from(domain::DomainError::InvalidConfig(
            "secret store detail".to_string(),
        ));
        assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(err.envelope.error.code, "internal_error");
        assert_eq!(err.envelope.error.message, "Internal server error");
        assert!(!err.envelope.error.message.contains("secret"));

        let snapshot = engine::WorldError::Snapshot("raw snapshot".to_string());
        assert_eq!(snapshot.code(), "internal_error");
        let err = ApiError::from(snapshot);
        assert_eq!(err.envelope.error.code, "internal_error");
        assert_eq!(err.envelope.error.message, "Internal server error");
        assert!(!err.envelope.error.message.contains("raw"));

        let err = ApiError::internal("persistence detail: secret");
        assert_eq!(err.envelope.error.code, "internal_error");
        assert_eq!(err.envelope.error.message, "Internal server error");
    }

    #[test]
    fn world_errors_map_to_stable_codes() {
        assert_eq!(
            ApiError::from(engine::WorldError::InvalidCode).status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            ApiError::from(engine::WorldError::CodeExpired).status(),
            StatusCode::GONE
        );
        assert_eq!(
            ApiError::from(engine::WorldError::CodeAlreadyRedeemed).status(),
            StatusCode::CONFLICT
        );
    }
}
