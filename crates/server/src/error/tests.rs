//! Unit tests for the API error envelope and error mappings.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use domain::DomainError;
use engine::WorldError;
use engine::vault::CheckoutChange;
use serde_json::{Value, json};

use super::{ApiError, ErrorBody, ErrorEnvelope};
use crate::runtime::error::RuntimeError;

fn expected_extra(fields: &[(&str, Value)]) -> BTreeMap<String, Value> {
    fields
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect()
}

fn assert_world_mapping(err: WorldError, status: StatusCode, code: &str, extra: &[(&str, Value)]) {
    let message = err.to_string();
    assert_eq!(err.code(), code, "engine code drifted for {err:?}");
    let api = ApiError::from(err);
    assert_eq!(api.status(), status, "status drifted for {code}");
    assert_eq!(api.envelope.error.code, code, "code drifted for {code}");
    assert_eq!(
        api.envelope.error.message, message,
        "message drifted for {code}"
    );
    assert_eq!(
        api.envelope.error.extra,
        expected_extra(extra),
        "extras drifted for {code}"
    );
}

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

    let err = ApiError::from(engine::WorldError::Snapshot("raw snapshot".to_string()));
    assert_eq!(err.envelope.error.code, "internal_error");
    assert_eq!(err.envelope.error.message, "Internal server error");
    assert!(!err.envelope.error.message.contains("raw"));

    let err = ApiError::internal("persistence detail: secret");
    assert_eq!(err.envelope.error.code, "internal_error");
    assert_eq!(err.envelope.error.message, "Internal server error");
}

#[test]
fn world_errors_map_to_stable_codes_and_messages() {
    assert_world_mapping(
        WorldError::InvalidCode,
        StatusCode::BAD_REQUEST,
        "invalid",
        &[],
    );
    assert_world_mapping(
        WorldError::InvalidCodeDefinition("missing title".to_string()),
        StatusCode::BAD_REQUEST,
        "invalid_code_definition",
        &[],
    );
    assert_world_mapping(
        WorldError::InvalidSku("sku-41061f8a5cc4_fn_normal".to_string()),
        StatusCode::NOT_FOUND,
        "sku_not_found",
        &[],
    );
    assert_world_mapping(
        WorldError::ProfileNotFound,
        StatusCode::NOT_FOUND,
        "profile_not_found",
        &[],
    );
    assert_world_mapping(
        WorldError::CatchingUp,
        StatusCode::CONFLICT,
        "catching_up",
        &[],
    );
    assert_world_mapping(
        WorldError::PrerequisitesNotMet("finish chapter 1".to_string()),
        StatusCode::FORBIDDEN,
        "prerequisites_not_met",
        &[],
    );
    assert_world_mapping(WorldError::CodeExpired, StatusCode::GONE, "expired", &[]);
    assert_world_mapping(
        WorldError::CodeAlreadyRedeemed,
        StatusCode::CONFLICT,
        "already_redeemed",
        &[],
    );
    assert_world_mapping(
        WorldError::ArmoryOfferExpired("offer-1".to_string()),
        StatusCode::GONE,
        "armory_offer_expired",
        &[],
    );
    assert_world_mapping(
        WorldError::SelfMatch,
        StatusCode::BAD_REQUEST,
        "self_match",
        &[],
    );
    assert_world_mapping(
        WorldError::SessionActive {
            profile_id: "p1".to_string(),
            profile_name: "Alice".to_string(),
        },
        StatusCode::CONFLICT,
        "session_active",
        &[],
    );
    assert_eq!(
        ApiError::from(WorldError::InvalidSku("sku-1".to_string()))
            .envelope
            .error
            .message,
        "unknown SKU `sku-1`"
    );
    assert_eq!(
        ApiError::from(WorldError::CatchingUp)
            .envelope
            .error
            .message,
        "offline catch-up is still in progress"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn world_error_extras_preserve_keys_and_values() {
    assert_world_mapping(
        WorldError::InsufficientFunds {
            required_cents: 1500,
            available_cents: 400,
        },
        StatusCode::BAD_REQUEST,
        "insufficient_funds",
        &[
            ("required_cents", json!(1500)),
            ("available_cents", json!(400)),
        ],
    );
    assert_world_mapping(
        WorldError::InsufficientItems {
            sku: "sticker-34_stack".to_string(),
            requested: 5,
            available: 2,
        },
        StatusCode::BAD_REQUEST,
        "insufficient_items",
        &[
            ("sku", json!("sticker-34_stack")),
            ("requested", json!(5)),
            ("available", json!(2)),
        ],
    );
    assert_world_mapping(
        WorldError::ItemLocked {
            item_id: "stack-1".to_string(),
            unlock_at_ms: 1_234_567,
            lock_scope: domain::enums::LockScope::NonMarket,
        },
        StatusCode::BAD_REQUEST,
        "item_locked",
        &[
            ("item_id", json!("stack-1")),
            ("unlock_at_ms", json!(1_234_567)),
            ("lock_scope", json!("non_market")),
        ],
    );
    assert_world_mapping(
        WorldError::VaultIntakeFull {
            sku: "skin-a".to_string(),
        },
        StatusCode::CONFLICT,
        "vault_intake_full",
        &[("sku", json!("skin-a"))],
    );
    assert_world_mapping(
        WorldError::VaultQuotaExceeded {
            scope: "units".to_string(),
            remaining: 7,
        },
        StatusCode::CONFLICT,
        "vault_quota_exceeded",
        &[("scope", json!("units")), ("remaining", json!(7))],
    );
    assert_world_mapping(
        WorldError::VaultOutOfStock {
            sku: "skin-a".to_string(),
            requested: 3,
            available: 1,
        },
        StatusCode::CONFLICT,
        "vault_out_of_stock",
        &[
            ("sku", json!("skin-a")),
            ("requested", json!(3)),
            ("available", json!(1)),
        ],
    );
    assert_world_mapping(
        WorldError::MissingKeys {
            container_sku: "case-1".to_string(),
            key_sku: "key-1".to_string(),
            required: 2,
            available: 1,
        },
        StatusCode::BAD_REQUEST,
        "missing_keys",
        &[
            ("container_sku", json!("case-1")),
            ("key_sku", json!("key-1")),
            ("required", json!(2)),
            ("available", json!(1)),
        ],
    );
    assert_world_mapping(
        WorldError::DailyContractLimit { max: 3 },
        StatusCode::CONFLICT,
        "daily_contract_limit",
        &[("max", json!(3))],
    );
    assert_world_mapping(
        WorldError::PathLocked { chapter: 8 },
        StatusCode::FORBIDDEN,
        "path_locked",
        &[("chapter", json!(8))],
    );
    assert_world_mapping(
        WorldError::TrustTooLow {
            contact: "architect".to_string(),
            required: 4,
            current: 2,
        },
        StatusCode::FORBIDDEN,
        "trust_too_low",
        &[
            ("contact", json!("architect")),
            ("required", json!(4)),
            ("current", json!(2)),
        ],
    );
    assert_world_mapping(
        WorldError::PartnerNotFound("alice".to_string()),
        StatusCode::NOT_FOUND,
        "partner_not_found",
        &[("partner", json!("alice"))],
    );
    assert_world_mapping(
        WorldError::OtcDeskNotFound("desk-1".to_string()),
        StatusCode::NOT_FOUND,
        "otc_desk_not_found",
        &[("desk", json!("desk-1"))],
    );
    assert_world_mapping(
        WorldError::QuietCoolingOff {
            exposure: 500,
            resume_below: 100,
        },
        StatusCode::CONFLICT,
        "quiet_cooling_off",
        &[("exposure", json!(500)), ("resume_below", json!(100))],
    );
    assert_world_mapping(
        WorldError::LotBidTooLow { minimum_cents: 90 },
        StatusCode::BAD_REQUEST,
        "lot_bid_too_low",
        &[("minimum_cents", json!(90))],
    );
    assert_world_mapping(
        WorldError::LtvExceeded {
            ltv_bps: 7000,
            max_ltv_bps: 6500,
        },
        StatusCode::CONFLICT,
        "ltv_exceeded",
        &[("ltv_bps", json!(7000)), ("max_ltv_bps", json!(6500))],
    );
    assert_world_mapping(
        WorldError::HouseCreditBudgetExceeded {
            requested_cents: 1000,
            available_cents: 250,
        },
        StatusCode::CONFLICT,
        "house_credit_budget_exceeded",
        &[
            ("requested_cents", json!(1000)),
            ("available_cents", json!(250)),
        ],
    );
    assert_world_mapping(
        WorldError::InsufficientShares {
            requested: 10,
            available: 4,
        },
        StatusCode::BAD_REQUEST,
        "insufficient_shares",
        &[("requested", json!(10)), ("available", json!(4))],
    );
    assert_world_mapping(
        WorldError::ArmoryInsufficientCredits {
            required: 40,
            available: 15,
        },
        StatusCode::CONFLICT,
        "armory_insufficient_credits",
        &[("required", json!(40)), ("available", json!(15))],
    );
    assert_world_mapping(
        WorldError::ArmoryRedeemLimit {
            offer: "offer-2".to_string(),
            max: 1,
        },
        StatusCode::CONFLICT,
        "armory_redeem_limit",
        &[("offer", json!("offer-2")), ("max", json!(1))],
    );
    assert_world_mapping(
        WorldError::ArmoryOfferValueLimit {
            offer: "offer-3".to_string(),
            fvm_cents: 900,
            max_fvm_cents: 800,
        },
        StatusCode::CONFLICT,
        "armory_offer_value_limit",
        &[
            ("offer", json!("offer-3")),
            ("fvm_cents", json!(900)),
            ("max_fvm_cents", json!(800)),
        ],
    );
    assert_world_mapping(
        WorldError::AlreadyCertified {
            instance_id: "item-1".to_string(),
        },
        StatusCode::CONFLICT,
        "already_certified",
        &[("instance_id", json!("item-1"))],
    );
    assert_world_mapping(
        WorldError::ContactLocked {
            contact: "mira".to_string(),
        },
        StatusCode::FORBIDDEN,
        "contact_locked",
        &[("contact", json!("mira"))],
    );
    assert_world_mapping(
        WorldError::OfficeItemNotOwned {
            item_id: "item-2".to_string(),
        },
        StatusCode::BAD_REQUEST,
        "office_item_not_owned",
        &[("item_id", json!("item-2"))],
    );
    assert_world_mapping(
        WorldError::CollateralLocked {
            item_id: "inst_collateral_9".to_string(),
        },
        StatusCode::CONFLICT,
        "collateral_locked",
        &[("item_id", json!("inst_collateral_9"))],
    );
    assert_world_mapping(
        WorldError::OfficeItemLocked {
            item_id: "furniture_locked_9".to_string(),
        },
        StatusCode::CONFLICT,
        "office_item_locked",
        &[("item_id", json!("furniture_locked_9"))],
    );
    // Player-facing error messages never echo raw contact/instance/item ids;
    // structured `extra` fields keep the ids for clients/support.
    for (err, raw_id) in [
        (
            WorldError::ContactLocked {
                contact: "mira".to_string(),
            },
            "mira",
        ),
        (
            WorldError::TrustTooLow {
                contact: "architect".to_string(),
                required: 4,
                current: 2,
            },
            "architect",
        ),
        (
            WorldError::AlreadyCertified {
                instance_id: "inst_cert_123".to_string(),
            },
            "inst_cert_123",
        ),
        (
            WorldError::CollateralLocked {
                item_id: "inst_collateral_9".to_string(),
            },
            "inst_collateral_9",
        ),
        (
            WorldError::OfficeItemLocked {
                item_id: "furniture_locked_9".to_string(),
            },
            "furniture_locked_9",
        ),
        (
            WorldError::OfficeItemNotOwned {
                item_id: "inst_display_9".to_string(),
            },
            "inst_display_9",
        ),
    ] {
        let message = ApiError::from(err).envelope.error.message;
        assert!(
            !message.contains(raw_id),
            "error message leaked raw id `{raw_id}`: {message}"
        );
    }
}

#[test]
fn vault_checkout_conflict_serializes_changed_lines_and_total() {
    let changed_lines = vec![CheckoutChange {
        index: 1,
        sku: "skin-a".to_string(),
        display_name: None,
        instance_id: Some("item-1".to_string()),
        expected_unit_price_cents: Some(100),
        current_unit_price_cents: 120,
        available: 3,
        reason: "price_changed".to_string(),
        message: "price changed".to_string(),
    }];
    let err = WorldError::VaultCheckoutConflict {
        changed_lines,
        new_total_cents: 240,
    };
    let message = err.to_string();
    let api = ApiError::from(err);
    assert_eq!(api.status(), StatusCode::CONFLICT);
    assert_eq!(api.envelope.error.code, "vault_checkout_conflict");
    assert_eq!(api.envelope.error.message, message);
    assert_eq!(api.envelope.error.extra["new_total_cents"], json!(240));
    let lines = api.envelope.error.extra["changed_lines"]
        .as_array()
        .expect("changed_lines array");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["index"], json!(1));
    assert_eq!(lines[0]["sku"], json!("skin-a"));
    assert_eq!(lines[0]["instance_id"], json!("item-1"));
    assert_eq!(lines[0]["current_unit_price_cents"], json!(120));
    assert_eq!(lines[0]["available"], json!(3));
    assert_eq!(lines[0]["reason"], json!("price_changed"));
}

#[test]
fn snapshot_and_domain_internal_errors_stay_generic_and_aligned() {
    let snapshot = WorldError::Snapshot("raw snapshot detail".to_string());
    assert_eq!(snapshot.code(), "internal_error");
    let api = ApiError::from(snapshot);
    assert_eq!(api.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(api.envelope.error.code, "internal_error");
    assert_eq!(api.envelope.error.message, "Internal server error");
    assert!(api.envelope.error.extra.is_empty());
    assert!(!api.envelope.error.message.contains("raw"));
}

#[test]
fn domain_errors_preserve_engine_codes_statuses_and_messages() {
    let public_cases = [
        (DomainError::InvalidName("x".to_string()), "invalid name: x"),
        (
            DomainError::InvalidAvatar("bad".to_string()),
            "invalid avatar: bad",
        ),
        (
            DomainError::InvalidDifficulty("impossible".to_string()),
            "invalid difficulty `impossible`",
        ),
        (
            DomainError::InvalidWallet("cash".to_string()),
            "invalid wallet `cash`",
        ),
        (
            DomainError::UnknownVocabulary {
                kind: "venue",
                value: "moon".to_string(),
            },
            "unknown venue `moon`",
        ),
        (
            DomainError::Validation("bad field".to_string()),
            "bad field",
        ),
    ];
    for (err, expected_message) in public_cases {
        let engine_code = WorldError::Domain(err.clone()).code();
        let api = ApiError::from(err);
        assert_eq!(api.status(), StatusCode::BAD_REQUEST);
        assert_eq!(api.envelope.error.code, engine_code);
        assert_eq!(api.envelope.error.message, expected_message);
        assert!(api.envelope.error.extra.is_empty());
    }

    let internal_cases = [
        DomainError::arithmetic("sum"),
        DomainError::InvalidConfig("secret config detail".to_string()),
        DomainError::Load {
            path: "/data/config.json".to_string(),
            message: "secret load detail".to_string(),
        },
        DomainError::UnsupportedSchema {
            found: 2,
            supported: 1,
        },
    ];
    for err in internal_cases {
        assert_eq!(WorldError::Domain(err.clone()).code(), "internal_error");
        let api = ApiError::from(err);
        assert_eq!(api.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(api.envelope.error.code, "internal_error");
        assert_eq!(api.envelope.error.message, "Internal server error");
        assert!(!api.envelope.error.message.contains("secret"));
    }
}

fn assert_runtime_mapping(err: RuntimeError, status: StatusCode, code: &str, message: &str) {
    let api = ApiError::from(err);
    assert_eq!(api.status(), status);
    assert_eq!(api.envelope.error.code, code);
    assert_eq!(api.envelope.error.message, message);
    assert!(api.envelope.error.extra.is_empty());
}

#[test]
fn runtime_errors_preserve_existing_statuses_codes_and_messages() {
    assert_runtime_mapping(
        RuntimeError::persistence("disk full"),
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "Internal server error",
    );
    assert_runtime_mapping(
        RuntimeError::internal("serialization failed"),
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "Internal server error",
    );
    assert_runtime_mapping(
        RuntimeError::writer_lock_lost(),
        StatusCode::SERVICE_UNAVAILABLE,
        "writer_lock_lost",
        "This API instance no longer holds the PostgreSQL writer lock; restart it after confirming no other API writer is running",
    );
    assert_runtime_mapping(
        RuntimeError::idempotency_key_reused(),
        StatusCode::CONFLICT,
        "idempotency_key_reused",
        "X-Idempotency-Key was already used with a different request body",
    );
}
