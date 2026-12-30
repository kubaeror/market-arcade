#!/usr/bin/env node
// Markdown link and anchor checker. Zero third-party dependencies (Node built-ins only).
//
// Scans README.md, docs/**/*.md and web/README.md under a repository root
// (default: this script's repo; override with --root <dir> for tests).
// Validates relative file/directory links, heading anchors (GitHub-style
// slugs with duplicate suffixes) and explicit <a id="...">/<a name="..."> anchors.
// Ignores external URLs (http(s)://, mailto:, tel:), fenced code blocks and
// inline code spans.
//
// Prints `file:line: link "..." <problem>` for each issue and a summary to
// stdout; exits 1 if any issue is found, 0 when clean.

import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
export const DEFAULT_ROOT = resolve(SCRIPT_DIR, "..", "..");

const EXTERNAL_RE = /^(?:https?:|mailto:|tel:)/i;
const FENCE_RE = /^\s{0,3}(`{3,}|~{3,})/;
const HEADING_RE = /^ {0,3}(#{1,6})[ \t]+(.*)$/;
const REF_DEF_RE = /^ {0,3}\[([^\]]+)\]:[ \t]*(.*)$/;

export function slugifyHeading(text) {
  let value = String(text ?? "").trim();
  // Markdown links/images keep their visible text.
  value = value
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]*)\]\[[^\]]*\]/g, "$1");
  // Strip simple HTML tags and decode common entities.
  value = value.replace(/<[^>]+>/g, "");
  value = value
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&nbsp;/g, " ");
  value = value.toLowerCase();
  // Keep letters/numbers/underscore/hyphen; everything else is punctuation.
  value = value.replace(/[^\p{L}\p{N}\s_-]/gu, "");
  value = value.trim();
  value = value.replace(/ /g, "-");
  return value;
}

function stripInlineCode(line) {
  let out = "";
  let i = 0;
  while (i < line.length) {
    if (line[i] === "`") {
      let run = 1;
      while (line[i + run] === "`") run++;
      const fence = "`".repeat(run);
      const close = line.indexOf(fence, i + run);
      if (close !== -1) {
        out += " ".repeat(close + run - i);
        i = close + run;
        continue;
      }
    }
    out += line[i++];
  }
  return out;
}

function stripHtmlComments(line, state) {
  let out = "";
  let i = 0;
  while (i < line.length) {
    if (state.inComment) {
      const end = line.indexOf("-->", i);
      if (end === -1) return out;
      state.inComment = false;
      i = end + 3;
      continue;
    }
    const start = line.indexOf("<!--", i);
    if (start === -1) {
      out += line.slice(i);
      break;
    }
    out += line.slice(i, start);
    const end = line.indexOf("-->", start + 4);
    if (end === -1) {
      state.inComment = true;
      return out;
    }
    i = end + 3;
  }
  return out;
}

function updateFence(fence, line) {
  const match = FENCE_RE.exec(line);
  if (!fence) {
    if (match) return { char: match[1][0], len: match[1].length };
    return null;
  }
  if (match && match[1][0] === fence.char && match[1].length >= fence.len) {
    const rest = line.slice(match[0].length);
    if (/^\s*$/.test(rest)) return null;
  }
  return fence;
}

function collectAnchors(content, anchorCache, absPath) {
  if (anchorCache.has(absPath)) return anchorCache.get(absPath);
  const anchors = new Set();
  const lines = content.split(/\r?\n/);
  let fence = null;
  const commentState = { inComment: false };
  for (const rawLine of lines) {
    if (fence) {
      fence = updateFence(fence, rawLine);
      continue;
    }
    const nextFence = updateFence(fence, rawLine);
    if (nextFence) {
      fence = nextFence;
      continue;
    }
    const noComments = stripHtmlComments(rawLine, commentState);
    const heading = HEADING_RE.exec(noComments);
    if (heading) {
      const text = heading[2]
        .replace(/[ \t]+#+[ \t]*$/, "")
        .trim();
      const base = slugifyHeading(text);
      if (base) {
        let candidate = base;
        let suffix = 0;
        while (anchors.has(candidate)) {
          suffix += 1;
          candidate = `${base}-${suffix}`;
        }
        anchors.add(candidate);
      }
    }
    const anchorLine = stripInlineCode(noComments);
    const tagRe = /<a\b([^>]*)>/gi;
    let tag;
    while ((tag = tagRe.exec(anchorLine))) {
      const attrRe =
        /\b(?:id|name)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))/gi;
      let attr;
      while ((attr = attrRe.exec(tag[1]))) {
        const value = attr[1] ?? attr[2] ?? attr[3] ?? "";
        if (value) {
          anchors.add(value);
          anchors.add(value.toLowerCase());
        }
      }
    }
  }
  anchorCache.set(absPath, anchors);
  return anchors;
}

function parseDestination(raw) {
  let dest = String(raw ?? "").trim();
  if (!dest) return null;
  if (dest.startsWith("<")) {
    const end = dest.indexOf(">");
    if (end === -1) return null;
    dest = dest.slice(1, end);
  } else {
    let out = "";
    for (let i = 0; i < dest.length; i++) {
      const ch = dest[i];
      if (ch === "\\" && i + 1 < dest.length) {
        out += dest[++i];
        continue;
      }
      if (/\s/.test(ch)) break;
      out += ch;
    }
    dest = out;
  }
  dest = dest.trim();
  return dest || null;
}

function extractInlineDestinations(line) {
  const out = [];
  let idx = 0;
  while ((idx = line.indexOf("](", idx)) !== -1) {
    const openParen = idx + 1;
    let depth = 1;
    let j = openParen + 1;
    while (j < line.length && depth > 0) {
      const ch = line[j];
      if (ch === "\\" && j + 1 < line.length) {
        j += 2;
        continue;
      }
      if (ch === "(") depth += 1;
      else if (ch === ")") depth -= 1;
      j += 1;
    }
    if (depth !== 0) {
      idx += 2;
      continue;
    }
    const raw = line.slice(openParen + 1, j - 1);
    const dest = parseDestination(raw);
    if (dest) out.push(dest);
    idx = j;
  }
  return out;
}

function decodeSafely(value) {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function walkMarkdown(dir, out) {
  if (!existsSync(dir)) return;
  const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
    a.name.localeCompare(b.name),
  );
  for (const entry of entries) {
    const full = resolve(dir, entry.name);
    if (entry.isDirectory()) walkMarkdown(full, out);
    else if (entry.isFile() && /\.md$/i.test(entry.name)) out.push(full);
  }
}

function collectMarkdownFiles(root) {
  const files = [];
  const addIfFile = (abs) => {
    if (existsSync(abs) && statSync(abs).isFile()) files.push(abs);
  };
  addIfFile(resolve(root, "README.md"));
  const docs = [];
  walkMarkdown(resolve(root, "docs"), docs);
  files.push(...docs);
  addIfFile(resolve(root, "web/README.md"));
  return files;
}

function checkTarget({ raw, fromFile, root, anchorsCache, violations, relFile, line }) {
  if (EXTERNAL_RE.test(raw) || raw.startsWith("//")) return;

  let target = raw;
  let fragment = "";
  const hashIndex = target.indexOf("#");
  if (hashIndex !== -1) {
    fragment = target.slice(hashIndex + 1);
    target = target.slice(0, hashIndex);
  }
  const queryIndex = target.indexOf("?");
  if (queryIndex !== -1) target = target.slice(0, queryIndex);

  const decodedPath = decodeSafely(target);
  const decodedFragment = fragment ? decodeSafely(fragment) : "";

  let targetFile;
  if (!decodedPath) {
    targetFile = fromFile;
  } else if (decodedPath.startsWith("/")) {
    targetFile = resolve(root, decodedPath.replace(/^\/+/, ""));
  } else {
    targetFile = resolve(dirname(fromFile), decodedPath);
  }

  if (!existsSync(targetFile)) {
    const shown = decodedPath || raw;
    violations.push({
      file: relFile,
      line,
      message: `link "${raw}" target "${shown}" not found`,
    });
    return;
  }

  const stat = statSync(targetFile);
  if (stat.isDirectory()) return;
  if (!decodedFragment) return;
  if (!/\.(?:md|markdown)$/i.test(targetFile)) return;

  const anchors = collectAnchors(
    readFileSync(targetFile, "utf8"),
    anchorsCache,
    targetFile,
  );
  const candidate = decodeSafely(decodedFragment);
  if (
    !anchors.has(candidate) &&
    !anchors.has(candidate.toLowerCase()) &&
    !anchors.has(decodeSafely(fragment))
  ) {
    const targetRel = relative(root, targetFile).replaceAll("\\", "/");
    violations.push({
      file: relFile,
      line,
      message: `link "${raw}" anchor "#${fragment}" not found in ${targetRel}`,
    });
  }
}

export function checkDocsLinks(rootDir = DEFAULT_ROOT) {
  const root = resolve(rootDir);
  const files = collectMarkdownFiles(root);
  const anchorsCache = new Map();
  const violations = [];
  let linksChecked = 0;

  for (const absFile of files) {
    const relFile = relative(root, absFile).replaceAll("\\", "/");
    const lines = readFileSync(absFile, "utf8").split(/\r?\n/);
    let fence = null;
    const commentState = { inComment: false };
    for (let i = 0; i < lines.length; i++) {
      const rawLine = lines[i];
      const lineNo = i + 1;
      if (fence) {
        fence = updateFence(fence, rawLine);
        continue;
      }
      const nextFence = updateFence(fence, rawLine);
      if (nextFence) {
        fence = nextFence;
        continue;
      }
      const noComments = stripHtmlComments(rawLine, commentState);
      if (!noComments.trim()) continue;

      const refMatch = REF_DEF_RE.exec(noComments);
      if (refMatch && !refMatch[1].startsWith("^")) {
        const dest = parseDestination(refMatch[2]);
        if (dest) {
          linksChecked += 1;
          checkTarget({
            raw: dest,
            fromFile: absFile,
            root,
            anchorsCache,
            violations,
            relFile,
            line: lineNo,
          });
        }
        continue;
      }

      const cleaned = stripInlineCode(noComments);
      for (const dest of extractInlineDestinations(cleaned)) {
        linksChecked += 1;
        checkTarget({
          raw: dest,
          fromFile: absFile,
          root,
          anchorsCache,
          violations,
          relFile,
          line: lineNo,
        });
      }
    }
  }

  return { filesScanned: files.length, linksChecked, violations };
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
      `check-docs-links: usage error: ${err.message}\nUsage: node scripts/ci/check-docs-links.mjs [--root <dir>]\n`,
    );
    return 1;
  }
  if (opts.help) {
    process.stdout.write(
      "Usage: node scripts/ci/check-docs-links.mjs [--root <dir>]\n",
    );
    return 0;
  }
  const root = opts.root ? resolve(opts.root) : DEFAULT_ROOT;
  const { filesScanned, linksChecked, violations } = checkDocsLinks(root);
  for (const violation of violations) {
    process.stdout.write(
      `${violation.file}:${violation.line}: ${violation.message}\n`,
    );
  }
  if (violations.length > 0) {
    process.stdout.write(
      `check-docs-links: ${violations.length} issue(s) in ${filesScanned} file(s) (${linksChecked} link(s) checked)\n`,
    );
    return 1;
  }
  process.stdout.write(
    `check-docs-links: clean (${filesScanned} file(s), ${linksChecked} link(s) checked)\n`,
  );
  return 0;
}

const argvPath = process.argv[1] ? resolve(process.argv[1]) : "";
const modulePath = fileURLToPath(import.meta.url);
if (argvPath === modulePath) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`check-docs-links: fatal: ${err?.stack ?? err}\n`);
    process.exitCode = 1;
  }
}
