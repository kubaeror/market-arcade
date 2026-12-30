# VAULT730 Testing, Coverage & Quality Gates

This document describes the automated quality gates in `.github/workflows/`
and how to run/update them locally. For dependency/action pins see
[`DEPENDENCIES.md`](DEPENDENCIES.md); for deployment checks see
[`DEPLOY.md`](DEPLOY.md).

## Gate overview

| Gate | Where | Trigger | Notes |
| --- | --- | --- | --- |
| Rust fmt, clippy (workspace + server/runtime all-features), tests (server with `test-helpers`, rest of workspace), catalog/content/games validators, content/games determinism, short balance harness (release), full-sim invariant matrix (release) | `ci.yml` → `rust` | PR, push `main`/`feat/*`, dispatch | Required PR gate; full-sim release step timeout 10m |
| PostgreSQL integration (`postgres_store`, `postgres_bootstrap`) | `ci.yml` → `postgres` | same | Pinned Postgres 18 service, throwaway creds |
| `cargo audit` + `npm audit --omit=dev --audit-level=high` | `ci.yml` → `audit`, `web` | same | See `DEPENDENCIES.md` for audit ignores |
| Web typecheck, Vitest, **coverage thresholds**, lint, build, **bundle budget** | `ci.yml` → `web` | same | Coverage artifact `web-coverage` + job summary |
| Playwright E2E (Chromium, axe, responsive) | `ci.yml` → `e2e` | same | Serial deterministic stack; HTML report on failure |
| Compose config validation (local + production) | `ci.yml` → `compose` | same | Dummy env values only |
| Container image builds/scans | `images.yml` | PR, push `main`/`v*`, dispatch | Trivy HIGH/CRITICAL gate; GHCR push on non-PR |
| Nightly long tests, release benchmarks, long harness, extended soak, chaos/restore drills, fuzz/analytics | `nightly.yml` | Daily `03:17 UTC` + dispatch (`extended-30d` option) | Logs uploaded as artifacts (14-day retention) |

All workflows use `permissions: contents: read` (images adds
`packages: write` for pushes), action SHAs pinned to the versions in
`DEPENDENCIES.md`, and explicit job/step timeouts.

### Server test helpers feature gate

`crates/server` has a non-default `test-helpers` Cargo feature that compiles
the `/api/test/*` route handlers and forwards to `runtime/test-helpers`; runtime
`TEST_HELPERS=1` is still required.
The default build excludes them entirely (requests fall through to the
unknown-route `404`), and feature-on with `TEST_HELPERS=0` returns the same
`404`. Run the server suite, or any test that uses `/api/test/*`
(`api_atomicity`, `api_auto_buy`, `api_immersion`, `api_journey_core`,
`api_journey_inventory_items`, `api_journey_progression_world`,
`api_journey_special`, `api_journey_venues`, `api_noop_paths`, `api_trade`,
`api_test_helpers`, and `tests/common/mod.rs`), with the feature enabled:

```sh
cargo test -p server --features test-helpers
cargo test --workspace --exclude server
cargo check -p server                     # default build, feature off
cargo test -p server --test arch_guards   # default build
```

`web/e2e/start-api.sh` builds the server with `--features test-helpers`.

## Nightly workflow (`nightly.yml`)

Scheduled daily at `03:17 UTC` and runnable via **Actions → Nightly → Run
workflow** (`workflow_dispatch`). It reuses the same pinned toolchain
(`1.98.1`), Rust cache and Postgres 18 service digest as `ci.yml`, and needs
no repository secrets (only the throwaway Postgres service credentials).

Jobs:

- **`rust-slow`** (80-minute job timeout; 20-minute margin over the 60-minute
  step timeout sum 10+10+10+20+10): runs ignored/release tests sequentially
  against the Postgres service with `TEST_DATABASE_URL`:
  1. `cargo test --locked --release -p persistence --test postgres_store -- --ignored --nocapture` (step timeout 10m)
  2. `cargo test --locked --release -p server --test postgres_bootstrap -- --ignored --nocapture` (step timeout 10m)
  3. `cargo test --locked --release -p persistence --test postgres_chaos -- --ignored --nocapture --test-threads=1` (step timeout 10m)
  4. `cargo test --locked --release -p server --test perf -- --ignored --nocapture` (step timeout 20m)
  5. `cargo test --locked --release -p engine --test sim_flow -- --ignored --nocapture`
     (30-day catch-up and throughput benchmarks; step timeout 10m)
  Logs tee to `nightly-logs/*.log` and upload as artifact `nightly-rust-logs`
  (14-day retention, also on failure).
- **`rust-harness`** (60-minute job timeout; step timeout sum 50 minutes):
  1. `cargo test --locked --release -p engine --test full_sim_invariants -- --nocapture`
     (full-sim invariant matrix, step timeout 10m)
  2. `cargo test --locked --release -p engine --test speed_fairness -- --nocapture`
     (x1/x1000/chunked replay and deadline fairness, step timeout 10m)
  3. `cargo test --locked --release -p engine --test full_sim_soak -- --ignored --nocapture --test-threads=1`
     (7-day week soak, 1k default/2k stress scale, x1000 replay/catch-up
     equivalence; step timeout 15m)
  4. `cargo test --locked --release -p importer --test full_harness -- --ignored --nocapture --test-threads=1`
     (release boom lifecycle bounds with normal event mix, full-catalog
     all-tradable invariant sweep, 1k/2k compressed+uncompressed snapshot
     budgets and full-catalog machine-readable JSON matrix; step timeout 15m)
  The JSON matrix probe is the single full-catalog harness run; there is no
  duplicate separate `harness --json` step. Logs upload as artifact
  `nightly-harness-logs` (14-day retention).
- **`harness-long`** (45-minute job timeout): `cargo run --locked --release
  -p importer -- harness --long --data-dir data` (2 simulated weeks per
  difficulty), step timeout 35 minutes, log artifact
  `nightly-harness-long-logs` (14-day retention).
- **`soak-extended`** (35-minute job timeout): ignored release 14-day
  deterministic soak (`cargo test --locked --release -p engine --test
  soak_extended -- --ignored --nocapture --test-threads=1
  soak_14_day_release_budget_and_invariants`), step timeout 30 minutes, total
  wall-clock budget 630 s (45 s/day) asserted in-test; log artifact
  `nightly-soak-extended-logs` (14-day retention).
- **`soak-30-day`** (manual `workflow_dispatch` input `soak_profile=extended-30d`,
  45-minute job timeout): ignored release 30-day soak with
  `VAULT730_RUN_30D_SOAK=1`, step timeout 40 minutes, total budget 1,350 s
  (45 s/day); log artifact `nightly-soak-30d-logs` (14-day retention). The
  scheduled daily run stays on the 14-day tier.
- **`chaos-restore`** (35-minute job timeout with 10-minute margin over the
  25-minute step timeout sum 10+10+5; no PostgreSQL service, no network):
  `cargo test --locked -p persistence --test chaos_restore`,
  `cargo test --locked -p server --test chaos_recovery`, and the stub-tool
  script suites `bash scripts/tests/test-restore-drill.sh` +
  `bash scripts/tests/test-backup-restore.sh`; log artifact
  `nightly-chaos-restore-logs` (14-day retention). `rust-slow` additionally
  runs the ignored `persistence --test postgres_chaos` against its throwaway
  Postgres 18 service (step timeout 10 minutes).
- **`fuzz-analytics`** (25-minute job timeout, no PostgreSQL service, no
  network): bounded release fuzz/mutation suite
  (`VAULT730_FUZZ_ITERATIONS=256 cargo test --locked --release -p engine
  --test fuzz_mutation -- --nocapture`, step timeout 15 minutes; default
  workspace run uses 64 iterations) plus replay-fingerprint comparison and
  deterministic simulation analytics fixture-script tests; logs uploaded as
  `nightly-fuzz-analytics-logs` (14-day retention). CI `rust` runs the same
  bounded fuzz suite explicitly (64 iterations, 10-minute step timeout), the
  `ops-scripts` job validates all stub/analytics scripts (10 minutes), and the
  `replay-matrix`/`replay-compare` jobs fingerprint Linux/macOS/Windows hosted
  runners and compare artifacts (25-minute matrix / 5-minute compare).

T62 operation details (restore drill, RTO/RPO, alert thresholds and operator
steps) live in [`docs/RUNBOOKS.md`](RUNBOOKS.md). Nightly runs only deterministic
fixtures/mocks/throwaway Postgres service; no production service or external
network is contacted. Local verification uses the targeted tests and script
tests below; the heavy 14/30-day soak tiers are nightly/CI-only.

### T63 fuzz/mutation, replay matrix and simulation analytics

- **Fuzz/mutation:** `crates/engine/tests/fuzz_mutation.rs` — bounded
  deterministic malformed JSON + mutable-`splitmix64` boundary command corpus
  with explicit empty/oversized (0/129) item/instance_id collections, mutated
  curated config and mutated world snapshots (no panic; accepted worlds
  invariant-clean, exact money-conserving and round-tripping; preview-only and
  rejected calls snapshot-verified not to mutate state; pristine legacy
  fixture house-reserve exemption explicitly tested while corrupted current
  conservation is rejected). Iterations default 64
  (`VAULT730_FUZZ_ITERATIONS` clamped 16..=512), 120 s ceiling per test; CI
  `rust` explicit step 64 iterations/10-minute timeout; nightly
  `fuzz-analytics` release step 256 iterations/15-minute timeout.
- **Cross-platform replay determinism:** `crates/engine/tests/replay_determinism.rs`
  emits canonical 16-hex FNV-1a fingerprint over sorted JSON for fixed
  seed/T0/speed/commands/12 ticks; CI `replay-matrix` runs `ubuntu-latest`,
  `macos-latest`, `windows-latest` (pinned toolchain 1.98.1), uploads
  fingerprint artifacts, and `replay-compare` validates/downloads them with
  `scripts/compare_replay_fingerprints.sh` (pinned `actions/download-artifact`
  SHA). Runner feasibility/rationale and costs (hosted macOS/Windows minutes)
  are documented in [`docs/ANALYTICS.md`](ANALYTICS.md); only Linux x86_64 is
  exercised locally, macOS/Windows are CI-verified.
- **Simulation analytics:** `scripts/sim_analytics.mjs` validates harness-shaped
  JSON (`short_seed730.json`/`long_seed730.json` fixtures), emits deterministic
  wealth/activity distributions, comparison deltas and calibration checks
  (hard failure on invariant/conservation/deadline issues; warnings on wealth
  Gini/top-share/inflation bounds and zero wealth participants; `--strict`
  fails on warnings; code-point sorting). Golden
  report `scripts/fixtures/sim_analytics/report.json` is byte-compared by
  `scripts/tests/test-sim-analytics.mjs`; CI `ops-scripts` and nightly
  `fuzz-analytics` run it. Full contract: [`docs/ANALYTICS.md`](ANALYTICS.md).

### T58 full invariant/soak harness

The explicit invariant registry (`crates/engine/src/invariants/mod.rs`) is shared
by engine tests and the importer harness. Stable ids cover: cash/balance
non-negativity, inventory non-negativity, supply-ledger partition/storage,
exact money conservation (fees/external inflow), escrow/locks/collateral,
market book integrity (including executable account-owned bid/ask coverage
for every tradable scope SKU), Vault pricing/offers, promo-aware buy caps,
quote-capacity reservations, cross-venue no-riskless-cross, tape/fill
attribution, credit/deadline state, account isolation/inactive eligibility,
and tape/ledger attribution. The importer harness additionally runs deep
checks: exact cash conservation, supply-ledger uniqueness/no phantom stock,
snapshot codec reload/re-encode determinism, deadline pipeline counters,
archive caps, documented wealth bounds (`gini_bps <= 9500`,
`top_1_share_bps <= 8000`, `top_10_share_bps <= 9500`) and supply-growth
inflation bound (`<= 1000 bps` per simulated day: `<= 1000 bps` for 1-day,
`<= 14000 bps` for 14-day); JSON output includes the merged
per-check `invariant_matrix` plus 1k/2k compressed/uncompressed snapshot
metrics, population bands, venue fills/volume and timings. Fully issued lazy
desk ask ladders restock deterministically at the sparse requote boundary so
two-sided account-owned coverage holds through multi-day runs while supply
still materializes concretely per fill. The 1k/2k scale and 7-day soak tests
use the curated deterministic fixture for runtime feasibility; full-catalog
coverage comes from the short release harness, its sampled per-scenario matrix
and the ignored all-tradable sweep, so full-catalog 1k/2k snapshot
extrapolation remains a documented T60/T61 pre-release risk. Deep checks run
on agent, stress, boom and promo-loop worlds; the promo-loop expiry probe
intentionally jumps projected time, so it still checks accounting/ledger/
snapshot/archive/wealth and deadline stage-run/late-skip bounds while allowing
the skipped-gap missed-tick counter (contiguous deadline exactness is enforced
by `full_sim_invariants` and the agent/stress/boom runs).

```sh
# Fast PR/nightly invariant matrix (release)
make full-sim-invariants
# or: cargo test --locked --release -p engine --test full_sim_invariants -- --nocapture

# Importer short harness with machine-readable summary (release CI)
cargo run --locked --release -p importer -- harness --json --data-dir data

# Nightly ignored release soak + 1k/2k scale + x1000/catch-up equivalence
make full-sim-soak
# or individually:
cargo test --locked --release -p engine --test full_sim_soak -- --ignored --nocapture --test-threads=1
cargo test --locked --release -p importer --test full_harness -- --ignored --nocapture --test-threads=1
```

Sticker Boom lifecycle bounds are calibrated under the full event mix: the
scenario does not clear or replace scheduled flash/macro/world events and
records live event-mix counts in `BoomMetrics.notes` for regression checks.
The ignored release `full_harness` all-tradable probe runs
`check_harness_invariants_full` over the committed 38k catalog after a tick and
reports coverage/check samples/timing. `sim_flow` throughput benchmarks are
`#[ignore]` release tests with hardware-calibrated budgets anchored to the
shared-runner baseline at BASE `a4705dbb` and HEAD (x1000 day 8.1 s vs 15 s
budget, 7-day catch-up 51 s vs 90 s, 30-day catch-up 233 s vs 420 s), keeping
~1.8x headroom while preserving tick/invariant assertions.
`cargo test -p server --features test-helpers` and
`cargo test --workspace --exclude server` contain no unmarked multi-day
soak/1k/2k or wall-clock benchmark assertions: all heavy soak/scale/snapshot-budget/
full-catalog boom/all-tradable/JSON harness probes and throughput benchmarks
are `#[ignore]` and run only in the bounded 60-minute `rust-harness` /
`rust-slow` release jobs above (and the 45-minute `harness-long` job).

The short CI harness runs in release mode against the full 38k catalog (debug
mode exceeds the PR job budget); it runs in ~8 minutes once the release
binary is built (measured 489.2 s `total_ms` for the full-catalog JSON
harness), well within the 20-minute CI step and 15-minute nightly probe
limits.

**Web E2E repeat is intentionally not duplicated nightly.** PR CI already runs
the full Chromium E2E suite on every change; a nightly repeat-each run would
only add cost without new coverage. When investigating E2E flakiness manually,
use:

```sh
npm --prefix web run e2e -- --repeat-each=2
```

## Games Arcade tests and gates

VAULT730 Games Arcade has dedicated data, runtime, API, docs-parity and web
coverage wired into the existing fast gates:

- **Domain / committed data:** `crates/domain/tests/games.rs` covers artifact
  schema/validators, family/rarity/pool/odds rules, PriceBook eligibility,
  event tags and enum wire strings; `crates/domain/tests/games_data.rs`
  (`committed_games_json_parses_and_passes_domain_validation`) reads committed
  `data/games.json` and validates structural/catalog/event rules.
- **Importer:** `crates/importer/tests/games.rs` covers blueprint hash/counts,
  byte-identical deterministic generation, economic bounds, validator mutation
  rejections, generated `docs/GAMES.md` sections/constants/scopes, CLI output
  and no catalog/content/PriceBook edits.
- **Engine:** `crates/engine/tests/games_*.rs` covers intrinsic value/premium
  cache, cases/bulk open, Upgrader single/ladder, battle quote/execute
  (Highest/Underdog), result sell-below batch, progression/claims,
  leaderboards, alerts, event cases, read models, cleanup, state and snapshot
  compatibility.
- **Server:** `crates/server/tests/api_games_{cases,upgrader,battles,meta,
  results,full}.rs` cover HTTP auth/bounds/idempotency/replay/error envelopes
  and full-catalog flows; `api_error_codes.rs` pins the error-code index
  (single status per code plus the documented 400/422 `invalid_request` split
  and exact `game_result_action_failed` `item_id`/`item_code` extras);
  `api_docs_inventory.rs` checks every registered route row, auth class and
  Games docs contract links/strings.
- **Web:** Games API/hook/component/page tests live under `web/src/` (Games
  hub/cases/detail/upgrader/battles/history/progression/leaderboards, result
  actions, preferences, replay, notification links); Playwright E2E
  (`web/e2e/09-games.spec.ts`) runs full-catalog hub/filter/detail/bulk-open,
  result actions, preferences/favorites persistence, Upgrader single/ladder,
  seeded-bot Highest/Underdog battles with reveal/rematch, progression claims,
  leaderboards, notification deep links, axe checks and 360/768/1440 overflow
  checks against the isolated in-memory API with `TEST_HELPERS=1`.

Focused commands:

```sh
cargo test -p domain --test games --test games_data
cargo test -p importer --test games
cargo test -p engine --test games_value --test games_cases --test games_cases_bulk \
  --test games_upgrader --test games_upgrader_plan --test games_battles \
  --test games_battles_execute --test games_results --test games_progression \
  --test games_leaderboards --test games_alerts --test games_cleanup \
  --test games_events --test games_read_models --test games_state --test games_snapshot
cargo test -p server --test api_error_codes --test api_docs_inventory \
  --test api_games_cases --test api_games_results --test api_games_upgrader \
  --test api_games_battles --test api_games_meta --test api_games_full
cargo run --locked -p importer -- validate-games --data-dir data
cargo run --locked -p importer -- gen-games --data-dir data --docs-dir docs
git diff --exit-code -- data/games.json docs/GAMES.md
npm --prefix web test -- --run src/pages/games src/components/games \
  src/api/games.test.ts src/hooks/gamesQueries.test.tsx
npm --prefix web run e2e -- e2e/09-games.spec.ts
```

Gate wiring:

- `make validate-data` runs `validate`, `validate-content` and `validate-games`;
  `make test` also runs `cargo test -p server --features test-helpers`,
  `cargo test --workspace --exclude server` and `gen-games-check`
  (regenerates and asserts byte-identical `data/games.json` + `docs/GAMES.md`);
  `make check` adds `lint`, `gen-content-check`, `gen-games-check` and both
  compose config validations.
- `.github/workflows/ci.yml` `rust` job runs fmt, workspace clippy, server
  all-features clippy, the split test commands above, `validate`,
  `validate-content`, `validate-games`, content and games
  generation determinism diffs and the short balance harness. The `web` job
  runs typecheck/Vitest/coverage/lint/build/bundle-size; `e2e` runs Playwright.
- `Dockerfile` builds `vault730-importer` in the build stage and runs
  `validate` + `validate-content` + `validate-games` over `data/` before the
  runtime image bakes `/data` (including `games.json`) read-only.
- `.github/workflows/nightly.yml` runs release/ignored slow tests and the long
  balance harness; full workspace/coverage/E2E gates stay in PR CI.

Curated-vs-full isolation:

- Curated tests (`testdata/curated`) use their own `content/config.json` copy
  with `simulation.population.enabled=false` (other content files symlink to
  `data/content`) so legacy 28-bot fallback tests stay deterministic and fast
  while the committed generated `data/content/config.json` enables the
  1,000-agent release population; full-catalog release/population tests load
  `data/` directly and assert the enabled default (including seed-730 bands).
- Curated tests (`testdata/curated`) never require or inherit
  `data/games.json`; without the artifact, public overview reports
  `available: false`, mutations/detail/progression return `503
  games_unavailable`, and persisted history/stats/feed/preferences reads remain
  available.
- Full-catalog tests (including `api_games_full.rs` and full-data E2E) use
  the committed full `data/` directory with `data/games.json`; `validate-games`
  and `gen-games-check` validate the committed artifact against the full
  catalog, content events and PriceBook. A present malformed/mismatched
  artifact fails bootstrap closed; a missing artifact is valid (fail-closed at
  the operation boundary). Docker and compose package `data/games.json`.

## Economy-depth UI and release-flow verification (T59)

The economy-depth UI flows are covered through the existing Vitest suites and
the serial Playwright stack:

- grouping/bulk/auto-sell: Inventory page/group tests, Trade page/grouping
  tests, Vault `SellToVaultModal`/cart/buy-all tests, `BulkListMarketModal`
  presets/CSV/templates tests, Games result/game-drop/auto-sell preference
  tests;
- naming/money: `nameHygiene`, `p1Naming`, `namingDisplay` and `format`
  suites plus the shared USD parser/validation tests;
- simulation surfaces: `AgentDirectoryPage`, `AgentProfileModal`,
  `LegacyHall`, `EconomyDashboard`, `LedgerPage`, order-book/depth and
  vault offer tests, paginated directory/portfolio tests;
- T59 fixes covered by tests: `BulkImportExport` renders catalog display
  names instead of raw SKU text, `SellCandidateList` keeps the rarity tint
  fallback token outside inline hex-style guards, and the order-ticket
  validation tests assert the stale-quote `quote_id` guard (null and
  pass-through) for limit and market tickets.

The exhaustive new Playwright spec matrix for every economy-depth page/flow is
recorded as post-release backlog in [`docs/DEFERRED.md`](DEFERRED.md); the
existing Chromium E2E suite and all web Vitest/coverage/typecheck/lint/build/
bundle gates remain the release gates. CI runs the full web gate on every PR.
Vitest `testTimeout` is 15 s (vs the 5 s default) so heavy jsdom interaction
suites do not flake on loaded shared runners; assertions and coverage
thresholds are unchanged.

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

Measured baseline on 2026-12-28 after the economy-depth UI/release
follow-through and T59 guard/name fixes: **1,185 tests / 234 files**
(`npm --prefix web run test:coverage`, all passing).

| Metric | Measured | CI threshold (`vite.config.ts`) |
| --- | ---: | ---: |
| Statements | 75.57% (14,814 / 19,602) | 66% |
| Branches | 68.68% (16,199 / 23,585) | 60% |
| Functions | 67.44% (3,964 / 5,877) | 58% |
| Lines | 76.18% (14,078 / 18,478) | 67% |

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
drawers (Tab/Shift+Tab focus trapping + Escape focus restoration), layout
assertions at 390/1280 (command-palette entry visible at 1280, mobile drawer
wallet balances, compact Trade offer bar with status strip, expandable terms
and fully visible results below, desktop sticky rail offset below the offer
bar), and the horizontal-overflow sweep at 360–1680px.
`web/e2e/04-exchange-quests.spec.ts` and
`web/e2e/09-exchange-trade.spec.ts` cover the CS.MONEY Exchange trade builder
(deep-linked contact/trader books, URL-synced filters/search/sort/favorites
with deterministic search-clear and partner-switch pagination waits,
inspect modal, mobile drawers, offer create and counter draft/confirm flows).
`web/e2e/10-shop-trade.spec.ts` covers the shared VAULT730 Shop mode from
`/trade` and `/exchange?tab=trade&partner=shop`: promo-only/search/sort URL
sync, effective promo availability/countdown cards, non-tradable inventory
exclusion, stackable promo preview/top-up/Vault Balance after, confirm +
idempotent execute with balance/inventory/promo-stock assertions, no-payout
disabled state (give > receive), deterministic 409 `shop_trade_conflict`
revalidation/re-confirm after promo exhaustion, and mobile drawers/overflow.
`web/e2e/11-platform-locks.spec.ts` proves the platform-scoped lock matrix
through real Market order fills and Vault checkout: Market-acquired items
relist/sell on Market immediately while Vault/Trade actions (Vault detail,
Trade inventory card) stay disabled with per-platform copy; Vault-acquired
items sell on Vault/Trade immediately while the Market ticket stays blocked
until expiry; advancing one purchase lock (6 test ticks) unlocks the opposite
platform; Shop give rejects Vault/Trade-locked inventory with server
`item_locked`/`lock_scope: non_market`; and the Games upgrader keeps
Market-only locked items stakeable while disabling Vault/Trade-locked ones.
Component/unit coverage for the same matrix lives in `web/src/lib/locks.test.ts`
plus Inventory/Market ticket/Vault sell/Trade panel/Containers/Games/Credit/
Wanted/Notifications tests.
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

Baseline and budgets on 2026-12-28 after the T38/T39 advanced ticket/preview
and T56/T57 realism/event-market UI chunks (no new runtime dependencies):

| Asset | Measured raw | Budget raw | Measured gzip | Budget gzip |
| --- | ---: | ---: | ---: | ---: |
| Total JS (all chunks) | 2,641,394 B | 2,668,000 B | 807,852 B | 817,000 B |
| Total CSS (1 file) | 198,663 B | 207,000 B | 27,962 B | 29,000 B |
| Largest JS chunk (`assets/index-C4oQKhoQ.js`) | 481,717 B | 600,000 B | 148,310 B | 175,000 B |
| Entry JS (`assets/index-C4oQKhoQ.js`) | 481,717 B | 600,000 B | 148,310 B | 175,000 B |
| Entry CSS (`assets/index-Bdx1FiDH.css`) | 198,663 B | 207,000 B | 27,962 B | 29,000 B |

Budgets carry ~1% headroom over the measured total JS baseline (~1.1% raw /
~1.0% gzip; CSS ~4.3% raw / ~3.8% gzip). Route/overlay code-splitting keeps
the entry payload down while aggregate gzip rises as chunks compress
independently. The T25/T26 bulk preset/CSV/template components (mostly
route-lazy chunks `BulkPresetBar`, `BulkListMarketModal` and
`SellToVaultModal`) raised total JS above the previous 2,570,000 / 788,000 B
budget, so the total-JS budget was raised deliberately to 2,626,000 /
806,000 B (no new runtime dependencies); the T59 guard fixes moved the
measured baseline slightly to 2,613,318 / 802,168 B within that same budget,
and the T38/T39/T56/T57 UI additions raised the measured total to
2,641,394 / 807,852 B, so the total-JS budget was raised deliberately to
2,668,000 / 817,000 B (no new runtime dependencies).
CSS and entry budgets also remain within their existing limits. To update after an intentional size change:
run the build and script, confirm the increase is expected/reviewed (e.g. a
new dependency or route), then update `BUDGETS` in
`web/scripts/check-bundle-size.mjs` and the table above in the same change.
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
  matching `nightly-rust-logs` / `nightly-harness-logs` /
  `nightly-harness-long-logs` artifact and check the captured output; local
  equivalents are the commands in the table below.

## Long-gate execution guidance

Full Rust workspace tests (server with `test-helpers`, rest of workspace) and
clippy, web coverage/build/bundle checks and the
Playwright E2E suite can exceed a 10-minute foreground shell/tool wait. Run
each long gate in background mode (or with an explicit timeout longer than 10
minutes where the tool supports it), redirect full output to a log file, wait
for process exit, and inspect the exit code and log before marking the gate
passed. Never treat a timeout, interruption or truncated foreground wait as
success. Split long gates into separate jobs when useful (for example
`cargo test -p server --features test-helpers --no-fail-fast`,
`cargo test --workspace --exclude server --no-fail-fast`, clippy, web
coverage/build/bundle and E2E separately), use the focused fast subsets above
while iterating, and if a
gate truly cannot run in the environment record exactly what could not run and
why.

## Local commands

```sh
# Quick gates
make validate-data
make gen-games-check
npm --prefix web run typecheck
npm --prefix web run lint
npm --prefix web test -- --run
npm --prefix web run test:coverage
npm --prefix web run build
npm --prefix web run bundle:check
make bundle-check

# Nightly-style long checks (release, slow)
cargo test --locked -p engine --test soak_extended -- --nocapture
cargo test --locked -p engine --test fuzz_mutation -- --nocapture
cargo test --locked -p engine --test replay_determinism -- --nocapture
cargo test --locked -p persistence --test chaos_restore -- --nocapture
cargo test --locked -p server --test chaos_recovery -- --nocapture
bash scripts/tests/test-restore-drill.sh
bash scripts/tests/test-replay-fingerprint.sh
node scripts/tests/test-sim-analytics.mjs
node scripts/sim_analytics.mjs --input scripts/fixtures/sim_analytics/short_seed730.json --input scripts/fixtures/sim_analytics/long_seed730.json --strict
cargo test --locked --release -p engine --test sim_flow -- --ignored --nocapture
cargo test --locked --release -p engine --test full_sim_soak -- --ignored --nocapture --test-threads=1
cargo test --locked --release -p importer --test full_harness -- --ignored --nocapture --test-threads=1
cargo test --locked --release -p server --test perf -- --ignored --nocapture
cargo run --locked --release -p importer -- harness --long --data-dir data
cargo run --locked --release -p importer -- harness --json --data-dir data
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  cargo test --locked --release -p persistence --test postgres_store -- --ignored --nocapture
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  cargo test --locked --release -p server --test postgres_bootstrap -- --ignored --nocapture

# Workflow/config validation
python3 -c "import yaml; [yaml.safe_load(open(f)) for f in ['.github/workflows/ci.yml','.github/workflows/images.yml','.github/workflows/nightly.yml','.github/dependabot.yml']]"
actionlint .github/workflows/ci.yml .github/workflows/images.yml .github/workflows/nightly.yml
docker compose config -q
```
