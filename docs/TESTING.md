# VAULT730 Testing, Coverage & Quality Gates

This document describes the automated quality gates in `.github/workflows/`
and how to run/update them locally. For dependency/action pins see
[`DEPENDENCIES.md`](DEPENDENCIES.md); for deployment checks see
[`DEPLOY.md`](DEPLOY.md).

## Gate overview

| Gate | Where | Trigger | Notes |
| --- | --- | --- | --- |
| Rust fmt, clippy, workspace tests, validators, short balance harness | `ci.yml` → `rust` | PR, push `main`/`feat/*`, dispatch | Required PR gate |
| PostgreSQL integration (`postgres_store`, `postgres_bootstrap`) | `ci.yml` → `postgres` | same | Pinned Postgres 18 service, throwaway creds |
| `cargo audit` + `npm audit --omit=dev --audit-level=high` | `ci.yml` → `audit`, `web` | same | See `DEPENDENCIES.md` for audit ignores |
| Web typecheck, Vitest, **coverage thresholds**, lint, build, **bundle budget** | `ci.yml` → `web` | same | Coverage artifact `web-coverage` + job summary |
| Playwright E2E (Chromium, axe, responsive), **visual snapshots**, **Firefox/WebKit smoke matrix** | `ci.yml` → `e2e` | same | Serial deterministic stack; baselines in `web/e2e/__screenshots__/`; report + diffs uploaded on failure |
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

**Web E2E, visual snapshots and the browser matrix are intentionally not
duplicated nightly.** PR CI already runs the full Chromium E2E suite (including
visual snapshots) and the Firefox/WebKit smoke matrix on every change; a
nightly repeat would only add cost without new coverage. When investigating E2E
flakiness manually, use:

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

Measured baseline on 2026-12-22 (225 tests / 49 files):

| Metric | Measured | CI threshold (`vite.config.ts`) |
| --- | ---: | ---: |
| Statements | 38.58% (5,086 / 13,182) | 38% |
| Branches | 31.03% (5,072 / 16,343) | 30% |
| Functions | 31.17% (1,367 / 4,385) | 30% |
| Lines | 39.12% (4,822 / 12,326) | 38% |

The thresholds are a ratchet slightly below the measured baseline (coverage
can vary by a single statement between runs). CI fails if any metric falls
below its threshold, adds the total table to the GitHub Actions job summary,
and uploads `web/coverage` as the `web-coverage` artifact (7-day retention).
When adding tests, update the thresholds and the baseline table together;
never lower a threshold without a documented reason.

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

Baseline and budgets on 2026-12-22 (Node 26, Vite production build):

| Asset | Measured raw | Budget raw | Measured gzip | Budget gzip |
| --- | ---: | ---: | ---: | ---: |
| Total JS (166 chunks) | 1,960,592 B | 2,100,000 B | 600,008 B | 650,000 B |
| Total CSS (1 file) | 150,164 B | 165,000 B | 20,254 B | 22,500 B |
| Largest JS chunk (`assets/index-*.js`) | 436,412 B | 600,000 B | 133,972 B | 175,000 B |
| Entry JS (`assets/index-*.js`) | 436,412 B | 600,000 B | 133,972 B | 175,000 B |
| Entry CSS (`assets/index-*.css`) | 150,164 B | 165,000 B | 20,254 B | 22,500 B |

Budgets carry ~8–10% headroom over the baseline. Route/overlay code-splitting
reduces the entry payload substantially (`543→436 kB` raw) while aggregate
gzip rises ~13% because chunks compress independently; the total-JS gzip
budget was raised deliberately to 650,000 B for that trade-off. To update
after an intentional size change: run the build and script, confirm the
increase is expected/reviewed (e.g. a new dependency or route), then update
`BUDGETS` in `web/scripts/check-bundle-size.mjs` and the table above in the
same change.
Chunk filenames are content-hashed, so the script identifies entries from
`index.html` rather than hard-coding names.

## Playwright visual regression snapshots

Spec: `web/e2e/09-visual.spec.ts`; baselines are committed under
`web/e2e/__screenshots__/chromium/` (custom `snapshotPathTemplate` in
`web/playwright.config.ts`). The suite captures 14 screenshots: seven views at
desktop (`1440×900`) and mobile (`390×844`) widths.

| View | Test data / snapshot prefix |
| --- | --- |
| Landing profile picker (`#profiles` section) | two deterministic profiles, no active session (`profiles-picker-{desktop,mobile}.png`) |
| Market catalog | seeded world `730`, fixed funds/items (`market-catalog-*`) |
| Market detail | `sticker-34_stack` detail with order ticket (`market-detail-*`) |
| VAULT730 storefront | seeded catalog/promos (`vault-*`) |
| Inventory | deterministic banana stack + cost basis (`inventory-*`) |
| Trade workspace | seeded trade desk + deterministic inventory (`trade-*`) |
| Public office showcase | deterministic `Visual Trader` profile (`public-office-showcase-*`) |

Determinism rules in the spec:

- `reducedMotion: 'reduce'` plus Playwright `animations: 'disabled'`,
  `caret: 'hide'`, `scale: 'css'` and `web/e2e/visual.css` (hides scrollbars and
  carets during capture).
- `page.clock.setFixedTime(...)` freezes `Date.now` while timers keep running.
- Each visual test resets the in-memory E2E world via
  `POST /api/operator/world/reset` (`{"confirm":"RESET","seed":730}`) so
  screenshots do not depend on earlier specs' mutations or spec order.
- `waitForRouteReady` + explicit waits for fonts, viewport images and two
  animation frames; no fixed sleeps.
- Dynamic regions are masked: `[data-testid="countdown"]` (ticker, campaigns,
  promos, intake quota, quests), `[data-testid="quest-tracker"]`,
  `[data-testid="profile-created"]` (server wall-clock timestamps) and
  `[aria-label^="Trade locked"]`. Ticker/pulse prices, balances and price
  flashes remain unmasked so seeded-world UI regressions are visible; the
  seeded world does not cross a market tick boundary during capture.

**Baseline update policy:** intentional UI changes must regenerate baselines in
the same PR with:

```sh
npm --prefix web run e2e:visual:update
```

Inspect the resulting PNG diffs before committing/requesting review; a reviewer
must be able to explain every changed snapshot. Never update baselines just to
silence an unexpected diff. Add new tests with both desktop and mobile
snapshots. Baselines are tied to the Linux Chromium build pinned by
`web/package-lock.json` (`@playwright/test` 1.66.1 / Chromium 1260) and to the
bundled Inter font; Firefox/WebKit and non-Linux hosts do not use these
baselines, and a Playwright/Chromium or font upgrade that changes rasterization
should update baselines in the same dependency PR with a note. On failure CI
uploads `web/playwright-report` and `web/test-results` as artifact
`playwright-report` (actual/expected/diff PNGs + traces); runtime locally is
~55 s for the 7 visual tests.

Local mismatch verification can be done by temporarily copying a different
PNG over a baseline (expect `toHaveScreenshot` to fail with a diff) and then
restoring it.

## Playwright browser matrix smoke

`web/e2e/matrix-smoke.spec.ts` is a small cross-engine subset (two tests, ~6
test runs across three projects) that runs on Chromium, Firefox and WebKit:

- Profile onboarding dismissal, market search/catalog card, item detail order
  ticket, plus axe WCAG A/AA critical/serious scan on the detail page.
- VAULT730/inventory/trade/public office render checks with seeded items and
  mobile navigation drawer at `390×844`.

Projects are defined in `web/playwright.config.ts`: `chromium` runs the full
suite, while `firefox` and `webkit` are restricted via `testMatch` to
`matrix-smoke.spec.ts`. Smoke tests share the same isolated in-memory API +
Vite stack and deterministic helpers as Chromium E2E.

```sh
# First run: install all three browsers (Linux apt deps may need sudo):
cd web && npx playwright install --with-deps chromium firefox webkit
npm run e2e:matrix        # Chromium + Firefox + WebKit (2 tests each)
```

CI's existing `e2e` job installs all three browsers (same pinned Playwright
version) and runs `npm run e2e:matrix` after the Chromium suite. Verified
locally on 2026-12-22: 6/6 passed in ~2.3 min. The matrix deliberately stays a
smoke subset (no visual snapshots or full journeys on every engine) to keep PR
runtime bounded; full Chromium journeys and visual snapshots remain the primary
UI gate.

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

- **Visual baseline portability:** committed screenshots target the pinned
  Linux Chromium build only; do not regenerate them on macOS/Windows (use CI
  or Docker/Linux) and refresh them only for reviewed intentional UI changes.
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

# Playwright E2E (Chromium suite incl. visual snapshots; first run install browsers)
# Matrix needs firefox + webkit too: npx playwright install --with-deps chromium firefox webkit
npm --prefix web run e2e
npm --prefix web run e2e:visual
npm --prefix web run e2e:visual:update    # intentional UI changes only
npm --prefix web run e2e:matrix           # Chromium + Firefox + WebKit smoke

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
