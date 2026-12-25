# VAULT730 Testing, Coverage & Quality Gates

This document describes the automated quality gates in `.github/workflows/`
and how to run/update them locally. For dependency/action pins see
[`DEPENDENCIES.md`](DEPENDENCIES.md); for deployment checks see
[`DEPLOY.md`](DEPLOY.md).

## Gate overview

| Gate | Where | Trigger | Notes |
| --- | --- | --- | --- |
| Rust fmt, clippy, workspace tests, validators, short balance harness (release) | `ci.yml` → `rust` | PR, push `main`/`feat/*`, dispatch | Required PR gate |
| PostgreSQL integration (`postgres_store`, `postgres_bootstrap`) | `ci.yml` → `postgres` | same | Pinned Postgres 18 service, throwaway creds |
| `cargo audit` + `npm audit --omit=dev --audit-level=high` | `ci.yml` → `audit`, `web` | same | See `DEPENDENCIES.md` for audit ignores |
| Web typecheck, Vitest, **coverage thresholds**, lint, build, **bundle budget** | `ci.yml` → `web` | same | Coverage artifact `web-coverage` + job summary |
| Playwright E2E (Chromium, axe, responsive) | `ci.yml` → `e2e` | same | Serial deterministic stack; HTML report on failure |
| Compose config validation (local + production) | `ci.yml` → `compose` | same | Dummy env values only |
| Container image builds/scans | `images.yml` | PR, push `main`/`v*`, dispatch | Trivy HIGH/CRITICAL gate; GHCR push on non-PR |
| Nightly long tests, release benchmarks, long harness | `nightly.yml` | Daily `03:17 UTC` + dispatch | Logs uploaded as artifacts |

All workflows use `permissions: contents: read` (images adds
`packages: write` for pushes), action SHAs pinned to the versions in
`DEPENDENCIES.md`, and explicit job/step timeouts.

## Nightly workflow (`nightly.yml`)

Scheduled daily at `03:17 UTC` and runnable via **Actions → Nightly → Run
workflow** (`workflow_dispatch`). It reuses the same pinned toolchain
(`1.98.1`), Rust cache and Postgres 18 service digest as `ci.yml`, and needs
no repository secrets (only the throwaway Postgres service credentials).

Jobs:

- **`rust-slow`** (90-minute job timeout): runs the ignored/release tests
  sequentially against the Postgres service with `TEST_DATABASE_URL`:
  1. `cargo test --locked --release -p persistence --test postgres_store -- --ignored --nocapture`
  2. `cargo test --locked --release -p server --test postgres_bootstrap -- --ignored --nocapture`
  3. `cargo test --locked --release -p server --test perf -- --ignored --nocapture`
  4. `cargo test --locked --release -p engine --test sim_flow -- --ignored --nocapture`
     (30-day catch-up budget benchmark)
  Each step has its own timeout, tees output to `nightly-logs/*.log`, and the
  logs are uploaded as artifact `nightly-rust-logs` (14-day retention, also on
  failure).
- **`harness-long`** (45-minute job timeout): `cargo run --locked --release
  -p importer -- harness --long --data-dir data` (2 simulated weeks per
  difficulty), step timeout 35 minutes, log artifact
  `nightly-harness-long-logs` (14-day retention).

The short CI harness runs in release mode against the full 38k catalog (debug
mode exceeds the PR job budget); it runs in ~2.5 minutes once the release
binary is built, within the 20-minute step limit.

**Web E2E repeat is intentionally not duplicated nightly.** PR CI already runs
the full Chromium E2E suite on every change; a nightly repeat-each run would
only add cost without new coverage. When investigating E2E flakiness manually,
use:

```sh
npm --prefix web run e2e -- --repeat-each=2
```

## Web coverage baseline

Tooling: `@vitest/coverage-v8` (5.1.2, matching Vitest 5.1.2), configured in
`web/vite.config.ts` under `test.coverage`.

```sh
npm --prefix web run test:coverage    # runs Vitest once with v8 coverage
# HTML report: web/coverage/index.html
# Machine summary: web/coverage/coverage-summary.json
```

Coverage includes all runtime source (`src/**/*.{ts,tsx}`), including files
not imported by tests, and excludes:

- `src/**/*.{test,spec}.{ts,tsx}` — test files
- `src/test/**` — Vitest setup
- `src/api/types.ts` — TypeScript declarations only (no runtime code)
- `src/main.tsx` — browser bootstrap/mount point

There is no generated runtime code in `web/src/` today; if codegen is added
later, exclude its output directory explicitly and document it here.

Measured baseline on 2026-12-25 (586 tests / 134 files, including the Phase
D2a CS.MONEY Exchange/trader parity, preview-blocker and partner-inbox suites):

| Metric | Measured | CI threshold (`vite.config.ts`) |
| --- | ---: | ---: |
| Statements | 71.57% (8,341 / 11,654) | 62% |
| Branches | 65.30% (9,065 / 13,882) | 55% |
| Functions | 62.48% (2,244 / 3,591) | 53% |
| Lines | 72.41% (7,955 / 10,985) | 63% |

The thresholds keep ~9 points of headroom below the measured baseline so
small coverage drift (e.g. a single statement) does not fail the gate. CI
fails if any metric falls below its threshold, adds the total table to the
GitHub Actions job summary, and uploads `web/coverage` as the `web-coverage`
artifact (7-day retention). When adding tests, update the baseline table and
thresholds together; never lower a threshold without a documented reason.

Design-system guard tests live in `web/src/lib/designSystemGuards.test.ts`
and run with the normal Vitest suite. They scan production source for
functional text below 10px, raw hex color utility classes, literal inline-style
hex, arbitrary radii, page-root max-widths, legacy Badge tone aliases in both
literal and dynamic `tone={…}` expressions/helper maps, hand-rolled
`role="tablist"` markup and icon-only `<button>` elements without an accessible
label; they also assert the shared token set in `web/src/index.css`. Legacy
files queued for later phases are listed in explicit allowlists inside the
test; shrink those sets as pages migrate and never add new entries for new
UI. Shared primitives have focused component tests in
`web/src/components/ui/primitives.test.tsx`,
`web/src/components/skins/CardParts.test.tsx`,
`web/src/components/inventory/InventoryPageHeader.test.tsx`, plus the existing
`FilterPanel`/`SkinCard`/card storefront suites and `layout/TopBar`/
`MobileNavDrawer`/`TradeOfferBar` responsive controls. Remaining allowlist
entries are limited to the decorative OfficeScene art, the public
landing/picker intrinsic widths and the documented SkinCard radius contract.

`web/e2e/06-a11y-responsive.spec.ts` runs axe (wcag2a/2aa/21a/21aa) across
21 routes (Market, VAULT730, Inventory, Trade, Exchange, Quests, News,
Sticker Boom, Portfolio, Armory, Credit, Office, Operator, Journal, Replay,
Trade-Up, Predictions, Hall of Fame, Collections, Screener, Network), keyboard
tests for Portfolio segmented tabs and the Market/Vault/Trade mobile filter
drawers, layout assertions at 390/1280 (command-palette entry visible at 1280,
mobile drawer wallet balances, compact Trade offer bar with visible results,
desktop sticky rail offset below the offer bar), and the horizontal-overflow
sweep at 360–1680px. `web/e2e/04-exchange-quests.spec.ts` and
`web/e2e/09-exchange-trade.spec.ts` cover the CS.MONEY Exchange trade builder
(deep-linked contact/trader books, URL-synced filters/search/sort/favorites,
inspect modal, mobile drawers, offer create and counter draft/confirm flows).
Visual regression is covered by these deterministic layout/visibility
assertions rather than pixel snapshots so CI does not depend on font/GPU
rasterisation baselines; add pixel snapshots only with a documented
baseline/update workflow.

## Web bundle-size budget

`web/scripts/check-bundle-size.mjs` inspects `web/dist` after `npm run build`
and enforces raw + gzip budgets for total JS, total CSS, the largest JS chunk,
the entry JS module and entry CSS (entry files parsed from `dist/index.html`).
Gzip sizes are deterministic (`zlib.gzipSync(..., { level: 9 })`).

```sh
npm --prefix web run build
npm --prefix web run bundle:check     # or: make bundle-check (builds then checks)
```

CI runs `npm run bundle:check` immediately after `npm run build` in the `web`
job, so a regression fails the PR. The script prints every measured raw/gzip
size against its budget and exits non-zero with an explicit list of exceeded
budgets.

Baseline and budgets on 2026-12-25 (Node 26, Vite production build; includes
the Auto-Buy / Sniper rules drawer chunk, the integrated H/B/F marketplace
changes and the Phase D2a CS.MONEY Exchange/trader workspace extraction). After
Phase H0/H1 foundations + Market/Vault, H2/H3 Trade + Exchange/Quiet/Lots, H4/H5
Inventory, Containers, Trade-Up, Auto-Buy and secondary-page alignment, H6
QA/polish, B/F non-tradable/delete integration and D2a shared TradeWorkspace /
offer inbox card parity the measured build is 2,102,182 B raw / 653,991 B gzip
total JS (one shared bundle per route + entry; CSS counted separately),
152,820 B raw / 20,988 B gzip CSS and 457,330 B raw / 141,211 B gzip entry JS —
still within the unchanged budgets below:

| Asset | Measured raw | Budget raw | Measured gzip | Budget gzip |
| --- | ---: | ---: | ---: | ---: |
| Total JS (all chunks) | 2,102,182 B | 2,160,000 B | 653,991 B | 665,000 B |
| Total CSS (1 file) | 152,820 B | 165,000 B | 20,988 B | 22,500 B |
| Largest JS chunk (`assets/index-*.js`) | 457,330 B | 600,000 B | 141,211 B | 175,000 B |
| Entry JS (`assets/index-*.js`) | 457,330 B | 600,000 B | 141,211 B | 175,000 B |
| Entry CSS (`assets/index-*.css`) | 152,820 B | 165,000 B | 20,988 B | 22,500 B |

Budgets carry ~1–8% headroom over the baseline. Route/overlay code-splitting
reduces the entry payload substantially (`543→452 kB` raw) while aggregate
gzip rises as chunks compress independently; the total-JS gzip budget was
raised deliberately to 665,000 B for that trade-off. To update
after an intentional size change: run the build and script, confirm the
increase is expected/reviewed (e.g. a new dependency or route), then update
`BUDGETS` in `web/scripts/check-bundle-size.mjs` and the table above in the
same change.
Chunk filenames are content-hashed, so the script identifies entries from
`index.html` rather than hard-coding names.

## Rust coverage — deferred (with next step)

`cargo llvm-cov` coverage is **not** enabled yet. Reasons:

- It requires `llvm-tools-preview` and `cargo-llvm-cov` in CI plus a complete
  instrumented rebuild of all five workspace crates and their integration
  tests, which is costly alongside the existing `rust`/`postgres` jobs.
- The workspace has no baseline yet, and several paths are ignored/perf tests
  that need the Postgres service (nightly) rather than the standard PR test
  run, so a simple threshold now would be noisy or misleading.

Measured next step (after the nightly workflow has run green for a few days):

1. Add a non-blocking `rust-coverage` nightly job (or a weekly schedule) using
   `dtolnay/rust-toolchain` with `components: llvm-tools-preview` and
   `taiki-e/install-action` (`tool: cargo-llvm-cov`), both pinned to the
   verified SHAs already in `ci.yml`.
2. Run `cargo llvm-cov --workspace --lcov --output-path lcov.info` (or
   `--summary-only`), upload `lcov.info`/summary as an artifact, and record
   lines/functions/branches baseline in this document.
3. After the baseline stabilizes, add `--fail-under-lines <baseline>` in
   nightly and ratchet it upward; keep PR CI free of the instrumentation cost.

## What remains manual / follow-ups

- **Visual regression screenshots:** not part of this gate subset; track
  deterministic screenshot baselines (reduced-motion, fixed viewports) as a
  separate Playwright project/script.
- **Browser matrix:** E2E currently runs Chromium only; add a WebKit/Firefox
  smoke project (or manual release check) separately.
- **Core Web Vitals / Lighthouse:** the bundle-size budget is the automated
  performance gate; Lighthouse runs remain manual/periodic until a dedicated
  job is added.
- **Server test flake hygiene:** fixed-sleep/poll helpers in some server tests
  and ignored-test coverage reporting are tracked separately.
- **Rust coverage:** deferred as described above.
- **Nightly artifact inspection:** if a nightly step fails, download the
  `nightly-rust-logs` / `nightly-harness-long-logs` artifact and check the
  captured output; local equivalents are the commands in the table below.

## Local commands

```sh
# Quick gates
npm --prefix web run typecheck
npm --prefix web run lint
npm --prefix web test -- --run
npm --prefix web run test:coverage
npm --prefix web run build
npm --prefix web run bundle:check
make bundle-check

# Nightly-style long checks (release, slow)
cargo test --locked --release -p engine --test sim_flow -- --ignored --nocapture
cargo test --locked --release -p server --test perf -- --ignored --nocapture
cargo run --locked --release -p importer -- harness --long --data-dir data
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  cargo test --locked --release -p persistence --test postgres_store -- --ignored --nocapture
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  cargo test --locked --release -p server --test postgres_bootstrap -- --ignored --nocapture

# Workflow/config validation
python3 -c "import yaml; [yaml.safe_load(open(f)) for f in ['.github/workflows/ci.yml','.github/workflows/images.yml','.github/workflows/nightly.yml','.github/dependabot.yml']]"
actionlint .github/workflows/ci.yml .github/workflows/images.yml .github/workflows/nightly.yml
docker compose config -q
```
