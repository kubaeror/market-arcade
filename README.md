# VAULT730

A private, singleplayer economy sandbox in the browser: trade real CS2 skins,
stickers, cases and capsules across two platforms with separate prices and
separate wallets — the **Market** (an order-book exchange) and **VAULT730** (a
storefront with stock, buyback, promos and a cart). All game logic runs on the
backend in Rust; the browser only renders what the engine says. The world ticks
every 5 game minutes, 24/7 — even while you are away — and can be sped up
(x1–x1000) while you are online.

> **Simulation only.** Every price, print, balance and odds value is simulated.
> No real money, no real trades, no Steam integration.

## Status

The **v1 product is feature-complete and release-ready**: backend Tasks 1–12
and the React frontend Tasks 13–17 (Market, VAULT730, Inventory, Container
Bay, Trade-Up, Exchange/Wanted/Quiet Desk/Lot House, Quests/Paths/Armory,
Predictions, Credit, Office, Newsroom/Tape/Gazette,
Portfolio/League/Rivals/Analyst, Screener/Journal/Replay, Operator Control
Room, Offline Report) are in place with Vitest and Playwright end-to-end
coverage. Production Compose for Coolify/Traefik, deployment/backup/restore
runbook, backup/restore tooling and a post-deploy smoke script are included
(`compose.coolify.yaml`, [`docs/DEPLOY.md`](docs/DEPLOY.md),
[`docs/BACKUP.md`](docs/BACKUP.md), `scripts/post-deploy-smoke.sh`,
`scripts/backup-db.sh`, `scripts/restore-db.sh`); the
controller performs the external GitHub push and Coolify deployment at
`market.local`.

- **VAULT730 Games Arcade:** 100 generated game cases across 7 families
  (`standard 24`, `seasonal 20`, `chance_1 14`, `chance_5 12`, `chance_10 12`,
  `coinflip_50_50 8`, `ultra_0_1 10`; 56 percentage-based), 6 case rarity tiers,
  7 pool types and 4 deterministic seasons; explicit drop tables/odds, Case of
  the Day, reference + live EV/RTP disclosure, bulk `qty` 1..=100 atomic open,
  exact-SKU prize delivery, and compact 32 KiB wire / 12 KiB history budgets.
  Includes Upgrader (5% house edge, 80% chance cap, 1% raw floor, 1..=5-step
  all-or-nothing ladder, advisory presets and favorites), Case Battles
  (Highest/Underdog free-for-all vs eligible bots with game-time weekly
  budgets), atomic batch Sell-below-to-Vault result actions, history/replay/
  feed/stats, game-owned Arcade Pass (10 tiers, 5 missions/season, 12
  achievements, cosmetic titles only), derived leaderboards, per-profile
  preferences/favorites and aggregated watchlist/Wanted alerts. All game math
  uses the shared FVM-estimated intrinsic value contract (stickers/provenance
  excluded) and debits/credits only `Wallet::Vault`; games are simulated
  items-only outcomes with deterministic audit trails (not provably-fair
  real-money claims), and reference EV is disclosed against real buyback/fee
  realization. Committed artifact `data/games.json` is optional at bootstrap
  (absent fails closed with `games_unavailable`; curated tests never require
  it), while `docs/GAMES.md` is generated documentation of the artifact's
  odds, valuation and progression rules and is never read at runtime.
- **VAULT730 Faza 2 (shared SkinCard + 1:1 storefront):** every Trade,
  Market, VAULT730 and Inventory grid uses one CS.MONEY-style `SkinCard`
  (`#282633` surface, 9px radius, 4:3 image, 2-line name, `ST / FN / float` or
  `×N` variant line, stickers/lock badges, bold price + Below Steam badge,
  quick actions). Market/Vault cards expose server preview fields
  (`preview_float_micro`, `preview_wear`, `preview_edition`,
  `preview_stickers`, `delivery_lock_ms`, `promo_purchase`) plus
  `only_listed`/`has_ask`, `below_steam`, `promo` and `price_to_steam_asc`
  filters/sorts; Inventory adds Storage lockers, new-category chips
  (charms/agents/music kits/pins/patches/graffiti), wear/edition/float filters
  and the `promo_purchase` marker. Market/Vault detail pages lead with the
  large image/price/variant/preview hero, chart and similar-items row and move
  order book/ticket/trades/stats into tabs below. Landing, Vault, Market and
  Inventory heroes keep a purple base with campaign accents restricted to
  badges/chips/glows; `GET /api/vault/deals` adds Knives below $X, Sticker Boom,
  Cases & Capsules, Best Deals and Under $5 rows.
- **VAULT730 Trade+:** CS.MONEY-style `/trade` workspace with server-priced
  "What you can get / Trade up to" suggestions, item inspect modal (float bar,
  patterns/phases, applied sticker values, pedigree, mini price chart,
  ←/→ navigation), bulk selection with server budget/category selection,
  live lock countdown + Locked/Ending soon filters/sorts + automatic
  `trade_lock_expired` notifications, server-persisted Trade favorites,
  recent searches, Float < 0.10 preset, richer deterministic bot/contact partner
  books, and the public `/sticker-boom` hub (`GET /api/booms`) with active and
  upcoming booms, real gainers and past boom history.
- **Immersion & autonomous world (Faza 4):** 19 flash events, 6 macro
  policies, 9 boom/bust templates, 13 hero promo campaigns, 28 titles and 8
  rival challenges; deterministic daily market beat guarantees lively
  flash/macro activity every game day alongside the 6-hour boom cadence and
  4–6 rotating hero campaigns (no operator required, catch-up/restart safe,
  legacy hydration backfills templates/campaigns without reset). Profile price
  target alerts (above/below, idempotent per crossing, capped at 60/profile),
  promo/boom/event start alerts, trade-lock/auction-ending/incoming-offer
  notifications (including deterministic autonomous partner offers), daily
  market recap cards (Newsroom + Offline Report), cosmetic check-in streak
  titles, public profile/showcase endpoint, guided replayable first-steps
  tour, notification unread filters/deep links, command-palette recents +
  shortcuts and reduced-motion-aware live price flash. Public SSE
  `notification` frames carry only generic invalidation hints; private inbox
  content stays behind authenticated `/api/me`.
- Full real CS2 catalog under `data/` (17,969 base items across 17 categories,
  38,330 SKUs, 473 containers with explicit 10,000-bps drop tables, 17,969 cached WebP
  images), plus the offline `data/pricebook.json` reference artifact and the
  full content data pack (config anchors, 12 contacts / 60 perks, 271 quest
  definitions, events/news/titles/predictions/rivals, office catalog, 28 named
  firms) — see `docs/CATALOG.md` and `docs/CONTENT.md`.
- Deterministic Rust engine (`crates/engine`): Market order book with
  limit/market/iceberg/ladder/basket orders, escrow, locks, fees, Global Tape,
  candles, valuation/FVM and the Market Impact Bus; VAULT730 storefront with
  dynamic pricing, intake states, quotas, promos, house treasury, cart checkout
  and buyback; inventory instances/stacks, lockers, moves, auto-file rules and
  watchlist; containers/keys, 10→1 and 5-Covert trade-ups, sticker craft,
  pedigree/certification; Exchange/OTC/Wanted/Quiet Desk/Lot House (bundles,
  auctions, liquidation); contacts, campaign/quests/paths/jobs/Armory; world
  events/macro/newsroom/Gazette/wires/rivals/analyst/leagues; Predictions
  (integer CPMM), Credit/Lombard and cosmetic Office; finite-capital bots,
  regimes/index/whale watch, exact x1 offline catch-up and Offline Report.
- Server (`crates/server`): Axum REST + SSE at `/api/events`, signed HttpOnly
  `vault_session` cookie sessions with single active session and idle watchdog,
  deferred chunked catch-up, operator Bearer endpoints under `/api/operator/*`,
  read-only allowlisted `/images/*` media, structured error envelopes,
  fail-closed PostgreSQL JSONB snapshot store (explicit
  `ALLOW_MEMORY_STORE=1` dev/E2E in-memory mode only; unreachable configured DB
  aborts startup; single API writer enforced by a PostgreSQL session advisory
  lock on a held connection, with guarded CLI `reset`), CLI admin helpers
  (`serve`, `migrate`, `reset`), `/api/health` liveness + `/api/ready`
  readiness (including writer-lock health) and `/api/bootstrap` data
  version/count reporting, and non-production `/api/test/*` helpers gated by
  the `test-helpers` Cargo feature + `TEST_HELPERS=1`.
- Frontend (`web/`): React 19 + TypeScript + Vite + Tailwind v4 storefront and
  trading terminal (dense dark CS2 skin-market styling, route-level code
  splitting, accessible dialogs/forms, responsive 360–1680 px layouts),
  TanStack Query server state, SSE live updates, and a Playwright Chromium E2E
  suite against the deterministic test stack with axe accessibility and
  horizontal-overflow checks.
- Tooling: `importer validate`, `validate-content`, `validate-games`,
  `validate-pricebook`, deterministic `gen-content` and `gen-games` (regenerates
  `data/games.json` + `docs/GAMES.md` and fails on drift), catalog/PriceBook
  importers, and the headless balance harness (`vault730-harness`, `--long`).
- Documentation: [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md) (devcontainer,
  one-command local stack/seeding, local dev secrets/cookies, test commands,
  reset/teardown, troubleshooting), [`docs/DEPLOY.md`](docs/DEPLOY.md) (Coolify runbook,
  Traefik/domain labels, env secrets, backups/restore, reset, upgrade/rollback,
  security, smoke usage), [`docs/BACKUP.md`](docs/BACKUP.md) (backup/restore
  scripts, retention, offsite hook, restore drills), [`docs/API.md`](docs/API.md) (every route, auth,
  error index, SSE reference, test helpers, idempotency/atomicity),
  [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md),
  [`docs/ECONOMY_SIMULATION.md`](docs/ECONOMY_SIMULATION.md) (full-simulation
  agents, money/supply, liquidity, scheduling, persistence, observability and
  deferred backlog),
  [`docs/GAMES.md`](docs/GAMES.md) (generated Games Arcade odds, EV/RTP,
  intrinsic value, progression, leaderboards and idempotency rules),
  [`docs/BALANCE.md`](docs/BALANCE.md) (harness metrics and release perf),
  [`docs/CATALOG.md`](docs/CATALOG.md), [`docs/CONTENT.md`](docs/CONTENT.md),
  [`docs/DEPENDENCIES.md`](docs/DEPENDENCIES.md) (dependency/container/action
  baseline, updates and major-migration plan), [`docs/TESTING.md`](docs/TESTING.md)
  (CI/nightly gates, web coverage baseline, bundle-size budget).
- Production assets: `compose.coolify.yaml` (web-only Traefik exposure,
  private api/db, required secrets, `TEST_HELPERS=0`, healthchecks, log
  rotation, resource limits, `pgdata` volume + read-only catalog mount) and
  `scripts/post-deploy-smoke.sh` (health/bootstrap/SPA/catalog/image/
  profile/code/trade checks without printing secrets).

## Architecture (summary of the §0.3 rulings and R1–R14)

- **Modular monolith (R1):** one `api` container hosts the Axum server and the
  in-process engine behind a Tokio mutex. `crates/engine` stays a pure crate
  with no HTTP/DB/file I/O, so a later process split is mechanical.
- **PostgreSQL 18 JSONB snapshot store:** one Postgres service, no TimescaleDB,
  no Valkey. The world is persisted as a versioned JSONB snapshot with
  optimistic revision checks and migrations via SQLx; bounded history windows
  keep snapshots compact.
- **REST + SSE:** REST mutations/queries plus SSE `/api/events` carrying
  revision/tick/session/redacted-notification/catch-up events; clients
  refresh through TanStack Query and poll `/api/world/status` while catching
  up.
- **Rust workspace:** `domain` (pure types/config/schemas, zero I/O), `engine`
  (pure deterministic game systems), `persistence` (Postgres snapshot store and
  migrations), `server` (Axum REST/SSE, sessions, operator CLI, test helpers),
  `importer` (catalog/content tooling, validators), `harness` (headless
  balance/invariant harness library and `vault730-harness` CLI). Frontend
  is `web/` (React 19 + TypeScript + Vite + Tailwind CSS v4).
- **Promo-buyback guard (R14):** promo-purchased items carry a
  `promo_purchase` marker whose Vault buyback is capped at `purchase_basis ×
  (1 − min_buyback_margin)` for life (suspended if below the minimum),
  preserved through lockers/splits/escrow/collateral/returns and cleared on
  transfer to another venue buyer, closing the promo+buyback riskless loop.
- Full decision record: `docs/ARCHITECTURE.md` and the implementation plan
  §0.1–0.3 / SDD ledger R1–R14.

## Prerequisites

- Rust stable (1.98+, edition 2024); CI and the devcontainer pin 1.98.1
  (`Dockerfile` uses `rust:1.98-slim`)
- Node 26 + npm 11 (for `web/`)
- Docker (Compose v2) for the container stack; optional for pure Rust/web dev
  except `make dev-db`
- `curl` and `jq` for the local dev lifecycle scripts; optional `gh`,
  Postgres client and Playwright Chromium (E2E)

Open in the bundled `.devcontainer/` (see
[`.devcontainer/README.md`](.devcontainer/README.md)) for a ready Ubuntu 24.04
environment with Rust 1.98.1, Node 26, Docker-in-Docker and the CLI tools.

## Local development

Full quickstart, URLs, local dev secrets/operator-key/cookie handling,
test/long-run commands and troubleshooting:
[`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md).

One-command full local stack (compose `db` + `api` + `web`, waits for health,
seeds a disposable `Demo Trader` profile via the public API):

```sh
make dev-up     # docker compose up -d --build; bounded readiness wait + seed
make dev-logs   # follow logs
make dev-down   # stop, preserving the local pgdata volume
make dev-reset  # prompt (or require CONFIRM_RESET=1), then delete ONLY local
                # vault730_pgdata and restart fresh
make dev-seed   # re-run demo seed (idempotent)
```

Web is on <http://localhost:8080>. `--no-seed` and `--no-web` are `dev-up`
flags: pass them via `make dev-up DEV_UP_ARGS="--no-seed"` (or `"--no-web"`)
or run `scripts/dev-up.sh` directly. See `scripts/dev-up.sh --help` /
`scripts/dev-down.sh --help` for details.

Alternatively run the pieces on the host:

```sh
# 1. Postgres only, published on loopback 127.0.0.1:5432 for step 2
make dev-db

# 2. Rust API on localhost:8080 (talks to localhost:5432; sets local-dev
#    OPERATOR_KEY/SESSION_SECRET/DATA_DIR defaults via Makefile)
make dev-api

# 3. Vite dev server on localhost:5173 (/api and /images proxied to :8080)
make dev-web
```

(`make dev-api` and compose `web` both use host port 8080; run one at a time.)

Full container stack without the seed:

```sh
make up        # docker compose up -d --build
curl localhost:8080/api/health
make logs      # follow all services
make down
```

A clean database auto-initializes a new world at startup using `WORLD_SEED`
(or a random seed when unset).

### Server CLI / admin helpers

The `vault730-server` binary is a thin CLI around the Axum server:

```sh
# Default (also `serve`): run the HTTP API. Reads the same env vars as compose.
cargo run -p server

# Apply pending SQL migrations to DATABASE_URL.
cargo run -p server -- migrate [--database-url postgres://...]

# Clear the stored snapshot and initialize a fresh world (PostgreSQL target).
# Requires --confirm RESET; optional deterministic seed and demo profile.
# Refuses safely while a live API server holds the writer lock.
cargo run -p server -- reset --confirm RESET --seed 730 --data-dir data \
  [--demo-profile "Demo Trader" --difficulty standard]
```

The operator HTTP routes remain available for runtime admin:
`POST /api/operator/world/reset` (body `{"confirm":"RESET","seed":...}`),
code create/list/revoke, profile list/retire/permanent delete, Quiet aggregate summary and
operator lot cancel. Operator routes require `Authorization: Bearer
<OPERATOR_KEY>`.

### Test helpers (non-production)

For frontend E2E tests (Task 17) and integration tests, build the server with
the `test-helpers` Cargo feature (`cargo build -p server --features test-helpers`)
and start it with env `TEST_HELPERS=1` to enable `/api/test/*` routes. The
default build compiles no helper handlers, so `/api/test/*` falls through to
the standard `404 not_found`; with the feature compiled in but `TEST_HELPERS`
unset/0 the helpers are still disabled and return the same `404 not_found`.
Never enable in production. Helpers: `GET /api/test/status`,
`POST /api/test/funds`, `/api/test/items`, `/api/test/ticks`,
`/api/test/contacts`, `/api/test/events`, `/api/test/armory`,
`/api/test/campaign`, `/api/test/quests`, `/api/test/fast-forward` (backdates
the clock for offline catch-up tests). Full request/response contracts and
examples are in `docs/API.md`.

## Verification and data tooling

```sh
# Fast local checks (subset of CI, excludes E2E): lint + test + content
# determinism + both compose configs. Broader local pass is `make ci-full`
# (long; see docs/DEVELOPMENT.md for excluded gates).
make check

# Rust tests (server with test-helpers, other crates without), validators,
# short harness, web typecheck/lint/Vitest/build
# (excludes fmt/clippy lint, content determinism, E2E, long harness/perf; see
# DEVELOPMENT.md: make lint / make gen-content-check / make e2e / make harness-long / make perf)
make test

# Path-aware local CI helpers (approximate .github/workflows/ci.yml jobs;
# scope/exclusions in docs/TESTING.md and docs/DEVELOPMENT.md)
make ci-meta                    # classifier/pin/docs/guard tests + actionlint if installed
make ci-docs                    # link/anchor + make-target checks
make ci-plan BASE=origin/main   # show suites selected for BASE...HEAD
make ci-backend                 # long: lint + tests + data validators + harness (no rust-engine/replay/audits)
make ci-web                     # typecheck, lint, test:coverage, build, bundle budget (no npm audit)
make ci-e2e                     # Playwright Chromium (long)
TEST_DATABASE_URL=postgres://vault:vault@localhost:5432/vault make ci-postgres
make ci-ops                     # ops script tests
make ci-compose                 # both compose configs (dummy env)
make ci-full                    # long: meta/docs/backend/web/e2e/ops/compose (+ci-postgres if URL); excludes engine/replay/audits/images

# Format, clippy (-D warnings), web typecheck + oxlint (warnings fail)
make lint
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p server --all-features --all-targets -- -D warnings
cargo clippy -p runtime --all-features --all-targets -- -D warnings
cargo test -p server --features test-helpers
cargo test --workspace --exclude server

# Catalog/content/games/PriceBook validation and deterministic generation checks
cargo run --locked -p importer -- validate --data-dir data
cargo run --locked -p importer -- validate-content --data-dir data
cargo run --locked -p importer -- validate-games --data-dir data
cargo run --locked -p importer -- validate-pricebook --data-dir data
make validate-pricebook
make gen-content-check          # regenerates and asserts no diff in data/content
make gen-games-check            # regenerates data/games.json + docs/GAMES.md; asserts no diff
make validate-data              # validate + validate-content + validate-games + validate-pricebook

# Focused games tests (data/parity/HTTP gates; full subset in docs/TESTING.md)
cargo test -p domain --test games --test games_data
cargo test -p importer --test games
cargo test -p server --test api_error_codes --test api_docs_inventory \
  --test api_games_cases --test api_games_results --test api_games_upgrader \
  --test api_games_battles --test api_games_meta --test api_games_full

# Offline PriceBook (schema/importer/validator; see docs/PRICEBOOK.md)
cargo run -p importer -- import-pricebook --data-dir data \
  --source-dir crates/importer/tests/fixtures/pricebook \
  --fetched-at 2026-12-22T00:00:00Z
cargo run -p importer -- validate-pricebook --data-dir data
# Network refresh (Skinport public API, 8 req/5 min shared, cached 5 min):
# cargo run -p importer -- import-pricebook --data-dir data --refresh

# Headless balance harness (no HTTP, release): scripted profiles + bots, metrics, invariants
make harness                    # short CI suite: 1 game day per difficulty
make harness-long               # 2 simulated weeks per difficulty
cargo run --locked --release -p harness -- --data-dir data [--long] [--days N]

# Release performance benchmark (snapshot size/encode/decode, 7-day catch-up, x1000 day)
make perf

# Frontend coverage baseline and bundle-size budget (see docs/TESTING.md)
npm --prefix web run test:coverage
npm --prefix web run build && npm --prefix web run bundle:check   # or: make bundle-check

# Frontend E2E (Playwright Chromium against an isolated in-memory API with TEST_HELPERS=1)
cd web && npx playwright install chromium   # first run only
npm run e2e
npm run e2e:ui                              # interactive mode (optional)

# Compose checks
docker compose config -q
docker compose up --build -d && curl -fsS localhost:8080/api/health && docker compose down
```

Task 12 integration evidence lives in `crates/server/tests`:
`api_journey_core.rs`, `api_journey_inventory_items.rs`,
`api_journey_venues.rs`, `api_journey_progression_world.rs`,
`api_journey_special.rs` (full HTTP journeys across every system, envelopes,
401/403/409 errors, Quiet privacy, non-negative balances),
`api_docs_inventory.rs` (every registered route is documented in
`docs/API.md`), and `perf.rs` (ignored release benchmark).
`crates/engine/tests/riskless_loops.rs` covers targeted no-arbitrage loops
(promo+buyback, Quiet cut/disposal, bundle/auction self loops, credit+
prediction fees, container/trade-up finite EV). CI is path-aware: a `changes`
job classifies the diff (`scripts/ci/changed-suites.mjs`, fail-safe to full on
unknown/empty/error) and runs only affected jobs: `docs` link/anchor + make
target checks and guarded docs tests, `rust-lint`, targeted `rust-tests`,
`rust-engine`, `rust-data` (`validate`, `validate-content`, `validate-games`,
`validate-pricebook`, determinism diffs, short harness), `postgres`
(`postgres_store`, `postgres_bootstrap`, `postgres_single_writer`), `replay`
matrix/compare, `web` (typecheck, single `test:coverage`, lint, build, bundle
budget), Playwright E2E (Chromium, axe + responsive), `ops-scripts`,
`audit-rust`/`audit-web` and `compose`; `meta` always runs classifier/pin/docs
tests, pinned `actionlint v1.7.12` and YAML parsing. **`CI Gate`** aggregates
success/skipped (with `changes` and `meta` required to succeed). Branch
protection/rulesets are owner-configured on `main` (not enabled by workflow
files). A separate path-aware `Container Images` workflow builds only touched
images on pull requests (read-only, no GHCR push, Trivy scan), publishes all
three `api`/`web`/`db` images to GHCR as `ghcr.io/<owner>/<repo>-{api,web,db}`
on push to `main`, `v*` tags and `workflow_dispatch`, and aggregates into
`Images Gate`; see [`docs/DEPENDENCIES.md`](docs/DEPENDENCIES.md) for image
tags, Coolify consumption notes and the dependency/migration baseline. A
daily `Nightly` workflow runs the ignored PostgreSQL/release perf/30-day
catch-up tests and the long balance harness, uploading logs as artifacts; see
[`docs/TESTING.md`](docs/TESTING.md) for the path-aware job map, `CI Gate`
skip logic, nightly workflow, web coverage thresholds and bundle-size budget.

```sh
# Validate both compose manifests (production compose requires env vars to be
# present; dummy values suffice for config validation):
docker compose config -q
DATABASE_URL=postgres://u:p@db:5432/u OPERATOR_KEY=x SESSION_SECRET=x \
  POSTGRES_PASSWORD=x docker compose -f compose.coolify.yaml config -q
```

## Environment variables

See `.env.example`. All compose variables have safe local-dev defaults;
production values (secrets) live in Coolify, never in git.

| Variable         | Used by | Meaning                                            |
| ---------------- | ------- | -------------------------------------------------- |
| `DATABASE_URL`   | api     | Postgres connection string; `db:5432` inside compose, `localhost:5432` for `make dev-api` |
| `OPERATOR_KEY`   | api     | Bearer token for `/api/operator/*`                 |
| `SESSION_SECRET` | api     | HMAC key for the signed `vault_session` cookie     |
| `DATA_DIR`       | api     | Catalog/content/images root (`/data` in compose, `data` for `make dev-api`) |
| `WORLD_SEED`     | api     | Optional u64 seed for a brand-new world (random when unset; ignored when a snapshot exists) |
| `TEST_HELPERS`   | api     | Non-production: build with `--features test-helpers` and set exactly `1` to register `/api/test/*` helpers (default build excludes them) |
| `ALLOW_MEMORY_STORE` | api | Explicit local-dev/E2E opt-in (`1`) for the ephemeral in-memory store when `DATABASE_URL` is unset; startup refuses to boot otherwise |
| `DB_PORT`        | db      | Host port for `make dev-db` (loopback, default 5432) |
| `PORT`           | api     | API listen port (default 8080)                     |
| `RUST_LOG`       | api     | tracing filter (default `info`)                    |
| `LOG_FORMAT`     | api     | `human` (default) or `json` structured logs        |
| `TICK_PERSIST_INTERVAL_MS` | api | Coalesced tick snapshot cadence in ms (default `15000`; positive integer, invalid/0 fails startup). Mutations/session/catch-up checkpoints and shutdown stay immediately durable |
| `STARTUP_CATCHUP_MAX_TICKS` | api | Synchronous restart-recovery catch-up budget in ticks (default `32` = 160 game minutes; unsigned u64, invalid fails startup). Remaining recovery is deferred to the resumable background worker |
| `COOLIFY_NETWORK` | prod compose | External Traefik Docker network name (default `coolify`); domain routing is Coolify-managed via `docker_compose_domains` for service `web` (`http://market.local`) |

Production-only keys (`POSTGRES_PASSWORD`, required `DATABASE_URL`,
`OPERATOR_KEY`, `SESSION_SECRET`, `COOLIFY_NETWORK`, `TEST_HELPERS=0`) plus the
Coolify-managed per-service domain (`docker_compose_domains` for `web`) are documented with secret generation
and Coolify steps in [`docs/DEPLOY.md`](docs/DEPLOY.md); keep all real secret
values in Coolify, never in git.

## Repository layout

```
crates/domain        Pure types, JSON parsing, catalog/content/pricebook schemas (zero I/O)
crates/engine        Deterministic game systems (no HTTP/DB/file I/O)
crates/persistence   Postgres snapshot store, migrations, in-memory store
crates/runtime       Transport-neutral runtime core: state, persistence facade, clock/SSE/mutations, snapshot prep
crates/server        Axum REST + SSE transport, sessions, clock/SSE facades, operator CLI, test helpers
crates/importer      Catalog/content/games/PriceBook CLI: import-catalog, import-pricebook, gen-content, gen-games, validators, docs
crates/harness       Headless balance/invariant harness library + vault730-harness CLI (scripted profiles, bots, stress/boom scenarios, invariants)
web/                 React 19 + TypeScript + Vite + Tailwind v4 SPA (incl. Games Arcade pages); Vitest tests in src/, Playwright specs in e2e/
data/                Committed catalog.json + images/ + content/ JSON + games.json (pricebook.json generated offline)
docs/                API.md, ARCHITECTURE.md, BACKUP.md, BALANCE.md, CATALOG.md, CONTENT.md, DEFERRED.md, DEPENDENCIES.md, DEPLOY.md, DEVELOPMENT.md, GAMES.md, PRICEBOOK.md, TESTING.md
compose.yaml         Local-dev api + db + web topology (web on localhost:8080)
compose.coolify.yaml Production Coolify/Traefik compose resource (web only public)
Caddyfile            Edge proxy: SPA, /api/*, /api/events SSE, /events, /images/*, security/cache headers
scripts/             post-deploy-smoke.sh, backup-db.sh, restore-db.sh, tests/test-backup-restore.sh, dev-up/dev-down/dev-seed (local lifecycle)
.devcontainer/       Ubuntu 24.04 devcontainer (Rust 1.98.1, Node 26, Docker-in-Docker)
Dockerfile           api multi-stage build (non-root)
web/Dockerfile       web build + Caddy serve
.github/workflows/   CI (path-aware jobs + CI Gate: Rust lint/tests/engine/data, Postgres, web/E2E, audits, compose) + Nightly (Postgres ignored/release perf + long harness) + Container Images (path-aware api/web/db PR builds + Images Gate, GHCR publish on main/tags)
```

## Deployment

The production resource is [`compose.coolify.yaml`](compose.coolify.yaml),
deployed as a single Docker Compose resource on the existing Coolify host
(Traefik 3.8) at `http://market.local`: only `web` is routed by Traefik;
`api` and `db` have no host ports and stay on the private network; `pgdata`
is the persistent Postgres volume and catalog/content/images are baked
read-only into the `api` image at `/data` (including `data/games.json`; local
dev `compose.yaml` bind-mounts `./data:/data:ro`). Production secrets live in Coolify env, `TEST_HELPERS` is pinned
to `0`, and containers have healthchecks, restart policy, log rotation and
resource limits.

See [`docs/DEPLOY.md`](docs/DEPLOY.md) for the exact Coolify steps, env vars
and secret generation, Coolify-managed per-service domain
(`docker_compose_domains` for `web` → `http://market.local`) plus hosts-file
mapping for `.local`, post-deploy verification and `scripts/post-deploy-smoke.sh`,
operator key handling, backup/restore commands, world reset, upgrade/rollback
and security notes. The controller handles GitHub push and the external
Coolify deployment.

## Data and attribution

- CS2 item names, categories, rarities and images © **Valve**. Used in a
  private, non-commercial fan project with no affiliation to Valve or CS.MONEY.
- Catalog source datasets by **ByMykel/CSGO-API** (<https://github.com/ByMykel/CSGO-API>),
  **MIT license**. The committed `data/catalog.json` records the source file
  list, snapshot SHA-256 and generation timestamp; `data/images/` caches the
  original item images and an original VAULT730 SVG placeholder.
- Offline PriceBook snapshots use the public **Skinport API**
  (<https://skinport.com>, see [`docs/PRICEBOOK.md`](docs/PRICEBOOK.md)).
  Market data remains subject to Skinport's terms and attribution
  requirements; the snapshot is an offline reference (live prices only when
  `quantity > 0`, never a live quote) and is fetched only by the importer CLI,
  never by runtime servers.
- “Steam Price” is VAULT730's *simulated* reference price — not the Steam
  Community Market price. All prices, balances and odds in the game are
  simulated integers computed by the engine. Seed prices are deterministic
  heuristics documented in `docs/CATALOG.md`, not live market data. Runtime
  servers load committed JSON and images locally and never call external item
  or price APIs.
- Original branding, logo, typography, copy and component design.
