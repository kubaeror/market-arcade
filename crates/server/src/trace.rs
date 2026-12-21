//! Request tracing helpers that keep voucher codes out of debug logs.

use axum::http::Request;
use tracing::Span;

/// Replaces the voucher code segment in operator revoke URIs with `<redacted>`.
///
/// The revoke route embeds the code in its path
/// (`/api/operator/codes/{code}/revoke`), so the default `TraceLayer` span
/// would print it whenever debug logging is enabled.
#[must_use]
pub fn redact_uri(uri: &str) -> String {
    let (path, query) = uri
        .split_once('?')
        .map_or((uri, None), |(path, query)| (path, Some(query)));
    if let Some(rest) = path.strip_prefix("/api/operator/codes/")
        && rest.ends_with("/revoke")
    {
        let mut redacted = String::from("/api/operator/codes/<redacted>/revoke");
        if let Some(query) = query {
            redacted.push('?');
            redacted.push_str(query);
        }
        return redacted;
    }
    uri.to_string()
}

/// Builds the request span used by the server's `TraceLayer`, with sensitive
/// operator revoke paths redacted.
pub fn request_span<B>(request: &Request<B>) -> Span {
    let method = request.method();
    let uri = redact_uri(&request.uri().to_string());
    tracing::debug_span!("request", %method, %uri, version = ?request.version())
}

#[cfg(test)]
mod tests {
    use super::redact_uri;

    #[test]
    fn redacts_operator_revoke_voucher_code_and_leaves_other_uris() {
        assert_eq!(
            redact_uri("/api/operator/codes/SECRET-VAULT-1234/revoke"),
            "/api/operator/codes/<redacted>/revoke"
        );
        assert_eq!(
            redact_uri("/api/operator/codes/secret-vault/revoke?retry=1"),
            "/api/operator/codes/<redacted>/revoke?retry=1"
        );
        assert_eq!(redact_uri("/api/operator/codes"), "/api/operator/codes");
        assert_eq!(
            redact_uri("/api/operator/codes/SECRET-VAULT"),
            "/api/operator/codes/SECRET-VAULT"
        );
        assert_eq!(redact_uri("/api/codes/redeem"), "/api/codes/redeem");
    }
}
