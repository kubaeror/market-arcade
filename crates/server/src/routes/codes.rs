//! Player voucher redemption: `POST /api/codes/redeem`.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use serde_json::json;

use crate::dto::{RedeemCodeRequest, RedeemCodeResponse};
use crate::error::ApiError;
use crate::extract::ApiJson;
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
) -> Result<Json<RedeemCodeResponse>, ApiError> {
    let claims = require_claims(&state, &headers)?;
    let now = now_ms();
    let (revision, outcome, balance_cents, net_worth_cents, world_time_ms) = {
        let mut world = state.world.lock().await;
        {
            let _ = verify_session(&world, &claims)?;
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
        }
        let profile_id = claims.profile_id.clone();
        let outcome = world
            .redeem_code(&request.code, &profile_id, now)
            .map_err(ApiError::from)?;
        let profile = world
            .profile(&profile_id)
            .ok_or(ApiError::from(engine::WorldError::ProfileNotFound))?;
        let balance_cents = profile.balance(outcome.wallet);
        let net_worth_cents = profile.net_worth_cents();
        (
            world.revision,
            outcome,
            balance_cents,
            net_worth_cents,
            world.world_time_ms,
        )
    };
    state.persist_world().await?;
    state.broadcast(json!({
        "type": "notification",
        "revision": revision,
        "profile_id": claims.profile_id,
        "notification": {
            "id": outcome.notification_id,
            "kind": "code_redeemed",
            "title": "Code redeemed",
            "message": format!(
                "Voucher code credited to your {} balance.",
                outcome.wallet.as_str()
            ),
        },
        "world_time_ms": world_time_ms,
    }));
    Ok(Json(RedeemCodeResponse {
        revision,
        code: outcome.code,
        wallet: outcome.wallet,
        amount_cents: outcome.amount_cents,
        balance_cents,
        net_worth_cents,
        remaining_redemptions: outcome.remaining_redemptions,
        ledger_entry_id: outcome.ledger_entry_id,
        notification_id: outcome.notification_id,
    }))
}
