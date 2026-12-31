#!/usr/bin/env node
// Workflow supply-chain / pin checker. Zero third-party dependencies.
//
// Scans `.github/workflows/*.yml`, optional `.github/actions/**/action.yml`,
// `.github/dependabot.yml`, `db/Dockerfile`, `Dockerfile`, `Cargo.toml` and
// `docs/DEPENDENCIES.md` under a repository root (default: this script's repo,
// override with `--root <dir>` for tests).
//
// Checks:
// - every `uses:` is pinned to a full 40-char lowercase hex SHA (local `./...` exempt)
// - no `pull_request_target` trigger
// - top-level `permissions` with `contents: read` and no top-level write
// - job-level write permissions only for publish jobs (id/name starts with "publish")
// - every job has `runs-on` and explicit numeric `timeout-minutes`
// - Postgres service digest matches `db/Dockerfile`
// - Rust toolchain matches `Cargo.toml` rust-version and `Dockerfile` rust pin
// - Node version 26 wherever setup-node / node-version is used
// - every action `owner/repo` + pinned SHA appears in `docs/DEPENDENCIES.md`
// - light structural sanity for `.github/dependabot.yml`
//
// Prints `file:line: [rule] message` for each violation; exits 1 if any, 0 if clean.

import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
export const DEFAULT_ROOT = resolve(SCRIPT_DIR, "..", "..");
export const EXPECTED_NODE_MAJOR = "26";

function stripYamlComment(line) {
  let inSingle = false;
  let inDouble = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (inDouble) {
      if (ch === "\\") {
        i++;
        continue;
      }
      if (ch === '"') inDouble = false;
    } else if (inSingle) {
      if (ch === "'") inSingle = false;
    } else if (ch === '"') {
      inDouble = true;
    } else if (ch === "'") {
      inSingle = true;
    } else if (ch === "#" && (i === 0 || /\s/.test(line[i - 1]))) {
      return line.slice(0, i);
    }
  }
  return line;
}

function indentOf(line) {
  return /^[ \t]*/.exec(line)[0].length;
}

function parseScalar(raw) {
  let value = String(raw ?? "").trim();
  if (
    value.length >= 2 &&
    ((value.startsWith('"') && value.endsWith('"')) ||
      (value.startsWith("'") && value.endsWith("'")))
  ) {
    value = value.slice(1, -1);
  }
  return value.trim();
}

function parseUsesValue(raw) {
  const trimmed = String(raw ?? "").trim();
  if (trimmed.startsWith('"') || trimmed.startsWith("'")) {
    const quote = trimmed[0];
    const end = trimmed.indexOf(quote, 1);
    if (end > 0) return trimmed.slice(1, end).trim();
  }
  return trimmed.split(/\s+/)[0] ?? "";
}

function parseActionPath(usesValue) {
  const at = usesValue.lastIndexOf("@");
  if (at <= 0) return null;
  return {
    path: usesValue.slice(0, at),
    ref: usesValue.slice(at + 1),
  };
}

function versionMatchesPrefix(value, prefix) {
  return value === prefix || value.startsWith(`${prefix}.`);
}

function addViolation(violations, file, lineIndex, rule, message) {
  violations.push({ file, line: lineIndex + 1, rule, message });
}

function collectTopLevel(lines) {
  const entries = [];
  for (let i = 0; i < lines.length; i++) {
    const code = stripYamlComment(lines[i]);
    if (!code.trim()) continue;
    if (indentOf(code) !== 0) continue;
    const match = /^([A-Za-z0-9_.-]+):(?:\s*(.*))?$/.exec(code);
    if (match) {
      entries.push({ key: match[1], value: (match[2] ?? "").trim(), line: i });
    }
  }
  return entries;
}

function sectionEnd(topEntries, entry, lineCount) {
  const next = topEntries.find((candidate) => candidate.line > entry.line);
  return next ? next.line : lineCount;
}

function readPermissions(lines, propEntry, endLine) {
  const entries = [];
  const propLine = propEntry.line ?? propEntry.index;
  const inlineValue = parseScalar(propEntry.value ?? "");
  if (inlineValue) {
    const lower = inlineValue.toLowerCase();
    if (lower === "read-all") {
      entries.push({ key: "*", value: "read", line: propLine });
    } else if (lower === "write-all" || lower === "write") {
      entries.push({ key: "*", value: "write", line: propLine });
    } else if (inlineValue.startsWith("{") && inlineValue.endsWith("}")) {
      for (const part of inlineValue.slice(1, -1).split(",")) {
        const match = /^\s*([A-Za-z0-9_-]+)\s*:\s*([A-Za-z0-9_-]+)\s*$/.exec(part);
        if (match) {
          entries.push({
            key: match[1],
            value: match[2].toLowerCase(),
            line: propLine,
          });
        }
      }
    } else {
      entries.push({ key: "?", value: lower, line: propLine });
    }
  }
  for (let i = propLine + 1; i < endLine; i++) {
    const code = stripYamlComment(lines[i]);
    if (!code.trim()) continue;
    if (indentOf(code) === 0) break;
    const match = /^\s*([A-Za-z0-9_-]+):\s*(.*)$/.exec(code);
    if (match) {
      entries.push({
        key: match[1],
        value: parseScalar(match[2]).toLowerCase(),
        line: i,
      });
    }
  }
  return entries;
}

function getDirectProps(lines, jobStart, jobEnd, jobIndent) {
  let propIndent = null;
  for (let i = jobStart + 1; i < jobEnd; i++) {
    const code = stripYamlComment(lines[i]);
    if (!code.trim()) continue;
    const indent = indentOf(code);
    if (indent > jobIndent && (propIndent === null || indent < propIndent)) {
      propIndent = indent;
    }
  }
  const props = [];
  if (propIndent !== null) {
    for (let i = jobStart + 1; i < jobEnd; i++) {
      const code = stripYamlComment(lines[i]);
      if (!code.trim()) continue;
      if (indentOf(code) !== propIndent) continue;
      const match = /^\s*([A-Za-z0-9_-]+):(?:\s*(.*))?$/.exec(code);
      if (match) {
        props.push({ key: match[1], value: (match[2] ?? "").trim(), index: i });
      }
    }
  }
  return { propIndent, props };
}

function findStepEnd(lines, usesIndex, jobStart, jobEnd, hasDash, spacesLen) {
  let dashIndent = spacesLen;
  if (!hasDash) {
    dashIndent = Math.max(0, spacesLen - 2);
    for (let k = usesIndex - 1; k >= jobStart; k--) {
      const code = stripYamlComment(lines[k]);
      if (!code.trim()) continue;
      const indent = indentOf(code);
      if (indent < spacesLen) {
        if (code.trim().startsWith("-")) dashIndent = indent;
        break;
      }
    }
  }
  let end = usesIndex + 1;
  while (end < jobEnd) {
    const code = stripYamlComment(lines[end]);
    if (!code.trim()) {
      end++;
      continue;
    }
    const indent = indentOf(code);
    if (indent < dashIndent) break;
    if (indent === dashIndent && code.trim().startsWith("-")) break;
    end++;
  }
  return end;
}

function findStepInput(lines, from, to, key) {
  const blockRe = new RegExp(`^\\s*(?:-\\s+)?${key}:\\s*(.*)$`);
  const braceRe = new RegExp(
    `(?:\\{|,)\\s*${key}\\s*:\\s*("[^"]*"|'[^']*'|[^,}\\s]+)`,
  );
  for (let i = from; i < to; i++) {
    const code = stripYamlComment(lines[i]);
    if (!code.trim()) continue;
    const block = blockRe.exec(code);
    if (block) return parseScalar(block[1]);
    const inline = braceRe.exec(code);
    if (inline) return parseScalar(inline[1]);
  }
  return undefined;
}

function scanUses(lines, relFile, violations, docLines) {
  for (let i = 0; i < lines.length; i++) {
    const code = stripYamlComment(lines[i]);
    if (!code.trim()) continue;
    const match = /^\s*(?:-\s+)?uses:\s*(.+)$/.exec(code);
    if (!match) continue;
    const value = parseUsesValue(match[1]);
    if (!value) continue;
    if (value.startsWith("./")) continue; // local action: exempt (documented behavior)
    const parsed = parseActionPath(value);
    if (!parsed) {
      addViolation(
        violations,
        relFile,
        i,
        "unpinned-action",
        `uses "${value}" must be pinned to a full 40-char lowercase hex SHA`,
      );
      continue;
    }
    if (!/^[0-9a-f]{40}$/.test(parsed.ref)) {
      addViolation(
        violations,
        relFile,
        i,
        "unpinned-action",
        `uses "${value}" must be pinned to a full 40-char lowercase hex SHA (got ref "${parsed.ref}")`,
      );
      continue;
    }
    const segments = parsed.path.split("/").filter(Boolean);
    const ownerRepo = segments.length >= 2 ? `${segments[0]}/${segments[1]}` : parsed.path;
    const documented = docLines.some(
      (line) => line.includes(ownerRepo) && line.includes(parsed.ref),
    );
    if (!documented) {
      addViolation(
        violations,
        relFile,
        i,
        "undocumented-action",
        `action ${parsed.path}@${parsed.ref} is not documented with its pinned SHA in docs/DEPENDENCIES.md`,
      );
    }
  }
}

function scanPostgresRefs(lines, relFile, violations, dbPostgres) {
  for (let i = 0; i < lines.length; i++) {
    const code = stripYamlComment(lines[i]);
    if (!code.trim()) continue;
    const re = /\bpostgres:([0-9][A-Za-z0-9._-]*)(@sha256:([0-9a-f]{64}))?/g;
    let match;
    while ((match = re.exec(code))) {
      const tag = match[1];
      const digest = match[3];
      if (!digest) {
        addViolation(
          violations,
          relFile,
          i,
          "postgres-not-pinned",
          `Postgres image "${match[0]}" must be pinned to tag@sha256:<64 lowercase hex>`,
        );
        continue;
      }
      if (!dbPostgres) {
        addViolation(
          violations,
          relFile,
          i,
          "postgres-source-missing",
          `Postgres image ${tag}@sha256:${digest} cannot be matched: db/Dockerfile has no pinned postgres base image`,
        );
        continue;
      }
      if (tag !== dbPostgres.tag || digest !== dbPostgres.digest) {
        addViolation(
          violations,
          relFile,
          i,
          "postgres-digest-mismatch",
          `Postgres image postgres:${tag}@sha256:${digest} does not match db/Dockerfile postgres:${dbPostgres.tag}@sha256:${dbPostgres.digest}`,
        );
      }
    }
  }
}

function checkWorkflowFile({
  relFile,
  lines,
  violations,
  docLines,
  cargoRustVersion,
  dockerRust,
  dbPostgres,
  isActionFile = false,
}) {
  scanUses(lines, relFile, violations, docLines);

  if (!isActionFile) {
    // Pull request target is forbidden anywhere in a workflow.
    for (let i = 0; i < lines.length; i++) {
      const code = stripYamlComment(lines[i]);
      if (/\bpull_request_target\b/.test(code)) {
        addViolation(
          violations,
          relFile,
          i,
          "pull-request-target",
          "pull_request_target trigger is forbidden (use pull_request)",
        );
      }
    }

    // Global version consistency scans over workflow lines.
    for (let i = 0; i < lines.length; i++) {
      const code = stripYamlComment(lines[i]);
      if (!code.trim()) continue;
      const toolchainMatch = /^\s*(?:-\s+)?toolchain:\s*(.+)$/.exec(code);
      if (toolchainMatch) {
        const value = parseScalar(toolchainMatch[1]);
        if (
          cargoRustVersion &&
          !versionMatchesPrefix(value, cargoRustVersion)
        ) {
          addViolation(
            violations,
            relFile,
            i,
            "rust-toolchain-mismatch",
            `Rust toolchain "${value}" does not match Cargo.toml rust-version = "${cargoRustVersion}"`,
          );
        }
        if (dockerRust && value !== dockerRust.version) {
          addViolation(
            violations,
            relFile,
            i,
            "rust-toolchain-mismatch",
            `Rust toolchain "${value}" does not match Dockerfile rust:${dockerRust.version}`,
          );
        }
      }
      const nodeMatch = /^\s*(?:-\s+)?node-version:\s*(.+)$/.exec(code);
      if (nodeMatch) {
        const value = parseScalar(nodeMatch[1]);
        if (value !== EXPECTED_NODE_MAJOR) {
          addViolation(
            violations,
            relFile,
            i,
            "node-version-mismatch",
            `Node version "${value}" must be "${EXPECTED_NODE_MAJOR}"`,
          );
        }
      }
    }

    const topEntries = collectTopLevel(lines);

    // Top-level permissions: present, contents: read, no write.
    const permEntry = topEntries.find((entry) => entry.key === "permissions");
    if (!permEntry) {
      addViolation(
        violations,
        relFile,
        0,
        "missing-top-level-permissions",
        "workflow must declare top-level permissions with contents: read",
      );
    } else {
      const end = sectionEnd(topEntries, permEntry, lines.length);
      const perms = readPermissions(lines, permEntry, end);
      for (const perm of perms) {
        if (perm.value === "write" || perm.value.startsWith("write")) {
          addViolation(
            violations,
            relFile,
            perm.line,
            "top-level-permissions-write",
            `top-level permissions must not grant write (${perm.key}: ${perm.value})`,
          );
        }
      }
      const hasReadAll = perms.some(
        (perm) => perm.key === "*" && perm.value === "read",
      );
      const contents = perms.find((perm) => perm.key === "contents");
      if (!hasReadAll && !(contents && contents.value === "read")) {
        addViolation(
          violations,
          relFile,
          permEntry.line,
          "top-level-permissions-missing-contents",
          "top-level permissions must include contents: read",
        );
      }
    }

    // Jobs.
    const jobsEntry = topEntries.find((entry) => entry.key === "jobs");
    if (jobsEntry) {
      const jobsEnd = sectionEnd(topEntries, jobsEntry, lines.length);
      let jobIndent = null;
      for (let i = jobsEntry.line + 1; i < jobsEnd; i++) {
        const code = stripYamlComment(lines[i]);
        if (!code.trim()) continue;
        const indent = indentOf(code);
        if (jobIndent === null || indent < jobIndent) jobIndent = indent;
      }
      const jobStarts = [];
      if (jobIndent !== null) {
        for (let i = jobsEntry.line + 1; i < jobsEnd; i++) {
          const code = stripYamlComment(lines[i]);
          if (!code.trim()) continue;
          if (indentOf(code) !== jobIndent) continue;
          const match = /^\s*([A-Za-z0-9_-]+):(?:\s*(.*))?$/.exec(code);
          if (match) jobStarts.push({ id: match[1], index: i });
        }
      }

      for (let j = 0; j < jobStarts.length; j++) {
        const jobId = jobStarts[j].id;
        const jobStart = jobStarts[j].index;
        const jobEnd = j + 1 < jobStarts.length ? jobStarts[j + 1].index : jobsEnd;
        const { props } = getDirectProps(lines, jobStart, jobEnd, jobIndent);

        const runsOn = props.find((prop) => prop.key === "runs-on");
        if (!runsOn || !parseScalar(runsOn.value)) {
          addViolation(
            violations,
            relFile,
            jobStart,
            "missing-runs-on",
            `job "${jobId}" must declare runs-on`,
          );
        }
        const timeout = props.find((prop) => prop.key === "timeout-minutes");
        if (!timeout) {
          addViolation(
            violations,
            relFile,
            jobStart,
            "missing-timeout-minutes",
            `job "${jobId}" must declare explicit timeout-minutes`,
          );
        } else {
          const timeoutValue = parseScalar(timeout.value);
          if (!/^\d+$/.test(timeoutValue) || Number(timeoutValue) <= 0) {
            addViolation(
              violations,
              relFile,
              timeout.index,
              "invalid-timeout-minutes",
              `job "${jobId}" timeout-minutes must be a positive integer (got "${timeoutValue}")`,
            );
          }
        }

        const nameProp = props.find((prop) => prop.key === "name");
        const jobName = nameProp ? parseScalar(nameProp.value) : "";
        const publishAllowed =
          /^publish/i.test(jobId) || /^publish/i.test(jobName);

        const permProp = props.find((prop) => prop.key === "permissions");
        if (permProp) {
          const propIndex = props.indexOf(permProp);
          const permEnd =
            propIndex + 1 < props.length ? props[propIndex + 1].index : jobEnd;
          const perms = readPermissions(lines, permProp, permEnd);
          for (const perm of perms) {
            if (perm.value === "write" || perm.value.startsWith("write")) {
              if (!publishAllowed) {
                addViolation(
                  violations,
                  relFile,
                  perm.line,
                  "job-permissions-write",
                  `job "${jobId}" grants ${perm.key}: ${perm.value}; job-level write permissions are only allowed for publish jobs`,
                );
              }
            }
          }
        }

        // Step action requirements: toolchain / node-version presence.
        for (let i = jobStart; i < jobEnd; i++) {
          const code = stripYamlComment(lines[i]);
          if (!code.trim()) continue;
          const usesMatch = /^(\s*)(-\s+)?uses:\s*(.+)$/.exec(code);
          if (!usesMatch) continue;
          const value = parseUsesValue(usesMatch[3]);
          const parsed = parseActionPath(value);
          const actionName = parsed ? parsed.path : value;
          if (actionName !== "dtolnay/rust-toolchain" && actionName !== "actions/setup-node") {
            continue;
          }
          const hasDash = Boolean(usesMatch[2]);
          const spacesLen = usesMatch[1].length;
          const stepEnd = findStepEnd(
            lines,
            i,
            jobStart,
            jobEnd,
            hasDash,
            spacesLen,
          );
          if (actionName === "dtolnay/rust-toolchain") {
            const toolchain = findStepInput(lines, i + 1, stepEnd, "toolchain");
            if (toolchain === undefined) {
              addViolation(
                violations,
                relFile,
                i,
                "rust-toolchain-missing",
                'dtolnay/rust-toolchain step must pin with: toolchain: "<version>"',
              );
            }
          } else if (actionName === "actions/setup-node") {
            const nodeVersion = findStepInput(lines, i + 1, stepEnd, "node-version");
            if (nodeVersion === undefined) {
              addViolation(
                violations,
                relFile,
                i,
                "node-version-missing",
                "actions/setup-node step must set with: node-version: 26",
              );
            }
          }
        }
      }
    }
  }

  scanPostgresRefs(lines, relFile, violations, dbPostgres);
}

function walkFiles(dir) {
  const out = [];
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
    a.name.localeCompare(b.name),
  )) {
    const full = resolve(dir, entry.name);
    if (entry.isDirectory()) out.push(...walkFiles(full));
    else if (entry.isFile()) out.push(full);
  }
  return out;
}

export function checkWorkflowPins(rootDir = DEFAULT_ROOT) {
  const violations = [];
  const root = resolve(rootDir);

  // docs/DEPENDENCIES.md (action pins documentation).
  const depsPath = resolve(root, "docs/DEPENDENCIES.md");
  const docLines = existsSync(depsPath)
    ? readFileSync(depsPath, "utf8").split(/\r?\n/)
    : [];

  // Cargo.toml rust-version.
  let cargoRustVersion = null;
  const cargoPath = resolve(root, "Cargo.toml");
  if (existsSync(cargoPath)) {
    const cargoLines = readFileSync(cargoPath, "utf8").split(/\r?\n/);
    for (let i = 0; i < cargoLines.length; i++) {
      const code = stripYamlComment(cargoLines[i]);
      const match =
        /^\s*rust-version\s*=\s*(?:"([^"]*)"|'([^']*)')/.exec(code);
      if (match) {
        cargoRustVersion = match[1] ?? match[2];
        break;
      }
    }
  }

  // Dockerfile Rust base pin.
  let dockerRust = null;
  const dockerPath = resolve(root, "Dockerfile");
  if (existsSync(dockerPath)) {
    const dockerLines = readFileSync(dockerPath, "utf8").split(/\r?\n/);
    for (let i = 0; i < dockerLines.length; i++) {
      const code = stripYamlComment(dockerLines[i]);
      const match =
        /\bFROM\s+rust:([0-9]+(?:\.[0-9]+)*)(?:[-@\s]|$)/i.exec(code);
      if (match) {
        dockerRust = { version: match[1], line: i };
        break;
      }
    }
    if (
      dockerRust &&
      cargoRustVersion &&
      !versionMatchesPrefix(dockerRust.version, cargoRustVersion)
    ) {
      addViolation(
        violations,
        "Dockerfile",
        dockerRust.line,
        "rust-toolchain-mismatch",
        `Dockerfile rust:${dockerRust.version} does not match Cargo.toml rust-version = "${cargoRustVersion}"`,
      );
    }
  }

  // db/Dockerfile Postgres base pin.
  let dbPostgres = null;
  const dbDockerPath = resolve(root, "db/Dockerfile");
  if (existsSync(dbDockerPath)) {
    const dbLines = readFileSync(dbDockerPath, "utf8").split(/\r?\n/);
    for (let i = 0; i < dbLines.length; i++) {
      const code = stripYamlComment(dbLines[i]);
      const match =
        /\bFROM\s+postgres:([0-9][A-Za-z0-9._-]*)@sha256:([0-9a-f]{64})\b/.exec(
          code,
        );
      if (match) {
        if (!dbPostgres) {
          dbPostgres = { tag: match[1], digest: match[2], line: i };
        }
      } else if (/\bFROM\s+postgres:/i.test(code)) {
        addViolation(
          violations,
          "db/Dockerfile",
          i,
          "postgres-not-pinned",
          "postgres base image in db/Dockerfile must be pinned to tag@sha256:<64 lowercase hex>",
        );
      }
    }
  }

  // Workflows (and composite actions if present).
  const workflowsDir = resolve(root, ".github/workflows");
  const workflowFiles = existsSync(workflowsDir)
    ? walkFiles(workflowsDir).filter((file) => /\.ya?ml$/i.test(file))
    : [];
  for (const absPath of workflowFiles) {
    const relFile = relative(root, absPath).replaceAll("\\", "/");
    const lines = readFileSync(absPath, "utf8").split(/\r?\n/);
    checkWorkflowFile({
      relFile,
      lines,
      violations,
      docLines,
      cargoRustVersion,
      dockerRust,
      dbPostgres,
    });
  }

  const actionsDir = resolve(root, ".github/actions");
  if (existsSync(actionsDir)) {
    for (const absPath of walkFiles(actionsDir)) {
      if (!/(^|\/)action\.ya?ml$/i.test(absPath)) continue;
      const relFile = relative(root, absPath).replaceAll("\\", "/");
      const lines = readFileSync(absPath, "utf8").split(/\r?\n/);
      checkWorkflowFile({
        relFile,
        lines,
        violations,
        docLines,
        cargoRustVersion,
        dockerRust,
        dbPostgres,
        isActionFile: true,
      });
    }
  }

  // dependabot.yml light structural check.
  const dependabotPath = resolve(root, ".github/dependabot.yml");
  if (existsSync(dependabotPath)) {
    const relFile = ".github/dependabot.yml";
    const lines = readFileSync(dependabotPath, "utf8").split(/\r?\n/);
    let hasVersion = false;
    let hasUpdates = false;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].includes("\t")) {
        addViolation(
          violations,
          relFile,
          i,
          "dependabot-structure",
          "tab characters are not valid YAML indentation",
        );
      }
      const code = stripYamlComment(lines[i]);
      if (!code.trim()) continue;
      if (indentOf(code) === 0 && /^version:\s*2\s*$/.test(code.trim())) {
        hasVersion = true;
      }
      if (indentOf(code) === 0 && /^updates:\s*$/.test(code.trim())) {
        hasUpdates = true;
      }
    }
    if (!hasVersion) {
      addViolation(
        violations,
        relFile,
        0,
        "dependabot-structure",
        "dependabot.yml must declare top-level version: 2",
      );
    }
    if (!hasUpdates) {
      addViolation(
        violations,
        relFile,
        0,
        "dependabot-structure",
        "dependabot.yml must declare top-level updates:",
      );
    }
  }

  violations.sort(
    (a, b) =>
      a.file.localeCompare(b.file) ||
      a.line - b.line ||
      a.rule.localeCompare(b.rule) ||
      a.message.localeCompare(b.message),
  );
  return violations;
}

export function formatViolation(violation) {
  return `${violation.file}:${violation.line}: [${violation.rule}] ${violation.message}`;
}

function parseCliArgs(argv) {
  const opts = { root: undefined, help: false };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      opts.help = true;
    } else if (arg === "--root" || arg.startsWith("--root=")) {
      if (arg.includes("=")) {
        opts.root = arg.slice(arg.indexOf("=") + 1);
      } else {
        if (i + 1 >= argv.length) throw new Error("--root requires a directory");
        opts.root = argv[++i];
      }
    } else {
      throw new Error(`unknown argument: ${arg}`);
    }
  }
  return opts;
}

function main(argv) {
  let opts;
  try {
    opts = parseCliArgs(argv);
  } catch (err) {
    process.stderr.write(
      `check-workflow-pins: usage error: ${err.message}\nUsage: node scripts/ci/check-workflow-pins.mjs [--root <dir>]\n`,
    );
    return 1;
  }
  if (opts.help) {
    process.stdout.write("Usage: node scripts/ci/check-workflow-pins.mjs [--root <dir>]\n");
    return 0;
  }
  const root = opts.root ? resolve(opts.root) : DEFAULT_ROOT;
  const violations = checkWorkflowPins(root);
  for (const violation of violations) {
    process.stdout.write(`${formatViolation(violation)}\n`);
  }
  if (violations.length > 0) {
    process.stderr.write(
      `check-workflow-pins: ${violations.length} violation(s) found\n`,
    );
    return 1;
  }
  process.stderr.write("check-workflow-pins: clean\n");
  return 0;
}

const argvPath = process.argv[1] ? resolve(process.argv[1]) : "";
const modulePath = fileURLToPath(import.meta.url);
if (argvPath === modulePath) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`check-workflow-pins: fatal: ${err?.stack ?? err}\n`);
    process.exitCode = 1;
  }
}
