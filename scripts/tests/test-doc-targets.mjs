#!/usr/bin/env node
// Zero-dependency tests for scripts/ci/check-doc-targets.mjs.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  extractMakeReferences,
  parseMakefileTargets,
} from "../ci/check-doc-targets.mjs";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const CHECKER_SCRIPT = resolve(REPO_ROOT, "scripts/ci/check-doc-targets.mjs");

const MAKEFILE = `.PHONY: check e2e test ci-meta foo-bar_baz only-phony

BASE ?= origin/main

check: lint test
\t@true

e2e:
\t@true

test:
\t@true

ci-meta:
\t@true

foo-bar_baz:
\t@true
`;

const WEB_MAKEFILE = `.PHONY: dev

dev:
\t@true
`;

function makeFixture(files) {
  const dir = mkdtempSync(join(tmpdir(), "doc-targets-"));
  for (const [rel, content] of Object.entries(files)) {
    const abs = join(dir, rel);
    mkdirSync(dirname(abs), { recursive: true });
    writeFileSync(abs, content, "utf8");
  }
  return dir;
}

function withCheck(files, fn) {
  const dir = makeFixture(files);
  try {
    const proc = spawnSync(process.execPath, [CHECKER_SCRIPT, "--root", dir], {
      encoding: "utf8",
      timeout: 30000,
    });
    fn({ dir, status: proc.status, stdout: proc.stdout, stderr: proc.stderr });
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

test("valid targets, inline commands, operators and variable assignments pass", () => {
  withCheck(
    {
      Makefile: MAKEFILE,
      "web/Makefile": WEB_MAKEFILE,
      "README.md": `# Root

Run \`make check\` or \`make foo-bar_baz\`.
\`make check && make e2e\`
\`VAR=1 make test\`
\`CONFIRM_RESET=1 make test\`
\`make -C web dev\`
\`make VAR=1 test\`
\`make\`
\`make -n check\`
\`make "test"\`
`,
      "docs/guide.md": `# Guide

\`\`\`sh
make ci-meta
make check && make e2e
# make ghost-target
\`\`\`

Prose like "this will make sure it works" is ignored.
`,
      "web/README.md": "# Web\n\n\`make -C web dev\`\n",
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );
});

test("code fences are scanned and unknown targets fail with file:line", () => {
  withCheck(
    {
      Makefile: MAKEFILE,
      "docs/guide.md": `# Guide

\`\`\`sh
make check
make no-such-target
\`\`\`
`,
    },
    ({ status, stdout }) => {
      assert.equal(status, 1);
      assert.match(
        stdout,
        /docs\/guide\.md:5: make target "no-such-target" is not defined/,
      );
      assert.match(stdout, /1 issue\(s\)/);
    },
  );
});

test("inline code unknown target fails; hyphen/underscore targets pass", () => {
  withCheck(
    {
      Makefile: MAKEFILE,
      "README.md": "# Root\n\nRun `make ghost-target`.\n",
    },
    ({ status, stdout }) => {
      assert.equal(status, 1);
      assert.match(stdout, /README\.md:3: make target "ghost-target"/);
    },
  );

  withCheck(
    {
      Makefile: MAKEFILE,
      "README.md": "# Root\n\nRun `make foo-bar_baz`.\n",
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );
});

test("comments and prose are ignored", () => {
  withCheck(
    {
      Makefile: MAKEFILE,
      "README.md": `# Root

# make ghost-target
\`\`\`sh
# make ghost-one
echo ok # make ghost-two
\`\`\`

This change will make the tests faster and make sure everything matches.
`,
      "docs/prose.md": `# Prose

- Active firms make real fills/prints and populate the ledger.
`,
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );
});

test(".PHONY-only target is not a real rule and fails", () => {
  withCheck(
    {
      Makefile: MAKEFILE,
      "README.md": "# Root\n\n`make only-phony`\n",
    },
    ({ status, stdout }) => {
      assert.equal(status, 1);
      assert.match(stdout, /make target "only-phony" is not defined/);
    },
  );
});

test("make -C checks web/Makefile only when it exists", () => {
  withCheck(
    {
      Makefile: MAKEFILE,
      "web/Makefile": WEB_MAKEFILE,
      "README.md": "# Root\n\n`make -C web missing-web-target`\n",
    },
    ({ status, stdout }) => {
      assert.equal(status, 1);
      assert.match(stdout, /make target "missing-web-target" is not defined in web\/Makefile/);
    },
  );

  withCheck(
    {
      Makefile: MAKEFILE,
      "README.md": "# Root\n\n`make -C web dev`\n",
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );
});

test("command substitutions and quoted arguments do not count as targets", () => {
  withCheck(
    {
      Makefile: MAKEFILE,
      "README.md": `# Root

\`echo $(make ghost-subst)\`
\`make "ghost-quoted"\`
`,
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );
});

test("parseMakefileTargets handles multiple targets, variables and recipes", () => {
  const { targets, phony } = parseMakefileTargets(`
VAR := x:y
.PHONY: alpha beta
alpha beta: dep
\tmake nested-not-a-target
%.o: %.c
\t@true
`);
  assert.equal(targets.has("alpha"), true);
  assert.equal(targets.has("beta"), true);
  assert.equal(targets.has("dep"), false);
  assert.equal(targets.has("nested-not-a-target"), false);
  assert.equal(targets.has("VAR"), false);
  assert.equal(phony.has("alpha"), true);
  assert.equal(phony.has("beta"), true);
});

test("extractMakeReferences returns line numbers and directories", () => {
  const refs = extractMakeReferences(
    "# T\n\n`make check && make -C web dev`\n",
  );
  assert.deepEqual(
    refs.map((r) => [r.line, r.target, r.directory]),
    [
      [3, "check", null],
      [3, "dev", "web"],
    ],
  );
});

test("repository docs pass against the repository Makefile", () => {
  const proc = spawnSync(process.execPath, [CHECKER_SCRIPT], {
    encoding: "utf8",
    cwd: REPO_ROOT,
    timeout: 30000,
  });
  assert.equal(proc.status, 0, proc.stdout + proc.stderr);
  assert.match(proc.stdout, /clean/);
});

console.log(`\n${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
