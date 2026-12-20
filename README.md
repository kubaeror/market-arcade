# VAULT730

A private, singleplayer economy sandbox in the browser: you trade real CS2
skins, stickers, cases and capsules across two platforms with separate prices
and separate wallets — the **Market** (an order-book exchange) and
**VAULT730** (a storefront with stock, buyback, promos and a cart). All game
logic runs on the backend in Rust; the browser only renders what the engine
says. The world ticks every 5 game minutes, 24/7 — even while you are away —
and can be sped up (x1–x1000) while you are online.

> **Simulation only.** Every price, print, balance and odds value is
> simulated. No real money, no real trades, no Steam integration.

## Status

Tasks 1–4 are complete: the monorepo builds, tests and boots with the target
container topology; the curated VAULT730 catalog is committed under
`data/` (153 real CS2 base items, 1,233 SKUs including wear/edition variants,
14 containers with explicit 10,000-bps drop tables, cached images and
`docs/CATALOG.md`); the full content data pack is committed under
`data/content/` (config, 12 contacts, 271 quest definitions, events/news/
titles/predictions/rivals, office catalog, 28 named firms; `docs/CONTENT.md`);
and the Task 4 API is live: PostgreSQL JSONB world snapshot persistence,
bootstrap/profile/session/speed/code/operator routes, SSE `/api/events`,
signed `vault_session` cookie, single active session with offline x1 catch-up
and idle watchdog, virtual clock ticker hook, and safe `/images/{file}` media.
See `docs/API.md` for every route and error code. The web app still shows a
branded placeholder built on the design tokens; Trading/game screens arrive
in later tasks.

### Catalog tooling

```sh
# Validate the committed catalog schema, references, odds and images
cargo run -p importer -- validate --data-dir data
make validate-catalog

# Rebuild data/catalog.json, data/images/ and docs/CATALOG.md
# (network is used only by this developer tool, never at runtime)
cargo run -p importer -- import-catalog --data-dir data --docs-dir docs
cargo run -p importer -- import-catalog --source-dir /path/to/csgo-api/en --offline
```

`import-catalog` consumes the seven ByMykel/CSGO-API English datasets
(`skins.json`, `skins_not_grouped.json`, `stickers.json`, `crates.json`,
`keys.json`, `collectibles.json`, `collections.json`), applies the curated
launch selection in `crates/importer/src/selection.rs`, computes deterministic
integer-cent seed prices, downloads/verifies images (falling back to an
original SVG placeholder), and writes the docs. See `docs/CATALOG.md` for the
exact JSON schema, counts, odds policy, pricing heuristics and validation
invariants.

### Content data pack

```sh
# Validate the committed content pack (config/contacts/quests/events/office/firms)
cargo run -p importer -- validate-content --data-dir data
make validate-content

# Regenerate data/content/*.json deterministically (validates before writing)
make gen-content
```

See `docs/CONTENT.md` for the full schema, vocabularies (objective/reward/
effect kinds, event kinds, perk feature tags) and the engine requirements
Tasks 8–10 must implement.

## Architecture (summary of the §0.3 rulings)

- **Modular monolith:** one `api` container hosts the Axum server and the
  in-process engine behind a Tokio mutex. `crates/engine` stays a pure crate
  with no HTTP/DB dependencies, so a later process split is mechanical.
- **PostgreSQL 18 snapshot store:** one Postgres service, no TimescaleDB, no
  Valkey. The world is persisted as a versioned JSONB snapshot.
- **REST + SSE:** `POST`-style mutations plus `/api/events` (SSE) carrying
  revision/notification/session events; the client refreshes through TanStack
  Query and polls `/api/world/status` while catching up.
- **Rust workspace:** `domain` (pure types/config/schemas, zero I/O), `engine` (pure
  deterministic game systems), `persistence` (Postgres snapshot store and
  migrations), `server` (Axum REST + SSE, sessions, operator endpoints),
  `importer` (catalog/content tooling). The frontend is `web/` (React 19 +
  TypeScript + Vite + Tailwind CSS v4).

## Prerequisites

- Rust stable (1.98+, edition 2024)
- Node 26 + npm 11
- Docker (Compose v2) for the container stack; optional for pure Rust/web dev
  except `make dev-db`

## Local development

```sh
# 1. Postgres only, published on loopback 127.0.0.1:5432 for step 2
#    (never exposed publicly — Coolify/Traefik does not route it)
make dev-db

# 2. Rust API on localhost:8080 (RUST_LOG=debug, talks to localhost:5432;
#    sets local-dev OPERATOR_KEY/SESSION_SECRET/DATA_DIR defaults via Makefile)
make dev-api

# 3. Vite dev server on localhost:5173 (/api and /images proxied to :8080)
make dev-web
```

Full container stack (builds images, web published on <http://localhost:8080>):

```sh
make up        # docker compose up -d --build
curl localhost:8080/api/health
make logs      # follow all services
make down
```

Verification:

```sh
make test      # cargo test --workspace + importer validate + npm test (Vitest)
make lint      # cargo fmt --check + clippy -D warnings + typecheck + oxlint
make build     # release build of workspace + web bundle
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
| `DB_PORT`        | db      | Host port for `make dev-db` (loopback, default 5432) |
| `PORT`           | api     | API listen port (default 8080)                     |
| `RUST_LOG`       | api     | tracing filter (default `info`)                    |

## Repository layout

```
crates/domain        Pure types, JSON parsing, catalog/content schemas (zero I/O)
crates/engine        Deterministic game systems (no HTTP/DB)
crates/persistence   Postgres snapshot store, migrations
crates/server        Axum REST + SSE transport, sessions
crates/importer      Catalog/content CLI: import-catalog, image cache, validator, docs generator
crates/importer/src/builder/...  Curated item/SKU/drop-table builders
crates/importer/tests/           Builder, image, drop-table and negative validator tests
web/                 React 19 + TypeScript + Vite + Tailwind v4
data/                Committed catalog.json + images/ + content/ (Task 3 content JSON)
docs/                API.md, CATALOG.md, CONTENT.md (grow per task)
compose.yaml         api + db + web topology
Caddyfile            Edge proxy: SPA, /api/*, /events, /images/*
Dockerfile           api multi-stage build (non-root)
web/Dockerfile       web build + Caddy serve
```

## Deployment intent

Single Docker Compose resource on the existing Coolify host (Traefik 3.8),
domain `market.local`: only the `web` container is public; Traefik routes the
domain to its port 80 with TLS. `api` and `db` stay on the internal network;
`pgdata` is the persistent database volume. Restore/backup and production
deployment are automated in Task 18.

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
