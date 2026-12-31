#!/usr/bin/env node
// Verify that every `make <target>` referenced in repository documentation is
// defined in the Makefile. Zero third-party dependencies (Node built-ins only).
//
// Scans README.md, docs/**/*.md and web/README.md (including code fences and
// inline code). Ignored: flags, variable assignments, shell operators, quoted
// arguments, comments and `make` with no target. `make -C <dir>` is checked
// against `<dir>/Makefile` when that file exists, otherwise skipped.
//
// Prints `file:line: make target "<name>" ...` for each unknown target and a
// summary to stdout; exits 1 if any issue is found, 0 when clean.

import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
export const DEFAULT_ROOT = resolve(SCRIPT_DIR, "..", "..");

const FENCE_RE = /^\s{0,3}(`{3,}|~{3,})/;
const MAKE_WORD_RE = /(?<![\w-])make(?=\s)/g;
const FLAGS_WITH_ARG = new Set(["-C", "-f", "-I", "-o", "-W"]);
const TARGET_RE = /^[A-Za-z0-9][A-Za-z0-9_.-]*$/;

export function parseMakefileTargets(text) {
  const targets = new Set();
  const phony = new Set();
  const lines = String(text).split(/\r?\n/);
  let inDefine = false;
  for (const rawLine of lines) {
    if (rawLine.startsWith("\t")) continue; // recipe line
    if (/^\s*#/.test(rawLine)) continue;
    if (inDefine) {
      if (/^\s*endef\b/.test(rawLine)) inDefine = false;
      continue;
    }
    if (/^\s*define\b/.test(rawLine)) {
      inDefine = true;
      continue;
    }
    if (/^\s*[A-Za-z0-9_.-]+\s*(?:\?=|\+=|:=|::=|!=|=)/.test(rawLine)) {
      continue;
    }
    const colon = findTargetColon(rawLine);
    if (colon === -1) continue;
    const lhs = rawLine.slice(0, colon).trim();
    if (!lhs) continue;
    const rhs = rawLine.slice(colon + 1).replace(/^:/, "").trim();
    for (const rawToken of lhs.split(/\s+/)) {
      const token = rawToken.trim();
      if (!token) continue;
      if (token === ".PHONY") {
        for (const name of rhs.split(/\s+/)) {
          if (TARGET_RE.test(name)) phony.add(name);
        }
        continue;
      }
      if (token.startsWith(".")) continue; // special targets (.DEFAULT_GOAL, ...)
      if (token.includes("%") || token.includes("$")) continue;
      if (!TARGET_RE.test(token)) continue;
      targets.add(token);
    }
  }
  return { targets, phony };
}

function findTargetColon(line) {
  let quote = null;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quote) {
      if (ch === quote && line[i - 1] !== "\\") quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === "\\") {
      i += 1;
    } else if (ch === ":") {
      return i;
    }
  }
  return -1;
}

function loadMakefile(path, cache) {
  if (cache.has(path)) return cache.get(path);
  const parsed = existsSync(path)
    ? parseMakefileTargets(readFileSync(path, "utf8"))
    : null;
  cache.set(path, parsed);
  return parsed;
}

function collectDocFiles(root) {
  const files = [];
  const add = (abs) => {
    if (existsSync(abs)) files.push(abs);
  };
  add(resolve(root, "README.md"));
  const walk = (dir) => {
    if (!existsSync(dir)) return;
    const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
      a.name.localeCompare(b.name),
    );
    for (const entry of entries) {
      const full = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.isFile() && /\.md$/i.test(entry.name)) files.push(full);
    }
  };
  walk(resolve(root, "docs"));
  add(resolve(root, "web/README.md"));
  return files;
}

// True when index is inside an unquoted shell comment introduced by `#`.
function inShellComment(line, index) {
  let quote = null;
  for (let i = 0; i < index; i++) {
    const ch = line[i];
    if (quote) {
      if (ch === quote && line[i - 1] !== "\\") quote = null;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === "\\") {
      i += 1;
    } else if (ch === "#" && (i === 0 || /\s/.test(line[i - 1]))) {
      return true;
    }
  }
  return false;
}

// Column ranges (start, end) of inline code spans on the line.
function inlineCodeRanges(line) {
  const ranges = [];
  let i = 0;
  while (i < line.length) {
    if (line[i] === "`") {
      let run = 1;
      while (line[i + run] === "`") run++;
      const fence = "`".repeat(run);
      const close = line.indexOf(fence, i + run);
      if (close !== -1) {
        ranges.push([i, close + run]);
        i = close + run;
        continue;
      }
    }
    i += 1;
  }
  return ranges;
}

function inRanges(ranges, index) {
  return ranges.some(([start, end]) => index >= start && index < end);
}

// Non-code context: accept `make` only at command position (start of line,
// after env assignments / prompt, or after a shell separator following another
// make command). Prose such as "make sure ..." is ignored.
const ENV_ASSIGN = `[A-Za-z_][A-Za-z0-9_]*=(?:"[^"]*"|'[^']*'|\\S*)\\s+`;

function isCommandPosition(line, index) {
  const prefix = line.slice(0, index);
  if (!prefix.trim()) return true;
  if (new RegExp(`^(?:\\$\\s*)?(?:${ENV_ASSIGN})*$`).test(prefix)) {
    return true;
  }
  const sepMatch = /(?:&&|\|\||;)\s*(?:[A-Za-z_][A-Za-z0-9_]*=(?:"[^"]*"|'[^']*'|\S*)\s+)*$/.exec(
    prefix,
  );
  if (sepMatch) {
    const beforeSep = prefix.slice(0, sepMatch.index);
    const segment = beforeSep.split(/(?:&&|\|\||;)/).pop() ?? "";
    return new RegExp(`^\\s*(?:${ENV_ASSIGN})*make\\s`).test(segment);
  }
  return false;
}

function insideCommandSubstitution(line, index) {
  const before = line.slice(0, index);
  const open = before.lastIndexOf("$(");
  if (open === -1) return false;
  const close = before.indexOf(")", open);
  return close === -1;
}

function skipQuoted(rest, index, quote) {
  let i = index + 1;
  while (i < rest.length) {
    if (rest[i] === "\\") {
      i += 2;
      continue;
    }
    if (rest[i] === quote) return i + 1;
    i += 1;
  }
  return rest.length;
}

// Parse tokens after a `make` word. Returns targets + optional directory / file.
function parseMakeArgs(rest) {
  const targets = [];
  let directory = null;
  let file = null;
  let invalid = false;
  let i = 0;
  while (i < rest.length) {
    const ch = rest[i];
    if (/\s/.test(ch)) {
      i += 1;
      continue;
    }
    if (ch === "#" || ch === "`") break;
    if (ch === ";" || ch === "|" || ch === "&" || ch === ">" || ch === "<") break;
    if (ch === "'" || ch === '"') {
      i = skipQuoted(rest, i, ch);
      continue;
    }
    if (ch === "$" && rest[i + 1] === "(") {
      let depth = 1;
      let j = i + 2;
      while (j < rest.length && depth > 0) {
        if (rest[j] === "(") depth += 1;
        else if (rest[j] === ")") depth -= 1;
        j += 1;
      }
      i = j;
      continue;
    }
    let j = i;
    while (
      j < rest.length &&
      !/[\s;|&<>`'"]/.test(rest[j]) &&
      !(rest[j] === "$" && rest[j + 1] === "(")
    ) {
      j += 1;
    }
    const token = rest.slice(i, j);
    i = j;
    if (!token) continue;
    if (token.startsWith("-")) {
      if (token === "-C" || token === "--directory") {
        while (i < rest.length && /\s/.test(rest[i])) i += 1;
        const start = i;
        while (i < rest.length && !/[\s;|&<>`'"]/.test(rest[i])) i += 1;
        directory = rest.slice(start, i) || null;
      } else if (token.startsWith("-C") && token.length > 2) {
        directory = token.slice(2);
      } else if (token.startsWith("--directory=")) {
        directory = token.slice("--directory=".length);
      } else if (token === "-f" || token === "--file") {
        while (i < rest.length && /\s/.test(rest[i])) i += 1;
        const start = i;
        while (i < rest.length && !/[\s;|&<>`'"]/.test(rest[i])) i += 1;
        file = rest.slice(start, i) || null;
      } else if (token.startsWith("--file=")) {
        file = token.slice("--file=".length);
      } else if (FLAGS_WITH_ARG.has(token)) {
        while (i < rest.length && /\s/.test(rest[i])) i += 1;
        while (i < rest.length && !/[\s;|&<>`'"]/.test(rest[i])) i += 1;
      }
      continue;
    }
    if (/^[A-Za-z_][A-Za-z0-9_]*=/.test(token)) continue; // VAR=value
    if (token.includes("$") || token.includes("(") || token.includes(")")) {
      continue;
    }
    const normalized = token.replace(/[.,;:]+$/, "");
    if (TARGET_RE.test(normalized)) targets.push(normalized);
    else invalid = true;
  }
  return { targets, directory, file, invalid };
}

export function extractMakeReferences(content, isMarkdown = true) {
  const references = [];
  const lines = String(content).split(/\r?\n/);
  let fence = null;
  for (let lineIndex = 0; lineIndex < lines.length; lineIndex++) {
    const line = lines[lineIndex];
    let inFence = false;
    if (fence) {
      const match = FENCE_RE.exec(line);
      if (
        match &&
        match[1][0] === fence.char &&
        match[1].length >= fence.len &&
        /^\s*$/.test(line.slice(match[0].length))
      ) {
        fence = null;
      } else {
        inFence = true;
      }
    } else {
      const match = isMarkdown ? FENCE_RE.exec(line) : null;
      if (match) fence = { char: match[1][0], len: match[1].length };
    }

    const codeRanges = inFence ? [] : inlineCodeRanges(line);
    MAKE_WORD_RE.lastIndex = 0;
    let match;
    while ((match = MAKE_WORD_RE.exec(line))) {
      const index = match.index;
      if (inShellComment(line, index)) continue;
      if (insideCommandSubstitution(line, index)) continue;
      const code = inFence || inRanges(codeRanges, index);
      if (!code && !isCommandPosition(line, index)) continue;
      const { targets, directory, file, invalid } = parseMakeArgs(
        line.slice(index + match[0].length),
      );
      if (!code && invalid) continue; // prose line that happens to start with "make ..."
      for (const target of targets) {
        references.push({
          line: lineIndex + 1,
          target,
          directory,
          file,
        });
      }
    }
  }
  return references;
}

export function checkDocTargets(rootDir = DEFAULT_ROOT) {
  const root = resolve(rootDir);
  const files = collectDocFiles(root);
  const cache = new Map();
  const violations = [];
  let referencesChecked = 0;

  for (const absFile of files) {
    const relFile = relative(root, absFile).replaceAll("\\", "/");
    const content = readFileSync(absFile, "utf8");
    for (const ref of extractMakeReferences(content, true)) {
      let makefilePath;
      if (ref.file) {
        makefilePath = resolve(root, ref.file);
      } else if (ref.directory) {
        makefilePath = resolve(root, ref.directory, "Makefile");
        if (!existsSync(makefilePath)) continue; // e.g. make -C web without web/Makefile
      } else {
        makefilePath = resolve(root, "Makefile");
      }
      const parsed = loadMakefile(makefilePath, cache);
      referencesChecked += 1;
      if (!parsed || !parsed.targets.has(ref.target)) {
        const shownMakefile = relative(root, makefilePath).replaceAll("\\", "/");
        violations.push({
          file: relFile,
          line: ref.line,
          message: `make target "${ref.target}" is not defined in ${shownMakefile}`,
        });
      }
    }
  }

  return { filesScanned: files.length, referencesChecked, violations };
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
      `check-doc-targets: usage error: ${err.message}\nUsage: node scripts/ci/check-doc-targets.mjs [--root <dir>]\n`,
    );
    return 1;
  }
  if (opts.help) {
    process.stdout.write(
      "Usage: node scripts/ci/check-doc-targets.mjs [--root <dir>]\n",
    );
    return 0;
  }
  const root = opts.root ? resolve(opts.root) : DEFAULT_ROOT;
  const { filesScanned, referencesChecked, violations } =
    checkDocTargets(root);
  for (const violation of violations) {
    process.stdout.write(
      `${violation.file}:${violation.line}: ${violation.message}\n`,
    );
  }
  if (violations.length > 0) {
    process.stdout.write(
      `check-doc-targets: ${violations.length} issue(s) in ${filesScanned} file(s) (${referencesChecked} reference(s) checked)\n`,
    );
    return 1;
  }
  process.stdout.write(
    `check-doc-targets: clean (${filesScanned} file(s), ${referencesChecked} reference(s) checked)\n`,
  );
  return 0;
}

const argvPath = process.argv[1] ? resolve(process.argv[1]) : "";
const modulePath = fileURLToPath(import.meta.url);
if (argvPath === modulePath) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`check-doc-targets: fatal: ${err?.stack ?? err}\n`);
    process.exitCode = 1;
  }
}
