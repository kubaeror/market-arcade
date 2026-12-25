#!/usr/bin/env node
// Verify the built SPA stays within the JS/CSS bundle-size budgets.
// Run after `npm run build` (or `make bundle-check`, which builds first).

import { readdirSync, readFileSync, statSync } from 'node:fs'
import { gzipSync } from 'node:zlib'
import { fileURLToPath } from 'node:url'
import path from 'node:path'

const DIST_DIR = path.resolve(fileURLToPath(new URL('../dist', import.meta.url)))

// Budgets are bytes. Measured baseline on 2026-12-25 after final
// minor-polish (PB backend promo/preview fixes + PW web/UI/tests/E2E polish)
// on top of Phase E2 (platform-scoped lock UI/copy/helpers, per-platform
// badges and tests), main PR #41 (VAULT730 Games Arcade), Phase D2a/D2b
// (CS.MONEY Exchange/trader parity + VAULT730 Shop trade UI) and PR #40
// (marketplace H+B+F + design-system guards):
//   total JS: 2,375,024 raw / 729,974 gzip (203 files)
//   total CSS: 156,302 raw / 21,370 gzip (1 file)
//   entry JS (index-BWs14nVr.js): 466,422 raw / 143,559 gzip
//   largest JS (entry): 466,422 raw / 143,559 gzip
// Final minor-polish added ~7.4 kB raw / ~2.35 kB gzip over the E2 baseline
// (2,367,623 / 727,624), within the existing total-JS budgets (2,410,000 /
// 735,000), so budgets stayed unchanged with ~1.45% raw / ~0.68% gzip headroom.
// Update budgets deliberately when a reviewed change grows the bundle (and
// record the new numbers here and in docs/TESTING.md).
const BUDGETS = {
  totalJs: { raw: 2_410_000, gzip: 735_000 },
  totalCss: { raw: 165_000, gzip: 22_500 },
  largestJs: { raw: 600_000, gzip: 175_000 },
  entryJs: { raw: 600_000, gzip: 175_000 },
  entryCss: { raw: 165_000, gzip: 22_500 },
}

function fail(message) {
  console.error(`bundle:check: ${message}`)
  process.exit(1)
}

function walk(dir) {
  const files = []
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) files.push(...walk(full))
    else if (entry.isFile()) files.push(full)
  }
  return files
}

function toAsset(file) {
  const data = readFileSync(file)
  return {
    file,
    relative: path.relative(DIST_DIR, file).split(path.sep).join('/'),
    raw: statSync(file).size,
    gzip: gzipSync(data, { level: 9 }).length,
  }
}

function sum(assets, key) {
  return assets.reduce((total, asset) => total + asset[key], 0)
}

function parseIndexEntries(html) {
  const scriptSrc = html.match(/<script[^>]*\btype=["']module["'][^>]*\bsrc=["']([^"']+)["']/i)?.[1]
  const styleHref = html.match(/<link[^>]*\brel=["']stylesheet["'][^>]*\bhref=["']([^"']+)["']/i)?.[1]
  return {
    entryJs: scriptSrc?.replace(/^\//, ''),
    entryCss: styleHref?.replace(/^\//, ''),
  }
}

function formatBytes(bytes) {
  return `${bytes.toLocaleString('en-US')} B (${(bytes / 1024).toFixed(1)} KiB)`
}

const htmlPath = path.join(DIST_DIR, 'index.html')
if (!statSync(DIST_DIR, { throwIfNoEntry: false })?.isDirectory()) {
  fail(`build output not found at ${DIST_DIR}; run "npm run build" first`)
}
if (!statSync(htmlPath, { throwIfNoEntry: false })?.isFile()) {
  fail(`build output missing ${htmlPath}; run "npm run build" first`)
}

const files = walk(DIST_DIR)
const jsAssets = files.filter((file) => file.endsWith('.js')).map(toAsset)
const cssAssets = files.filter((file) => file.endsWith('.css')).map(toAsset)
if (jsAssets.length === 0) fail(`no JS assets found in ${DIST_DIR}`)

const entries = parseIndexEntries(readFileSync(htmlPath, 'utf8'))
const byRelative = new Map([...jsAssets, ...cssAssets].map((asset) => [asset.relative, asset]))
const entryJs = entries.entryJs ? byRelative.get(entries.entryJs) : undefined
const entryCss = entries.entryCss ? byRelative.get(entries.entryCss) : undefined
if (!entryJs) {
  fail(`could not find entry JS module from index.html in ${DIST_DIR} (parsed: ${entries.entryJs ?? 'none'})`)
}

const largestJs = [...jsAssets].sort((a, b) => b.raw - a.raw)[0]
const rows = [
  {
    label: 'Total JS (all chunks)',
    raw: sum(jsAssets, 'raw'),
    gzip: sum(jsAssets, 'gzip'),
    budget: BUDGETS.totalJs,
  },
  {
    label: 'Total CSS',
    raw: sum(cssAssets, 'raw'),
    gzip: sum(cssAssets, 'gzip'),
    budget: BUDGETS.totalCss,
  },
  {
    label: `Largest JS chunk (${largestJs.relative})`,
    raw: largestJs.raw,
    gzip: largestJs.gzip,
    budget: BUDGETS.largestJs,
  },
  {
    label: `Entry JS (${entryJs.relative})`,
    raw: entryJs.raw,
    gzip: entryJs.gzip,
    budget: BUDGETS.entryJs,
  },
]
if (entryCss) {
  rows.push({
    label: `Entry CSS (${entryCss.relative})`,
    raw: entryCss.raw,
    gzip: entryCss.gzip,
    budget: BUDGETS.entryCss,
  })
}

const violations = []
console.log(`Bundle size budget (${path.relative(process.cwd(), DIST_DIR) || 'dist'}/):`)
for (const row of rows) {
  const ok = row.raw <= row.budget.raw && row.gzip <= row.budget.gzip
  console.log(
    `  ${ok ? 'OK  ' : 'FAIL'} ${row.label}: raw ${formatBytes(row.raw)} / budget ${formatBytes(row.budget.raw)}; ` +
      `gzip ${formatBytes(row.gzip)} / budget ${formatBytes(row.budget.gzip)}`,
  )
  if (row.raw > row.budget.raw) {
    violations.push(`${row.label}: raw ${row.raw} B exceeds budget ${row.budget.raw} B by ${row.raw - row.budget.raw} B`)
  }
  if (row.gzip > row.budget.gzip) {
    violations.push(`${row.label}: gzip ${row.gzip} B exceeds budget ${row.budget.gzip} B by ${row.gzip - row.budget.gzip} B`)
  }
}

if (violations.length > 0) {
  console.error(`\nbundle:check failed: ${violations.length} budget violation(s):`)
  for (const violation of violations) console.error(`  - ${violation}`)
  console.error(
    'If the growth is intentional, update BUDGETS in web/scripts/check-bundle-size.mjs and the baseline in docs/TESTING.md.',
  )
  process.exit(1)
}

console.log('All bundle size budgets passed.')
