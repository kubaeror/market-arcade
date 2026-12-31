use super::{
    LogFormat, access_path_template, generate_request_id, is_valid_request_id, redact_uri,
    sanitize_path_for_log,
};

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

#[test]
fn request_ids_validate_length_and_charset() {
    assert!(is_valid_request_id("req-123_abc.def"));
    assert!(is_valid_request_id(&"a".repeat(64)));
    assert!(!is_valid_request_id(""));
    assert!(!is_valid_request_id(&"a".repeat(65)));
    assert!(!is_valid_request_id("bad id"));
    assert!(!is_valid_request_id("bad/id"));
    assert!(!is_valid_request_id("bad\u{7f}id"));
    let generated = generate_request_id();
    assert!(is_valid_request_id(&generated));
    assert_ne!(generated, generate_request_id());
}

#[test]
fn parses_log_format_with_human_default() {
    assert_eq!(LogFormat::parse(None), LogFormat::Human);
    assert_eq!(LogFormat::parse(Some("")), LogFormat::Human);
    assert_eq!(LogFormat::parse(Some("human")), LogFormat::Human);
    assert_eq!(LogFormat::parse(Some("json")), LogFormat::Json);
    assert_eq!(LogFormat::parse(Some(" JSON ")), LogFormat::Json);
    assert_eq!(LogFormat::parse(Some("yaml")), LogFormat::Human);
}

#[test]
fn access_log_uses_route_templates_and_never_query_strings() {
    assert_eq!(
        access_path_template(
            "/api/operator/codes/SECRET-VAULT-1234/revoke?token=hidden",
            Some("/api/operator/codes/{code}/revoke"),
        ),
        "/api/operator/codes/{code}/revoke"
    );
    assert_eq!(
        access_path_template(
            "/api/items/inst-1/pedigree?cookie=SECRET",
            Some("/api/items/{instance_id}/pedigree"),
        ),
        "/api/items/{instance_id}/pedigree"
    );
    assert_eq!(
        access_path_template("/api/health?token=SECRET-TOKEN", None),
        "/api/health"
    );
}

#[test]
fn unmatched_paths_redact_code_segments_and_bound_length() {
    assert_eq!(
        sanitize_path_for_log("/api/operator/codes/SECRET-CODE/revoke?x=1"),
        "/api/operator/codes/<redacted>/revoke"
    );
    assert_eq!(
        sanitize_path_for_log("/api/codes/SECRET-CODE?token=SECRET"),
        "/api/codes/<redacted>"
    );
    let long = format!("/api/{}?secret=SECRET", "x".repeat(400));
    let sanitized = sanitize_path_for_log(&long);
    assert!(!sanitized.contains("SECRET"));
    assert!(sanitized.len() <= super::MAX_LOGGED_PATH_LEN + 3);
    assert!(!sanitize_path_for_log("/api/\u{1}bad").contains('\u{1}'));
}
