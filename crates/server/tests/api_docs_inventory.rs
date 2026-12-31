//! Route-inventory documentation check: every Axum route registered in
//! `app.rs` / `routes/*.rs` must appear in the `docs/API.md` endpoint index
//! with its method, path and auth class.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

struct Route {
    method: String,
    path: String,
}

fn find_closing_paren(source: &str, open_index: usize) -> usize {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut index = open_index;
    while index < bytes.len() {
        match bytes[index] {
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return index;
                }
            }
            _ => {}
        }
        index += 1;
    }
    source.len()
}

fn extract_routes(source: &str, out: &mut Vec<Route>) {
    let mut cursor = 0usize;
    while let Some(relative) = source[cursor..].find(".route(") {
        let call_start = cursor + relative + ".route(".len();
        let call_end = find_closing_paren(source, call_start - 1);
        let call = &source[call_start..call_end];
        let Some(first_quote) = call.find('"') else {
            cursor = call_end;
            continue;
        };
        let rest = &call[first_quote + 1..];
        let Some(second_quote) = rest.find('"') else {
            cursor = call_end;
            continue;
        };
        let raw_path = &rest[..second_quote];
        let full_path = if raw_path.starts_with("/images") || raw_path.starts_with("/api") {
            raw_path.to_string()
        } else {
            format!("/api{raw_path}")
        };
        let methods_part = &rest[second_quote + 1..];
        let bytes = methods_part.as_bytes();
        let mut index = 0usize;
        while index < bytes.len() {
            let rest_slice = &methods_part[index..];
            let mut matched = None;
            for method in ["get", "post", "put", "delete", "patch"] {
                let needle = format!("{method}(");
                if rest_slice.starts_with(&needle) {
                    matched = Some((method, needle.len()));
                    break;
                }
            }
            if let Some((method, len)) = matched {
                out.push(Route {
                    method: method.to_uppercase(),
                    path: full_path.clone(),
                });
                index += len;
            } else {
                index += 1;
            }
        }
        cursor = call_end;
    }
}

fn collect_route_files(root: &Path) -> Vec<PathBuf> {
    let mut files = vec![root.join("crates/server/src/app.rs")];
    let mut route_files = Vec::new();
    collect_rs_files(&root.join("crates/server/src/routes"), &mut route_files);
    route_files.sort();
    files.extend(route_files);
    files
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("read dir {}: {err}", dir.display()))
        .map(|entry| entry.expect("directory entry").path())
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

#[test]
fn collect_route_files_recurses_into_nested_route_directories() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    let routes = root.join("crates/server/src/routes");
    fs::create_dir_all(routes.join("nested/deep")).expect("create nested routes dir");
    fs::create_dir_all(root.join("crates/server/src")).expect("create src dir");
    fs::write(root.join("crates/server/src/app.rs"), "// app").expect("write app.rs");
    fs::write(routes.join("top.rs"), "// top").expect("write top.rs");
    fs::write(routes.join("nested/deep.rs"), "// deep").expect("write deep.rs");
    fs::write(routes.join("nested/deep/inner.rs"), "// inner").expect("write inner.rs");
    fs::write(routes.join("nested/notes.txt"), "// not rust").expect("write non-rs file");

    let files = collect_route_files(root);
    let relative: Vec<String> = files
        .iter()
        .map(|path| {
            path.strip_prefix(root)
                .expect("path under temp root")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(
        relative,
        vec![
            "crates/server/src/app.rs",
            "crates/server/src/routes/nested/deep/inner.rs",
            "crates/server/src/routes/nested/deep.rs",
            "crates/server/src/routes/top.rs",
        ]
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn every_registered_route_is_documented_with_method_path_and_auth() {
    let root = repo_root();
    let mut routes = Vec::new();
    for file in collect_route_files(&root) {
        let source = fs::read_to_string(&file).expect("route source");
        extract_routes(&source, &mut routes);
    }
    assert!(
        routes.len() >= 180,
        "expected full route inventory, found {}",
        routes.len()
    );
    let docs = fs::read_to_string(root.join("docs/API.md")).expect("docs/API.md");
    let mut missing = Vec::new();
    let mut seen = BTreeSet::new();
    for route in &routes {
        let key = (route.method.clone(), route.path.clone());
        if !seen.insert(key) {
            continue;
        }
        let row_prefix = format!("| `{}` | `{}` |", route.method, route.path);
        if !docs.contains(&row_prefix) {
            missing.push(format!("{} {}", route.method, route.path));
        }
    }
    assert!(
        missing.is_empty(),
        "routes missing from docs/API.md endpoint index: {missing:?}"
    );
    // Core documentation sections required by the API completeness pass.
    for heading in [
        "## Route inventory index",
        "## Error code index",
        "### Idempotency, atomicity and optimistic concurrency",
        "## Server-Sent Events",
        "## Test helpers (non-production, `TEST_HELPERS=1`)",
    ] {
        assert!(
            docs.contains(heading),
            "docs/API.md missing section {heading}"
        );
    }
    for code in [
        "invalid_request",
        "vault_checkout_conflict",
        "quiet_cooling_off",
        "catching_up",
        "prediction_cap_exceeded",
        "ltv_exceeded",
        "unauthorized",
        "forbidden",
        "profile_not_found",
    ] {
        assert!(
            docs.contains(&format!("`{code}`")),
            "docs/API.md error index missing {code}"
        );
    }
    assert!(docs.contains("`catchup_progress`"));
    assert!(docs.contains("`offline_report`"));
    assert!(docs.contains("/api/test/fast-forward"));

    // Auth-column sanity: operator and TEST_HELPERS routes must carry their
    // documented auth class, and core public/session routes must match.
    let allowed_auth = [
        "public",
        "optional cookie",
        "session cookie",
        "Bearer operator",
        "TEST_HELPERS=1",
    ];
    let mut checked = 0usize;
    for line in docs.lines() {
        if !line.starts_with("| `") {
            continue;
        }
        let columns: Vec<&str> = line.split('|').map(str::trim).collect();
        if columns.len() < 6 {
            continue;
        }
        let method = columns[1].trim_matches('`');
        let path = columns[2].trim_matches('`');
        let auth = columns[3];
        assert!(
            allowed_auth.iter().any(|allowed| auth.contains(allowed)),
            "unrecognized auth class `{auth}` for {method} {path}"
        );
        checked += 1;
        if path.starts_with("/api/operator/") {
            assert!(
                auth.contains("Bearer operator"),
                "operator route {method} {path} must be Bearer operator, got `{auth}`"
            );
        }
        if path.starts_with("/api/test/") {
            assert!(
                auth.contains("TEST_HELPERS=1"),
                "test route {method} {path} must be TEST_HELPERS=1, got `{auth}`"
            );
        }
        let public_routes = [
            ("GET", "/api/health"),
            ("GET", "/api/bootstrap"),
            ("GET", "/api/world/status"),
            ("GET", "/api/profiles"),
        ];
        if public_routes.contains(&(method, path)) {
            assert_eq!(auth, "public", "{method} {path} should be public");
        }
        let public_post_routes = [("POST", "/api/session/select")];
        if public_post_routes.contains(&(method, path)) {
            assert_eq!(auth, "public", "{method} {path} should be public");
        }
        let session_routes = [
            ("POST", "/api/session/leave"),
            ("POST", "/api/session/heartbeat"),
            ("POST", "/api/codes/redeem"),
        ];
        if session_routes.contains(&(method, path)) {
            assert_eq!(
                auth, "session cookie",
                "{method} {path} should require session cookie"
            );
        }
    }
    assert!(
        checked >= 180,
        "route inventory table parsed too few rows: {checked}"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn games_docs_cover_routes_contracts_and_architecture_links() {
    let root = repo_root();
    let api = fs::read_to_string(root.join("docs/API.md")).expect("docs/API.md");
    let games_doc = fs::read_to_string(root.join("docs/GAMES.md")).expect("docs/GAMES.md");
    let architecture =
        fs::read_to_string(root.join("docs/ARCHITECTURE.md")).expect("docs/ARCHITECTURE.md");
    let readme = fs::read_to_string(root.join("README.md")).expect("README.md");
    let development =
        fs::read_to_string(root.join("docs/DEVELOPMENT.md")).expect("docs/DEVELOPMENT.md");

    // Every games route row is present with its documented auth class,
    // including both result-action routes and the PATCH preferences route.
    for (method, path, auth) in [
        ("GET", "/api/games/overview", "public"),
        ("GET", "/api/games/cases", "public"),
        ("GET", "/api/games/cases/{case_id}", "public"),
        ("POST", "/api/games/cases/{case_id}/open", "session cookie"),
        ("GET", "/api/games/history", "session cookie"),
        ("GET", "/api/games/stats", "session cookie"),
        ("GET", "/api/games/preferences", "session cookie"),
        ("PATCH", "/api/games/preferences", "session cookie"),
        ("GET", "/api/games/feed", "public"),
        ("GET", "/api/games/progression", "session cookie"),
        ("POST", "/api/games/progression/claim", "session cookie"),
        ("GET", "/api/games/leaderboards", "public"),
        (
            "POST",
            "/api/games/upgrader/targets",
            "public (optional session)",
        ),
        ("POST", "/api/games/upgrader/preview", "session cookie"),
        ("POST", "/api/games/upgrader/execute", "session cookie"),
        ("POST", "/api/games/battles/quote", "session cookie"),
        ("POST", "/api/games/battles", "session cookie"),
        (
            "POST",
            "/api/games/result-actions/sell-to-vault/preview",
            "session cookie",
        ),
        (
            "POST",
            "/api/games/result-actions/sell-to-vault",
            "session cookie",
        ),
    ] {
        let row = format!("| `{method}` | `{path}` | {auth} |");
        assert!(api.contains(&row), "docs/API.md missing games row {row}");
    }

    for needle in [
        "[`docs/GAMES.md`](GAMES.md)",
        "[`docs/ARCHITECTURE.md`](ARCHITECTURE.md#vault730-games-arcade)",
        "family=standard|seasonal|chance_1|chance_5|chance_10|coinflip_50_50|ultra_0_1",
        "season=<season id>",
        "available=true|false",
        "rarity=common|uncommon|rare|epic|legendary|mythic",
        "pool_type=knife_only|glove_only|sticker_only|agent_only|charm_only|weapon_only|mixed",
        "event_tag=world_event:<kind>|boom:<kind>",
        "sort=rarity|price|family|name|top_chance|season",
        "order=asc|desc",
        r#""target":{"kind":"pass_tier","tier":<u8>}"#,
        r#""target":{"kind":"mission","mission_id":"..."}"#,
        "game_result_action_failed",
        "item_code",
        "stack_id",
        "Unknown/foreign refs",
        "instance_not_found",
        "insufficient_items",
        "`(kind, item_id)` refs",
        "strictly `< threshold_cents`",
        "`valid: false`",
        "HTTP 200",
        "X-Idempotency-Key",
        "games.cases.open",
        "games.preferences.patch",
        "games.progression.claim",
        "games.upgrader.execute",
        "games.battles.execute",
        "games.result_actions.sell_to_vault",
        "absent",
        "explicit `null`",
        "422 invalid_request",
        "GAME_FEED_MIN_VALUE_CENTS = 500",
        "provably-fair",
        "FVM",
        "buyback",
        "legacy snapshot",
    ] {
        assert!(
            api.contains(needle),
            "docs/API.md missing games contract text `{needle}`"
        );
    }

    for needle in [
        "crates/engine/src/games/",
        "cached_expected_premiums_bps_exact",
        "expected_premium_cache_computes",
        "expected_premium_cache_len",
        "FloatTailWeights::DEFAULT",
        "validate_stored_game_refs",
        "validate_invariants",
        "GamesState::is_empty",
        "WORLD_SCHEMA_VERSION",
        "legacy snapshots",
        "games_case_open",
        "games_upgrade",
        "games_battle",
        "bot_charge_budget",
        "bot_roll_week",
        "attach_games_catalog_arc",
        "cleanup_profile",
        "prune_inactive_bot_stats",
        "games_unavailable",
        "X-Idempotency-Key",
    ] {
        assert!(
            architecture.contains(needle),
            "docs/ARCHITECTURE.md missing games architecture text `{needle}`"
        );
    }

    for needle in [
        "| Case rarity | Top chance (bps) |\n| --- | ---: |\n| `common` | 250 |",
        "pricebook_live_listing_median_price_cents",
        "GAME_FEED_MIN_VALUE_CENTS = 500",
        "POST /api/games/result-actions/sell-to-vault/preview",
        "strictly `< threshold_cents`",
        "games.cases.open",
        "games.preferences.patch",
        "games.progression.claim",
        "games.upgrader.execute",
        "games.battles.execute",
        "games.result_actions.sell_to_vault",
    ] {
        assert!(
            games_doc.contains(needle),
            "docs/GAMES.md missing `{needle}`"
        );
    }
    assert!(
        !api.contains("duplicate/unknown refs and authentication use existing error contracts"),
        "docs/API.md must keep the result-action error contract accurate"
    );
    assert!(
        readme.contains("`docs/GAMES.md` is generated documentation")
            && readme.contains("never read at runtime"),
        "README.md must scope games bootstrap optionality to data/games.json"
    );
    assert!(
        !development.contains("there is no scheduled/nightly workflow yet")
            && development.contains(".github/workflows/nightly.yml"),
        "docs/DEVELOPMENT.md must reflect the existing Nightly workflow"
    );
}
