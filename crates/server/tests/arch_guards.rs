//! Architecture guards freezing crate dependency directions, direct world
//! locks in routes, and untyped `Json<Value>` responses in routes.
//!
//! These tests scan repository files synchronously (no async runtime, no
//! network). Allowlists are exact per file: adding a new entry fails, and
//! reducing an existing count requires updating the allowlist down in the
//! same change.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_route_sources() -> BTreeMap<String, String> {
    let routes_root = repo_root().join("crates/server/src/routes");
    let mut sources = BTreeMap::new();
    collect_rs_files(&routes_root, &routes_root, &mut sources);
    assert!(
        !sources.is_empty(),
        "route source directory {} yielded no Rust files",
        routes_root.display()
    );
    sources
}

fn collect_rs_files(dir: &Path, base: &Path, out: &mut BTreeMap<String, String>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("read dir {}: {err}", dir.display()))
        .map(|entry| entry.expect("directory entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_rs_files(&path, base, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let relative = path
                .strip_prefix(base)
                .unwrap_or_else(|err| panic!("strip prefix {}: {err}", path.display()))
                .to_string_lossy()
                .replace('\\', "/");
            let source = fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            out.insert(relative, source);
        }
    }
}

const DEPENDENCY_SECTIONS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

fn first_toml_key(rest: &str) -> Option<String> {
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let key = if let Some(inner) = rest.strip_prefix('"') {
        &inner[..inner.find('"')?]
    } else if let Some(inner) = rest.strip_prefix('\'') {
        &inner[..inner.find('\'')?]
    } else {
        rest.split('.').next().unwrap_or(rest).trim()
    };
    (!key.is_empty()).then(|| key.to_string())
}

fn dependency_subtable_name(section: &str) -> Option<String> {
    for kind in DEPENDENCY_SECTIONS {
        let direct_prefix = format!("{kind}.");
        if let Some(rest) = section.strip_prefix(&direct_prefix) {
            return first_toml_key(rest);
        }
        let nested_marker = format!(".{kind}.");
        if let Some(index) = section.find(&nested_marker) {
            return first_toml_key(&section[index + nested_marker.len()..]);
        }
    }
    None
}

fn dependency_names(manifest: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut in_dependency_section = false;
    for raw_line in manifest.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let section = line[1..line.len() - 1].trim();
            in_dependency_section = DEPENDENCY_SECTIONS.contains(&section)
                || DEPENDENCY_SECTIONS
                    .iter()
                    .any(|kind| section.ends_with(&format!(".{kind}")));
            if !in_dependency_section && let Some(name) = dependency_subtable_name(section) {
                names.insert(name);
            }
            continue;
        }
        if !in_dependency_section {
            continue;
        }
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || key.starts_with('[') {
            continue;
        }
        let name = key
            .split('.')
            .next()
            .unwrap_or(key)
            .trim()
            .trim_matches('"');
        if !name.is_empty() {
            names.insert(name.to_string());
        }
    }
    names
}

fn normal_dependency_names(manifest: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut in_normal_section = false;
    for raw_line in manifest.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let section = line[1..line.len() - 1].trim();
            in_normal_section = section == "dependencies" || section.ends_with(".dependencies");
            if !in_normal_section {
                if let Some(rest) = section.strip_prefix("dependencies.")
                    && let Some(name) = first_toml_key(rest)
                {
                    names.insert(name);
                } else if let Some(index) = section.find(".dependencies.")
                    && let Some(name) = first_toml_key(&section[index + ".dependencies.".len()..])
                {
                    names.insert(name);
                }
            }
            continue;
        }
        if !in_normal_section {
            continue;
        }
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || key.starts_with('[') {
            continue;
        }
        let name = key
            .split('.')
            .next()
            .unwrap_or(key)
            .trim()
            .trim_matches('"');
        if !name.is_empty() {
            names.insert(name.to_string());
        }
    }
    names
}

fn check_forbidden_dependencies(manifest: &str, forbidden: &[&str]) -> Vec<String> {
    let names = dependency_names(manifest);
    forbidden
        .iter()
        .filter(|dependency| names.contains(**dependency))
        .map(|dependency| (*dependency).to_string())
        .collect()
}

fn assert_dependency_direction(crate_name: &str, forbidden: &[&str]) {
    let path = repo_root()
        .join("crates")
        .join(crate_name)
        .join("Cargo.toml");
    let manifest =
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let violations = check_forbidden_dependencies(&manifest, forbidden);
    assert!(
        violations.is_empty(),
        "{} violates crate dependency direction: forbidden dependency(ies): {}",
        path.display(),
        violations.join(", ")
    );
}

#[test]
fn crate_dependency_directions_are_enforced() {
    assert_dependency_direction(
        "domain",
        &[
            "engine",
            "persistence",
            "server",
            "importer",
            "harness",
            "axum",
            "sqlx",
            "tokio",
        ],
    );
    assert_dependency_direction(
        "engine",
        &[
            "persistence",
            "server",
            "importer",
            "harness",
            "axum",
            "sqlx",
            "tokio",
        ],
    );
    assert_dependency_direction(
        "persistence",
        &["engine", "domain", "server", "importer", "harness", "axum"],
    );
    assert_dependency_direction("server", &["importer", "harness"]);
    assert_dependency_direction(
        "runtime",
        &[
            "axum",
            "tower-http",
            "sqlx",
            "server",
            "importer",
            "harness",
        ],
    );
    assert_dependency_direction("importer", &["persistence", "harness"]);
    assert_dependency_direction(
        "harness",
        &["persistence", "importer", "server", "axum", "sqlx"],
    );
}

#[test]
fn importer_normal_dependencies_exclude_persistence_and_harness() {
    let path = repo_root().join("crates/importer/Cargo.toml");
    let manifest =
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let names = normal_dependency_names(&manifest);
    assert!(
        !names.contains("persistence"),
        "importer normal dependencies must not include `persistence`; got {names:?}"
    );
    assert!(
        !names.contains("harness"),
        "importer normal dependencies must not include `harness`; got {names:?}"
    );
}

#[test]
fn persistence_dependency_direction_catches_all_dependency_sections() {
    let manifest = r#"
[package]
name = "persistence"

[dependencies]
serde.workspace = true

[dev-dependencies]
engine = { path = "../engine" }

[build-dependencies]
domain = { path = "../domain" }

[target.'cfg(unix)'.dependencies]
engine = { path = "../engine" }

[target.'cfg(unix)'.dev-dependencies.serde]
version = "1"
"#;
    assert_eq!(
        check_forbidden_dependencies(manifest, &["engine", "domain"]),
        vec!["engine".to_string(), "domain".to_string()]
    );
}

#[test]
fn server_normal_dependencies_are_runtime_facade_only() {
    let path = repo_root().join("crates/server/Cargo.toml");
    let manifest =
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let names = normal_dependency_names(&manifest);
    assert!(
        names.contains("runtime"),
        "server normal dependencies must include `runtime`; got {names:?}"
    );
    assert!(
        !names.contains("persistence"),
        "server normal dependencies must not include `persistence`; got {names:?}"
    );
    assert!(
        !names.contains("sqlx"),
        "server normal dependencies must not include `sqlx`; got {names:?}"
    );
}

#[test]
fn dependency_parser_normal_only_excludes_dev_and_build_dependencies() {
    let manifest = r#"
[package]
name = "server"

[dependencies]
serde.workspace = true
runtime = { path = "../runtime" }

[dependencies.axum]
version = "0.8"

[dev-dependencies]
sqlx = { workspace = true }
persistence = { path = "../persistence" }

[dev-dependencies.tower]
version = "0.5"

[build-dependencies]
tokio = "1"

[target.'cfg(unix)'.dependencies]
tower-http = { workspace = true }

[target.'cfg(unix)'.dependencies.serde_json]
version = "1"

[target.'cfg(unix)'.dev-dependencies]
clap = { workspace = true }

[target.'cfg(unix)'.build-dependencies.cc]
version = "1"
"#;
    assert_eq!(
        normal_dependency_names(manifest),
        BTreeSet::from([
            "axum".to_string(),
            "runtime".to_string(),
            "serde".to_string(),
            "serde_json".to_string(),
            "tower-http".to_string(),
        ])
    );
    assert_eq!(
        check_forbidden_dependencies(manifest, &["persistence", "sqlx", "tokio"]),
        vec![
            "persistence".to_string(),
            "sqlx".to_string(),
            "tokio".to_string()
        ]
    );
}

#[test]
fn dependency_parser_detects_table_style_dependencies() {
    let manifest = r#"
[package]
name = "domain"

[dependencies.axum]
version = "0.8"
features = ["macros"]

[dev-dependencies.serde]
version = "1"

[target.'cfg(unix)'.build-dependencies.tokio.features]
version = "1"

[features]
default = []
"#;
    assert_eq!(
        dependency_names(manifest),
        BTreeSet::from(["axum".to_string(), "serde".to_string(), "tokio".to_string(),])
    );
    assert_eq!(
        check_forbidden_dependencies(manifest, &["axum", "tokio"]),
        vec!["axum".to_string(), "tokio".to_string()]
    );
}

#[test]
fn dependency_parser_detects_forbidden_dependency() {
    let manifest = r#"
[package]
name = "domain"

[dependencies]
serde.workspace = true

[dev-dependencies]
sqlx = { workspace = true }

[build-dependencies]
tokio = "1"
"#;
    assert_eq!(
        dependency_names(manifest),
        BTreeSet::from(["serde".to_string(), "sqlx".to_string(), "tokio".to_string(),])
    );
    assert_eq!(
        check_forbidden_dependencies(manifest, &["sqlx", "axum", "tokio"]),
        vec!["sqlx".to_string(), "tokio".to_string()]
    );
}

fn expected_map(entries: &[(&str, usize)]) -> BTreeMap<String, usize> {
    entries
        .iter()
        .map(|(path, count)| ((*path).to_string(), *count))
        .collect()
}

fn count_occurrences(
    sources: &BTreeMap<String, String>,
    needles: &[&str],
) -> BTreeMap<String, usize> {
    sources
        .iter()
        .filter_map(|(path, source)| {
            let count: usize = needles
                .iter()
                .map(|needle| source.matches(needle).count())
                .sum();
            (count > 0).then(|| (path.clone(), count))
        })
        .collect()
}

fn compact_whitespace(source: &str) -> String {
    source.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn count_occurrences_ignoring_whitespace(
    sources: &BTreeMap<String, String>,
    needles: &[&str],
) -> BTreeMap<String, usize> {
    let needles: Vec<String> = needles
        .iter()
        .map(|needle| compact_whitespace(needle))
        .collect();
    sources
        .iter()
        .filter_map(|(path, source)| {
            let compact = compact_whitespace(source);
            let count: usize = needles
                .iter()
                .map(|needle| compact.matches(needle).count())
                .sum();
            (count > 0).then(|| (path.clone(), count))
        })
        .collect()
}

fn allowlist_diff(
    actual: &BTreeMap<String, usize>,
    expected: &BTreeMap<String, usize>,
) -> Vec<String> {
    let mut diffs = Vec::new();
    for (path, expected_count) in expected {
        match actual.get(path) {
            None => diffs.push(format!(
                "removed {path}: expected {expected_count}, found 0 (update allowlist down)"
            )),
            Some(actual_count) if actual_count < expected_count => diffs.push(format!(
                "reduced {path}: expected {expected_count}, found {actual_count} (update allowlist down)"
            )),
            Some(actual_count) if actual_count > expected_count => diffs.push(format!(
                "added in {path}: expected {expected_count}, found {actual_count}"
            )),
            Some(_) => {}
        }
    }
    for (path, actual_count) in actual {
        if !expected.contains_key(path) {
            diffs.push(format!(
                "new file/count {path}: expected 0, found {actual_count}"
            ));
        }
    }
    diffs.sort();
    diffs
}

fn assert_route_allowlist(
    sources: &BTreeMap<String, String>,
    expected: &[(&str, usize)],
    needles: &[&str],
    label: &str,
    hint: &str,
) {
    let actual = count_occurrences(sources, needles);
    assert_route_allowlist_counts(&actual, expected, label, hint);
}

fn assert_route_allowlist_ignoring_whitespace(
    sources: &BTreeMap<String, String>,
    expected: &[(&str, usize)],
    needles: &[&str],
    label: &str,
    hint: &str,
) {
    let actual = count_occurrences_ignoring_whitespace(sources, needles);
    assert_route_allowlist_counts(&actual, expected, label, hint);
}

fn assert_route_allowlist_counts(
    actual: &BTreeMap<String, usize>,
    expected: &[(&str, usize)],
    label: &str,
    hint: &str,
) {
    let expected = expected_map(expected);
    let diffs = allowlist_diff(actual, &expected);
    assert!(
        diffs.is_empty(),
        "{label} allowlist changed:\n{}\n{}",
        diffs.join("\n"),
        hint
    );
}

#[test]
fn allowlist_comparison_detects_additions_reductions_and_new_files() {
    let expected = expected_map(&[("a.rs", 2)]);
    let increased = BTreeMap::from([("a.rs".to_string(), 3), ("b.rs".to_string(), 1)]);
    let diffs = allowlist_diff(&increased, &expected);
    assert!(diffs.iter().any(|diff| diff.contains("added in a.rs")));
    assert!(
        diffs
            .iter()
            .any(|diff| diff.contains("new file/count b.rs"))
    );

    let reduced = BTreeMap::from([("a.rs".to_string(), 1)]);
    let diffs = allowlist_diff(&reduced, &expected);
    assert!(diffs.iter().any(|diff| diff.contains("reduced a.rs")));

    let removed = BTreeMap::new();
    let diffs = allowlist_diff(&removed, &expected);
    assert!(diffs.iter().any(|diff| diff.contains("removed a.rs")));
}

#[test]
fn occurrence_counter_counts_both_json_variants_and_world_locks() {
    let sources = BTreeMap::from([
        (
            "route.rs".to_string(),
            "let world = state.world.lock().await;\nlet x = self.app.world.lock().await;\n"
                .to_string(),
        ),
        (
            "json.rs".to_string(),
            "Json<Value>, Json<serde_json::Value>, ApiJson<Value>\n".to_string(),
        ),
    ]);
    assert_eq!(
        count_occurrences(&sources, &[".world.lock()"]),
        BTreeMap::from([("route.rs".to_string(), 2)])
    );
    // The route allowlist intentionally counts `ApiJson<Value>` too because
    // `Json<Value>` is a literal substring of it (frozen at 87 occurrences).
    assert_eq!(
        count_occurrences(&sources, &["Json<Value>", "Json<serde_json::Value>"]),
        BTreeMap::from([("json.rs".to_string(), 3)])
    );
}

const ROUTE_WORLD_LOCK_ALLOWLIST: &[(&str, usize)] = &[
    ("actors.rs", 2),
    ("analyst.rs", 2),
    ("armory.rs", 8),
    ("auto_buy.rs", 5),
    ("booms.rs", 1),
    ("calendar.rs", 1),
    ("catalog.rs", 1),
    ("collections.rs", 2),
    ("contacts.rs", 4),
    ("credit.rs", 13),
    ("directory.rs", 3),
    ("economy/ledger.rs", 2),
    ("economy/metrics.rs", 1),
    ("economy/summary.rs", 1),
    ("economy/trace.rs", 1),
    ("exchange.rs", 14),
    ("exchange/shop.rs", 3),
    ("exchange/trade.rs", 5),
    ("games/battle.rs", 2),
    ("games/catalog.rs", 6),
    ("games/progression.rs", 5),
    ("games/result_actions.rs", 2),
    ("games/upgrader.rs", 3),
    ("hall_of_fame/query.rs", 1),
    ("inventory/list.rs", 2),
    ("inventory/tools.rs", 11),
    ("inventory/watchlist.rs", 5),
    ("items.rs", 11),
    ("league.rs", 5),
    ("lots.rs", 11),
    ("market/advanced.rs", 5),
    ("market/orders.rs", 4),
    ("market/read/facets.rs", 2),
    ("market/read/item.rs", 4),
    ("market/read/list.rs", 1),
    ("market/read/movers.rs", 1),
    ("market/rfq.rs", 7),
    ("market/stream.rs", 4),
    ("market/tape.rs", 1),
    ("market_data.rs", 1),
    ("metrics.rs", 1),
    ("narratives.rs", 2),
    ("news.rs", 6),
    ("office.rs", 5),
    ("operator.rs", 3),
    ("portfolio.rs", 1),
    ("predictions.rs", 6),
    ("profile_preferences.rs", 2),
    ("profiles.rs", 2),
    ("quests.rs", 10),
    ("quiet.rs", 8),
    ("realism.rs", 3),
    ("rivals.rs", 9),
    ("screener/handler.rs", 1),
    ("sim.rs", 6),
    ("test_helpers/status.rs", 1),
    ("trade_journal.rs", 4),
    ("vault/campaigns.rs", 3),
    ("vault/read/detail.rs", 1),
    ("vault/read/intake.rs", 1),
    ("vault/read/list.rs", 1),
    ("vault/trade.rs", 4),
    ("wanted.rs", 7),
    ("world.rs", 6),
];

#[test]
fn route_world_lock_allowlist_is_frozen() {
    let sources = load_route_sources();
    assert_route_allowlist(
        &sources,
        ROUTE_WORLD_LOCK_ALLOWLIST,
        &[".world.lock()"],
        "direct `state.world.lock()`",
        "New direct world locks in routes are forbidden; route them through the runtime/query service instead.",
    );
}

const ROUTE_JSON_VALUE_ALLOWLIST: &[(&str, usize)] = &[
    ("analyst.rs", 1),
    ("armory.rs", 3),
    ("calendar.rs", 1),
    ("contacts.rs", 2),
    ("credit.rs", 11),
    ("exchange.rs", 6),
    ("exchange/trade.rs", 3),
    ("league.rs", 2),
    ("lots.rs", 2),
    ("news.rs", 4),
    ("office.rs", 5),
    ("predictions.rs", 6),
    ("quests.rs", 2),
    ("quiet.rs", 7),
    ("rivals.rs", 9),
    ("scenario.rs", 2),
    ("sim.rs", 4),
    ("test_helpers/funds.rs", 3),
    ("test_helpers/state.rs", 6),
    ("test_helpers/status.rs", 1),
    ("trade_journal.rs", 3),
    ("wanted.rs", 4),
];

#[test]
fn route_json_value_allowlist_is_frozen() {
    let sources = load_route_sources();
    assert_route_allowlist_ignoring_whitespace(
        &sources,
        ROUTE_JSON_VALUE_ALLOWLIST,
        &["Json<Value>", "Json<serde_json::Value>"],
        "untyped `Json<Value>`",
        "New untyped `Json<Value>` responses in routes are forbidden; use typed DTOs instead.",
    );
}

fn load_crate_sources(crate_name: &str) -> BTreeMap<String, String> {
    let src_root = repo_root().join("crates").join(crate_name).join("src");
    let mut sources = BTreeMap::new();
    collect_rs_files(&src_root, &src_root, &mut sources);
    assert!(
        !sources.is_empty(),
        "crate source directory {} yielded no Rust files",
        src_root.display()
    );
    sources
}

#[test]
fn route_query_btreemap_maps_are_forbidden() {
    let sources = load_route_sources();
    let occurrences =
        count_occurrences_ignoring_whitespace(&sources, &["Query<BTreeMap<String, String>>"]);
    assert!(
        occurrences.is_empty(),
        "untyped `Query<BTreeMap<String, String>>` maps are forbidden; introduce typed query DTOs instead: {occurrences:?}"
    );
}

#[test]
fn whitespace_normalized_route_guards_detect_spaced_variants() {
    let sources = BTreeMap::from([
        (
            "query.rs".to_string(),
            "fn handler(Query< BTreeMap<String , String > >) {}\n".to_string(),
        ),
        (
            "query_newline.rs".to_string(),
            "fn handler(\n    Query<\n        BTreeMap< String,\n            String >\n    >,\n) {}\n"
                .to_string(),
        ),
        (
            "json.rs".to_string(),
            "fn raw() -> Json< Value > { todo!() }\nfn api() -> ApiJson< serde_json :: Value > { todo!() }\n"
                .to_string(),
        ),
    ]);
    assert_eq!(
        count_occurrences_ignoring_whitespace(&sources, &["Query<BTreeMap<String, String>>"],),
        BTreeMap::from([
            ("query.rs".to_string(), 1),
            ("query_newline.rs".to_string(), 1),
        ])
    );
    assert_eq!(
        count_occurrences_ignoring_whitespace(
            &sources,
            &["Json<Value>", "Json<serde_json::Value>"],
        ),
        BTreeMap::from([("json.rs".to_string(), 2)])
    );
}

const SERVER_DIRECT_SQLX_ALLOWLIST: &[(&str, usize)] = &[];

#[test]
fn server_direct_sqlx_and_persistence_sqlx_allowlist_is_frozen() {
    let sources = load_crate_sources("server");
    assert_route_allowlist(
        &sources,
        SERVER_DIRECT_SQLX_ALLOWLIST,
        &["sqlx::"],
        "direct `sqlx::` in server",
        "New direct sqlx usage in server is forbidden; route persistence through the store abstraction.",
    );
    let persistence_sqlx = count_occurrences(&sources, &["persistence::sqlx"]);
    assert!(
        persistence_sqlx.is_empty(),
        "server must not import the `persistence::sqlx` re-export: {persistence_sqlx:?}"
    );
}

const FORBIDDEN_PURE_TOKENS: &[&str] = &[
    "std::fs",
    "std::net",
    "std::process",
    "std::time::Instant",
    "std::time::SystemTime",
    "Instant::",
    "SystemTime::",
];

fn mask_byte(byte: u8) -> u8 {
    if byte == b'\n' || byte == b'\r' {
        byte
    } else {
        b' '
    }
}

fn raw_string_start(bytes: &[u8], index: usize) -> Option<(usize, usize)> {
    let identifier_byte = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let previous_is_ident = index > 0 && identifier_byte(bytes[index - 1]);
    if previous_is_ident {
        return None;
    }
    let mut cursor = index;
    if matches!(bytes.get(cursor), Some(b'b' | b'c')) {
        if cursor > 0 && identifier_byte(bytes[cursor - 1]) {
            return None;
        }
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'r') {
        return None;
    }
    cursor += 1;
    let mut hashes = 0;
    while bytes.get(cursor) == Some(&b'#') {
        hashes += 1;
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'"') {
        return None;
    }
    Some((cursor - index + 1, hashes))
}

fn char_literal_end(source: &str, bytes: &[u8], index: usize) -> Option<usize> {
    let len = bytes.len();
    let mut cursor = index + 1;
    if cursor >= len {
        return None;
    }
    if bytes[cursor] == b'\\' {
        cursor += 1;
        while cursor < len && bytes[cursor] != b'\'' && bytes[cursor] != b'\n' {
            cursor += 1;
        }
        return (bytes.get(cursor) == Some(&b'\'')).then_some(cursor + 1);
    }
    let ch = source.get(cursor..)?.chars().next()?;
    let end = cursor + ch.len_utf8();
    (bytes.get(end) == Some(&b'\'')).then_some(end + 1)
}

fn mask_comments_and_literals(source: &str) -> String {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut index = 0;
    while index < len {
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            while index < len && bytes[index] != b'\n' {
                out.push(mask_byte(bytes[index]));
                index += 1;
            }
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
            let mut depth = 1_usize;
            out.push(b' ');
            out.push(b' ');
            index += 2;
            while index < len && depth > 0 {
                if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
                    depth += 1;
                    out.push(b' ');
                    out.push(b' ');
                    index += 2;
                } else if bytes[index] == b'*' && bytes.get(index + 1) == Some(&b'/') {
                    depth -= 1;
                    out.push(b' ');
                    out.push(b' ');
                    index += 2;
                } else {
                    out.push(mask_byte(bytes[index]));
                    index += 1;
                }
            }
            continue;
        }
        if let Some((prefix_len, hashes)) = raw_string_start(bytes, index) {
            let start = index;
            let mut cursor = index + prefix_len;
            while cursor < len {
                if bytes[cursor] == b'"' {
                    let mut matched = 0_usize;
                    while matched < hashes && bytes.get(cursor + 1 + matched) == Some(&b'#') {
                        matched += 1;
                    }
                    if matched == hashes {
                        cursor += 1 + hashes;
                        break;
                    }
                }
                cursor += 1;
            }
            for byte in &bytes[start..cursor] {
                out.push(mask_byte(*byte));
            }
            index = cursor;
            continue;
        }
        if bytes[index] == b'"' {
            out.push(b' ');
            index += 1;
            while index < len {
                if bytes[index] == b'\\' {
                    out.push(b' ');
                    index += 1;
                    if index < len {
                        out.push(mask_byte(bytes[index]));
                        index += 1;
                    }
                    continue;
                }
                if bytes[index] == b'"' {
                    out.push(b' ');
                    index += 1;
                    break;
                }
                out.push(mask_byte(bytes[index]));
                index += 1;
            }
            continue;
        }
        if bytes[index] == b'\''
            && let Some(end) = char_literal_end(source, bytes, index)
        {
            for byte in &bytes[index..end] {
                out.push(mask_byte(*byte));
            }
            index = end;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).expect("masked source remains valid UTF-8")
}

fn matching_bracket_end(bytes: &[u8], open_index: usize) -> usize {
    let mut depth = 0_usize;
    for (offset, byte) in bytes[open_index..].iter().enumerate() {
        match byte {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return open_index + offset + 1;
                }
            }
            _ => {}
        }
    }
    panic!("unterminated attribute in source");
}

fn is_cfg_test_attribute(attribute: &str) -> bool {
    let compact: String = attribute.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact == "#[cfg(test)]"
}

fn skip_rust_item(source: &str, start: usize) -> usize {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut index = start;
    while index < len && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    let ident_byte = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    if source[index..].starts_with("pub")
        && !bytes.get(index + 3).is_some_and(|byte| ident_byte(*byte))
    {
        index += 3;
        if bytes.get(index) == Some(&b'(') {
            let mut depth = 0_usize;
            while index < len {
                match bytes[index] {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        index += 1;
                        if depth == 0 {
                            break;
                        }
                        continue;
                    }
                    _ => {}
                }
                index += 1;
            }
        }
        while index < len && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
    }
    let keyword_start = index;
    while index < len && ident_byte(bytes[index]) {
        index += 1;
    }
    let keyword = &source[keyword_start..index];
    let item_like = matches!(
        keyword,
        "fn" | "mod"
            | "struct"
            | "enum"
            | "impl"
            | "trait"
            | "union"
            | "use"
            | "const"
            | "static"
            | "type"
            | "extern"
            | "macro_rules"
            | "async"
            | "unsafe"
            | "auto"
    );
    let mut paren = 0_i32;
    let mut bracket = 0_i32;
    let mut brace = 0_i32;
    let mut angle = 0_i32;
    let mut cursor = keyword_start;
    while cursor < len {
        let byte = bytes[cursor];
        match byte {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'[' => bracket += 1,
            b']' => bracket -= 1,
            b'<' if !item_like => angle += 1,
            b'>' if !item_like && angle > 0 => angle -= 1,
            b'{' => brace += 1,
            b'}' => {
                if brace == 0 {
                    return cursor;
                }
                brace -= 1;
                if brace == 0 && paren == 0 && bracket == 0 {
                    return cursor + 1;
                }
            }
            b';' if paren == 0 && bracket == 0 && brace == 0 => return cursor + 1,
            b',' if !item_like && paren == 0 && bracket == 0 && brace == 0 && angle == 0 => {
                return cursor + 1;
            }
            _ => {}
        }
        cursor += 1;
    }
    cursor
}

fn strip_cfg_test_items(source: &str) -> String {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(source.len());
    let mut index = 0;
    while index < len {
        if bytes[index] == b'#' && bytes.get(index + 1) == Some(&b'[') {
            let attribute_end = matching_bracket_end(bytes, index + 1);
            if is_cfg_test_attribute(&source[index..attribute_end]) {
                let mut cursor = attribute_end;
                loop {
                    while cursor < len && bytes[cursor].is_ascii_whitespace() {
                        cursor += 1;
                    }
                    if bytes.get(cursor) == Some(&b'#') && bytes.get(cursor + 1) == Some(&b'[') {
                        cursor = matching_bracket_end(bytes, cursor + 1);
                    } else {
                        break;
                    }
                }
                while cursor < len && bytes[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                index = skip_rust_item(source, cursor).max(cursor);
                continue;
            }
            out.push_str(&source[index..attribute_end]);
            index = attribute_end;
            continue;
        }
        let ch = source[index..]
            .chars()
            .next()
            .expect("index is on a character boundary");
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

fn production_source_without_tests(source: &str) -> String {
    let masked = mask_comments_and_literals(source);
    strip_cfg_test_items(&masked)
}

/// Sibling `tests.rs` / `tests/*.rs` modules are compiled only under
/// `#[cfg(test)]` from their parent module and are not production code.
fn is_test_only_module_path(path: &str) -> bool {
    path == "tests.rs"
        || path.ends_with("/tests.rs")
        || path.starts_with("tests/")
        || path.contains("/tests/")
}

#[test]
fn test_only_module_path_matches_exact_test_boundaries() {
    for path in ["tests.rs", "sub/tests.rs", "tests/x.rs", "foo/tests/bar.rs"] {
        assert!(
            is_test_only_module_path(path),
            "expected test-only module path: {path}"
        );
    }
    for path in [
        "contest.rs",
        "foo/contest.rs",
        "tests_support.rs",
        "foo/tests_support.rs",
        "tests_utils/foo.rs",
        "tests.rs.bak",
    ] {
        assert!(
            !is_test_only_module_path(path),
            "near-miss path must stay production: {path}"
        );
    }
}

fn forbidden_pure_token_counts(
    sources: &BTreeMap<String, String>,
) -> BTreeMap<String, BTreeMap<String, usize>> {
    let mut violations = BTreeMap::new();
    for (path, source) in sources {
        if is_test_only_module_path(path) {
            continue;
        }
        let production = production_source_without_tests(source);
        let mut counts = BTreeMap::new();
        for token in FORBIDDEN_PURE_TOKENS {
            let count = production.matches(token).count();
            if count > 0 {
                counts.insert((*token).to_string(), count);
            }
        }
        if !counts.is_empty() {
            violations.insert(path.clone(), counts);
        }
    }
    violations
}

fn load_pure_crate_sources() -> BTreeMap<String, String> {
    let mut sources = BTreeMap::new();
    for crate_name in ["domain", "engine"] {
        for (path, source) in load_crate_sources(crate_name) {
            sources.insert(format!("crates/{crate_name}/src/{path}"), source);
        }
    }
    sources
}

#[test]
fn domain_and_engine_production_code_has_no_io_or_wall_clock() {
    let sources = load_pure_crate_sources();
    let violations = forbidden_pure_token_counts(&sources);
    assert!(
        violations.is_empty(),
        "domain/engine production code must not use I/O or wall clock:\n{violations:#?}"
    );
}

#[test]
fn purity_scan_ignores_external_test_modules_but_checks_production_sources() {
    let sources = BTreeMap::from([
        (
            "crates/engine/src/foo/tests.rs".to_string(),
            "fn fixture() { let _ = std::fs::read_to_string(\"x\"); let _ = SystemTime::now(); }\n"
                .to_string(),
        ),
        (
            "crates/engine/src/foo/prod.rs".to_string(),
            "fn prod() { let _ = std::fs::read_to_string(\"x\"); let _ = SystemTime::now(); }\n"
                .to_string(),
        ),
        (
            "crates/engine/src/foo/inline.rs".to_string(),
            "#[cfg(test)]\nmod tests { fn t() { let _ = std::fs::read_to_string(\"x\"); let _ = SystemTime::now(); } }\n"
                .to_string(),
        ),
    ]);
    let violations = forbidden_pure_token_counts(&sources);
    assert!(
        violations.contains_key("crates/engine/src/foo/prod.rs"),
        "production source tokens must still be reported: {violations:#?}"
    );
    assert!(
        !violations.contains_key("crates/engine/src/foo/tests.rs"),
        "external tests.rs module must be ignored: {violations:#?}"
    );
    assert!(
        !violations.contains_key("crates/engine/src/foo/inline.rs"),
        "inline #[cfg(test)] module must remain stripped: {violations:#?}"
    );
}

#[test]
fn snapshot_codec_is_pure_and_dependency_direction_is_enforced() {
    assert_dependency_direction(
        "snapshot-codec",
        &[
            "domain",
            "engine",
            "persistence",
            "sqlx",
            "tokio",
            "axum",
            "tower-http",
            "server",
            "importer",
            "harness",
        ],
    );
    let mut sources = BTreeMap::new();
    for (path, source) in load_crate_sources("snapshot-codec") {
        sources.insert(format!("crates/snapshot-codec/src/{path}"), source);
    }
    let violations = forbidden_pure_token_counts(&sources);
    assert!(
        violations.is_empty(),
        "snapshot-codec production code must not use I/O or wall clock:\n{violations:#?}"
    );
}

#[test]
fn cfg_test_stripper_ignores_test_module_io() {
    let source = r#"
pub fn production() -> u64 {
    1
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_file() {
        let _ = std::fs::read_to_string("fixture");
        let _ = std::time::SystemTime::now();
    }
}
"#;
    let stripped = production_source_without_tests(source);
    assert!(!stripped.contains("std::fs"));
    assert!(!stripped.contains("SystemTime"));
    assert!(stripped.contains("pub fn production"));
}

#[test]
fn cfg_test_stripper_detects_production_after_test_fn() {
    let source = r#"
#[cfg(test)]
fn test_helper() {
    let _ = std::fs::read_to_string("fixture");
}

#[allow(dead_code)]
pub fn production() {
    let _ = std::process::id();
}
"#;
    let stripped = production_source_without_tests(source);
    assert!(!stripped.contains("test_helper"));
    assert!(!stripped.contains("std::fs"));
    assert_eq!(stripped.matches("std::process").count(), 1);
    assert!(stripped.contains("pub fn production"));
}

#[test]
fn test_helpers_module_and_merge_are_feature_gated() {
    let routes_mod = fs::read_to_string(repo_root().join("crates/server/src/routes/mod.rs"))
        .expect("read routes/mod.rs");
    let routes_lines: Vec<&str> = routes_mod.lines().map(str::trim).collect();
    let mod_index = routes_lines
        .iter()
        .position(|line| *line == "pub mod test_helpers;")
        .expect("routes/mod.rs must declare `pub mod test_helpers;`");
    assert!(
        mod_index > 0 && routes_lines[mod_index - 1] == "#[cfg(feature = \"test-helpers\")]",
        "routes::test_helpers must be immediately preceded by `#[cfg(feature = \"test-helpers\")]`"
    );

    let app_source =
        fs::read_to_string(repo_root().join("crates/server/src/app.rs")).expect("read app.rs");
    let app_lines: Vec<&str> = app_source.lines().map(str::trim).collect();
    let merge_index = app_lines
        .iter()
        .position(|line| line.contains("routes::test_helpers::router()"))
        .expect("app.rs must merge routes::test_helpers::router()");
    assert!(
        merge_index > 0 && app_lines[merge_index - 1] == "let api = if state.test_helpers {",
        "app.rs test_helpers merge must be inside `if state.test_helpers`"
    );
    assert!(
        merge_index > 1 && app_lines[merge_index - 2] == "#[cfg(feature = \"test-helpers\")]",
        "app.rs test_helpers merge must be immediately preceded by `#[cfg(feature = \"test-helpers\")]`"
    );
}

#[test]
fn runtime_module_is_axum_error_dto_free() {
    let runtime_root = repo_root().join("crates/runtime/src");
    let mut sources = BTreeMap::new();
    collect_rs_files(&runtime_root, &runtime_root, &mut sources);
    assert!(
        !sources.is_empty(),
        "runtime source directory {} yielded no Rust files",
        runtime_root.display()
    );
    let needles = [
        "axum::",
        "sqlx::",
        "tower_http",
        "ApiError",
        "StatusCode",
        "PgPool",
        "crate::dto",
        "crate::session",
        "crate::views",
        "crate::bootstrap",
        "crate::state",
        "server::",
    ];
    let violations = count_occurrences(&sources, &needles);
    assert!(
        violations.is_empty(),
        "runtime crate must stay transport-neutral:\n{violations:#?}"
    );
}

#[test]
fn server_production_sources_have_no_direct_persistence_imports() {
    let sources = load_crate_sources("server");
    let mut violations = BTreeMap::new();
    for (path, source) in &sources {
        if is_test_only_module_path(path) {
            continue;
        }
        let production = production_source_without_tests(source);
        let count = production.matches("persistence::").count();
        if count > 0 {
            violations.insert(path.clone(), count);
        }
    }
    assert!(
        violations.is_empty(),
        "server production code must route persistence through the runtime facade:\n{violations:#?}"
    );
}

fn count_standalone_identifier(source: &str, identifier: &str) -> usize {
    let bytes = source.as_bytes();
    let is_ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut count = 0_usize;
    let mut offset = 0_usize;
    while let Some(found) = source[offset..].find(identifier) {
        let start = offset + found;
        let end = start + identifier.len();
        let before_ok = start == 0 || !is_ident(bytes[start - 1]);
        let after_ok = end == bytes.len() || !is_ident(bytes[end]);
        if before_ok && after_ok {
            count += 1;
        }
        offset = end;
    }
    count
}

#[test]
fn persistence_production_is_world_free() {
    let sources = load_crate_sources("persistence");
    let mut violations = BTreeMap::new();
    for (path, source) in &sources {
        let production = production_source_without_tests(source);
        let mut counts = BTreeMap::new();
        let engine_world = production.matches("engine::world").count();
        if engine_world > 0 {
            counts.insert("engine::world".to_string(), engine_world);
        }
        for token in ["World", "WorldDelta"] {
            let count = count_standalone_identifier(&production, token);
            if count > 0 {
                counts.insert(token.to_string(), count);
            }
        }
        if !counts.is_empty() {
            violations.insert(path.clone(), counts);
        }
    }
    assert!(
        violations.is_empty(),
        "persistence production code must stay engine-state-free (World/WorldDelta/engine::world):\n{violations:#?}"
    );
}

#[test]
fn persistence_production_has_no_engine_or_domain_references() {
    let sources = load_crate_sources("persistence");
    let mut violations = BTreeMap::new();
    for (path, source) in &sources {
        let production = production_source_without_tests(source);
        let mut counts = BTreeMap::new();
        for token in ["engine::", "domain::"] {
            let count = production.matches(token).count();
            if count > 0 {
                counts.insert(token.to_string(), count);
            }
        }
        if !counts.is_empty() {
            violations.insert(path.clone(), counts);
        }
    }
    assert!(
        violations.is_empty(),
        "persistence production code must not reference engine/domain crates:\n{violations:#?}"
    );
}

#[test]
fn persistence_integration_tests_have_no_engine_or_domain_references() {
    let tests_root = repo_root().join("crates/persistence/tests");
    let mut sources = BTreeMap::new();
    collect_rs_files(&tests_root, &tests_root, &mut sources);
    assert!(
        !sources.is_empty(),
        "persistence tests directory {} yielded no Rust files",
        tests_root.display()
    );
    let mut violations = BTreeMap::new();
    for (path, source) in &sources {
        let masked = mask_comments_and_literals(source);
        let mut counts = BTreeMap::new();
        for token in ["engine::", "domain::"] {
            let count = masked.matches(token).count();
            if count > 0 {
                counts.insert(token.to_string(), count);
            }
        }
        if !counts.is_empty() {
            violations.insert(path.clone(), counts);
        }
    }
    assert!(
        violations.is_empty(),
        "persistence tests must not reference engine/domain crates:\n{violations:#?}"
    );
}

#[test]
fn persistence_lib_does_not_reexport_sqlx() {
    let lib_path = repo_root().join("crates/persistence/src/lib.rs");
    let source = fs::read_to_string(&lib_path).expect("read persistence lib.rs");
    let masked = mask_comments_and_literals(&source);
    assert!(
        !masked.contains("pub use sqlx"),
        "persistence/src/lib.rs must not re-export sqlx"
    );
}

#[test]
fn no_workspace_crate_imports_persistence_sqlx() {
    let crates_root = repo_root().join("crates");
    let mut sources = BTreeMap::new();
    collect_rs_files(&crates_root, &crates_root, &mut sources);
    assert!(
        !sources.is_empty(),
        "crates directory {} yielded no Rust files",
        crates_root.display()
    );
    let mut violations = BTreeMap::new();
    for (path, source) in &sources {
        let masked = mask_comments_and_literals(source);
        let count = masked.matches("persistence::sqlx").count();
        if count > 0 {
            violations.insert(path.clone(), count);
        }
    }
    assert!(
        violations.is_empty(),
        "workspace crates must not import persistence::sqlx:\n{violations:#?}"
    );
}

#[test]
fn cfg_test_stripper_handles_attributes_fields_and_functions() {
    let source = r"
#[derive(Debug)]
pub struct State {
    pub kept: u32,
    #[cfg(test)]
    pub test_only: std::fs::File,
    pub after_field: u32,
}

#[cfg(test)]
#[allow(dead_code)]
fn test_only() {
    let _ = std::net::Ipv4Addr::LOCALHOST;
}

#[allow(dead_code)]
pub fn after_function() {
    let _ = std::process::id();
}
";
    let stripped = production_source_without_tests(source);
    assert!(!stripped.contains("std::fs"));
    assert!(!stripped.contains("std::net"));
    assert!(stripped.contains("pub after_field"));
    assert!(stripped.contains("pub fn after_function"));
    assert_eq!(stripped.matches("std::process").count(), 1);
    // Ordinary attributes must remain attached to production code.
    assert!(stripped.contains("#[derive(Debug)]"));
    assert!(stripped.contains("#[allow(dead_code)]"));
}
