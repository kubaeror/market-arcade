//! Signed `vault_session` cookie helpers and active-session verification.

use axum::http::{HeaderMap, header};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use engine::profile::Profile;
use engine::world::World;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::error::ApiError;
use crate::state::AppState;

/// Cookie name required by the global contract.
pub const COOKIE_NAME: &str = "vault_session";
/// Cookie lifetime in seconds (browser-side cap; the server still requires
/// the cookie to match the single active session).
pub const COOKIE_MAX_AGE_SECS: i64 = 86_400;

type HmacSha256 = Hmac<Sha256>;

/// Claims embedded in the signed cookie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionClaims {
    /// Profile bound to the session.
    pub profile_id: String,
    /// Session id issued by `select_session`.
    pub session_id: String,
    /// Real UTC issue timestamp in milliseconds.
    pub issued_at_ms: i64,
}

fn sign_payload(secret: &[u8], payload: &str) -> Result<Vec<u8>, ApiError> {
    let mut mac = HmacSha256::new_from_slice(secret).map_err(|_| {
        ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "cookie_error",
            "invalid session signing key",
        )
    })?;
    mac.update(payload.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

/// Encodes and signs claims into a compact cookie value
/// `base64url(payload_json).base64url(hmac_sha256(payload_b64))`.
///
/// # Errors
///
/// Returns a structured 500 when serialization or HMAC initialization fails.
pub fn encode_cookie(secret: &[u8], claims: &SessionClaims) -> Result<String, ApiError> {
    let json = serde_json::to_vec(claims).map_err(|err| {
        ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "cookie_error",
            err.to_string(),
        )
    })?;
    let payload = URL_SAFE_NO_PAD.encode(json);
    let signature = sign_payload(secret, &payload)?;
    Ok(format!("{payload}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

/// Verifies a cookie value's signature and decodes its claims. Returns `None`
/// for any malformed, tampered or unsigned value.
#[must_use]
pub fn decode_cookie(secret: &[u8], value: &str) -> Option<SessionClaims> {
    let (payload, signature_b64) = value.split_once('.')?;
    if payload.is_empty() || signature_b64.is_empty() || signature_b64.contains('.') {
        return None;
    }
    let provided = URL_SAFE_NO_PAD.decode(signature_b64).ok()?;
    let expected = sign_payload(secret, payload).ok()?;
    if provided.len() != expected.len() || !bool::from(provided.ct_eq(&expected)) {
        return None;
    }
    let json = URL_SAFE_NO_PAD.decode(payload).ok()?;
    let claims: SessionClaims = serde_json::from_slice(&json).ok()?;
    if claims.profile_id.is_empty() || claims.session_id.is_empty() {
        return None;
    }
    Some(claims)
}

/// Builds the `Set-Cookie` header value for a new session cookie.
#[must_use]
pub fn session_cookie_header(value: &str, secure: bool) -> String {
    let mut header = format!(
        "{COOKIE_NAME}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={COOKIE_MAX_AGE_SECS}"
    );
    if secure {
        header.push_str("; Secure");
    }
    header
}

/// Builds the `Set-Cookie` header value that clears the session cookie.
#[must_use]
pub fn clear_cookie_header(secure: bool) -> String {
    let mut header = format!("{COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    if secure {
        header.push_str("; Secure");
    }
    header
}

/// Reads a named cookie from request headers.
#[must_use]
pub fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        for pair in raw.split(';') {
            let pair = pair.trim();
            let Some((cookie_name, cookie_value)) = pair.split_once('=') else {
                continue;
            };
            if cookie_name.trim() == name {
                return Some(cookie_value.trim().to_string());
            }
        }
    }
    None
}

/// Whether the request came through HTTPS (set by Caddy/Traefik) so cookies
/// get the `Secure` attribute.
#[must_use]
pub fn is_secure_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|proto| {
            proto
                .split(',')
                .next()
                .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"))
        })
}

/// Extracts and verifies session claims from the request cookie.
///
/// # Errors
///
/// Returns `401 unauthorized` when the cookie is missing, malformed or its
/// signature does not verify.
pub fn require_claims(state: &AppState, headers: &HeaderMap) -> Result<SessionClaims, ApiError> {
    let raw = read_cookie(headers, COOKIE_NAME)
        .ok_or_else(|| ApiError::unauthorized("A valid session cookie is required"))?;
    decode_cookie(&state.session_secret, &raw)
        .ok_or_else(|| ApiError::unauthorized("A valid session cookie is required"))
}

/// Verifies that `claims` belong to the currently active, non-retired profile.
///
/// # Errors
///
/// Returns structured `no_active_session`, `session_mismatch` or
/// `profile_retired` errors.
pub fn verify_session<'a>(
    world: &'a World,
    claims: &SessionClaims,
) -> Result<&'a Profile, ApiError> {
    let active = world.active_session.as_ref().ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "no_active_session",
            "No active session; select a profile first",
        )
    })?;
    if active.id != claims.session_id || active.profile_id != claims.profile_id {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "session_mismatch",
            "Session is no longer active",
        ));
    }
    let profile = world
        .profile(&claims.profile_id)
        .ok_or_else(|| ApiError::unauthorized("Profile no longer exists"))?;
    if profile.retired {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "profile_retired",
            "Profile is retired",
        ));
    }
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue, header};

    use super::{
        SessionClaims, clear_cookie_header, decode_cookie, encode_cookie, read_cookie,
        session_cookie_header,
    };

    fn claims() -> SessionClaims {
        SessionClaims {
            profile_id: "p_0001".to_string(),
            session_id: "s_000001_deadbeef".to_string(),
            issued_at_ms: 1234,
        }
    }

    #[test]
    fn cookie_roundtrips_and_rejects_tampering() {
        let secret = b"test-secret";
        let value = encode_cookie(secret, &claims()).unwrap();
        assert_eq!(decode_cookie(secret, &value), Some(claims()));
        assert_eq!(decode_cookie(b"other-secret", &value), None);

        let mut parts = value.split('.');
        let payload = parts.next().unwrap().to_string();
        let sig = parts.next().unwrap().to_string();
        assert_eq!(decode_cookie(secret, &format!("{payload}.x{sig}")), None);
        let flipped = if payload.starts_with('A') { "B" } else { "A" };
        let tampered = format!("{flipped}{}.{sig}", &payload[1..]);
        assert_eq!(decode_cookie(secret, &tampered), None);
        assert_eq!(decode_cookie(secret, "garbage"), None);
        assert_eq!(decode_cookie(secret, ".sig"), None);
        assert_eq!(decode_cookie(secret, "payload."), None);
    }

    #[test]
    fn cookie_headers_have_required_attributes() {
        let header = session_cookie_header("abc", false);
        assert!(header.starts_with("vault_session=abc;"));
        assert!(header.contains("HttpOnly"));
        assert!(header.contains("SameSite=Lax"));
        assert!(header.contains("Path=/"));
        assert!(!header.contains("Secure"));
        assert!(session_cookie_header("abc", true).contains("; Secure"));
        let clear = clear_cookie_header(true);
        assert!(clear.contains("Max-Age=0"));
        assert!(clear.contains("; Secure"));
    }

    #[test]
    fn reads_named_cookie_from_cookie_header() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("other=1; vault_session=abc.def; third=2"),
        );
        assert_eq!(
            read_cookie(&headers, "vault_session").as_deref(),
            Some("abc.def")
        );
        assert_eq!(read_cookie(&headers, "missing"), None);
    }
}
