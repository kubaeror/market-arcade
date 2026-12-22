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

The **v1 product is feature-complete and release-ready**: the Rust backend and
React frontend (Market, VAULT730, Inventory, Container
Bay, Trade-Up, Exchange/Wanted/Quiet Desk/Lot House, Quests/Paths/Armory,
Predictions, Credit, Office, Newsroom/Tape/Gazette,
Portfolio/League/Rivals/Analyst, Screener/Journal/Replay, Operator Control
Room, Offline Report) are in place with Vitest and Playwright end-to-end
coverage. Production runs as three standalone Coolify resources
(`vault730-db`, `vault730-api`, `vault730-web`) with the legacy
single-resource `compose.coolify.yaml` supported as a fallback; the runbook,
verified backup/restore tooling and post-deploy smoke script live in
[`docs/DEPLOY.md`](docs/DEPLOY.md), [`docs/BACKUP.md`](docs/BACKUP.md),
`scripts/post-deploy-smoke.sh`, `scripts/backup-db.sh` and
`scripts/restore-db.sh`. The controller performs external GitHub pushes and
Coolify deployments at `market.local`.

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
- Curated real CS2 catalog under `data/` (550 base items across 16 categories,
  4,108 SKUs, 29 containers with explicit 10,000-bps drop tables, cached WebP images) and the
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
  `TEST_HELPERS=1`.
- Frontend (`web/`): React 19 + TypeScript + Vite + Tailwind v4 storefront and
  trading terminal (dense dark CS2 skin-market styling, route-level code
  splitting, accessible dialogs/forms, responsive 360–1680 px layouts),
  TanStack Query server state, SSE live updates, and a Playwright Chromium E2E
  suite against the deterministic test stack with axe accessibility and
  horizontal-overflow checks.
- Tooling: `importer validate`, `validate-content`, deterministic `gen-content`,
  catalog importer, and the headless balance harness (`harness`, `--long`).
- Documentation: [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md) (devcontainer,
  one-command local stack/seeding, local dev secrets/cookies, test commands,
  reset/teardown, troubleshooting), [`docs/DEPLOY.md`](docs/DEPLOY.md) (Coolify runbook,
  Traefik/domain labels, env secrets, backups/restore, reset, upgrade/rollback,
  security, smoke usage), [`docs/BACKUP.md`](docs/BACKUP.md) (backup/restore
  scripts, retention, offsite hook, restore drills), [`docs/API.md`](docs/API.md) (every route, auth,
  error index, SSE reference, test helpers, idempotency/atomicity),
  [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md),
  [`docs/BALANCE.md`](docs/BALANCE.md) (harness metrics and release perf),
  [`docs/CATALOG.md`](docs/CATALOG.md), [`docs/CONTENT.md`](docs/CONTENT.md),
  [`docs/DEPENDENCIES.md`](docs/DEPENDENCIES.md) (dependency/container/action
  baseline, updates and major-migration plan), [`docs/TESTING.md`](docs/TESTING.md)
  (CI/nightly gates, web coverage baseline, bundle-size budget),
  [`docs/DEFERRED.md`](docs/DEFERRED.md) (accepted residuals and deferred
  follow-ups), [`docs/AUDIT-2026-12-22.md`](docs/AUDIT-2026-12-22.md) and
  [`docs/AUDIT-2026-12-22-PLAN.md`](docs/AUDIT-2026-12-22-PLAN.md) (architecture
  audit findings and P0–P3 remediation roadmap).
- Production assets: three standalone Coolify resources (`vault730-db`,
  `vault730-api`, `vault730-web`) documented in `docs/DEPLOY.md`; the legacy
  [`compose.coolify.yaml`](compose.coolify.yaml) single-resource fallback
  (web-only Traefik exposure, private api/db, required secrets,
  `TEST_HELPERS=0`, healthchecks, log rotation, resource limits, `pgdata`
  volume + read-only catalog mount); and `scripts/post-deploy-smoke.sh`
  (health/bootstrap/SPA/catalog/image/profile/code/trade/retire checks without
  printing secrets).

## Architecture (summary of the §0.3 rulings and R1–R14)

- **Modular monolith (R1):** one `api` container hosts the Axum server and the
  in-process engine behind a Tokio mutex. `crates/engine` stays a pure crate
  with no HTTP/DB/file I/O, keeping persistence/frontend separation clean while
  the single API writer remains authoritative.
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
  `importer` (catalog/content tooling, validators, balance harness). Frontend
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
  (`Dockerfile` build stage uses `rust:1.98.1-slim` pinned by digest; API
  runtime uses pinned `debian:trixie-slim` matching the trixie build stage)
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
code create/list/revoke, profile list/retire, Quiet aggregate summary and
operator lot cancel. Operator routes require `Authorization: Bearer
<OPERATOR_KEY>`.

### Test helpers (non-production)

For frontend E2E and integration tests, start the API with
env `TEST_HELPERS=1` to enable `/api/test/*` routes; when unset/0 every
`/api/test/*` path is a standard `404 not_found` and no handlers are
registered. Never enable in production. Helpers: `GET /api/test/status`,
`POST /api/test/funds`, `/api/test/items`, `/api/test/ticks`,
`/api/test/contacts`, `/api/test/events`, `/api/test/armory`,
`/api/test/campaign`, `/api/test/quests`, `/api/test/fast-forward` (backdates
the clock for offline catch-up tests). Full request/response contracts and
examples are in `docs/API.md`.

## Verification and data tooling

```sh
# Fast local CI-style gate (excludes E2E, coverage/bundle budgets, Postgres
# integration, audits and image builds): lint + test + content determinism +
# both compose configs (Playwright E2E stays in make e2e)
make check

# Workspace tests, validators, short harness, web typecheck/lint/Vitest/build
# (excludes fmt/clippy lint, content determinism, E2E, long harness/perf; see
# DEVELOPMENT.md: make lint / make gen-content-check / make e2e / make harness-long / make perf)
make test

# Format, clippy (-D warnings), web typecheck + oxlint (warnings fail)
make lint
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Catalog/content validation and deterministic generation check
cargo run --locked -p importer -- validate --data-dir data
cargo run --locked -p importer -- validate-content --data-dir data
make gen-content-check          # regenerates and asserts no diff in data/content

# Headless balance harness (no HTTP): scripted profiles + bots, metrics, invariants
make harness                    # short CI suite: 1 game day per difficulty
make harness-long               # release: 2 simulated weeks per difficulty
cargo run -p importer -- harness --data-dir data [--long] [--days N]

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

Integration evidence lives in `crates/server/tests`:
`api_journey_core.rs`, `api_journey_inventory_items.rs`,
`api_journey_venues.rs`, `api_journey_progression_world.rs`,
`api_journey_special.rs` (full HTTP journeys across every system, envelopes,
401/403/409 errors, Quiet privacy, non-negative balances),
`api_docs_inventory.rs` (every registered route is documented in
`docs/API.md`), `api_error_codes.rs` (error-code index/mapping parity),
`api_readiness.rs` / `api_hardening.rs` / `api_catchup_lifecycle.rs`
(readiness, hardening, bounded catch-up), `api_snapshot_migrations.rs`, and
`perf.rs` (ignored release benchmark).
`crates/engine/tests/riskless_loops.rs` covers targeted no-arbitrage loops
(promo+buyback, Quiet cut/disposal, bundle/auction self loops, credit+
prediction fees, container/trade-up finite EV). CI runs fmt, clippy, workspace
tests, PostgreSQL integration tests (`postgres_store`, `postgres_bootstrap`),
validators, `gen-content` determinism diff, the short harness, `cargo audit`,
`npm audit --omit=dev --audit-level=high`, web
typecheck/Vitest/coverage/lint/build/bundle budget, Playwright E2E (Chromium,
axe + responsive) and `docker compose config -q` for both local and production
compose files. A separate `Container Images` workflow builds the `api`, `web`
and `db` Dockerfiles on pull requests (no push), scans them with Trivy and
publishes them to GHCR as `ghcr.io/<owner>/<repo>-{api,web,db}` on `main`,
`v*` tags and `workflow_dispatch`; see
[`docs/DEPENDENCIES.md`](docs/DEPENDENCIES.md) for image tags, Coolify
consumption notes and the dependency/migration baseline. A daily `Nightly`
workflow runs the ignored PostgreSQL/release perf/30-day catch-up tests and
the long balance harness, uploading logs as artifacts; see
[`docs/TESTING.md`](docs/TESTING.md) for the nightly workflow, web coverage
thresholds (enforced in PR CI) and the bundle-size budget.

```sh
# Validate both compose manifests (production compose requires env vars to be
# present; dummy values suffice for config validation):
docker compose config -q
DATABASE_URL=postgres://u:p@db:5432/u OPERATOR_KEY=x SESSION_SECRET=x \
  POSTGRES_PASSWORD=x docker compose -f compose.coolify.yaml config -q
```

## Environment variables

All defaults live in `.env.example`; production secrets live in Coolify, never
in git. Full production and backup/restore variable reference:
[`docs/DEPLOY.md`](docs/DEPLOY.md) and [`docs/BACKUP.md`](docs/BACKUP.md).

| Variable | Used by | Meaning |
| --- | --- | --- |
| `VAULT_ENV` | api | `development` (default) or `production`; production requires absolute `DATA_DIR`, `DATABASE_URL`, `TEST_HELPERS=0`, `ALLOW_MEMORY_STORE=0` |
| `POSTGRES_USER` / `POSTGRES_PASSWORD` / `POSTGRES_DB` | db / compose | Postgres role, password and database (local defaults `vault`/`vault`/`vault`; production password required) |
| `DB_PORT` | dev db | Host loopback port for `make dev-db` (default `5432`) |
| `DATABASE_URL` | api | Postgres connection string; required in production/split deployment, `db:5432` in compose or the `vault730-db` UUID hostname in split Coolify |
| `OPERATOR_KEY` | api | Operator Bearer token for `/api/operator/*`; required, min 16 bytes with ≥6 distinct values |
| `SESSION_SECRET` | api | HMAC key for the signed `vault_session` cookie; required, min 32 bytes with ≥6 distinct values |
| `DATA_DIR` | api | Catalog/content/images root (default `data`; absolute `/data` in production, baked read-only into the api image) |
| `PORT` | api | API listen port (default `8080`; must be `1..=65535`) |
| `WORLD_SEED` | api | Optional u64 seed for initializing a brand-new world (random when unset; ignored when a snapshot exists) |
| `TEST_HELPERS` | api | Non-production: exactly `1` registers `/api/test/*` helpers; must be `0` in production |
| `ALLOW_MEMORY_STORE` | api | Explicit dev/E2E opt-in (`1`) for the ephemeral in-memory store only when `DATABASE_URL` is unset; must be `0` in production; configured/unreachable DB aborts startup |
| `TICK_PERSIST_INTERVAL_MS` | api | Coalesced tick snapshot cadence in ms (default `1500`; positive integer, invalid/0 fails startup); mutations/session/catch-up checkpoints/shutdown stay immediately durable |
| `STARTUP_CATCHUP_MAX_TICKS` | api | Synchronous restart-recovery catch-up budget in ticks (default `32` = 160 game minutes; unsigned u64, `0` defers all recovery ticks, invalid fails startup) |
| `SSE_REPLAY_EVENTS` | api | In-memory SSE `Last-Event-ID` replay ring bound (default `256`, max `4096`; `0` disables replay) |
| `RUST_LOG` | api | Tracing filter (default `info`; invalid filter aborts startup) |
| `LOG_FORMAT` | api | `human` (default) or `json` structured logs with request ids/access fields |
| `TRUST_PROXY_HEADERS` | api | `1` (default) trusts rightmost `X-Forwarded-*` from the trusted edge; `0` ignores forwarded headers and uses the TCP peer |
| `SESSION_MAX_AGE_HOURS` | api | Signed cookie max lifetime in hours (default `168` = 7 days; `1..=8760`); heartbeat rolls active sessions forward |
| `REQUEST_TIMEOUT_SECS` | api | Read-only GET/HEAD timeout in seconds (default `30`; `1..=3600`; SSE, lazy pedigree GET and mutations exempt) |
| `RATE_LIMIT_MUTATIONS_PER_MINUTE` | api | Per-client mutating-request budget per 60 s window (default `120`) |
| `RATE_LIMIT_READS_PER_MINUTE` | api | Per-client GET/HEAD budget per 60 s window (default `1200`) |
| `OPERATOR_AUTH_MAX_FAILURES` | api | Failed operator-auth attempts per client/window before `429` (default `10`) |
| `OPERATOR_AUTH_GLOBAL_MAX_FAILURES` | api | Global failed operator-auth budget/window (default `50`) |
| `OPERATOR_AUTH_WINDOW_SECS` | api | Operator-auth failure window seconds (default `300`; `1..=86400`) |
| `SSE_MAX_SUBSCRIBERS` | api | Max concurrent `/api/events` streams (default `64`; excess returns `503 sse_unavailable`) |
| `CADDY_TRUSTED_PROXIES` | web/Caddy | Space-separated exact proxy IPs/CIDRs Caddy trusts for `X-Forwarded-*` (default loopback `127.0.0.1/32 ::1`; set exact Traefik IP/CIDR in production) |
| `API_UPSTREAM` | web/Caddy | Optional API proxy upstream (default `api:8080`, matching the compose service and split Coolify network alias) |
| `COOLIFY_NETWORK` | legacy compose | External Traefik Docker network name for legacy `compose.coolify.yaml` (default `coolify`); split resources join Coolify's network individually |
| `WEB_DOMAIN` / `TRAEFIK_ENTRYPOINT` | legacy compose | Unused with Coolify-managed per-service domains (`docker_compose_domains` for `web` → `http://market.local`) |
| `VITE_CLIENT_ERROR_ENDPOINT` | web build | Client error reporting endpoint (default `/api/client-errors`; `off` disables) |
| `BACKUP_DIR` / `BACKUP_RETENTION_DAYS` / `BACKUP_RETENTION_COUNT` / `BACKUP_OFFSITE_CMD` | backup/restore scripts | Backup output/retention/offsite-hook settings; see [`docs/BACKUP.md`](docs/BACKUP.md) |

Production-only keys (`POSTGRES_PASSWORD`, required `DATABASE_URL`,
`OPERATOR_KEY`, `SESSION_SECRET`, `VAULT_ENV=production`, `TEST_HELPERS=0`,
`ALLOW_MEMORY_STORE=0`) plus the Coolify-managed domain and edge proxy list
(`CADDY_TRUSTED_PROXIES`) are documented with secret generation and split
deploy steps in [`docs/DEPLOY.md`](docs/DEPLOY.md); keep all real secret
values in Coolify, never in git.

## Repository layout

```
crates/domain        Pure types, JSON parsing, catalog/content schemas (zero I/O)
crates/engine        Deterministic game systems (no HTTP/DB/file I/O)
crates/persistence   Postgres snapshot store, migrations, in-memory store
crates/server        Axum REST + SSE transport, sessions, clock/SSE, operator CLI, test helpers
crates/importer      Catalog/content CLI: import-catalog, validators, docs, balance harness
web/                 React 19 + TypeScript + Vite + Tailwind v4 SPA; Vitest tests in src/, Playwright specs in e2e/
data/                Committed catalog.json + images/ + content/ JSON
docs/                API.md, ARCHITECTURE.md, BACKUP.md, BALANCE.md, CATALOG.md, CONTENT.md, DEFERRED.md, DEPENDENCIES.md, DEPLOY.md, DEVELOPMENT.md, TESTING.md, AUDIT-2026-12-22.md, AUDIT-2026-12-22-PLAN.md
compose.yaml         Local-dev api + db + web topology (web on localhost:8080)
compose.coolify.yaml Legacy single-resource Coolify/Traefik compose fallback (web only public)
Caddyfile            Edge proxy: SPA, /api/*, /api/events SSE, /events, /images/*, security/cache headers; API_UPSTREAM default api:8080
scripts/             post-deploy-smoke.sh, backup-db.sh, restore-db.sh, tests/test-backup-restore.sh, dev-up/dev-down/dev-seed (local lifecycle)
.devcontainer/       Ubuntu 24.04 devcontainer (Rust 1.98.1, Node 26, Docker-in-Docker)
Dockerfile           api multi-stage build (non-root)
web/Dockerfile       web build + Caddy serve
.github/workflows/   CI (Rust fmt/clippy/test, validators, harness, web + E2E, both compose files) + Nightly (Postgres ignored/release perf + long harness) + Container Images (api/web/db builds on PRs, GHCR push on main/tags)
```

## Deployment

Production runs as **three standalone Coolify resources** in project
`vault730` on the existing Coolify host (Traefik 3.8) at
`http://market.local`: `vault730-db` (PostgreSQL 18, private), `vault730-api`
(Rust API, no public domain, custom network alias `api`, exactly one writer)
and `vault730-web` (Caddy SPA, Traefik-routed container port 80). Only `web` is
public; `api` and `db` stay on the private network. Catalog/content/images are
baked read-only into the `api` image at `/data` (local dev `compose.yaml`
bind-mounts `./data:/data:ro`). Production secrets live in Coolify env,
`TEST_HELPERS=0` and `ALLOW_MEMORY_STORE=0`; containers have healthchecks,
restart policy, log rotation and resource limits.

The legacy single-resource [`compose.coolify.yaml`](compose.coolify.yaml)
stack remains supported as a local-equivalent fallback/rollback reference
(web routed by Traefik, private api/db, `pgdata` volume). Git/Dockerfile
build packs remain the default until GHCR image tags are switched in Coolify.

See [`docs/DEPLOY.md`](docs/DEPLOY.md) for the split-resource topology, exact
env vars, secret generation, deploy order (`db` → migrations → single `api` →
`web`), `CADDY_TRUSTED_PROXIES` setup, post-deploy verification and
`scripts/post-deploy-smoke.sh`, operator key handling, backup/restore
commands, world reset, upgrade/rollback and security notes. The controller
handles GitHub push and the external Coolify deployment.

## Data and attribution

- CS2 item names, categories, rarities and images © **Valve**. Used in a
  private, non-commercial fan project with no affiliation to Valve or CS.MONEY.
- Catalog source datasets by **ByMykel/CSGO-API** (<https://github.com/ByMykel/CSGO-API>),
  **MIT license**. The committed `data/catalog.json` records the source file
  list, snapshot SHA-256 and generation timestamp; `data/images/` caches the
  original item images and an original VAULT730 SVG placeholder.
- “Steam Price” is VAULT730's *simulated* reference price — not the Steam
  Community Market price. All prices, balances and odds in the game are
  simulated integers computed by the engine. Seed prices are deterministic
  heuristics documented in `docs/CATALOG.md`, not live market data. Runtime
  servers load the committed JSON and images locally and never call external
  item or price APIs.
- Original branding, logo, typography, copy and component design.
