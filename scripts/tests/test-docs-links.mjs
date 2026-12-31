#!/usr/bin/env node
// Zero-dependency tests for scripts/ci/check-docs-links.mjs.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { slugifyHeading } from "../ci/check-docs-links.mjs";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const CHECKER_SCRIPT = resolve(REPO_ROOT, "scripts/ci/check-docs-links.mjs");

function makeFixture(files) {
  const dir = mkdtempSync(join(tmpdir(), "docs-links-"));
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

const GUIDE = `# Guide

## Section One

Text.

## Duplicate

a

## Duplicate

b

## Hello, World! (v2)

c

<a id="custom-anchor"></a>

<a name="legacy-anchor"></a>
`;

test("valid relative file, directory, heading and explicit anchors pass", () => {
  withCheck(
    {
      "README.md": `# Root

[guide](docs/guide.md)
[guide anchor](docs/guide.md#section-one)
[duplicate second](docs/guide.md#duplicate-1)
[punctuated](docs/guide.md#hello-world-v2)
[custom](docs/guide.md#custom-anchor)
[legacy](docs/guide.md#legacy-anchor)
[dir](docs)
[self](#root)
`,
      "docs/guide.md": GUIDE,
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
      assert.match(stdout, /clean/);
    },
  );
});

test("titles, angle brackets, queries and percent-encoded paths are handled", () => {
  withCheck(
    {
      "README.md": `# Root

[title](docs/guide.md "Guide title")
[angle](<docs/guide.md>)
[query](docs/guide.md?view=1#section-one)
[encoded](docs/my%20file.md)
`,
      "docs/guide.md": GUIDE,
      "docs/my file.md": "# My file\n",
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );
});

test("image links and reference-style definitions are validated", () => {
  withCheck(
    {
      "README.md": `# Root

![ok](assets/pic.png)
[ref link][guide]

[guide]: docs/guide.md#section-one
`,
      "assets/pic.png": "png",
      "docs/guide.md": GUIDE,
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );

  withCheck(
    {
      "README.md": `# Root

![broken](assets/missing.png)
[ref]: docs/missing.md
`,
    },
    ({ status, stdout }) => {
      assert.equal(status, 1);
      assert.match(stdout, /README\.md:3: link .*missing\.png/);
      assert.match(stdout, /README\.md:4: link .*missing\.md/);
    },
  );
});

test("broken file and broken anchor fail with file:line", () => {
  withCheck(
    {
      "README.md": `# Root

[missing](docs/nope.md)
[bad anchor](docs/guide.md#no-such-heading)
[bad self](#missing-self)
`,
      "docs/guide.md": GUIDE,
    },
    ({ status, stdout }) => {
      assert.equal(status, 1);
      assert.match(stdout, /README\.md:3: link "docs\/nope\.md"/);
      assert.match(stdout, /README\.md:4: link .*no-such-heading/);
      assert.match(stdout, /README\.md:5: link "#missing-self"/);
    },
  );
});

test("external, mailto and tel links are ignored", () => {
  withCheck(
    {
      "README.md": `# Root

[web](https://example.com/missing?x=1#nope)
[mail](mailto:someone@example.com)
[phone](tel:+48123456789)
`,
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );
});

test("fenced code blocks, inline code and HTML comments are ignored", () => {
  withCheck(
    {
      "README.md": `# Root

\`\`\`md
[broken in fence](docs/missing.md)
\`\`\`

\`\`\`\`md
\`\`\`
[still fence](docs/missing.md)
\`\`\`\`

Inline \`[broken inline](docs/missing.md)\` link is ignored.

<!-- [commented](docs/missing.md) -->
`,
    },
    ({ status, stdout }) => {
      assert.equal(status, 0, stdout);
    },
  );
});

test("web/README.md and nested docs files are scanned", () => {
  withCheck(
    {
      "web/README.md": "# Web\n\n[broken](../docs/missing.md)\n",
      "docs/superpowers/spec.md": "# Spec\n\n[broken](../missing.md)\n",
    },
    ({ status, stdout }) => {
      assert.equal(status, 1);
      assert.match(stdout, /web\/README\.md:3: link/);
      assert.match(stdout, /docs\/superpowers\/spec\.md:3: link/);
    },
  );
});

test("heading slug algorithm handles punctuation, formatting and duplicates", () => {
  assert.equal(slugifyHeading("Hello, World! (v2)"), "hello-world-v2");
  assert.equal(slugifyHeading("`code` and **bold**"), "code-and-bold");
  assert.equal(slugifyHeading("Snake_case Name"), "snake_case-name");
  assert.equal(slugifyHeading("A / B"), "a--b");
  assert.equal(slugifyHeading("C# & .NET"), "c--net");
});

console.log(`\n${passed} passed, ${failed} failed`);
if (failed > 0) process.exit(1);
