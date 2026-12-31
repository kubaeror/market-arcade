//! Error-contract parity check.
//!
//! Verifies that:
//! - the engine `WorldError::code()` table and the server `WorldError`
//!   mapping table cover the same variants;
//! - every engine code is documented in the `docs/API.md` error index with
//!   consistent HTTP statuses;
//! - the error index has no stale codes, duplicate entries, or conflicting
//!   statuses (the documented 400/422 `invalid_request` split is the only
//!   intentional multi-status code);
//! - the server derives error codes from `WorldError::code()` instead of
//!   keeping a parallel code-string table.
//!
//! Source parsing works on Rust tokens (comments and formatting ignored), so
//! this check is resilient to formatting changes in the mapping tables.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use axum::response::IntoResponse;
use domain::DomainError;
use engine::WorldError;
use server::error::ApiError;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Ident(String),
    Str(String),
    ColonColon,
    Arrow,
    DotDot,
    Punct(char),
    Other,
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

#[allow(clippy::too_many_lines)]
fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut index = 0usize;
    let mut tokens = Vec::new();
    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_whitespace() {
            index += 1;
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'/') {
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            index += 2;
            let mut depth = 1usize;
            while index < bytes.len() && depth > 0 {
                if bytes.get(index) == Some(&b'/') && bytes.get(index + 1) == Some(&b'*') {
                    depth += 1;
                    index += 2;
                } else if bytes.get(index) == Some(&b'*') && bytes.get(index + 1) == Some(&b'/') {
                    depth -= 1;
                    index += 2;
                } else {
                    index += 1;
                }
            }
            continue;
        }
        if byte == b'"' {
            index += 1;
            let mut content = String::new();
            while index < bytes.len() {
                let current = bytes[index];
                if current == b'\\' && index + 1 < bytes.len() {
                    let escaped = bytes[index + 1];
                    match escaped {
                        b'n' => content.push('\n'),
                        b't' => content.push('\t'),
                        b'r' => content.push('\r'),
                        b'0' => content.push('\0'),
                        b'"' => content.push('"'),
                        b'\\' => content.push('\\'),
                        other => content.push(other as char),
                    }
                    index += 2;
                } else if current == b'"' {
                    index += 1;
                    break;
                } else {
                    content.push(current as char);
                    index += 1;
                }
            }
            tokens.push(Token::Str(content));
            continue;
        }
        if byte == b'\'' {
            if index + 2 < bytes.len() && bytes[index + 1] != b'\\' && bytes[index + 2] == b'\'' {
                index += 3;
                continue;
            }
            if index + 1 < bytes.len() && bytes[index + 1] == b'\\' {
                let mut end = index + 2;
                while end < bytes.len() && bytes[end] != b'\'' {
                    end += 1;
                }
                index = (end + 1).min(bytes.len());
                continue;
            }
            index += 1;
            continue;
        }
        if is_ident_start(byte) {
            let start = index;
            index += 1;
            while index < bytes.len() && is_ident_continue(bytes[index]) {
                index += 1;
            }
            tokens.push(Token::Ident(source[start..index].to_string()));
            continue;
        }
        if byte.is_ascii_digit() {
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            tokens.push(Token::Other);
            continue;
        }
        if byte == b':' && bytes.get(index + 1) == Some(&b':') {
            tokens.push(Token::ColonColon);
            index += 2;
            continue;
        }
        if byte == b'=' && bytes.get(index + 1) == Some(&b'>') {
            tokens.push(Token::Arrow);
            index += 2;
            continue;
        }
        if byte == b'.' && bytes.get(index + 1) == Some(&b'.') {
            tokens.push(Token::DotDot);
            index += 2;
            continue;
        }
        tokens.push(Token::Punct(byte as char));
        index += 1;
    }
    tokens
}

fn next_arrow(tokens: &[Token], start: usize) -> Option<usize> {
    let mut index = start;
    while index < tokens.len() {
        match tokens[index] {
            Token::Arrow => return Some(index),
            Token::Punct(';') => return None,
            _ => index += 1,
        }
    }
    None
}

#[derive(Default)]
struct EngineCodes {
    /// Direct `WorldError` arms mapping to a literal code.
    world_direct: BTreeMap<String, String>,
    /// `WorldError` arms whose code comes from an expression (Domain helper).
    world_special: BTreeSet<String>,
    /// `DomainError` code mappings used by `WorldError::Domain`.
    domain: BTreeMap<String, String>,
}

fn parse_engine_codes(source: &str) -> EngineCodes {
    let tokens = tokenize(source);
    let mut codes = EngineCodes::default();
    let mut index = 0usize;
    while index + 2 < tokens.len() {
        if let (Token::Ident(owner), Token::ColonColon, Token::Ident(variant)) =
            (&tokens[index], &tokens[index + 1], &tokens[index + 2])
            && matches!(owner.as_str(), "Self" | "WorldError" | "DomainError")
            && let Some(arrow) = next_arrow(&tokens, index + 3)
        {
            if let Some(Token::Str(code)) = tokens.get(arrow + 1) {
                match owner.as_str() {
                    "Self" | "WorldError" => {
                        assert!(
                            codes
                                .world_direct
                                .insert(variant.clone(), code.clone())
                                .is_none(),
                            "duplicate engine code arm for WorldError::{variant}"
                        );
                    }
                    "DomainError" => {
                        assert!(
                            codes.domain.insert(variant.clone(), code.clone()).is_none(),
                            "duplicate engine code arm for DomainError::{variant}"
                        );
                    }
                    _ => {}
                }
            } else if owner != "DomainError" {
                codes.world_special.insert(variant.clone());
            }
        }
        index += 1;
    }
    codes
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MappingTarget {
    Status(u16),
    Internal,
    DelegateDomain,
}

#[derive(Default)]
struct ServerMapping {
    world: BTreeMap<String, MappingTarget>,
    domain: BTreeMap<String, (String, u16)>,
}

fn status_from_ident(ident: &str) -> u16 {
    match ident {
        "BAD_REQUEST" => 400,
        "FORBIDDEN" => 403,
        "NOT_FOUND" => 404,
        "CONFLICT" => 409,
        "GONE" => 410,
        "SERVICE_UNAVAILABLE" => 503,
        "INTERNAL_SERVER_ERROR" => 500,
        other => panic!("unexpected status identifier `{other}` in error mapping"),
    }
}

fn parse_server_mapping(source: &str) -> ServerMapping {
    let tokens = tokenize(source);
    let mut mapping = ServerMapping::default();
    let mut index = 0usize;
    while index + 2 < tokens.len() {
        if let (Token::Ident(owner), Token::ColonColon, Token::Ident(variant)) =
            (&tokens[index], &tokens[index + 1], &tokens[index + 2])
        {
            if owner == "WorldError" {
                let arrow = next_arrow(&tokens, index + 3)
                    .unwrap_or_else(|| panic!("WorldError::{variant} has no mapping arm"));
                let target = match tokens.get(arrow + 1) {
                    Some(Token::Ident(ident)) if ident == "INTERNAL" => MappingTarget::Internal,
                    Some(Token::Ident(ident)) if ident == "DELEGATE" => {
                        MappingTarget::DelegateDomain
                    }
                    Some(Token::Ident(ident)) => MappingTarget::Status(status_from_ident(ident)),
                    other => {
                        panic!("unexpected mapping target for WorldError::{variant}: {other:?}")
                    }
                };
                assert!(
                    mapping.world.insert(variant.clone(), target).is_none(),
                    "duplicate WorldError mapping arm for {variant}"
                );
            } else if owner == "DomainError" {
                let arrow = next_arrow(&tokens, index + 3)
                    .unwrap_or_else(|| panic!("DomainError::{variant} has no mapping arm"));
                let mut cursor = arrow + 1;
                if tokens.get(cursor) == Some(&Token::Punct('{')) {
                    cursor += 1;
                }
                assert!(
                    matches!(tokens.get(cursor), Some(Token::Ident(ident)) if ident == "Self"),
                    "DomainError::{variant} arm should call Self::..."
                );
                assert_eq!(tokens.get(cursor + 1), Some(&Token::ColonColon));
                let method = match tokens.get(cursor + 2) {
                    Some(Token::Ident(method)) => method.as_str(),
                    other => panic!("unexpected DomainError::{variant} method: {other:?}"),
                };
                cursor += 3;
                let (code, status) = match method {
                    "internal" => ("internal_error".to_string(), 500),
                    "bad_request" => {
                        assert_eq!(tokens.get(cursor), Some(&Token::Punct('(')));
                        match tokens.get(cursor + 1) {
                            Some(Token::Str(code)) => (code.clone(), 400),
                            other => panic!(
                                "DomainError::{variant} bad_request missing code literal: {other:?}"
                            ),
                        }
                    }
                    other => panic!("unexpected DomainError method `{other}`"),
                };
                assert!(
                    mapping
                        .domain
                        .insert(variant.clone(), (code, status))
                        .is_none(),
                    "duplicate DomainError mapping arm for {variant}"
                );
            }
        }
        index += 1;
    }
    mapping
}

fn backtick_codes(cell: &str) -> Vec<String> {
    let mut codes = Vec::new();
    let mut rest = cell;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else {
            break;
        };
        let candidate = &after[..end];
        if !candidate.is_empty()
            && candidate
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        {
            codes.push(candidate.to_string());
        }
        rest = &after[end + 1..];
    }
    codes
}

struct DocsErrorIndex {
    /// Documented HTTP statuses per error code.
    statuses: BTreeMap<String, BTreeSet<u16>>,
    duplicate_entries: Vec<(String, u16)>,
    rows: usize,
    entries: usize,
}

fn parse_docs_error_index(docs: &str) -> DocsErrorIndex {
    let section_start = docs
        .find("## Error code index")
        .expect("docs/API.md missing Error code index section");
    let after_heading = &docs[section_start..];
    let section_end = after_heading[3..]
        .find("\n## ")
        .map_or(after_heading.len(), |offset| offset + 3);
    let section = &after_heading[..section_end];
    let mut index = DocsErrorIndex {
        statuses: BTreeMap::new(),
        duplicate_entries: Vec::new(),
        rows: 0,
        entries: 0,
    };
    for line in section.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = trimmed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() < 2 {
            continue;
        }
        let digits: String = cells[0].chars().take_while(char::is_ascii_digit).collect();
        if digits.len() != 3 {
            continue;
        }
        let status: u16 = digits.parse().expect("status code");
        let codes = backtick_codes(cells[1]);
        assert!(
            !codes.is_empty(),
            "error index row for status {status} has no code literals: {line}"
        );
        index.rows += 1;
        let mut seen_in_row = BTreeSet::new();
        for code in codes {
            if !seen_in_row.insert(code.clone()) {
                index.duplicate_entries.push((code.clone(), status));
            }
            index.entries += 1;
            index.statuses.entry(code).or_default().insert(status);
        }
    }
    index
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn collect_rs_files(directory: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(directory)
        .unwrap_or_else(|err| panic!("read {}: {err}", directory.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn server_string_literals(root: &Path) -> BTreeSet<String> {
    let mut files = Vec::new();
    collect_rs_files(&root.join("crates/server/src"), &mut files);
    let mut strings = BTreeSet::new();
    for file in files {
        let source = fs::read_to_string(&file)
            .unwrap_or_else(|err| panic!("read {}: {err}", file.display()));
        for token in tokenize(&source) {
            if let Token::Str(value) = token {
                strings.insert(value);
            }
        }
    }
    strings
}

#[test]
#[allow(clippy::too_many_lines)]
fn error_codes_match_engine_docs_and_server_mapping() {
    let root = repo_root();
    let docs = fs::read_to_string(root.join("docs/API.md")).expect("docs/API.md");
    let docs_index = parse_docs_error_index(&docs);
    assert!(docs_index.rows >= 8, "error index parsed too few rows");
    assert!(
        docs_index.entries >= 140,
        "error index parsed too few codes: {}",
        docs_index.entries
    );
    assert!(
        docs_index.duplicate_entries.is_empty(),
        "duplicate codes within an error index row: {:?}",
        docs_index.duplicate_entries
    );

    let multi_status: Vec<(&String, &BTreeSet<u16>)> = docs_index
        .statuses
        .iter()
        .filter(|(_, statuses)| statuses.len() > 1)
        .collect();
    assert_eq!(
        multi_status.len(),
        1,
        "unexpected multi-status codes in docs error index: {multi_status:?}"
    );
    assert_eq!(multi_status[0].0, "invalid_request");
    assert_eq!(
        *multi_status[0].1,
        BTreeSet::from([400, 422]),
        "invalid_request must be the documented 400 validation / 422 extractor split"
    );

    let engine_error_dir = root.join("crates/engine/src/error");
    let mut engine_error_files = Vec::new();
    collect_rs_files(&engine_error_dir, &mut engine_error_files);
    assert!(
        !engine_error_files.is_empty(),
        "engine error directory {} yielded no Rust files",
        engine_error_dir.display()
    );
    let mut engine_source = String::new();
    for file in &engine_error_files {
        let source =
            fs::read_to_string(file).unwrap_or_else(|err| panic!("read {}: {err}", file.display()));
        engine_source.push_str(&source);
        engine_source.push('\n');
    }
    let engine = parse_engine_codes(&engine_source);
    assert!(
        engine.world_direct.len() + engine.world_special.len() >= 120,
        "parsed too few WorldError variants: {}",
        engine.world_direct.len() + engine.world_special.len()
    );
    assert_eq!(
        engine.world_special,
        BTreeSet::from(["Domain".to_string()]),
        "unexpected WorldError variants with non-literal codes"
    );
    assert_eq!(
        engine.domain.len(),
        10,
        "parsed unexpected DomainError variant count: {}",
        engine.domain.len()
    );

    // Duplicate code detection in the engine table: direct WorldError codes
    // must be unique; repeated DomainError codes are allowed only for the
    // shared internal_error code.
    let mut direct_by_code: BTreeMap<&str, &str> = BTreeMap::new();
    for (variant, code) in &engine.world_direct {
        if let Some(previous) = direct_by_code.insert(code, variant) {
            panic!("duplicate WorldError code `{code}` for `{previous}` and `{variant}`");
        }
    }
    let mut domain_by_code: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (variant, code) in &engine.domain {
        domain_by_code.entry(code).or_default().push(variant);
    }
    for (code, variants) in &domain_by_code {
        if variants.len() > 1 {
            assert!(
                matches!(*code, "internal_error" | "invalid_request"),
                "duplicate DomainError code `{code}` for {variants:?}"
            );
        }
    }

    let engine_codes: BTreeSet<String> = engine
        .world_direct
        .values()
        .chain(engine.domain.values())
        .cloned()
        .collect();
    let missing_docs: Vec<&String> = engine_codes
        .iter()
        .filter(|code| !docs_index.statuses.contains_key(*code))
        .collect();
    assert!(
        missing_docs.is_empty(),
        "engine error codes missing from docs/API.md error index: {missing_docs:?}"
    );

    let server_mapping_path = root.join("crates/server/src/error/mapping.rs");
    let mapping_source = fs::read_to_string(&server_mapping_path).expect("server error/mapping.rs");
    let server = parse_server_mapping(&mapping_source);

    let engine_world_variants: BTreeSet<String> = engine
        .world_direct
        .keys()
        .chain(engine.world_special.iter())
        .cloned()
        .collect();
    let server_world_variants: BTreeSet<String> = server.world.keys().cloned().collect();
    assert_eq!(
        server_world_variants, engine_world_variants,
        "server WorldError mapping variants must match engine WorldError::code() arms"
    );
    let engine_domain_variants: BTreeSet<String> = engine.domain.keys().cloned().collect();
    let server_domain_variants: BTreeSet<String> = server.domain.keys().cloned().collect();
    assert_eq!(
        server_domain_variants, engine_domain_variants,
        "server DomainError mapping variants must match engine DomainError code arms"
    );

    // The server mapping must source codes from `err.code()`, not from a
    // parallel code-string table. Check the token sequence `err.code()` and
    // that the mapping table entries contain no code literals before `=>`.
    let mapping_tokens = tokenize(&mapping_source);
    let uses_err_code = mapping_tokens.windows(5).any(|window| {
        matches!(&window[0], Token::Ident(name) if name == "err")
            && matches!(&window[1], Token::Punct('.'))
            && matches!(&window[2], Token::Ident(name) if name == "code")
            && matches!(&window[3], Token::Punct('('))
            && matches!(&window[4], Token::Punct(')'))
    });
    assert!(
        uses_err_code,
        "server error mapping must derive envelope codes from WorldError::code()"
    );

    let mut server_code_statuses: BTreeMap<String, BTreeSet<u16>> = BTreeMap::new();
    for (variant, code) in &engine.world_direct {
        let target = server
            .world
            .get(variant)
            .unwrap_or_else(|| panic!("server mapping missing WorldError::{variant}"));
        let (status, is_internal) = match target {
            MappingTarget::Status(status) => (*status, false),
            MappingTarget::Internal => {
                assert_eq!(
                    variant, "Snapshot",
                    "only Snapshot may use the generic internal handler"
                );
                (500, true)
            }
            MappingTarget::DelegateDomain => {
                assert_eq!(variant, "Domain", "only Domain may delegate to DomainError");
                continue;
            }
        };
        if is_internal {
            assert_eq!(
                code, "internal_error",
                "internal snapshot code must be internal_error"
            );
        }
        let documented = docs_index
            .statuses
            .get(code)
            .unwrap_or_else(|| panic!("engine code `{code}` missing from docs/API.md"));
        assert!(
            documented.contains(&status),
            "HTTP {status} for WorldError::{variant} (`{code}`) is not documented in {documented:?}"
        );
        server_code_statuses
            .entry(code.clone())
            .or_default()
            .insert(status);
    }
    for (variant, (server_code, status)) in &server.domain {
        let engine_code = engine
            .domain
            .get(variant)
            .unwrap_or_else(|| panic!("engine DomainError mapping missing {variant}"));
        assert_eq!(
            server_code, engine_code,
            "server DomainError::{variant} code differs from engine code"
        );
        let documented = docs_index
            .statuses
            .get(engine_code)
            .unwrap_or_else(|| panic!("engine code `{engine_code}` missing from docs/API.md"));
        assert!(
            documented.contains(status),
            "HTTP {status} for DomainError::{variant} (`{engine_code}`) is not documented in {documented:?}"
        );
        server_code_statuses
            .entry(engine_code.clone())
            .or_default()
            .insert(*status);
    }

    for (code, statuses) in &server_code_statuses {
        assert_eq!(
            statuses.len(),
            1,
            "conflicting server HTTP statuses for engine code `{code}`: {statuses:?}"
        );
        let server_status = *statuses.iter().next().expect("one status");
        let documented = docs_index
            .statuses
            .get(code)
            .unwrap_or_else(|| panic!("engine code `{code}` missing from docs/API.md"));
        if code == "invalid_request" {
            assert_eq!(server_status, 400);
            assert_eq!(documented, &BTreeSet::from([400, 422]));
        } else {
            assert_eq!(
                documented, statuses,
                "docs statuses for `{code}` differ from server mapping status {server_status}"
            );
        }
    }

    let server_strings = server_string_literals(&root);
    let stale_docs: Vec<&String> = docs_index
        .statuses
        .keys()
        .filter(|code| !engine_codes.contains(*code) && !server_strings.contains(*code))
        .collect();
    assert!(
        stale_docs.is_empty(),
        "docs/API.md error index contains codes not produced by engine or server: {stale_docs:?}"
    );
}

#[tokio::test]
async fn representative_error_envelopes_preserve_json_contract() {
    let err = ApiError::from(WorldError::InsufficientFunds {
        required_cents: 1500,
        available_cents: 400,
    });
    let response = err.into_response();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("error body");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json error body");
    assert_eq!(
        json,
        serde_json::json!({
            "error": {
                "code": "insufficient_funds",
                "message": "insufficient funds: $15.00 required, $4.00 available",
                "required_cents": 1500,
                "available_cents": 400,
            }
        })
    );

    let response =
        ApiError::from(WorldError::Snapshot("secret snapshot detail".to_string())).into_response();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("internal error body");
    let text = String::from_utf8(body.to_vec()).expect("utf8 body");
    assert!(text.contains("\"internal_error\""), "body: {text}");
    assert!(text.contains("\"Internal server error\""), "body: {text}");
    assert!(!text.contains("secret"), "internal detail leaked: {text}");

    let response = ApiError::from(DomainError::InvalidWallet("cash".to_string())).into_response();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("domain error body");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json error body");
    assert_eq!(json["error"]["code"], "invalid_wallet");
    assert_eq!(json["error"]["message"], "invalid wallet `cash`");
}

#[tokio::test]
async fn game_result_action_failed_envelope_pins_exact_item_extras() {
    let err = WorldError::GameResultActionFailed {
        item_id: "inst_000123".to_string(),
        code: "vault_buyback_suspended".to_string(),
        message: "VAULT730 buyback for this item is temporarily suspended".to_string(),
    };
    assert_eq!(err.code(), "game_result_action_failed");
    let response = ApiError::from(err).into_response();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("error body");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json error body");
    assert_eq!(
        json,
        serde_json::json!({
            "error": {
                "code": "game_result_action_failed",
                "message": "VAULT730 buyback for this item is temporarily suspended",
                "item_id": "inst_000123",
                "item_code": "vault_buyback_suspended",
            }
        })
    );
}

#[tokio::test]
async fn unknown_request_fields_map_to_422_invalid_request() {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct StrictBody {
        qty: u32,
    }

    async fn handler(
        server::extract::ApiJson(body): server::extract::ApiJson<StrictBody>,
    ) -> axum::Json<u32> {
        axum::Json(body.qty)
    }

    let app = axum::Router::new().route("/strict", axum::routing::post(handler));
    let request = Request::builder()
        .method("POST")
        .uri("/strict")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"qty":1,"stop_on_win":true}"#))
        .expect("request");
    let response = app.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("error body");
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json error body");
    assert_eq!(json["error"]["code"], "invalid_request");
}

#[test]
fn preferences_patch_absent_and_explicit_null_have_distinct_request_hashes() {
    let absent: engine::games::GamePreferencesPatch =
        serde_json::from_str("{}").expect("absent patch");
    let explicit_null: engine::games::GamePreferencesPatch =
        serde_json::from_str(r#"{"auto_sell_threshold_cents":null}"#).expect("null patch");
    assert_eq!(serde_json::to_string(&absent).expect("absent json"), "{}");
    assert_eq!(
        serde_json::to_string(&explicit_null).expect("null json"),
        r#"{"auto_sell_threshold_cents":null}"#
    );
    let absent_hash = server::idempotency::request_hash(&absent).expect("hash absent");
    let null_hash = server::idempotency::request_hash(&explicit_null).expect("hash null");
    assert_ne!(absent_hash, null_hash);
}
