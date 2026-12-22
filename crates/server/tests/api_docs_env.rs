//! Environment-variable documentation parity check.
//!
//! Keeps the serve/hardening env contract in `docs/API.md`, `README.md`,
//! `docs/DEPLOY.md` and `.env.example` aligned with the server source, and
//! checks that every env key referenced by compose/Caddy/backup tooling is
//! documented. Source parsing is token-based (no prose assertions beyond
//! variable names) so formatting changes stay safe.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const SERVER_ENV_VARS: &[&str] = &[
    "VAULT_ENV",
    "PORT",
    "DATABASE_URL",
    "OPERATOR_KEY",
    "SESSION_SECRET",
    "DATA_DIR",
    "WORLD_SEED",
    "STARTUP_CATCHUP_MAX_TICKS",
    "RUST_LOG",
    "TEST_HELPERS",
    "ALLOW_MEMORY_STORE",
    "TICK_PERSIST_INTERVAL_MS",
    "TRUST_PROXY_HEADERS",
    "SESSION_MAX_AGE_HOURS",
    "REQUEST_TIMEOUT_SECS",
    "RATE_LIMIT_MUTATIONS_PER_MINUTE",
    "RATE_LIMIT_READS_PER_MINUTE",
    "OPERATOR_AUTH_MAX_FAILURES",
    "OPERATOR_AUTH_GLOBAL_MAX_FAILURES",
    "OPERATOR_AUTH_WINDOW_SECS",
    "SSE_MAX_SUBSCRIBERS",
    "LOG_FORMAT",
    "SSE_REPLAY_EVENTS",
];

const BACKUP_ENV_VARS: &[&str] = &[
    "BACKUP_DIR",
    "BACKUP_RETENTION_DAYS",
    "BACKUP_RETENTION_COUNT",
    "BACKUP_OFFSITE_CMD",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn read(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative)).unwrap_or_else(|err| panic!("read {relative}: {err}"))
}

fn is_var_char(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_'
}

/// Whole-token env-name match (so `PORT` does not match inside `DB_PORT`).
fn contains_token(text: &str, token: &str) -> bool {
    let bytes = text.as_bytes();
    text.match_indices(token).any(|(index, _)| {
        let before = index.checked_sub(1).is_some_and(|i| is_var_char(bytes[i]));
        let after = bytes
            .get(index + token.len())
            .is_some_and(|byte| is_var_char(*byte));
        !before && !after
    })
}

/// Extracts map-style keys under `environment:` blocks in compose YAML.
fn compose_environment_keys(source: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut env_indent: Option<usize> = None;
    for line in source.lines() {
        let trimmed = line.trim();
        let indent = line.len() - line.trim_start().len();
        if let Some(base) = env_indent {
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if indent <= base && !trimmed.starts_with('-') {
                env_indent = None;
            } else {
                let entry = trimmed.trim_start_matches("- ").trim();
                if let Some((key, _)) = entry.split_once(':') {
                    let key = key.trim();
                    if !key.is_empty() && key.bytes().all(is_var_char) {
                        keys.insert(key.to_string());
                    }
                }
                continue;
            }
        }
        if trimmed == "environment:" {
            env_indent = Some(indent);
        }
    }
    keys
}

fn caddy_env_vars(source: &str) -> BTreeSet<String> {
    let mut vars = BTreeSet::new();
    let mut rest = source;
    while let Some(start) = rest.find("{$") {
        let after = &rest[start + 2..];
        let end = after
            .find(|ch: char| !(ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_'))
            .unwrap_or(after.len());
        if end > 0 {
            vars.insert(after[..end].to_string());
        }
        rest = &after[end..];
    }
    vars
}

#[test]
fn server_env_vars_match_source_and_docs() {
    let root = repo_root();
    let source = format!(
        "{}\n{}\n{}",
        read(&root, "crates/server/src/config.rs"),
        read(&root, "crates/server/src/trace.rs"),
        read(&root, "crates/server/src/sse.rs")
    );
    let docs: [(&str, String); 4] = [
        (".env.example", read(&root, ".env.example")),
        ("README.md", read(&root, "README.md")),
        ("docs/DEPLOY.md", read(&root, "docs/DEPLOY.md")),
        ("docs/API.md", read(&root, "docs/API.md")),
    ];
    for variable in SERVER_ENV_VARS {
        let quoted = format!("\"{variable}\"");
        assert!(
            source.contains(&quoted),
            "server source does not read documented env var {variable}"
        );
        for (doc_path, text) in &docs {
            assert!(
                contains_token(text, variable),
                "{doc_path} is missing server env var {variable}"
            );
        }
    }
}

#[test]
fn compose_environment_keys_are_documented_and_safe() {
    let root = repo_root();
    let env_example = read(&root, ".env.example");
    let readme = read(&root, "README.md");
    let deploy = read(&root, "docs/DEPLOY.md");
    let mut all_keys = BTreeSet::new();
    for compose in ["compose.yaml", "compose.coolify.yaml"] {
        let keys = compose_environment_keys(&read(&root, compose));
        assert!(
            keys.len() >= 10,
            "{compose}: parsed too few environment keys: {keys:?}"
        );
        for key in keys {
            for (doc_name, text) in [
                (".env.example", &env_example),
                ("README.md", &readme),
                ("docs/DEPLOY.md", &deploy),
            ] {
                assert!(
                    contains_token(text, &key),
                    "{compose} env key {key} is missing from {doc_name}"
                );
            }
            all_keys.insert(key);
        }
    }
    assert!(all_keys.contains("DATABASE_URL"));
    assert!(all_keys.contains("OPERATOR_KEY"));
    assert!(all_keys.contains("SESSION_SECRET"));
    assert!(all_keys.contains("TEST_HELPERS"));
    let prod = read(&root, "compose.coolify.yaml");
    assert!(
        prod.contains("TEST_HELPERS: \"0\""),
        "production compose must pin TEST_HELPERS to 0"
    );
}

#[test]
fn caddy_env_vars_are_documented() {
    let root = repo_root();
    let vars = caddy_env_vars(&read(&root, "Caddyfile"));
    assert!(
        vars.contains("CADDY_TRUSTED_PROXIES") && vars.contains("API_UPSTREAM"),
        "unexpected Caddy env vars: {vars:?}"
    );
    let docs: [(&str, String); 3] = [
        (".env.example", read(&root, ".env.example")),
        ("README.md", read(&root, "README.md")),
        ("docs/DEPLOY.md", read(&root, "docs/DEPLOY.md")),
    ];
    for variable in vars {
        for (doc_path, text) in &docs {
            assert!(
                contains_token(text, &variable),
                "{doc_path} is missing Caddy env var {variable}"
            );
        }
    }
}

#[test]
fn backup_and_web_build_env_vars_are_documented() {
    let root = repo_root();
    let env_example = read(&root, ".env.example");
    let readme = read(&root, "README.md");
    let deploy = read(&root, "docs/DEPLOY.md");
    let backup_doc = read(&root, "docs/BACKUP.md");
    let backup_script = read(&root, "scripts/backup-db.sh");
    for variable in BACKUP_ENV_VARS {
        for (doc_name, text) in [
            (".env.example", &env_example),
            ("README.md", &readme),
            ("docs/DEPLOY.md", &deploy),
            ("docs/BACKUP.md", &backup_doc),
        ] {
            assert!(
                contains_token(text, variable),
                "{doc_name} is missing backup env var {variable}"
            );
        }
        assert!(
            backup_script.contains(variable),
            "scripts/backup-db.sh does not implement {variable}"
        );
    }
    let web_var = "VITE_CLIENT_ERROR_ENDPOINT";
    for (doc_name, text) in [
        (".env.example", &env_example),
        ("README.md", &readme),
        ("docs/DEPLOY.md", &deploy),
        ("docs/API.md", &read(&root, "docs/API.md")),
        (
            "web/src/lib/clientErrors.ts",
            &read(&root, "web/src/lib/clientErrors.ts"),
        ),
    ] {
        assert!(
            contains_token(text, web_var),
            "{doc_name} is missing {web_var}"
        );
    }
}
