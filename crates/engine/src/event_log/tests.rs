use super::record::{sanitize_command, sanitize_refs};
use super::replay::value_fingerprint;
use super::{CommandLogMeta, EventLogError, MAX_EVENT_LOG_REF_FIELDS, ReplayLog};
use crate::world::World;
use serde_json::Value;

#[test]
fn from_json_bytes_rejects_corrupt_checkpoint_hydration_even_with_matching_fingerprint() {
    let value: Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/snapshots/v2_current.json"
    ))
    .expect("fixture JSON");
    let world = World::from_snapshot_value(value).expect("fixture world");
    let mut log = ReplayLog::new(&world).expect("replay log");
    log.checkpoint_value["profiles"] = serde_json::json!("not-an-array");
    log.checkpoint_fingerprint = value_fingerprint(&log.checkpoint_value).expect("fingerprint");
    let bytes = serde_json::to_vec(&log).expect("serialize corrupt log");
    let err = ReplayLog::from_json_bytes(&bytes).expect_err("corrupt hydration rejected");
    assert!(
        matches!(err, EventLogError::CorruptCheckpoint { .. }),
        "{err:?}"
    );
}

#[test]
fn metadata_sanitization_redacts_secrets_and_bounds_fields() {
    let mut meta = CommandLogMeta::new(" profile.create ");
    meta.agent_id = Some("agent_1".to_string());
    meta.account_id = Some("p_0001".to_string());
    meta.venue = Some("Market".to_string());
    meta.refs
        .insert("session_token".to_string(), "SECRET-COOKIE".to_string());
    meta.refs
        .insert("profile_id".to_string(), "p_0001".to_string());
    meta.refs
        .insert("cookie".to_string(), "SECRET-SESSION".to_string());
    meta.refs.insert("sku".to_string(), "sku-1".to_string());
    let sanitized = meta.sanitized();
    assert_eq!(sanitized.command, "profile.create");
    assert_eq!(sanitized.venue.as_deref(), Some("market"));
    assert_eq!(
        sanitized.refs.get("session_token").map(String::as_str),
        Some("<redacted>")
    );
    assert_eq!(
        sanitized.refs.get("cookie").map(String::as_str),
        Some("<redacted>")
    );
    assert_eq!(
        sanitized.refs.get("profile_id").map(String::as_str),
        Some("p_0001")
    );
    let rendered = serde_json::to_string(&sanitized).expect("serialize");
    assert!(!rendered.contains("SECRET"));
}

#[test]
fn reference_map_and_command_are_bounded() {
    let mut refs = std::collections::BTreeMap::new();
    for index in 0..(MAX_EVENT_LOG_REF_FIELDS + 8) {
        refs.insert(format!("k{index:02}"), "x".repeat(400));
    }
    let sanitized = sanitize_refs(&refs);
    assert_eq!(sanitized.len(), MAX_EVENT_LOG_REF_FIELDS);
    assert!(
        sanitized
            .values()
            .all(|value| value.len() <= super::MAX_EVENT_LOG_REF_CHARS)
    );
    assert_eq!(
        sanitize_command(&"a".repeat(400)).len(),
        super::MAX_EVENT_LOG_COMMAND_CHARS
    );
    assert_eq!(sanitize_command("!!!"), "command");
}
