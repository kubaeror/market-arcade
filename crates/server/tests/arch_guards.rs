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
            "axum",
            "sqlx",
            "tokio",
        ],
    );
    assert_dependency_direction(
        "engine",
        &["persistence", "server", "importer", "axum", "sqlx", "tokio"],
    );
    // `engine` is a known persistence debt tracked for B4 and stays allowed.
    assert_dependency_direction("persistence", &["server", "importer", "axum"]);
    assert_dependency_direction("server", &["importer"]);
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
    let expected = expected_map(expected);
    let diffs = allowlist_diff(&actual, &expected);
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
    ("economy.rs", 5),
    ("exchange.rs", 14),
    ("exchange/shop.rs", 3),
    ("exchange/trade.rs", 5),
    ("games.rs", 18),
    ("hall_of_fame.rs", 1),
    ("inventory/list.rs", 2),
    ("inventory/tools.rs", 11),
    ("inventory/watchlist.rs", 5),
    ("items.rs", 11),
    ("league.rs", 5),
    ("lots.rs", 11),
    ("market/advanced.rs", 5),
    ("market/orders.rs", 4),
    ("market/read.rs", 7),
    ("market/read_list.rs", 1),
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
    ("screener.rs", 1),
    ("sim.rs", 6),
    ("test_helpers.rs", 1),
    ("trade_journal.rs", 4),
    ("vault/campaigns.rs", 3),
    ("vault/read.rs", 3),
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
    ("test_helpers.rs", 10),
    ("trade_journal.rs", 3),
    ("wanted.rs", 4),
];

#[test]
fn route_json_value_allowlist_is_frozen() {
    let sources = load_route_sources();
    assert_route_allowlist(
        &sources,
        ROUTE_JSON_VALUE_ALLOWLIST,
        &["Json<Value>", "Json<serde_json::Value>"],
        "untyped `Json<Value>`",
        "New untyped `Json<Value>` responses in routes are forbidden; use typed DTOs instead.",
    );
}
