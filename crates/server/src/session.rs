//! Signed `vault_session` cookie helpers and active-session verification.

use axum::http::{HeaderMap, Uri, header};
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
/// Default cookie lifetime in seconds (7 days; configured by
/// `SESSION_MAX_AGE_HOURS`). The server enforces the same lifetime on
/// `issued_at_ms` and still requires the cookie to match the single active
/// session.
pub const COOKIE_MAX_AGE_SECS: i64 = 7 * 24 * 60 * 60;
/// Maximum tolerated clock skew for a cookie issued slightly in the future.
pub const MAX_FUTURE_ISSUED_SKEW_MS: i64 = 60_000;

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
    let json = serde_json::to_vec(claims)
        .map_err(|err| ApiError::internal(format!("cookie serialization failed: {err}")))?;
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

/// Builds the `Set-Cookie` header value for a new session cookie with an
/// explicit configured `Max-Age` lifetime.
#[must_use]
pub fn session_cookie_header(value: &str, secure: bool, max_age_secs: u64) -> String {
    let mut header =
        format!("{COOKIE_NAME}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}");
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

/// Whether the request came through HTTPS so cookies get the `Secure`
/// attribute.
///
/// When `trust_proxy_headers` is enabled (deployment behind Caddy/Traefik),
/// the first `X-Forwarded-Proto` value is trusted; the edge proxy must
/// strip/overwrite client-supplied forwarding headers. When disabled, the
/// header is ignored and only the actual request URI scheme (`https`) counts
/// (the API container itself serves plain HTTP).
#[must_use]
pub fn is_secure_request(trust_proxy_headers: bool, headers: &HeaderMap, uri: &Uri) -> bool {
    if trust_proxy_headers
        && let Some(proto) = headers
            .get("x-forwarded-proto")
            .and_then(|value| value.to_str().ok())
    {
        return proto
            .split(',')
            .next()
            .is_some_and(|part| part.trim().eq_ignore_ascii_case("https"));
    }
    uri.scheme_str()
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https"))
}

/// Whether signed claims are outside their configured maximum lifetime or
/// implausibly future-dated (more than [`MAX_FUTURE_ISSUED_SKEW_MS`]).
#[must_use]
pub fn claims_outside_lifetime(claims: &SessionClaims, now_ms: i64, max_age_ms: i64) -> bool {
    let max_age_ms = max_age_ms.max(0);
    let age_ms = now_ms.saturating_sub(claims.issued_at_ms);
    claims.issued_at_ms <= 0 || age_ms > max_age_ms || age_ms < -MAX_FUTURE_ISSUED_SKEW_MS
}

/// Extracts and verifies session claims from the request cookie.
///
/// # Errors
///
/// Returns `401 unauthorized` when the cookie is missing, malformed or its
/// signature does not verify.
pub fn require_claims(state: &AppState, headers: &HeaderMap) -> Result<SessionClaims, ApiError> {
    require_claims_at(state, headers, crate::state::now_ms())
}

/// Like [`require_claims`] with an explicit real-time clock value for
/// deterministic lifetime tests.
///
/// # Errors
///
/// Returns `401 unauthorized` for missing/malformed/tampered or expired
/// cookies.
pub fn require_claims_at(
    state: &AppState,
    headers: &HeaderMap,
    now_ms: i64,
) -> Result<SessionClaims, ApiError> {
    let raw = read_cookie(headers, COOKIE_NAME)
        .ok_or_else(|| ApiError::unauthorized("A valid session cookie is required"))?;
    let claims = decode_cookie(&state.session_secret, &raw)
        .ok_or_else(|| ApiError::unauthorized("A valid session cookie is required"))?;
    let max_age_ms = i64::try_from(state.hardening.config.session_max_age_secs)
        .unwrap_or(i64::MAX)
        .saturating_mul(1_000);
    if claims_outside_lifetime(&claims, now_ms, max_age_ms) {
        return Err(ApiError::unauthorized("Session cookie has expired"));
    }
    Ok(claims)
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

    use axum::http::Uri;

    use super::{
        SessionClaims, claims_outside_lifetime, clear_cookie_header, decode_cookie, encode_cookie,
        is_secure_request, read_cookie, session_cookie_header,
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
        let header = session_cookie_header("abc", false, 604_800);
        assert!(header.starts_with("vault_session=abc;"));
        assert!(header.contains("HttpOnly"));
        assert!(header.contains("SameSite=Lax"));
        assert!(header.contains("Path=/"));
        assert!(header.contains("Max-Age=604800"));
        assert!(!header.contains("Secure"));
        assert!(session_cookie_header("abc", true, 3600).contains("; Secure"));
        assert!(session_cookie_header("abc", true, 3600).contains("Max-Age=3600"));
        let clear = clear_cookie_header(true);
        assert!(clear.contains("Max-Age=0"));
        assert!(clear.contains("; Secure"));
    }

    #[test]
    fn claims_lifetime_enforces_max_age_and_future_skew() {
        let base = claims();
        let max_age = 604_800_000_i64;
        assert!(!claims_outside_lifetime(&base, base.issued_at_ms, max_age));
        assert!(!claims_outside_lifetime(
            &base,
            base.issued_at_ms + max_age,
            max_age
        ));
        assert!(claims_outside_lifetime(
            &base,
            base.issued_at_ms + max_age + 1,
            max_age
        ));
        assert!(claims_outside_lifetime(
            &base,
            base.issued_at_ms - super::MAX_FUTURE_ISSUED_SKEW_MS - 1,
            max_age
        ));
        assert!(!claims_outside_lifetime(
            &base,
            base.issued_at_ms - super::MAX_FUTURE_ISSUED_SKEW_MS,
            max_age
        ));
        let zero = SessionClaims {
            issued_at_ms: 0,
            ..base.clone()
        };
        assert!(claims_outside_lifetime(&zero, 1_000, max_age));
    }

    #[test]
    fn secure_request_trusts_forwarded_proto_only_when_enabled() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-proto", HeaderValue::from_static("https, http"));
        let plain_uri: Uri = "/api/session/select".parse().expect("uri");
        assert!(is_secure_request(true, &headers, &plain_uri));
        assert!(!is_secure_request(false, &headers, &plain_uri));
        let https_uri: Uri = "https://market.local/api/session/select"
            .parse()
            .expect("uri");
        assert!(is_secure_request(false, &headers, &https_uri));
        headers.insert("x-forwarded-proto", HeaderValue::from_static("http"));
        assert!(!is_secure_request(true, &headers, &https_uri));
        assert!(!is_secure_request(true, &HeaderMap::new(), &plain_uri));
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
