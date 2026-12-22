# VAULT730 development guide

Quickstart for running VAULT730 locally, either inside the devcontainer or on
the host, plus the test/check commands and troubleshooting for the local
stack. Production/Coolify deployment is covered in
[`docs/DEPLOY.md`](DEPLOY.md); API contracts are in
[`docs/API.md`](API.md).

> **Local dev only.** `.env.example` and `compose.yaml` contain public,
> disposable local defaults (database password `vault`, dev operator/session
> keys). Never reuse them on a shared or public deployment. Production secrets
> live only in Coolify env (see [`docs/DEPLOY.md`](DEPLOY.md)).

## 1. Quickstart

### Option A — devcontainer (recommended)

The repository ships `.devcontainer/` (Ubuntu 24.04 base pinned by digest) with:

- Rust **1.98.1** (matches CI/devcontainer pin; `Dockerfile` uses pinned `rust:1.98.1-slim`; workspace `rust-version = 1.98`; API runtime pinned `debian:trixie-slim`)
- Node **26.13.1** + npm (CI and `web/Dockerfile` track the Node 26 line)
- Docker-in-Docker with the Compose plugin
- `git`, `gh`, `curl`, `jq`, `psql` (postgresql-client)

Open the checkout in VS Code **Dev Containers** / Codespaces (or run
`devcontainer up --workspace-folder .`). `postCreateCommand` installs missing
CLI packages, verifies the toolchain versions, checks `docker info` for the
nested daemon and runs `npm ci` in `web/`.
Forwarded ports: `8080` (compose web/API or host API), `5173` (Vite dev
server), `5432` (Postgres on loopback).

```sh
make dev-up     # db + api + web, waits for readiness, seeds "Demo Trader"
# open http://localhost:8080 (port forwarded)
```

Details and the host-Docker vs Docker-in-Docker caveat are in
[`.devcontainer/README.md`](../.devcontainer/README.md).

### Option B — host toolchain

Prerequisites:

- Rust **1.98.1** (`rustup toolchain install 1.98.1 && rustup default 1.98.1`)
- Node **26** + npm 11 (for `web/`)
- Docker Engine with Compose v2+ (for the compose stack / `make dev-db`)
- `curl` and `jq` (dev lifecycle scripts and `scripts/post-deploy-smoke.sh`)
- Optional: `gh`, `psql`/Postgres client, Playwright Chromium for E2E

No `.env` is required: `compose.yaml` and the Makefile have safe local-dev
defaults matching `.env.example`. To override ports/passwords, copy
`.env.example` to `.env` (gitignored) and edit only local values.

## 2. One-command full local stack

```sh
make dev-up          # docker compose up -d --build db api web; wait; seed demo profile
make dev-logs        # follow compose logs (Ctrl-C detaches, stack keeps running)
make dev-down        # stop containers/network; keeps the Postgres volume
make dev-reset       # prompt to delete ONLY local vault730_pgdata, then start fresh
make dev-seed        # re-run the demo profile seed via the public API
```

`make dev-reset` asks for confirmation at an interactive prompt. In a
non-interactive shell it refuses unless you explicitly opt in with
`CONFIRM_RESET=1 make dev-reset` (or `make dev-reset CONFIRM_RESET=1`); the
same safety checks as `scripts/dev-down.sh --volumes` apply.

What `make dev-up` / `scripts/dev-up.sh` does:

1. Validates Docker Compose and the compose project name (accepts only
   `vault730` or `vault730-*`; default project `vault730`).
2. Runs `docker compose up -d --build db api web` (first build compiles Rust
   release + web; subsequent starts reuse the cache).
3. Polls readiness with bounded retries (default timeout 180 s, override with
   `DEV_READY_TIMEOUT`): `GET /api/health` must report `status: "ok"` and
   `database: "ok"`, and `GET /` through Caddy must return 200. There are no
   long fixed sleeps; polling stops as soon as the stack is ready.
4. Seeds one disposable demo profile through the public API
   `POST /api/profiles` (`Demo Trader`, difficulty `standard`) unless disabled.
   The seed is idempotent by name and does not create a session or cookie.

Useful flags/variables:

| Flag / env | Effect |
| --- | --- |
| `--no-seed` or `DEV_DEMO_SEED=0` | Skip creating the demo profile |
| `--no-web` | Start only `db` + `api` (stops/removes an existing `web` container so host port `8080` is free; API stays internal and seeding is skipped) |
| `DEV_DEMO_PROFILE` | Seed profile name (default `Demo Trader`, 1–24 chars) |
| `DEV_DEMO_DIFFICULTY` | `casual`, `standard` (default) or `hardcore` |
| `DEV_READY_TIMEOUT` | Readiness timeout in seconds (default `180`) |
| `make dev-up DEV_UP_ARGS="--no-seed"` | Pass flags through the Makefile (`--no-web` works the same way) |
| `DB_PORT` (in `.env`/env) | Host loopback port for Postgres (default `5432`) |

`scripts/dev-up.sh --no-web` is mainly useful for API/database-only checks;
the API has no host port in `compose.yaml`, so use `make dev-up` (with `web`)
or the host workflow below when you need HTTP access. If a full stack was
already running in the same compose project, `--no-web` stops and removes the
existing `web` container rather than leaving host port `8080` published.

### Where things run

| Endpoint | Full compose stack (`make dev-up`) | Host hybrid dev |
| --- | --- | --- |
| Web SPA + `/api` + `/images` proxy | `http://localhost:8080/` (Caddy in `web`, `0.0.0.0:8080:80` — local dev only) | Vite dev server `http://localhost:5173/` |
| Rust API | Internal `http://api:8080` on the compose network; proxied at `localhost:8080/api/*` | `http://localhost:8080` (`make dev-api`) |
| PostgreSQL | Internal `db:5432`; host loopback `127.0.0.1:${DB_PORT:-5432}` | `127.0.0.1:${DB_PORT:-5432}` (`make dev-db`) |
| SSE live events | `http://localhost:8080/api/events` | `http://localhost:5173/api/events` (proxied) |
| Disposable E2E stack | `npm run e2e` uses isolated in-memory API `127.0.0.1:8080` + Vite `127.0.0.1:5173` | same |

`compose.yaml` publishes the dev `web` port `8080` on all interfaces and
`db` only on loopback; it is **not** the production manifest (production uses
the split Coolify resources or the legacy fallback described in
[`docs/DEPLOY.md`](DEPLOY.md)).

### Demo profile, credentials and cookies

- There are **no in-game accounts or passwords**. The web app shows a profile
  picker; the seeded demo profile is a normal disposable profile with starting
  funds/items. Creating it requires no authentication, and the seed script
  never reads or prints operator/session secrets.
- The seed does not select a session, so it cannot collide with an existing
  active session; if another profile is already playing, the seed exits 0 with
  a note instead of creating a profile. In the browser, selecting a profile
  calls `POST /api/session/select`, which sets the signed **HttpOnly**
  `vault_session` cookie (HMAC-SHA256 with `SESSION_SECRET`, `SameSite=Lax`,
  `Secure` under HTTPS). Only one session can be active (`409 session_active`
  unless the browser/picker replaces it). `POST /api/session/leave` clears the
  cookie.
- For manual `curl` testing use a private temp cookie jar
  (`chmod 600 "$COOKIE_JAR"`, pass `-c "$COOKIE_JAR" -b "$COOKIE_JAR"`), and
  never paste cookies, headers or secrets into logs, commits or chat. Avoid
  `curl -v` / `set -x` when auth headers are in play.

### Local dev secrets and operator key

Local defaults (public, localhost-only; from `.env.example` / `compose.yaml` /
`Makefile`):

| Variable | Local-dev default | Notes |
| --- | --- | --- |
| `POSTGRES_USER` / `POSTGRES_DB` | `vault` / `vault` | Compose-network Postgres credentials |
| `POSTGRES_PASSWORD` | `vault` | Local-only; use hex random for anything shared |
| `DATABASE_URL` | `postgres://vault:vault@db:5432/vault` in compose; `postgres://vault:vault@localhost:5432/vault` for host `make dev-api` | Change hostname/port if `DB_PORT` is overridden |
| `OPERATOR_KEY` | `dev-operator-key-change-me` | Bearer token for `/api/operator/*` (Control Room, codes, retire, reset) |
| `SESSION_SECRET` | `dev-session-secret-change-me-32bytes-min` | Signs `vault_session`; changing it invalidates cookies |
| `TEST_HELPERS` | `0` | Do not use with the compose stack: `compose.yaml` does not forward it and `/api/test/*` stays disabled (404). Host `make dev-api` inherits an exported `TEST_HELPERS=1` (disposable local debugging only); E2E's isolated API sets it internally. Never enable on shared/public deployments. |

All other runtime/hardening settings (for example `VAULT_ENV`,
`ALLOW_MEMORY_STORE`, `LOG_FORMAT`, `RUST_LOG`, `TRUST_PROXY_HEADERS`,
`SESSION_MAX_AGE_HOURS`, `REQUEST_TIMEOUT_SECS`, `RATE_LIMIT_*`,
`OPERATOR_AUTH_*`, `SSE_MAX_SUBSCRIBERS`, `SSE_REPLAY_EVENTS`,
`TICK_PERSIST_INTERVAL_MS`, `STARTUP_CATCHUP_MAX_TICKS`,
`CADDY_TRUSTED_PROXIES`) have documented defaults in `.env.example` and the
full reference in [`README.md`](../README.md#environment-variables) and
[`docs/DEPLOY.md`](DEPLOY.md#production-environment-variables). The compose
stack starts an explicit local database (no memory fallback). Host development
without `DATABASE_URL` requires the explicit `ALLOW_MEMORY_STORE=1` opt-in.

Override by creating a gitignored `.env` from `.env.example` with new
local-only values. To generate secret values (prints hex, never commit them):

```sh
openssl rand -hex 24   # e.g. a local POSTGRES_PASSWORD
openssl rand -hex 32   # e.g. a local SESSION_SECRET or OPERATOR_KEY
```

Export the operator key in your shell **without printing it** (reads `.env`
if present, else falls back to the public local default):

```sh
export OPERATOR_KEY="${OPERATOR_KEY:-$(sed -n 's/^OPERATOR_KEY=//p' .env 2>/dev/null | tail -n 1)}"
export OPERATOR_KEY="${OPERATOR_KEY:-dev-operator-key-change-me}"

# Example operator call (header value is not echoed):
curl -fsS http://localhost:8080/api/operator/world \
  -H "Authorization: Bearer ${OPERATOR_KEY}" | jq .
```

Operator routes require `Authorization: Bearer <OPERATOR_KEY>`. Voucher codes
are also operator-only to create; redeem codes through the game UI/API. Never
put production secrets in `.env` or the devcontainer.

## 3. Host dev workflow (no compose web)

```sh
make dev-db    # Postgres on 127.0.0.1:${DB_PORT:-5432}
make dev-api   # Rust API on localhost:8080 (debug, DATA_DIR=data, dev defaults)
make dev-web   # Vite on localhost:5173, proxies /api and /images to :8080
```

Run `dev-db` first, then `dev-api`, then `dev-web` (each in its own terminal).
`make dev-api` sets local-dev `OPERATOR_KEY`/`SESSION_SECRET` defaults only
when unset; export your own values to override. A clean database initializes
a new world using `WORLD_SEED` or a random seed. `/api/test/*` stays disabled
unless you export `TEST_HELPERS=1` before `make dev-api` (disposable local API
only). The compose stack (`make dev-up`) does not forward `TEST_HELPERS` from
`.env`/shell, so test helpers are always 404 there; use the host `make dev-api`
flow or E2E's isolated API to exercise them.

> The full compose stack and `make dev-api` both bind host port `8080` (compose
> `web` and the API respectively). Use one at a time: `make dev-down` before
> switching to the host workflow, or stop the host API before `make dev-up`.
> If `DB_PORT` was changed in `.env`, export `DATABASE_URL` pointing at
> `localhost:<DB_PORT>` for `make dev-api`.

## 4. Tests and quality gates

From the repository root:

| Command | Scope |
| --- | --- |
| `make test` | Rust workspace tests, catalog/content validators, short harness, web typecheck/lint/Vitest/build. Excludes Rust fmt/clippy (`make lint`), content determinism, E2E, long harness/perf and compose configs. |
| `make check` | **Fast local gate (subset of CI; excludes E2E, coverage/bundle budgets, Postgres integration, dependency audits and image builds):** `lint` + `test` + `gen-content-check` (byte-for-byte content determinism diff) + `docker compose config -q` for both `compose.yaml` and `compose.coolify.yaml`. |
| `make lint` | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, web typecheck + oxlint (`--deny-warnings`). |
| `make gen-content-check` | Regenerates content and asserts no diff under `data/content`. |
| `make e2e` | Playwright Chromium E2E against an isolated in-memory API (`TEST_HELPERS=1`) and Vite dev server. Requires Chromium once: `cd web && npx playwright install chromium` (or `--with-deps chromium` on Linux/CI). |
| `make build` | Release Rust workspace build + web production build. |
| `make harness` / `make harness-long` | Short CI harness (1 game day per difficulty) / long balance harness (2 simulated weeks per difficulty, release). |
| `make perf` | Release performance benchmark (ignored test, snapshot/catch-up/x1000). |

Useful targeted commands:

```sh
# Rust
cargo test -p engine
cargo test -p server --test api_journey_core
cargo test -p importer
cargo run --locked -p importer -- validate --data-dir data

# Web
npm --prefix web run typecheck
npm --prefix web run lint
npm --prefix web test -- --run src/pages/market/MarketPage.test.tsx
npm --prefix web run build

# Full local CI-parity pass before pushing UI changes
make check && make e2e
```

What runs when:

- **Before every push:** `make check` covers the fast local gate (fmt/clippy/
  web typecheck+lint, workspace tests, validators, short harness, web
  Vitest/build, gen-content determinism and both compose config validations).
  CI additionally runs PostgreSQL integration tests, `cargo audit`,
  `npm audit --omit=dev --audit-level=high`, web coverage thresholds and the
  bundle-size budget, Playwright E2E, image builds/scans, and the nightly
  long-running jobs; see [`docs/TESTING.md`](TESTING.md).
- **UI/E2E changes and before merge when Playwright may be affected:** run
  `make e2e` (CI runs it in its own `e2e` job as part of the workflow, not an
  optional/continue-on-error job).
- **Long-running manual commands:** `make harness-long` and `make perf` are
  not part of `make test`/`make check`. A daily `Nightly` workflow
  (`.github/workflows/nightly.yml`, 03:17 UTC) runs the ignored PostgreSQL/
  release perf/30-day catch-up tests and the long balance harness; run them
  manually on a beefy host before merging balance/engine or
  persistence/snapshot changes (for example `make harness-long && make
  perf`). `make gen-content-check` is in `make check` and CI; `make build` is
  covered by `make test` for web and by release builds for containers.

## 5. Seed, reset and teardown

- `make dev-seed` / `scripts/dev-seed.sh [--name NAME] [--difficulty LEVEL]
  [--url URL]` creates the disposable demo profile through the public API.
  Repeat runs are no-ops if the profile name exists; if an active session
  blocks profile creation it exits 0 with a note.
- `scripts/dev-up.sh --no-seed` starts the stack without a profile.
- `make dev-down` runs `docker compose down` and **preserves** the local
  `vault730_pgdata` volume.
- `scripts/dev-down.sh --volumes [--yes]` (or `make dev-down
  DEV_DOWN_ARGS="--volumes --yes"`) additionally removes **only** the
  project's `pgdata` volume. It refuses compose projects other than `vault730`
  or `vault730-*`, verifies the volume is `<project>_pgdata` with matching
  `com.docker.compose.project=<project>` and
  `com.docker.compose.volume=pgdata` labels, and requires `--yes` when stdin
  is not a TTY; on a terminal it prompts `[y/N]` and aborts unless confirmed.
  It never touches host files or other projects' volumes.
- `make dev-reset` stops the stack, prompts `[y/N]` to delete the local
  `vault730_pgdata` volume (after the same safety checks), and starts a fresh
  stack only if confirmed. Non-interactive use refuses unless you explicitly
  pass `CONFIRM_RESET=1` (`CONFIRM_RESET=1 make dev-reset` or
  `make dev-reset CONFIRM_RESET=1`).
- Runtime world reset (keeps the stack/volume; wipes the world snapshot and
  profiles): use the operator API with your local `OPERATOR_KEY`, e.g.
  `POST http://localhost:8080/api/operator/world/reset` with body
  `{"confirm":"RESET","seed":730}`. The CLI reset (`vault730-server reset
  --confirm RESET ...`) acquires the same PostgreSQL writer advisory lock and
  atomically replaces (`WorldStore::replace`) the stored snapshot; it refuses
  safely while a live API holds the lock, so stop the running API before using
  the CLI path. See [`docs/DEPLOY.md`](DEPLOY.md).

## 6. Troubleshooting

| Symptom | Fix |
| --- | --- |
| `make dev-up` fails binding port `5432` | Another Postgres uses host `5432`. Set `DB_PORT=5433` in `.env` (or env) and rerun; for host `make dev-api`, also export `DATABASE_URL=postgres://vault:vault@localhost:5433/vault`. |
| `make dev-up` fails binding port `8080` | Compose `web` always publishes `8080:80` locally. Stop the conflicting service or use the host hybrid flow (`make dev-db`, `make dev-api`, `make dev-web` on `5173`) after stopping any compose web. `make dev-up DEV_UP_ARGS="--no-web"` (or `scripts/dev-up.sh --no-web`) stops/removes an existing `web` container and starts db+api only. |
| Readiness timeout / `API ready=false` | First build compiles Rust release + web and happens before the readiness wait. If containers started but never healthy, run `make dev-logs`; check `db` is healthy, `DATABASE_URL` matches `POSTGRES_PASSWORD`/`DB_PORT`, and raise `DEV_READY_TIMEOUT` only if the host is very slow. |
| `/api/health` shows `database: "unavailable"` | The API is fail-closed: a configured but unreachable DB aborts startup instead of falling back to memory. Check `docker compose ps`, `make dev-logs`, `DATABASE_URL` credentials and the `pgdata` volume; fix env/DB and restart `make dev-up`. Memory mode is used only without `DATABASE_URL` plus explicit `ALLOW_MEMORY_STORE=1` (local/E2E). |
| Seed says profile session is active / `409 session_active` | Only one session can be active. Open the web UI, leave the playing profile (or use the picker's replace flow), then rerun `make dev-seed`. Use `make dev-reset` for a fresh world. |
| `rustc`/`cargo` version mismatch | Install Rust `1.98.1`: `rustup toolchain install 1.98.1 && rustup default 1.98.1`; in the devcontainer rebuild/reopen or check `post-create.sh`. CI and the devcontainer pin `1.98.1`; `Dockerfile` build stage pins `rust:1.98.1-slim` by digest (runtime `debian:trixie-slim` matches its Debian 13 build stage). |
| `node`/`npm` version mismatch | Install Node `26` with npm 11 (e.g. `nvm install 26`) and re-run `npm --prefix web ci`. Restart the devcontainer if its Node feature is stale. |
| `docker: Cannot connect to the Docker daemon` in devcontainer | Docker-in-Docker needs a privileged/nested-capable devcontainer host; check Docker feature status/rebuild the container. Host-Docker socket workaround and caveats are in `.devcontainer/README.md`. |
| `jq`/`curl` missing | Install them (devcontainer `postCreateCommand` does this; on host use your package manager). |
| `/api/test/*` returns 404 | Expected on the compose stack (`make dev-up`): `compose.yaml` does not forward `TEST_HELPERS`, so helpers stay disabled. To exercise them on a disposable local API, run `make dev-db` and `TEST_HELPERS=1 make dev-api` (or use `make e2e`'s isolated API, which sets `TEST_HELPERS=1` internally). Never enable on shared/public deployments. |
| Playwright E2E missing browser | `cd web && npx playwright install chromium` (add `--with-deps` on Linux/CI). Ensure port `8080`/`5173` are free of the dev stack (E2E overrides via `E2E_API_PORT`/`E2E_WEB_URL` exist but defaults expect those ports free). |
