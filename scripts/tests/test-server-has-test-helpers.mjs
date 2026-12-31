#!/usr/bin/env node
// Zero-dependency tests for scripts/ci/server-has-test-helpers.sh.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const HELPER = resolve(REPO_ROOT, "scripts/ci/server-has-test-helpers.sh");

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

function runHelper(manifestContent) {
  const dir = mkdtempSync(join(tmpdir(), "server-feature-"));
  try {
    const manifest = join(dir, "Cargo.toml");
    if (manifestContent !== null) writeFileSync(manifest, manifestContent, "utf8");
    const proc = spawnSync("bash", [HELPER, manifest], {
      encoding: "utf8",
      timeout: 10000,
    });
    return { status: proc.status, stdout: proc.stdout, stderr: proc.stderr };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("declared unquoted test-helpers feature exits 0", () => {
  const proc = runHelper(
    "[package]\nname = \"server\"\n\n[features]\ntest-helpers = [\"runtime/test-helpers\"]\n",
  );
  assert.equal(proc.status, 0, proc.stderr);
});

test("declared quoted test-helpers feature exits 0 with indentation/comments", () => {
  const proc = runHelper(
    "[features]\n  # comment\n  \"test-helpers\" = []\n\n[dependencies]\nanyhow = \"1\"\n",
  );
  assert.equal(proc.status, 0, proc.stderr);
});

test("manifest without test-helpers feature exits 1 (current 5-crate baseline)", () => {
  const proc = runHelper(
    "[package]\nname = \"server\"\n\n[dependencies]\ndomain = { path = \"../domain\" }\n",
  );
  assert.equal(proc.status, 1, proc.stderr);
  const featuresOnly = runHelper("[features]\ndefault = []\n");
  assert.equal(featuresOnly.status, 1, featuresOnly.stderr);
});

test("test-helpers outside [features] or only in comments is not a feature", () => {
  const dep = runHelper(
    "[dependencies]\ntest-helpers = \"1\"\n\n[features]\ndefault = []\n",
  );
  assert.equal(dep.status, 1, dep.stderr);
  const commented = runHelper(
    "[features]\n# test-helpers = []\ndefault = []\n",
  );
  assert.equal(commented.status, 1, commented.stderr);
  const quotedInDeps = runHelper(
    "[features]\ndefault = []\n\n[dependencies]\n\"test-helpers\" = \"1\"\n",
  );
  assert.equal(quotedInDeps.status, 1, quotedInDeps.stderr);
});

test("missing manifest exits 2 with diagnostic", () => {
  const proc = runHelper(null);
  assert.equal(proc.status, 2, proc.stderr);
  assert.match(proc.stderr, /manifest not found/);
});

function simulateServerTestCommand(manifestContent) {
  const dir = mkdtempSync(join(tmpdir(), "server-command-"));
  try {
    const manifest = join(dir, "Cargo.toml");
    writeFileSync(manifest, manifestContent, "utf8");
    const script = `
set -euo pipefail
cargo() { printf 'cargo'; printf ' %s' "$@"; printf '\\n'; }
server_features=()
if bash "$1" "$2"; then
  server_features=(--features test-helpers)
fi
cargo test --locked -p server "\${server_features[@]}" --test api_docs_inventory
`;
    const proc = spawnSync("bash", ["-c", script, "bash", HELPER, manifest], {
      encoding: "utf8",
      timeout: 10000,
    });
    return { status: proc.status, stdout: proc.stdout.trim(), stderr: proc.stderr };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("simulated cargo command omits test-helpers when absent and adds it when declared", () => {
  const absent = simulateServerTestCommand(
    "[package]\nname = \"server\"\n\n[dependencies]\nanyhow = \"1\"\n",
  );
  assert.equal(absent.status, 0, absent.stderr);
  assert.equal(
    absent.stdout,
    "cargo test --locked -p server --test api_docs_inventory",
  );

  const present = simulateServerTestCommand(
    "[features]\ntest-helpers = [\"runtime/test-helpers\"]\n",
  );
  assert.equal(present.status, 0, present.stderr);
  assert.equal(
    present.stdout,
    "cargo test --locked -p server --features test-helpers --test api_docs_inventory",
  );
});

test("CI workflows and Makefile guard every --features test-helpers usage", () => {
  const ci = readFileSync(resolve(REPO_ROOT, ".github/workflows/ci.yml"), "utf8");
  const makefile = readFileSync(resolve(REPO_ROOT, "Makefile"), "utf8");
  const usageRe = /--features(?:=|\s+)test-helpers/g;
  const guardRe = /server-has-test-helpers\.sh/g;
  const stripCommentLines = (text) =>
    text
      .split(/\r?\n/)
      .filter((line) => !line.trimStart().startsWith("#"))
      .join("\n");
  for (const [name, text] of [
    [".github/workflows/ci.yml", stripCommentLines(ci)],
    ["Makefile", stripCommentLines(makefile)],
  ]) {
    const usages = text.match(usageRe)?.length ?? 0;
    const guards = text.match(guardRe)?.length ?? 0;
    assert.ok(usages > 0, `${name} should invoke server tests with test-helpers`);
    assert.ok(guards > 0, `${name} must guard test-helpers with the feature check`);
    assert.equal(
      guards,
      usages,
      `${name}: every --features test-helpers must be paired with the feature guard`,
    );
  }
});

console.log(`\n${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
