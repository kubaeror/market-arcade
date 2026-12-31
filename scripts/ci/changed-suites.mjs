#!/usr/bin/env node
// Path-aware CI change classifier. Zero third-party dependencies (Node built-ins only).
//
// Exports a pure `classify(files, options)` function for tests and a CLI that either
// classifies an explicit file list (`--files a,b`) or derives the changed files from
// git (`--event pull_request|push|merge_group|local`, with env fallbacks used by the
// GitHub Actions `changes` job).
//
// Fail-safe policy: anything unknown, invalid, empty, or any error in git/manifest
// detection falls back to `full=true` (all flags true, all workspace packages).
// Outputs suitable for `$GITHUB_OUTPUT` are written to stdout only; diagnostics,
// warnings and `UNCLASSIFIED: <path>` lines go to stderr.

import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));

export const DEFAULT_ROOT = resolve(SCRIPT_DIR, "..", "..");

// All boolean suite flags (excluding `full`, which is derived; including `full`
// in the output contract).
export const ALL_FLAGS = [
  "rust_lint",
  "rust_engine",
  "rust_data",
  "postgres",
  "replay",
  "web",
  "e2e",
  "docs",
  "docs_api_guard",
  "docs_generated_guard",
  "ops",
  "audit_rust",
  "audit_web",
  "compose",
  "image_api",
  "image_web",
  "image_db",
];

// Order of KEY=value lines emitted for $GITHUB_OUTPUT (brief contract).
export const OUTPUT_BOOL_KEYS = [
  "full",
  "rust_lint",
  "rust_engine",
  "rust_data",
  "postgres",
  "replay",
  "web",
  "e2e",
  "docs",
  "docs_api_guard",
  "docs_generated_guard",
  "ops",
  "audit_rust",
  "audit_web",
  "compose",
  "image_api",
  "image_web",
  "image_db",
];

// Reverse-dependency closure per crate directory. Entries are filtered to
// actual workspace members; every workspace crate (domain, engine,
// snapshot-codec, persistence, runtime, server, importer, harness) is mapped.
// `harness` depends on domain/engine/snapshot-codec, so changes to those crates
// also include it in `rust_packages`.
export const CRATE_CLOSURES = {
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

export const DATA_PAYLOAD_FILES = [
  "data/catalog.json",
  "data/games.json",
  "data/pricebook.json",
];

export const GUARDED_GENERATED_DOCS = [
  "docs/GAMES.md",
  "docs/CATALOG.md",
  "README.md",
  "docs/ARCHITECTURE.md",
  "docs/DEVELOPMENT.md",
];

const ZERO_SHA = /^0{40}$/;
const SAFE_REF = /^[A-Za-z0-9._/@{}~^:-]+$/;

function stripTomlComment(line) {
  let quote = null;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quote) {
      if (ch === quote && line[i - 1] !== "\\") quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === "#") {
      return line.slice(0, i);
    }
  }
  return line;
}

// Parse `[workspace] members = [...]` from a root Cargo.toml text.
export function parseWorkspaceMembers(tomlText) {
  const lines = String(tomlText).split(/\r?\n/);
  const workspaceLines = [];
  let section = null;
  for (const raw of lines) {
    const line = stripTomlComment(raw).trim();
    if (!line) continue;
    const sectionMatch = /^\[([^\]]+)\]$/.exec(line);
    if (sectionMatch) {
      section = sectionMatch[1].trim();
      continue;
    }
    if (section === "workspace") workspaceLines.push(line);
  }
  const membersMatch = /\bmembers\s*=\s*\[([\s\S]*?)\]/.exec(workspaceLines.join("\n"));
  if (!membersMatch) {
    throw new Error("workspace.members not found in Cargo.toml");
  }
  const members = [];
  const stringRe = /"([^"]*)"|'([^']*)'/g;
  let match;
  while ((match = stringRe.exec(membersMatch[1]))) {
    const rawPath = (match[1] ?? match[2] ?? "")
      .replaceAll("\\", "/")
      .replace(/^\.\//, "")
      .replace(/\/+$/, "");
    if (!rawPath) continue;
    const name = rawPath.split("/").filter(Boolean).at(-1);
    if (name && !members.includes(name)) members.push(name);
  }
  if (!members.length) {
    throw new Error("workspace.members is empty in Cargo.toml");
  }
  return members;
}

// Read and parse workspace members from `<rootDir>/Cargo.toml`; throws on failure.
export function resolveWorkspaceMembers(rootDir = DEFAULT_ROOT) {
  const cargoPath = resolve(rootDir, "Cargo.toml");
  return parseWorkspaceMembers(readFileSync(cargoPath, "utf8"));
}

export function classify(files, options = {}) {
  const input = files == null ? [] : Array.from(files);
  const flags = Object.fromEntries(ALL_FLAGS.map((key) => [key, false]));
  const unclassified = [];
  const packages = new Set();
  const changedCrates = new Set();

  let full = Boolean(options.forcedFull);
  let members;
  if (options.workspaceMembers !== undefined) {
    members = [...new Set(Array.from(options.workspaceMembers, String))].sort();
  } else {
    try {
      members = [...new Set(resolveWorkspaceMembers(options.rootDir ?? DEFAULT_ROOT))].sort();
    } catch {
      // Manifest unreadable/unparseable: fail closed. With no known members we
      // cannot list packages, but all flags are forced true.
      full = true;
      members = [];
    }
  }
  const memberSet = new Set(members);

  const addPackages = (names) => {
    for (const name of names) {
      if (memberSet.has(name)) packages.add(name);
    }
  };
  const addCrate = (crate) => {
    changedCrates.add(crate);
    addPackages(CRATE_CLOSURES[crate]);
  };

  if (input.length === 0) full = true;

  for (const raw of input) {
    if (typeof raw !== "string") {
      full = true;
      unclassified.push(String(raw));
      continue;
    }
    const f = raw.replaceAll("\\", "/");
    if (f.length === 0 || f.startsWith("/") || f.split("/").includes("..")) {
      full = true;
      unclassified.push(f || raw);
      continue;
    }

    // Orchestration / CI controls: any change validates everything.
    if (f.startsWith(".github/")) {
      full = true;
      continue;
    }
    if (f.startsWith("scripts/ci/")) {
      full = true;
      continue;
    }

    // Workspace manifests and lockfile.
    if (f === "Cargo.toml" || f === "Cargo.lock") {
      flags.audit_rust = true;
      full = true;
      continue;
    }

    // Cargo toolchain / lint configs.
    if (f === ".cargo/audit.toml") {
      flags.audit_rust = true;
      flags.rust_lint = true;
      continue;
    }
    if (f.startsWith(".cargo/")) {
      full = true;
      unclassified.push(f);
      continue;
    }
    if (
      f.startsWith("rust-toolchain") ||
      f === "rustfmt.toml" ||
      f === "clippy.toml"
    ) {
      flags.rust_lint = true;
      flags.audit_rust = true;
      continue;
    }

    // Crate manifests (same as crate change + rust audit).
    const crateManifest = /^crates\/([^/]+)\/Cargo\.toml$/.exec(f);
    if (crateManifest) {
      const crate = crateManifest[1];
      if (Object.hasOwn(CRATE_CLOSURES, crate)) {
        addCrate(crate);
        flags.audit_rust = true;
      } else {
        full = true;
        unclassified.push(f);
      }
      continue;
    }

    // Crate sources (handled before generic markdown rules so crate READMEs
    // trigger their owning crate, not docs-only).
    const cratePath = /^crates\/([^/]+)\//.exec(f);
    if (cratePath) {
      const crate = cratePath[1];
      if (Object.hasOwn(CRATE_CLOSURES, crate)) {
        addCrate(crate);
        if (crate === "persistence" && f.includes("/migrations/")) {
          flags.postgres = true;
        }
      } else {
        full = true;
        unclassified.push(f);
      }
      continue;
    }

    // Data payload and derived data.
    if (DATA_PAYLOAD_FILES.includes(f) || f.startsWith("data/content/")) {
      addPackages(["domain", "engine", "importer", "server"]);
      flags.rust_engine = true;
      flags.rust_data = true;
      flags.e2e = true;
      flags.image_api = true;
      continue;
    }
    if (f.startsWith("data/images/")) {
      flags.rust_data = true;
      flags.image_api = true;
      continue;
    }
    if (f.startsWith("data/")) {
      full = true;
      unclassified.push(f);
      continue;
    }

    // Shared test fixtures.
    if (f === "testdata" || f.startsWith("testdata/")) {
      addPackages(members);
      flags.rust_engine = true;
      flags.postgres = true;
      continue;
    }

    // Docs. Only docs/**, root-level *.md and web/README.md are docs; markdown
    // inside crates/ or web/src/ stays with its owning path rule.
    if (f === "docs/API.md") {
      flags.docs = true;
      flags.docs_api_guard = true;
      continue;
    }
    if (GUARDED_GENERATED_DOCS.includes(f)) {
      flags.docs = true;
      flags.docs_generated_guard = true;
      continue;
    }
    if (f === "web/README.md") {
      flags.docs = true;
      continue;
    }
    if (f.startsWith("docs/")) {
      flags.docs = true;
      continue;
    }
    if (!f.includes("/") && f.endsWith(".md")) {
      flags.docs = true;
      continue;
    }

    // Web paths (special cases before generic web/**).
    if (f === "web/e2e/start-api.sh") {
      addPackages(["server"]);
      flags.web = true;
      flags.e2e = true;
      continue;
    }
    if (f === "web/Dockerfile") {
      flags.image_web = true;
      flags.compose = true;
      continue;
    }
    if (f.startsWith("web/e2e/")) {
      flags.web = true;
      flags.e2e = true;
      continue;
    }
    if (f.startsWith("web/")) {
      flags.web = true;
      flags.e2e = true;
      flags.image_web = true;
      if (f === "web/package.json" || f === "web/package-lock.json") {
        flags.audit_web = true;
      }
      continue;
    }

    // Ops scripts (scripts/ci/** already handled above).
    if (f.startsWith("scripts/")) {
      flags.ops = true;
      if (f === "scripts/compare_replay_fingerprints.sh") flags.replay = true;
      continue;
    }

    // Compose / container inputs.
    if (
      ["compose.yaml", "compose.coolify.yaml", "Caddyfile", "Dockerfile"].includes(f) ||
      f.startsWith("db/")
    ) {
      flags.compose = true;
      if (f === "Dockerfile") flags.image_api = true;
      if (f === "Caddyfile") flags.image_web = true;
      if (f.startsWith("db/")) {
        flags.image_db = true;
        flags.postgres = true;
      }
      continue;
    }
    if (f === ".dockerignore") {
      flags.compose = true;
      flags.image_api = true;
      flags.image_web = true;
      flags.image_db = true;
      continue;
    }

    // Always-present meta files with no suite flags.
    if (
      f === "Makefile" ||
      f === ".env.example" ||
      f === ".gitignore" ||
      f.startsWith(".devcontainer/")
    ) {
      continue;
    }

    full = true;
    unclassified.push(f);
  }

  if (full) {
    for (const key of ALL_FLAGS) flags[key] = true;
    packages.clear();
    for (const member of members) packages.add(member);
  } else {
    const anyChanged = (...names) => names.some((name) => changedCrates.has(name));
    if (changedCrates.size) {
      flags.rust_lint = true;
      flags.image_api = true;
    }
    if (anyChanged("engine", "domain", "snapshot-codec")) {
      flags.rust_engine = true;
      flags.replay = true;
    }
    if (anyChanged("engine", "domain", "importer", "harness")) {
      flags.rust_data = true;
    }
    if (
      anyChanged(
        "persistence",
        "runtime",
        "server",
        "engine",
        "domain",
        "snapshot-codec",
      )
    ) {
      flags.postgres = true;
      flags.e2e = true;
    }
  }

  const rustPackages = [...packages]
    .filter((name) => memberSet.has(name))
    .sort()
    .join(" ");

  return {
    full,
    ...flags,
    rust_packages: rustPackages,
    unclassified,
  };
}

export function formatKeyValue(result) {
  const lines = [];
  for (const key of OUTPUT_BOOL_KEYS) {
    const value = key === "full" ? result.full : result[key];
    lines.push(`${key}=${Boolean(value)}`);
    if (key === "rust_lint") lines.push(`rust_packages=${result.rust_packages}`);
  }
  return `${lines.join("\n")}\n`;
}

class UsageError extends Error {}

function parseCliArgs(argv) {
  const opts = {
    filesProvided: false,
    files: [],
    json: false,
    event: undefined,
    base: undefined,
    head: undefined,
    root: undefined,
    forcedFull: false,
    help: false,
  };
  const takeValue = (arg, index) => {
    if (arg.includes("=")) return [arg.slice(arg.indexOf("=") + 1), index];
    if (index + 1 >= argv.length) throw new UsageError(`${arg} requires a value`);
    return [argv[index + 1], index + 1];
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--json") {
      opts.json = true;
    } else if (arg === "--forced-full") {
      opts.forcedFull = true;
    } else if (arg === "--help" || arg === "-h") {
      opts.help = true;
    } else if (arg === "--files" || arg.startsWith("--files=")) {
      let value;
      [value, i] = takeValue(arg, i);
      opts.filesProvided = true;
      for (const part of value.split(/[\n,]+/)) {
        const trimmed = part.trim();
        if (trimmed) opts.files.push(trimmed);
      }
    } else if (arg === "--event" || arg.startsWith("--event=")) {
      [opts.event, i] = takeValue(arg, i);
    } else if (arg === "--base" || arg.startsWith("--base=")) {
      [opts.base, i] = takeValue(arg, i);
    } else if (arg === "--head" || arg.startsWith("--head=")) {
      [opts.head, i] = takeValue(arg, i);
    } else if (arg === "--root" || arg.startsWith("--root=")) {
      [opts.root, i] = takeValue(arg, i);
    } else {
      throw new UsageError(`unknown argument: ${arg}`);
    }
  }
  return opts;
}

const USAGE = `Usage: node scripts/ci/changed-suites.mjs [options]

Options:
  --files <a,b|csv|newline>   Classify explicit repo-relative paths (repeatable; skips git)
  --event <name>              pull_request | push | merge_group | local | workflow_dispatch
  --base <ref/sha>            Base ref (overrides event env)
  --head <ref/sha>            Head ref (overrides event env)
  --root <dir>                Repository root (defaults to this script's repo)
  --forced-full               Force full classification
  --json                      Emit a single JSON object to stdout
  -h, --help                  Show this help

Environment fallbacks: EVENT_NAME, PR_BASE_SHA, PUSH_BEFORE, MERGE_BASE_SHA,
MERGE_HEAD_SHA, HEAD_SHA, DISPATCH_MODE, GITHUB_STEP_SUMMARY.
`;

function isSafeRef(ref) {
  return (
    typeof ref === "string" &&
    ref.length > 0 &&
    ref.length <= 256 &&
    !ref.startsWith("-") &&
    SAFE_REF.test(ref)
  );
}

function gitEnv() {
  return { ...process.env, GIT_TERMINAL_PROMPT: "0", LC_ALL: "C" };
}

function main(argv, env = process.env) {
  let opts;
  try {
    opts = parseCliArgs(argv);
  } catch (err) {
    if (err instanceof UsageError) {
      process.stderr.write(`changed-suites: usage error: ${err.message}\n${USAGE}`);
      return 1;
    }
    throw err;
  }
  if (opts.help) {
    process.stdout.write(USAGE);
    return 0;
  }

  const rootDir = opts.root ? resolve(opts.root) : DEFAULT_ROOT;
  const warning = (message) => process.stderr.write(`changed-suites: warning: ${message}\n`);
  const warnings = [];
  const warn = (message) => {
    warnings.push(message);
    warning(message);
  };

  let members = [];
  let manifestError = null;
  try {
    members = resolveWorkspaceMembers(rootDir);
  } catch (err) {
    manifestError = err;
  }

  const fullResult = () =>
    classify([], {
      forcedFull: true,
      workspaceMembers: manifestError ? [] : members,
    });

  let result;
  let exitCode = 0;

  if (manifestError) {
    process.stderr.write(
      `changed-suites: ERROR: cannot read workspace members from ${resolve(rootDir, "Cargo.toml")}: ${manifestError.message}\n`,
    );
    result = classify([], { forcedFull: true, workspaceMembers: [] });
    exitCode = 1;
  } else if (opts.filesProvided) {
    result = classify(opts.files, {
      forcedFull: opts.forcedFull,
      workspaceMembers: members,
    });
  } else if (opts.forcedFull) {
    warn("forced full classification requested");
    result = fullResult();
  } else {
    const event = opts.event ?? env.EVENT_NAME ?? "";
    if (!event) {
      warn("event name is missing; falling back to full");
      result = fullResult();
    } else if (event === "workflow_dispatch") {
      // workflow_dispatch defaults to full (plan §4.2); mode=changed is not
      // enabled by default, so keep dispatch always full and fail-safe.
      warn("workflow_dispatch event always classifies as full");
      result = fullResult();
    } else {
      let base;
      let head;
      if (event === "pull_request") {
        base = opts.base ?? env.PR_BASE_SHA;
        head = opts.head ?? env.HEAD_SHA;
      } else if (event === "push") {
        base = opts.base ?? env.PUSH_BEFORE;
        head = opts.head ?? env.HEAD_SHA;
      } else if (event === "merge_group") {
        base = opts.base ?? env.MERGE_BASE_SHA;
        head = opts.head ?? env.MERGE_HEAD_SHA ?? env.HEAD_SHA;
      } else if (event === "local") {
        base = opts.base;
        head = opts.head ?? env.HEAD_SHA;
      } else {
        warn(`unknown event "${event}"; falling back to full`);
        result = fullResult();
      }

      if (!result) {
        if (!isSafeRef(base) || !isSafeRef(head)) {
          warn(`missing or invalid base/head for event "${event}"; falling back to full`);
          result = fullResult();
        } else if (ZERO_SHA.test(base)) {
          warn(`all-zero base sha for push (${event}); falling back to full`);
          result = fullResult();
        } else {
          try {
            const gitOpts = {
              cwd: rootDir,
              env: gitEnv(),
              stdio: ["ignore", "pipe", "pipe"],
              encoding: "utf8",
              maxBuffer: 64 * 1024 * 1024,
              timeout: 30000,
            };
            execFileSync("git", ["cat-file", "-e", `${base}^{commit}`], {
              ...gitOpts,
              stdio: "ignore",
            });
            execFileSync("git", ["cat-file", "-e", `${head}^{commit}`], {
              ...gitOpts,
              stdio: "ignore",
            });
            const diff = execFileSync(
              "git",
              ["diff", "--name-only", "--no-renames", base, head],
              gitOpts,
            );
            const changed = diff
              .split(/\r?\n/)
              .map((line) => line.trim())
              .filter(Boolean);
            if (!changed.length) {
              warn("git diff is empty; falling back to full");
              result = fullResult();
            } else {
              result = classify(changed, { workspaceMembers: members });
              process.stderr.write(
                `changed-suites: ${changed.length} changed file(s) from git diff ${base}..${head}\n`,
              );
            }
          } catch (err) {
            const detail = err?.stderr?.toString?.().trim() || err?.message || String(err);
            warn(`git change detection failed (${detail}); falling back to full`);
            result = fullResult();
          }
        }
      }
    }
  }

  for (const path of result.unclassified) {
    process.stderr.write(`UNCLASSIFIED: ${path}\n`);
  }
  const active = OUTPUT_BOOL_KEYS.filter((key) => key !== "full" && result[key]);
  process.stderr.write(
    `changed-suites: full=${result.full} active=[${active.join(",")}] rust_packages="${result.rust_packages}"\n`,
  );

  const stdout = opts.json
    ? `${JSON.stringify(result, null, 2)}\n`
    : formatKeyValue(result);
  process.stdout.write(stdout);

  if (env.GITHUB_STEP_SUMMARY) {
    try {
      const lines = [
        "### Change classification",
        "",
        `- full: \`${result.full}\``,
        `- active: ${active.length ? active.map((key) => `\`${key}\``).join(", ") : "(none)"}`,
        `- rust_packages: \`${result.rust_packages || "(none)"}\``,
        `- unclassified: ${result.unclassified.length ? result.unclassified.map((p) => `\`${p}\``).join(", ") : "(none)"}`,
        ...(warnings.length
          ? ["", "Warnings:", ...warnings.map((message) => `- ${message}`)]
          : []),
        "",
      ];
      appendFileSync(env.GITHUB_STEP_SUMMARY, `${lines.join("\n")}\n`);
    } catch (err) {
      process.stderr.write(
        `changed-suites: warning: failed to write GITHUB_STEP_SUMMARY: ${err.message}\n`,
      );
    }
  }

  return exitCode;
}

const argvPath = process.argv[1] ? resolve(process.argv[1]) : "";
const modulePath = fileURLToPath(import.meta.url);
if (argvPath === modulePath) {
  try {
    process.exitCode = main(process.argv.slice(2), process.env);
  } catch (err) {
    process.stderr.write(`changed-suites: fatal: ${err?.stack ?? err}\n`);
    process.exitCode = 1;
  }
}
