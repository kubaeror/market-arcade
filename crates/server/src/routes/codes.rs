//! Player voucher redemption: `POST /api/codes/redeem`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::json;

use crate::dto::{RedeemCodeRequest, RedeemCodeResponse};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::idempotency::{idempotency_key, into_http_response, request_hash, response_value};
use crate::session::{require_claims, verify_session};
use crate::state::{AppState, now_ms};

/// `POST /api/codes/redeem` — normalizes the code, validates it, credits the
/// configured wallet, appends a ledger entry and notification, persists and
/// broadcasts a `notification` event.
///
/// # Errors
///
/// Returns structured authentication, code-validation or persistence API
/// errors.
pub async fn redeem_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<RedeemCodeRequest>,
) -> Result<Response, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let key = idempotency_key(&headers)?;
    let request_hash = request_hash(&request)?;
    let now = now_ms();
    let commit = state
        .commit_idempotent_mutation(
            &claims.profile_id,
            "codes.redeem",
            key.as_deref(),
            request_hash,
            StatusCode::OK,
            |world| {
                let _ = verify_session(world, &claims)?;
                if world
                    .active_session
                    .as_ref()
                    .is_some_and(|session| session.catching_up)
                {
                    return Err(ApiError::new(
                        axum::http::StatusCode::CONFLICT,
                        "catching_up",
                        "Offline catch-up is still in progress; retry shortly",
                    ));
                }
                Ok(())
            },
            |world| {
                let profile_id = claims.profile_id.clone();
                let outcome = world
                    .redeem_code(&request.code, &profile_id, now)
                    .map_err(ApiError::from)?;
                let profile = world
                    .profile(&profile_id)
                    .ok_or(ApiError::from(engine::WorldError::ProfileNotFound))?;
                let balance_cents = profile.balance(outcome.wallet);
                let net_worth_cents = profile.net_worth_cents();
                Ok((outcome, balance_cents, net_worth_cents))
            },
            |(outcome, balance_cents, net_worth_cents), revision, _world_time_ms| {
                response_value(&RedeemCodeResponse {
                    revision,
                    code: outcome.code,
                    wallet: outcome.wallet,
                    amount_cents: outcome.amount_cents,
                    balance_cents,
                    net_worth_cents,
                    remaining_redemptions: outcome.remaining_redemptions,
                    ledger_entry_id: outcome.ledger_entry_id,
                    notification_id: outcome.notification_id,
                })
            },
        )
        .await?;
    if !commit.replayed {
        let revision = commit.revision;
        let world_time_ms = commit.world_time_ms;
        let notification_id = commit.body["notification_id"].clone();
        let wallet = commit.body["wallet"].as_str().unwrap_or("");
        state.broadcast(json!({
            "type": "notification",
            "revision": revision,
            "profile_id": claims.profile_id,
            "notification": {
                "id": notification_id,
                "kind": "code_redeemed",
                "title": "Code redeemed",
                "message": format!(
                    "Voucher code credited to your {wallet} balance."
                ),
            },
            "world_time_ms": world_time_ms,
        }));
    }
    Ok(into_http_response(commit))
}
