#!/usr/bin/env node
// Zero-dependency tests for scripts/ci/changed-suites.mjs.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  ALL_FLAGS,
  CRATE_CLOSURES,
  OUTPUT_BOOL_KEYS,
  classify,
  parseWorkspaceMembers,
  resolveWorkspaceMembers,
} from "../ci/changed-suites.mjs";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const CLI_SCRIPT = resolve(REPO_ROOT, "scripts/ci/changed-suites.mjs");

const CURRENT_MEMBERS = resolveWorkspaceMembers(REPO_ROOT).slice().sort();
const CURRENT_SORTED = CURRENT_MEMBERS.join(" ");
const FUTURE_MEMBERS = [
  "domain",
  "engine",
  "snapshot-codec",
  "persistence",
  "runtime",
  "server",
  "importer",
  "harness",
];
const FUTURE_SORTED = FUTURE_MEMBERS.slice().sort().join(" ");

const classifyFuture = (files, extra = {}) =>
  classify(files, { workspaceMembers: FUTURE_MEMBERS, ...extra });

const pkgs = (result) => (result.rust_packages ? result.rust_packages.split(" ") : []);

function assertFull(result, expectedPackages) {
  assert.equal(result.full, true, "expected full=true");
  for (const key of ALL_FLAGS) {
    assert.equal(result[key], true, `expected ${key}=true on full fallback`);
  }
  assert.equal(result.rust_packages, expectedPackages, "full rust_packages");
}

function assertFlags(result, trueKeys = [], falseKeys = []) {
  for (const key of trueKeys) {
    assert.equal(result[key], true, `expected ${key}=true`);
  }
  for (const key of falseKeys) {
    assert.equal(result[key], false, `expected ${key}=false`);
  }
}

function assertOnlyFlags(result, trueKeys) {
  const trueSet = new Set(trueKeys);
  for (const key of ALL_FLAGS) {
    if (trueSet.has(key)) {
      assert.equal(result[key], true, `expected ${key}=true`);
    } else {
      assert.equal(result[key], false, `expected ${key}=false (only ${trueKeys.join(",")})`);
    }
  }
}

let passed = 0;
let failed = 0;

function test(name, fn) {
  try {
    fn();
    console.log(`PASS ${name}`);
    passed++;
  } catch (err) {
    console.error(`FAIL ${name}`);
    console.error(err?.stack ?? String(err));
    failed++;
  }
}

function runCli(args, envOverrides = {}) {
  const env = {
    ...process.env,
    GITHUB_STEP_SUMMARY: "",
    EVENT_NAME: "",
    PR_BASE_SHA: "",
    PUSH_BEFORE: "",
    MERGE_BASE_SHA: "",
    MERGE_HEAD_SHA: "",
    HEAD_SHA: "",
    DISPATCH_MODE: "",
    ...envOverrides,
  };
  return spawnSync(process.execPath, [CLI_SCRIPT, ...args], {
    encoding: "utf8",
    cwd: tmpdir(),
    env,
    timeout: 30000,
  });
}

function parseKeyValues(stdout) {
  const lines = stdout.split("\n").filter((line) => line.length > 0);
  const result = {};
  for (const line of lines) {
    const match = /^([A-Za-z0-9_]+)=(.*)$/.exec(line);
    assert.ok(match, `stdout line is not KEY=value: ${JSON.stringify(line)}`);
    assert.ok(!(match[1] in result), `duplicate output key ${match[1]}`);
    result[match[1]] = match[2];
  }
  return result;
}

function parseJson(stdout) {
  const trimmed = stdout.trim();
  assert.ok(trimmed.startsWith("{") && trimmed.endsWith("}"));
  return JSON.parse(trimmed);
}

const ALL_OUTPUT_KEYS = new Set([...OUTPUT_BOOL_KEYS, "rust_packages"]);

// ---------------------------------------------------------------------------
// Pure classify(): categories
// ---------------------------------------------------------------------------

test("empty file list falls back to full", () => {
  const result = classifyFuture([]);
  assertFull(result, FUTURE_SORTED);
  assert.deepEqual(result.unclassified, []);
});

test("docs light stays docs-only", () => {
  const result = classifyFuture(["docs/TESTING.md"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["docs"]);
  assert.equal(result.rust_packages, "");
});

test("docs/API.md triggers only docs + docs_api_guard", () => {
  const result = classifyFuture(["docs/API.md"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["docs", "docs_api_guard"]);
  assert.equal(result.rust_packages, "");
});

for (const path of [
  "docs/GAMES.md",
  "docs/CATALOG.md",
  "README.md",
  "docs/ARCHITECTURE.md",
  "docs/DEVELOPMENT.md",
]) {
  test(`guarded generated doc ${path} triggers docs_generated_guard`, () => {
    const result = classifyFuture([path]);
    assert.equal(result.full, false);
    assertOnlyFlags(result, ["docs", "docs_generated_guard"]);
    assert.equal(result.rust_packages, "");
  });
}

test("other root markdown and docs/** markdown are docs light", () => {
  const result = classifyFuture(["CHANGELOG.md", "docs/superpowers/specs/x.md"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["docs"]);
});

test("web/README.md is docs light, not web", () => {
  const result = classifyFuture(["web/README.md"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["docs"]);
  assert.equal(result.rust_packages, "");
});

test("crates/domain/README.md follows crate rule, not docs-only", () => {
  const result = classifyFuture(["crates/domain/README.md"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, [
    "rust_lint",
    "rust_engine",
    "rust_data",
    "postgres",
    "e2e",
    "replay",
    "image_api",
  ]);
  assert.equal(result.rust_packages, FUTURE_SORTED);
});

test("domain src closure and flags", () => {
  const result = classifyFuture(["crates/domain/src/lib.rs"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, [
    "rust_lint",
    "rust_engine",
    "rust_data",
    "postgres",
    "e2e",
    "replay",
    "image_api",
  ]);
  assert.equal(result.rust_packages, FUTURE_SORTED);
});

test("engine src closure includes snapshot-codec when present", () => {
  const result = classifyFuture(["crates/engine/src/lib.rs"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, [
    "rust_lint",
    "rust_engine",
    "rust_data",
    "postgres",
    "e2e",
    "replay",
    "image_api",
  ]);
  assert.equal(
    result.rust_packages,
    ["engine", "harness", "importer", "persistence", "runtime", "server", "snapshot-codec"].join(" "),
  );
});

test("engine closure filtered to current workspace crates", () => {
  const result = classifyFuture(["crates/engine/src/lib.rs"]);
  assert.deepEqual(
    pkgs(result).filter((p) => CURRENT_MEMBERS.includes(p)),
    ["engine", "harness", "importer", "persistence", "runtime", "server", "snapshot-codec"],
  );
});

test("snapshot-codec src sets engine/replay/postgres/e2e but not rust_data", () => {
  const result = classifyFuture(["crates/snapshot-codec/src/lib.rs"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, [
    "rust_lint",
    "rust_engine",
    "postgres",
    "e2e",
    "replay",
    "image_api",
  ]);
  assert.equal(
    result.rust_packages,
    ["engine", "harness", "importer", "persistence", "runtime", "server", "snapshot-codec"].join(" "),
  );
});

test("persistence src closure excludes engine/domain/snapshot and no replay/rust_data", () => {
  const result = classifyFuture(["crates/persistence/src/lib.rs"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_lint", "postgres", "e2e", "image_api"]);
  assert.equal(result.rust_packages, "importer persistence runtime server");
});

test("persistence migrations also postgres (same closure)", () => {
  const result = classifyFuture(["crates/persistence/migrations/001_init.sql"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_lint", "postgres", "e2e", "image_api"]);
  assert.equal(result.rust_packages, "importer persistence runtime server");
});

test("runtime src closure is runtime+server", () => {
  const result = classifyFuture(["crates/runtime/src/lib.rs"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_lint", "postgres", "e2e", "image_api"]);
  assert.equal(result.rust_packages, "runtime server");
});

test("server src closure is server only without rust_data/replay/rust_engine", () => {
  const result = classifyFuture(["crates/server/src/app.rs"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_lint", "postgres", "e2e", "image_api"]);
  assert.equal(result.rust_packages, "server");
});

test("crates/server/README.md follows server rule", () => {
  const result = classifyFuture(["crates/server/README.md"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_lint", "postgres", "e2e", "image_api"]);
  assert.equal(result.rust_packages, "server");
});

test("importer src closure is importer only without postgres/e2e/replay", () => {
  const result = classifyFuture(["crates/importer/src/main.rs"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_lint", "rust_data", "image_api"]);
  assert.equal(result.rust_packages, "importer");
});

test("harness src closure is harness only and runs rust_data", () => {
  const result = classifyFuture(["crates/harness/src/lib.rs"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_lint", "rust_data", "image_api"]);
  assert.equal(result.rust_packages, "harness");
});

test("crate manifests trigger same closure plus audit_rust", () => {
  const serverManifest = classifyFuture(["crates/server/Cargo.toml"]);
  assert.equal(serverManifest.full, false);
  assertOnlyFlags(serverManifest, [
    "rust_lint",
    "postgres",
    "e2e",
    "image_api",
    "audit_rust",
  ]);
  assert.equal(serverManifest.rust_packages, "server");

  const domainManifest = classifyFuture(["crates/domain/Cargo.toml"]);
  assert.equal(domainManifest.full, false);
  assertOnlyFlags(domainManifest, [
    "rust_lint",
    "rust_engine",
    "rust_data",
    "postgres",
    "e2e",
    "replay",
    "image_api",
    "audit_rust",
  ]);
  assert.equal(domainManifest.rust_packages, FUTURE_SORTED);
});

test("unknown crate source and manifest fall back to full + unclassified", () => {
  const src = classifyFuture(["crates/newcrate/src/lib.rs"]);
  assertFull(src, FUTURE_SORTED);
  assert.deepEqual(src.unclassified, ["crates/newcrate/src/lib.rs"]);

  const manifest = classifyFuture(["crates/newcrate/Cargo.toml"]);
  assertFull(manifest, FUTURE_SORTED);
  assert.deepEqual(manifest.unclassified, ["crates/newcrate/Cargo.toml"]);
});

test("root Cargo.toml and Cargo.lock trigger full + audit_rust", () => {
  for (const path of ["Cargo.toml", "Cargo.lock"]) {
    const result = classifyFuture([path]);
    assertFull(result, FUTURE_SORTED);
    assert.equal(result.audit_rust, true);
    assert.deepEqual(result.unclassified, []);
  }
});

test("cargo audit and toolchain/lint configs", () => {
  const audit = classifyFuture([".cargo/audit.toml"]);
  assert.equal(audit.full, false);
  assertOnlyFlags(audit, ["rust_lint", "audit_rust"]);
  assert.equal(audit.rust_packages, "");

  for (const path of ["rust-toolchain", "rust-toolchain.toml", "rustfmt.toml", "clippy.toml"]) {
    const result = classifyFuture([path]);
    assert.equal(result.full, false, `${path} should not be full`);
    assertOnlyFlags(result, ["rust_lint", "audit_rust"]);
    assert.equal(result.rust_packages, "");
  }
});

test("other .cargo/** paths fail safe to full", () => {
  const result = classifyFuture([".cargo/config.toml"]);
  assertFull(result, FUTURE_SORTED);
  assert.deepEqual(result.unclassified, [".cargo/config.toml"]);
});

test("data payload files trigger data/engine/e2e/image_api without web/postgres/audit", () => {
  for (const path of [
    "data/catalog.json",
    "data/games.json",
    "data/pricebook.json",
    "data/content/content.json",
  ]) {
    const result = classifyFuture([path]);
    assert.equal(result.full, false, `${path} should not be full`);
    assertOnlyFlags(result, ["rust_engine", "rust_data", "e2e", "image_api"]);
    assert.equal(result.rust_packages, "domain engine importer server");
    assert.equal(result.rust_lint, false);
  }
});

test("data/images/** only triggers rust_data + image_api", () => {
  const result = classifyFuture(["data/images/foo.png"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_data", "image_api"]);
  assert.equal(result.rust_packages, "");
});

test("data/images/README.md follows data/images rule, not docs", () => {
  const result = classifyFuture(["data/images/README.md"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_data", "image_api"]);
});

test("unknown data path falls back to full + unclassified", () => {
  const result = classifyFuture(["data/other/file.bin"]);
  assertFull(result, FUTURE_SORTED);
  assert.deepEqual(result.unclassified, ["data/other/file.bin"]);
});

test("testdata/** selects all workspace packages + rust_engine + postgres only", () => {
  const result = classifyFuture(["testdata/fixtures/state.json"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["rust_engine", "postgres"]);
  assert.equal(result.rust_packages, FUTURE_SORTED);
});

test("scripts ops and replay script", () => {
  const ops = classifyFuture(["scripts/dev-up.sh"]);
  assert.equal(ops.full, false);
  assertOnlyFlags(ops, ["ops"]);
  assert.equal(ops.rust_packages, "");

  const tests = classifyFuture(["scripts/tests/test-sim-analytics.mjs"]);
  assert.equal(tests.full, false);
  assertOnlyFlags(tests, ["ops"]);

  const replay = classifyFuture(["scripts/compare_replay_fingerprints.sh"]);
  assert.equal(replay.full, false);
  assertOnlyFlags(replay, ["ops", "replay"]);
});

test("scripts/ci/** triggers full", () => {
  for (const path of [
    "scripts/ci/changed-suites.mjs",
    "scripts/ci/check-workflow-pins.mjs",
  ]) {
    const result = classifyFuture([path]);
    assertFull(result, FUTURE_SORTED);
    assert.deepEqual(result.unclassified, []);
  }
});

test(".github/** triggers full", () => {
  for (const path of [
    ".github/workflows/ci.yml",
    ".github/dependabot.yml",
    ".github/actions/local/action.yml",
  ]) {
    const result = classifyFuture([path]);
    assertFull(result, FUTURE_SORTED);
    assert.deepEqual(result.unclassified, []);
  }
});

test("web/e2e/start-api.sh couples server + web + e2e without image_web", () => {
  const result = classifyFuture(["web/e2e/start-api.sh"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["web", "e2e"]);
  assert.equal(result.rust_packages, "server");
});

test("other web/e2e/** triggers web+e2e without image_web", () => {
  const result = classifyFuture(["web/e2e/01-profile.spec.ts"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["web", "e2e"]);
  assert.equal(result.rust_packages, "");
});

test("web/Dockerfile triggers image_web + compose without web/e2e", () => {
  const result = classifyFuture(["web/Dockerfile"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["compose", "image_web"]);
  assert.equal(result.rust_packages, "");
});

test("generic web/** triggers web/e2e/image_web", () => {
  for (const path of [
    "web/src/App.tsx",
    "web/src/foo.md",
    "web/public/icon.svg",
    "web/index.html",
    "web/vite.config.ts",
    "web/tsconfig.app.json",
    "web/.oxlintrc.json",
    "web/playwright.config.ts",
    "web/scripts/check-bundle-size.mjs",
  ]) {
    const result = classifyFuture([path]);
    assert.equal(result.full, false, `${path} should not be full`);
    assertOnlyFlags(result, ["web", "e2e", "image_web"]);
    assert.equal(result.rust_packages, "");
  }
});

test("web/package.json and lockfile also trigger audit_web", () => {
  for (const path of ["web/package.json", "web/package-lock.json"]) {
    const result = classifyFuture([path]);
    assert.equal(result.full, false);
    assertOnlyFlags(result, ["web", "e2e", "image_web", "audit_web"]);
  }
});

test("compose / Caddyfile / Dockerfile / db paths", () => {
  const compose = classifyFuture(["compose.yaml"]);
  assertOnlyFlags(compose, ["compose"]);

  const coolify = classifyFuture(["compose.coolify.yaml"]);
  assertOnlyFlags(coolify, ["compose"]);

  const caddy = classifyFuture(["Caddyfile"]);
  assertOnlyFlags(caddy, ["compose", "image_web"]);

  const dockerfile = classifyFuture(["Dockerfile"]);
  assertOnlyFlags(dockerfile, ["compose", "image_api"]);

  const db = classifyFuture(["db/init.sql"]);
  assertOnlyFlags(db, ["compose", "image_db", "postgres"]);
  assert.equal(db.rust_packages, "");
});

test(".dockerignore triggers compose + all image flags", () => {
  const result = classifyFuture([".dockerignore"]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["compose", "image_api", "image_web", "image_db"]);
  assert.equal(result.rust_packages, "");
});

test("meta files have no suite flags and are not full", () => {
  const result = classifyFuture([
    "Makefile",
    ".env.example",
    ".gitignore",
    ".devcontainer/devcontainer.json",
  ]);
  assert.equal(result.full, false);
  assertOnlyFlags(result, []);
  assert.equal(result.rust_packages, "");
  assert.deepEqual(result.unclassified, []);
});

test("forcedFull overrides any file list", () => {
  const result = classifyFuture(["docs/TESTING.md"], { forcedFull: true });
  assertFull(result, FUTURE_SORTED);
});

test("unknown path falls back to full + unclassified", () => {
  const result = classifyFuture(["unknown/file.txt"]);
  assertFull(result, FUTURE_SORTED);
  assert.deepEqual(result.unclassified, ["unknown/file.txt"]);
});

test("invalid paths (absolute, .. traversal) fail safe", () => {
  for (const path of ["/etc/passwd", "../secret.txt", "docs/../web/src/App.tsx"]) {
    const result = classifyFuture([path]);
    assertFull(result, FUTURE_SORTED);
    assert.ok(result.unclassified.includes(path), `unclassified should include ${path}`);
  }
});

test("windows backslash paths are normalized to /", () => {
  const server = classifyFuture(["crates\\server\\src\\lib.rs"]);
  assert.equal(server.full, false);
  assertOnlyFlags(server, ["rust_lint", "postgres", "e2e", "image_api"]);
  assert.equal(server.rust_packages, "server");

  const docs = classifyFuture(["docs\\TESTING.md"]);
  assert.equal(docs.full, false);
  assertOnlyFlags(docs, ["docs"]);
});

test("full result packages always filtered to actual workspace members", () => {
  const result = classifyFuture(["Cargo.lock"]);
  assert.deepEqual(pkgs(result), FUTURE_MEMBERS.slice().sort());
  const current = classify(["Cargo.lock"]);
  assertFull(current, CURRENT_SORTED);
  assert.deepEqual(pkgs(current), CURRENT_MEMBERS);
});

// ---------------------------------------------------------------------------
// CLI contract
// ---------------------------------------------------------------------------

test("CLI --files ... --json emits single JSON object", () => {
  const proc = runCli(["--files", "docs/TESTING.md", "--json"]);
  assert.equal(proc.status, 0, proc.stderr);
  const result = parseJson(proc.stdout);
  assert.equal(result.full, false);
  assert.equal(result.docs, true);
  assert.equal(result.rust_packages, "");
  assert.deepEqual(result.unclassified, []);
  assert.ok(proc.stderr.includes("changed-suites:"), "stderr should carry diagnostics");
});

test("CLI KEY=value output has exactly the required keys and order-safe lines", () => {
  const proc = runCli([
    "--files",
    "docs/API.md,web/src/App.tsx,crates/server/src/lib.rs,Cargo.lock",
  ]);
  assert.equal(proc.status, 0, proc.stderr);
  const values = parseKeyValues(proc.stdout);
  assert.deepEqual(new Set(Object.keys(values)), ALL_OUTPUT_KEYS);
  assert.equal(values.full, "true");
  assert.equal(values.docs, "true");
  assert.equal(values.web, "true");
  assert.equal(values.rust_packages, CURRENT_SORTED);
  for (const key of ALL_FLAGS) {
    assert.equal(values[key], "true", `full fallback should set ${key}=true`);
  }
});

test("CLI accepts repeated --files and comma/newline lists", () => {
  const repeated = runCli([
    "--files",
    "docs/TESTING.md",
    "--files",
    "web/README.md",
    "--json",
  ]);
  assert.equal(repeated.status, 0, repeated.stderr);
  const repeatedResult = parseJson(repeated.stdout);
  assert.equal(repeatedResult.full, false);
  assertOnlyFlags(repeatedResult, ["docs"]);

  const multiline = runCli(["--files", "docs/TESTING.md\nweb/src/App.tsx", "--json"]);
  assert.equal(multiline.status, 0, multiline.stderr);
  const multilineResult = parseJson(multiline.stdout);
  assert.equal(multilineResult.full, false);
  assertOnlyFlags(multilineResult, ["docs", "web", "e2e", "image_web"]);
});

test("CLI unknown path warns UNCLASSIFIED and fails safe with exit 0", () => {
  const proc = runCli(["--files", "unknown/file.txt", "--json"]);
  assert.equal(proc.status, 0, proc.stderr);
  const result = parseJson(proc.stdout);
  assertFull(result, CURRENT_SORTED);
  assert.ok(result.unclassified.includes("unknown/file.txt"));
  assert.ok(proc.stderr.includes("UNCLASSIFIED: unknown/file.txt"));
});

test("CLI missing base/head in pull_request mode yields full + exit 0", () => {
  const proc = runCli(["--json"], { EVENT_NAME: "pull_request" });
  assert.equal(proc.status, 0, proc.stderr);
  const result = parseJson(proc.stdout);
  assertFull(result, CURRENT_SORTED);
  assert.ok(/base\/head|falling back/i.test(proc.stderr));
});

test("CLI push with all-zero base yields full + exit 0", () => {
  const proc = runCli(["--json"], {
    EVENT_NAME: "push",
    PUSH_BEFORE: "0".repeat(40),
    HEAD_SHA: "deadbeef",
  });
  assert.equal(proc.status, 0, proc.stderr);
  const result = parseJson(proc.stdout);
  assertFull(result, CURRENT_SORTED);
  assert.ok(proc.stderr.includes("all-zero"));
});

test("CLI workflow_dispatch always yields full", () => {
  const proc = runCli(["--json"], {
    EVENT_NAME: "workflow_dispatch",
    PR_BASE_SHA: "abc123",
    HEAD_SHA: "def456",
  });
  assert.equal(proc.status, 0, proc.stderr);
  const result = parseJson(proc.stdout);
  assertFull(result, CURRENT_SORTED);
  assert.ok(proc.stderr.includes("workflow_dispatch"));
});

test("CLI unknown event and merge_group without shas yield full", () => {
  const unknown = runCli(["--json"], { EVENT_NAME: "deployment" });
  assert.equal(unknown.status, 0, unknown.stderr);
  assertFull(parseJson(unknown.stdout), CURRENT_SORTED);

  const mergeGroup = runCli(["--json"], { EVENT_NAME: "merge_group" });
  assert.equal(mergeGroup.status, 0, mergeGroup.stderr);
  assertFull(parseJson(mergeGroup.stdout), CURRENT_SORTED);
});

test("CLI --files wins over event/git detection", () => {
  const proc = runCli(["--files", "docs/TESTING.md", "--json"], {
    EVENT_NAME: "push",
    PUSH_BEFORE: "0".repeat(40),
    HEAD_SHA: "deadbeef",
  });
  assert.equal(proc.status, 0, proc.stderr);
  const result = parseJson(proc.stdout);
  assert.equal(result.full, false);
  assertOnlyFlags(result, ["docs"]);
});

test("CLI git mode with valid shas and empty diff falls back to full", () => {
  const head = spawnSync("git", ["rev-parse", "HEAD"], {
    cwd: REPO_ROOT,
    encoding: "utf8",
  });
  assert.equal(head.status, 0, head.stderr);
  const sha = head.stdout.trim();
  const proc = runCli(["--json"], {
    EVENT_NAME: "pull_request",
    PR_BASE_SHA: sha,
    HEAD_SHA: sha,
  });
  assert.equal(proc.status, 0, proc.stderr);
  const result = parseJson(proc.stdout);
  assertFull(result, CURRENT_SORTED);
  assert.ok(proc.stderr.includes("empty"));
});

test("CLI missing Cargo.toml outputs fail-safe full and exits 1", () => {
  const dir = mkdtempSync(join(tmpdir(), "changed-suites-"));
  try {
    const proc = runCli([
      "--root",
      dir,
      "--files",
      "docs/TESTING.md",
      "--json",
    ]);
    assert.equal(proc.status, 1, proc.stderr);
    const result = parseJson(proc.stdout);
    assertFull(result, "");
    assert.ok(proc.stderr.includes("Cargo.toml"));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------
// Repository meta coverage
// ---------------------------------------------------------------------------

test("parseWorkspaceMembers handles multiline/comment members", () => {
  const parsed = parseWorkspaceMembers(`
[workspace]
resolver = "3"
members = [
  "crates/alpha", # first
  'crates/beta/',
]
`);
  assert.deepEqual(parsed, ["alpha", "beta"]);
});

test("real Cargo.toml workspace members are all mapped with valid closures", () => {
  const cargoText = readFileSync(resolve(REPO_ROOT, "Cargo.toml"), "utf8");
  const actual = parseWorkspaceMembers(cargoText);
  const actualSet = new Set(actual);
  assert.ok(actual.length > 0);

  // Independent expected full dependency closures (brief/plan §3.2).
  const expectedFull = {
    domain: [
      "domain",
      "engine",
      "snapshot-codec",
      "persistence",
      "runtime",
      "server",
      "importer",
      "harness",
    ],
    engine: [
      "engine",
      "persistence",
      "runtime",
      "server",
      "importer",
      "snapshot-codec",
      "harness",
    ],
    "snapshot-codec": [
      "snapshot-codec",
      "engine",
      "persistence",
      "runtime",
      "server",
      "importer",
      "harness",
    ],
    persistence: ["persistence", "runtime", "server", "importer"],
    runtime: ["runtime", "server"],
    server: ["server"],
    importer: ["importer"],
    harness: ["harness"],
  };

  for (const member of actual) {
    assert.ok(
      Object.hasOwn(CRATE_CLOSURES, member),
      `workspace member ${member} has no mapping entry in CRATE_CLOSURES`,
    );
    assert.ok(
      CRATE_CLOSURES[member].includes(member),
      `closure for ${member} must include itself`,
    );
  }

  for (const [crate, expectedClosure] of Object.entries(expectedFull)) {
    assert.ok(Object.hasOwn(CRATE_CLOSURES, crate), `${crate} should be mapped`);
    const got = CRATE_CLOSURES[crate].filter((name) => actualSet.has(name)).sort();
    const expected = expectedClosure.filter((name) => actualSet.has(name)).sort();
    assert.deepEqual(got, expected, `filtered closure mismatch for ${crate}`);
  }

  // Future config entries are present even if not current members yet.
  for (const crate of ["snapshot-codec", "runtime"]) {
    assert.ok(Object.hasOwn(CRATE_CLOSURES, crate), `${crate} future config missing`);
    assert.ok(CRATE_CLOSURES[crate].includes(crate), `${crate} closure must include itself`);
  }

  const full = classify(["Cargo.lock"]);
  assertFull(full, actual.slice().sort().join(" "));
});

test("default classify reads workspace members from repo root Cargo.toml", () => {
  const docs = classify(["docs/TESTING.md"]);
  assert.equal(docs.full, false);
  assertOnlyFlags(docs, ["docs"]);

  const full = classify(["Cargo.toml"]);
  assertFull(full, CURRENT_SORTED);
});

console.log(`\n${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
