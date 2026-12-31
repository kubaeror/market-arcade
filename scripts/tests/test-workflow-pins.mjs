#!/usr/bin/env node
// Zero-dependency tests for scripts/ci/check-workflow-pins.mjs.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const CHECKER_SCRIPT = resolve(REPO_ROOT, "scripts/ci/check-workflow-pins.mjs");

const CHECKOUT_SHA = "3d3c42e5aac5ba805825da76410c181273ba90b1";
const SETUP_NODE_SHA = "8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce";
const RUST_TOOLCHAIN_SHA = "e3de266d830a87de7ef0d2a8fd0427848d6e58f1";
const PG_DIGEST =
  "8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5";
const RUST_DOCKER_DIGEST =
  "4cd829461bd5c4d511c32e269da9cb8929223b666519d8004e35fc8d1d771ab7";

const DEFAULT_WORKFLOW = `name: CI

on:
  pull_request:

permissions:
  contents: read

jobs:
  build:
    name: Build
    runs-on: ubuntu-latest
    timeout-minutes: 10
    services:
      postgres:
        image: postgres:18-alpine@sha256:${PG_DIGEST}
    steps:
      - uses: actions/checkout@${CHECKOUT_SHA}
      - uses: actions/setup-node@${SETUP_NODE_SHA}
        with:
          node-version: 26
      - uses: dtolnay/rust-toolchain@${RUST_TOOLCHAIN_SHA}
        with:
          toolchain: 1.98.1
`;

const DEFAULT_FILES = {
  ".github/workflows/ci.yml": DEFAULT_WORKFLOW,
  ".github/dependabot.yml": `version: 2

updates:
  - package-ecosystem: cargo
    directory: "/"
    schedule:
      interval: weekly
`,
  "db/Dockerfile": `FROM postgres:18-alpine@sha256:${PG_DIGEST} AS runtime\n`,
  Dockerfile: `FROM rust:1.98.1-slim@sha256:${RUST_DOCKER_DIGEST} AS build\n`,
  "Cargo.toml": `[workspace]\nresolver = "3"\n\n[workspace.package]\nrust-version = "1.98"\n`,
  "docs/DEPENDENCIES.md": `# Dependencies

| Action | Pinned commit |
| --- | --- |
| \`actions/checkout\` | \`${CHECKOUT_SHA}\` |
| \`actions/setup-node\` | \`${SETUP_NODE_SHA}\` |
| \`dtolnay/rust-toolchain\` | \`${RUST_TOOLCHAIN_SHA}\` |
`,
};

const NODE_PIN_BLOCK = `        with:\n          node-version: 26\n`;
const TOOLCHAIN_PIN_BLOCK = `        with:\n          toolchain: 1.98.1\n`;

function makeFixture(overrides = {}) {
  const dir = mkdtempSync(join(tmpdir(), "workflow-pins-"));
  const files = { ...DEFAULT_FILES, ...overrides };
  for (const [rel, content] of Object.entries(files)) {
    if (content === null || content === undefined) continue;
    const abs = join(dir, rel);
    mkdirSync(dirname(abs), { recursive: true });
    writeFileSync(abs, content, "utf8");
  }
  return dir;
}

function parseViolations(stdout) {
  return stdout
    .split("\n")
    .filter((line) => line.length > 0)
    .map((line) => {
      const match = /^([^:]+):(\d+): \[([^\]]+)\] (.*)$/.exec(line);
      assert.ok(match, `violation line has unexpected format: ${JSON.stringify(line)}`);
      return {
        file: match[1],
        line: Number(match[2]),
        rule: match[3],
        message: match[4],
      };
    });
}

function withCheck(overrides, fn) {
  const dir = makeFixture(overrides);
  try {
    const proc = spawnSync(process.execPath, [CHECKER_SCRIPT, "--root", dir], {
      encoding: "utf8",
      timeout: 30000,
    });
    const violations = parseViolations(proc.stdout);
    fn({ dir, status: proc.status, stdout: proc.stdout, stderr: proc.stderr, violations });
  } finally {
    rmSync(dir, { recursive: true, force: true });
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

function expectRule(violations, rule, extra = {}) {
  assert.ok(
    violations.some(
      (v) =>
        v.rule === rule &&
        (extra.file === undefined || v.file === extra.file) &&
        (extra.fileIncludes === undefined || v.file.includes(extra.fileIncludes)),
    ),
    `expected rule ${rule}; got: ${JSON.stringify(violations, null, 2)}`,
  );
}

function appendJob(workflow, jobYaml) {
  return `${workflow.trimEnd()}\n${jobYaml}\n`;
}

// ---------------------------------------------------------------------------
// Fixture tests
// ---------------------------------------------------------------------------

test("valid fixture passes cleanly", () => {
  withCheck({}, ({ status, stdout, stderr, violations }) => {
    assert.equal(status, 0, stdout + stderr);
    assert.equal(violations.length, 0);
    assert.equal(stdout.trim(), "");
    assert.ok(stderr.includes("clean"));
  });
});

test("comments, quoted values and local action do not cause false positives", () => {
  const workflow = `# uses: actions/cache@v4 is only a comment
# pull_request_target must not trigger inside comments
${DEFAULT_WORKFLOW.replace(
    `      - uses: actions/checkout@${CHECKOUT_SHA}`,
    `      - uses: "actions/checkout@${CHECKOUT_SHA}"`,
  )
    .replace(
      `      - uses: actions/setup-node@${SETUP_NODE_SHA}`,
      `      - uses: 'actions/setup-node@${SETUP_NODE_SHA}'`,
    )
    .replace(
      `      - uses: dtolnay/rust-toolchain@${RUST_TOOLCHAIN_SHA}`,
      `      - uses: dtolnay/rust-toolchain@${RUST_TOOLCHAIN_SHA} # pinned`,
    )
    .replace("          node-version: 26", `          node-version: "26"`)
    .replace("          toolchain: 1.98.1", `          toolchain: '1.98.1'`)
    .trimEnd()}\n      - uses: ./.github/actions/local\n`;
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, stdout, stderr }) => {
    assert.equal(status, 0, stdout + stderr);
  });
});

test("local ./action is exempt from pinning and documentation", () => {
  const workflow = DEFAULT_WORKFLOW.replace(
    `      - uses: actions/checkout@${CHECKOUT_SHA}`,
    `      - uses: ./.github/actions/local`,
  );
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, stdout, stderr, violations }) => {
    assert.equal(status, 0, stdout + stderr);
    assert.equal(violations.length, 0);
  });
});

test("publish job with packages: write passes (id or name starting with publish)", () => {
  const publishJob = `  publish:
    name: Publish images
    runs-on: ubuntu-latest
    timeout-minutes: 10
    permissions:
      contents: read
      packages: write
    steps:
      - uses: actions/checkout@${CHECKOUT_SHA}
  publish-api:
    name: Build and push api
    runs-on: ubuntu-latest
    timeout-minutes: 10
    permissions:
      contents: read
      packages: write
    steps:
      - uses: actions/checkout@${CHECKOUT_SHA}
  release:
    name: Publish via name only
    runs-on: ubuntu-latest
    timeout-minutes: 10
    permissions: { contents: read, packages: write }
    steps:
      - uses: actions/checkout@${CHECKOUT_SHA}`;
  const workflow = appendJob(DEFAULT_WORKFLOW, publishJob);
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, stdout, stderr, violations }) => {
    assert.equal(status, 0, stdout + stderr);
    assert.equal(violations.length, 0);
  });
});

test("non-publish job with packages: write fails job-permissions-write", () => {
  const imagesJob = `  images:
    name: Build and scan image
    runs-on: ubuntu-latest
    timeout-minutes: 10
    permissions:
      contents: read
      packages: write
    steps:
      - uses: actions/checkout@${CHECKOUT_SHA}`;
  const workflow = appendJob(DEFAULT_WORKFLOW, imagesJob);
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, stdout, stderr, violations }) => {
    assert.equal(status, 1, stdout + stderr);
    expectRule(violations, "job-permissions-write", {
      file: ".github/workflows/ci.yml",
    });
    assert.equal(violations.length, 1, JSON.stringify(violations));
    assert.ok(violations[0].message.includes('job "images"'));
  });
});

test("non-publish job inline write permissions fails", () => {
  const job = `  build-write:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    permissions: { contents: read, packages: write }
    steps:
      - uses: actions/checkout@${CHECKOUT_SHA}`;
  withCheck(
    { ".github/workflows/ci.yml": appendJob(DEFAULT_WORKFLOW, job) },
    ({ status, violations }) => {
      assert.equal(status, 1);
      expectRule(violations, "job-permissions-write");
    },
  );
});

test("unpinned action refs are rejected (tag, branch, short, uppercase, missing @)", () => {
  const cases = [
    ["tag", DEFAULT_WORKFLOW.replace(`actions/checkout@${CHECKOUT_SHA}`, "actions/checkout@v7")],
    ["short", DEFAULT_WORKFLOW.replace(`actions/checkout@${CHECKOUT_SHA}`, "actions/checkout@3d3c42e")],
    [
      "uppercase",
      DEFAULT_WORKFLOW.replace(`actions/checkout@${CHECKOUT_SHA}`, `actions/checkout@${CHECKOUT_SHA.toUpperCase()}`),
    ],
    ["branch", DEFAULT_WORKFLOW.replace(`actions/checkout@${CHECKOUT_SHA}`, "actions/checkout@main")],
    ["missing-at", DEFAULT_WORKFLOW.replace(`actions/checkout@${CHECKOUT_SHA}`, "actions/checkout")],
  ];
  for (const [label, workflow] of cases) {
    withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
      assert.equal(status, 1, `${label} should fail`);
      expectRule(violations, "unpinned-action", { file: ".github/workflows/ci.yml" });
    });
  }
});

test("pull_request_target trigger is rejected", () => {
  const workflow = DEFAULT_WORKFLOW.replace("  pull_request:", "  pull_request_target:");
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "pull-request-target", {
      file: ".github/workflows/ci.yml",
    });
  });
});

test("missing top-level permissions fails", () => {
  const workflow = DEFAULT_WORKFLOW.replace("permissions:\n  contents: read\n\n", "");
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "missing-top-level-permissions");
  });
});

test("top-level write permissions fail", () => {
  const workflow = DEFAULT_WORKFLOW.replace("  contents: read", "  contents: write");
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "top-level-permissions-write");
    expectRule(violations, "top-level-permissions-missing-contents");
  });

  const workflowWriteAll = DEFAULT_WORKFLOW.replace(
    "permissions:\n  contents: read",
    "permissions: write-all",
  );
  withCheck({ ".github/workflows/ci.yml": workflowWriteAll }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "top-level-permissions-write");
  });
});

test("top-level permissions without contents: read fails", () => {
  const workflow = DEFAULT_WORKFLOW.replace(
    "permissions:\n  contents: read",
    "permissions:\n  packages: read",
  );
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "top-level-permissions-missing-contents");
  });

  const readAll = DEFAULT_WORKFLOW.replace(
    "permissions:\n  contents: read",
    "permissions: read-all",
  );
  withCheck({ ".github/workflows/ci.yml": readAll }, ({ status, stdout, stderr }) => {
    assert.equal(status, 0, stdout + stderr);
  });
});

test("job without runs-on fails", () => {
  const workflow = DEFAULT_WORKFLOW.replace("    runs-on: ubuntu-latest\n", "");
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "missing-runs-on");
  });
});

test("job without timeout-minutes fails", () => {
  const workflow = DEFAULT_WORKFLOW.replace("    timeout-minutes: 10\n", "");
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "missing-timeout-minutes");
  });
});

test("job with non-numeric timeout-minutes fails", () => {
  const workflow = DEFAULT_WORKFLOW.replace(
    "    timeout-minutes: 10",
    "    timeout-minutes: 0",
  );
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "invalid-timeout-minutes");
  });
});

test("Postgres digest mismatch against db/Dockerfile fails", () => {
  const workflow = DEFAULT_WORKFLOW.replace(PG_DIGEST, "a".repeat(64));
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "postgres-digest-mismatch", {
      file: ".github/workflows/ci.yml",
    });
  });
});

test("unpinned Postgres image fails", () => {
  const workflow = DEFAULT_WORKFLOW.replace(
    `        image: postgres:18-alpine@sha256:${PG_DIGEST}`,
    "        image: postgres:18-alpine",
  );
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "postgres-not-pinned");
  });
});

test("missing db/Dockerfile Postgres pin fails when workflow references Postgres", () => {
  withCheck({ "db/Dockerfile": null }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "postgres-source-missing");
  });
});

test("Rust toolchain mismatch fails (workflow, Dockerfile, Cargo.toml)", () => {
  const workflowBad = DEFAULT_WORKFLOW.replace("toolchain: 1.98.1", "toolchain: 1.97.0");
  withCheck({ ".github/workflows/ci.yml": workflowBad }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "rust-toolchain-mismatch", {
      file: ".github/workflows/ci.yml",
    });
  });

  withCheck(
    {
      Dockerfile: `FROM rust:1.99.0-slim@sha256:${RUST_DOCKER_DIGEST} AS build\n`,
    },
    ({ status, violations }) => {
      assert.equal(status, 1);
      expectRule(violations, "rust-toolchain-mismatch", { file: "Dockerfile" });
      expectRule(violations, "rust-toolchain-mismatch", {
        file: ".github/workflows/ci.yml",
      });
    },
  );

  withCheck(
    { "Cargo.toml": `[workspace.package]\nrust-version = "1.99"\n` },
    ({ status, violations }) => {
      assert.equal(status, 1);
      expectRule(violations, "rust-toolchain-mismatch", { file: "Dockerfile" });
      expectRule(violations, "rust-toolchain-mismatch", {
        file: ".github/workflows/ci.yml",
      });
    },
  );
});

test("dtolnay/rust-toolchain without toolchain input fails", () => {
  const workflow = DEFAULT_WORKFLOW.replace(TOOLCHAIN_PIN_BLOCK, "");
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "rust-toolchain-missing");
  });
});

test("Node version mismatch and missing node-version fail", () => {
  const mismatch = DEFAULT_WORKFLOW.replace("node-version: 26", "node-version: 22");
  withCheck({ ".github/workflows/ci.yml": mismatch }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "node-version-mismatch");
  });

  const missing = DEFAULT_WORKFLOW.replace(NODE_PIN_BLOCK, "");
  withCheck({ ".github/workflows/ci.yml": missing }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "node-version-missing");
  });
});

test("undocumented action SHA fails; documented passes", () => {
  const extraSha = "a".repeat(40);
  const workflow = DEFAULT_WORKFLOW.replace(
    `      - uses: actions/checkout@${CHECKOUT_SHA}`,
    `      - uses: actions/checkout@${CHECKOUT_SHA}
      - uses: actions/cache@${extraSha}`,
  );
  withCheck({ ".github/workflows/ci.yml": workflow }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "undocumented-action", {
      file: ".github/workflows/ci.yml",
    });
    assert.ok(violations.some((v) => v.message.includes("actions/cache")));
  });

  const docsWithCache = `${DEFAULT_FILES["docs/DEPENDENCIES.md"]}| \`actions/cache\` | \`${extraSha}\` |\n`;
  withCheck(
    {
      ".github/workflows/ci.yml": workflow,
      "docs/DEPENDENCIES.md": docsWithCache,
    },
    ({ status, stdout, stderr }) => {
      assert.equal(status, 0, stdout + stderr);
    },
  );
});

test("dependabot light structural checks", () => {
  withCheck(
    { ".github/dependabot.yml": "version: 2\n" },
    ({ status, violations }) => {
      assert.equal(status, 1);
      expectRule(violations, "dependabot-structure", {
        file: ".github/dependabot.yml",
      });
    },
  );

  withCheck(
    { ".github/dependabot.yml": "version: 2\nupdates:\n\t- package-ecosystem: cargo\n" },
    ({ status, violations }) => {
      assert.equal(status, 1);
      expectRule(violations, "dependabot-structure", {
        file: ".github/dependabot.yml",
      });
    },
  );
});

test("composite action files are scanned for pinning (if present)", () => {
  const action = `name: Local composite
runs:
  using: composite
  steps:
    - uses: actions/checkout@v4
`;
  withCheck({ ".github/actions/local/action.yml": action }, ({ status, violations }) => {
    assert.equal(status, 1);
    expectRule(violations, "unpinned-action", {
      file: ".github/actions/local/action.yml",
    });
  });
});

test("current repository reports only the expected images.yml publish-permission violation", () => {
  const proc = spawnSync(process.execPath, [CHECKER_SCRIPT], {
    encoding: "utf8",
    cwd: REPO_ROOT,
    timeout: 30000,
  });
  if (proc.status !== 0) {
    const violations = parseViolations(proc.stdout);
    assert.ok(violations.length > 0, proc.stderr);
    for (const violation of violations) {
      assert.equal(
        violation.file,
        ".github/workflows/images.yml",
        `unexpected current repo violation: ${violation.file}:${violation.line} [${violation.rule}] ${violation.message}`,
      );
      assert.equal(violation.rule, "job-permissions-write");
    }
  } else {
    assert.equal(proc.status, 0, proc.stderr);
  }
});

console.log(`\n${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
