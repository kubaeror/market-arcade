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

- Rust **1.98.1** (matches CI/devcontainer pin; `Dockerfile` uses `rust:1.98-slim`; workspace `rust-version = 1.98`)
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
`db` only on loopback; it is **not** the production manifest (see
`compose.coolify.yaml` and `docs/DEPLOY.md`).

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
| `SESSION_SECRET` | `dev-session-secret-change-me` | Signs `vault_session`; changing it invalidates cookies |
| `TEST_HELPERS` | `0` | Helpers are compiled only with `--features test-helpers`; run `TEST_HELPERS=1 cargo run -p server --features test-helpers` on a disposable local API to exercise them. Do not use with the compose stack: `compose.yaml` does not forward it and `/api/test/*` stays disabled (404); `make dev-api` builds without the feature. E2E's isolated API builds with the feature and sets it internally. Never enable on shared/public deployments. |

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
a new world using `WORLD_SEED` or a random seed. `/api/test/*` routes are
compiled only with the `test-helpers` Cargo feature and still require
`TEST_HELPERS=1`; `make dev-api` builds the default server without the feature,
so helpers are unavailable there. To exercise them locally run
`cargo run -p server --features test-helpers` with `TEST_HELPERS=1`
(disposable local API only). The compose stack (`make dev-up`) does not
forward `TEST_HELPERS` from `.env`/shell, so test helpers are always 404
there; E2E's isolated API builds with the feature and enables them.

> The full compose stack and `make dev-api` both bind host port `8080` (compose
> `web` and the API respectively). Use one at a time: `make dev-down` before
> switching to the host workflow, or stop the host API before `make dev-up`.
> If `DB_PORT` was changed in `.env`, export `DATABASE_URL` pointing at
> `localhost:<DB_PORT>` for `make dev-api`.

## 4. Tests and quality gates

From the repository root:

| Command | Scope |
| --- | --- |
| `make test` | Rust tests (`cargo test -p server --features test-helpers` + `cargo test --workspace --exclude server`), catalog/content/games/PriceBook validators (`validate-pricebook`), games generation determinism check, short harness, web typecheck/lint/Vitest/build. Excludes Rust fmt/clippy (`make lint`), content determinism, E2E, long harness/perf and compose configs. |
| `make check` | Fast local checks (subset of CI, excludes E2E): `lint` + `test` + `gen-content-check` + `docker compose config -q` for both `compose.yaml` and `compose.coolify.yaml` (`gen-games-check` already runs inside `test`). Not full CI parity — use `ci-*` targets below. |
| `make lint` | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy -p server --all-features --all-targets -- -D warnings`, `cargo clippy -p runtime --all-features --all-targets -- -D warnings`, web typecheck + oxlint (`--deny-warnings`). |
| `make validate-data` | Runs `validate`, `validate-content`, `validate-games` and `validate-pricebook` over `data/`. |
| `make validate-pricebook` | Validate the committed offline PriceBook snapshot with `importer validate-pricebook --data-dir data`. |
| `make gen-content-check` | Regenerates content and asserts no diff under `data/content`. |
| `make gen-games-check` | Regenerates `data/games.json` + `docs/GAMES.md` and asserts no diff. |
| `make e2e` | Playwright Chromium E2E against an isolated in-memory API (`TEST_HELPERS=1`) and Vite dev server. Requires Chromium once: `cd web && npx playwright install chromium` (or `--with-deps chromium` on Linux/CI). |
| `make build` | Release Rust workspace build + web production build. |
| `make harness` / `make harness-long` | Short CI harness (1 game day per difficulty, release) / long balance harness (2 simulated weeks per difficulty, release). |
| `make perf` | Release performance benchmark (ignored test, snapshot/catch-up/x1000). |
| `make ci-meta` | Mirrors CI `meta`: classifier/workflow-pin/docs/server-feature-guard script tests, `check-workflow-pins.mjs`, link/anchor + make-target checks, `actionlint` when installed (otherwise prints an instruction), YAML parse when PyYAML is available. |
| `make ci-docs` | Mirrors CI `docs`: `check-docs-links.mjs` + `check-doc-targets.mjs`. |
| `make ci-backend` | Long backend checks for `rust-lint` + `rust-tests` style + `rust-data` (not a full mirror): fmt, workspace/server/runtime-if-present clippy, server tests (`--features test-helpers` only when declared in `crates/server/Cargo.toml`, else plain), workspace-minus-server tests, data validators including PriceBook, content/games determinism, release short harness. Excludes `rust-engine` (`fuzz_mutation`, `full_sim_invariants`), replay matrix/compare, `audit-rust`/`audit-web`, Postgres, E2E and image builds. Run missing gates manually (see below). |
| `make ci-web` | CI `web` equivalents: `typecheck`, `lint`, single `test:coverage` run, `build`, `bundle:check` in `web/`. Does not run npm audit (`audit-web`); run `npm --prefix web audit --package-lock-only --omit=dev --audit-level=high` manually. |
| `make ci-e2e` | Mirrors CI `e2e`: `npm --prefix web run e2e` (Chromium must be installed; long). |
| `make ci-postgres` | Mirrors CI `postgres`: requires `TEST_DATABASE_URL` (dedicated disposable DB); runs `postgres_store`, `postgres_bootstrap`, `postgres_single_writer` sequentially (`--test-threads=1` for single writer). |
| `make ci-ops` | Mirrors CI `ops-scripts` (same tests as `make test-scripts`). |
| `make ci-compose` | Mirrors CI `compose`: validates `compose.yaml` and `compose.coolify.yaml` with dummy env values. |
| `make ci-full` | Broad local CI pass (long; not full parity): `ci-meta`, `ci-docs`, `ci-backend`, `ci-web`, `ci-e2e`, `ci-postgres` (only when `TEST_DATABASE_URL` is set), `ci-ops`, `ci-compose`. Excludes `rust-engine` (`fuzz_mutation`, `full_sim_invariants`), `replay-matrix`/`replay-compare` (multi-OS), `audit-rust`/`audit-web`, and image builds/Trivy; run missing gates manually (see below). |
| `make ci-plan BASE=origin/main` | Runs the path-aware classifier on the local diff `BASE...HEAD` and prints the selected suites as JSON. |

Useful targeted commands:

```sh
# Rust
cargo test -p engine
cargo test -p server --features test-helpers --test api_journey_core
cargo test -p importer
cargo run --locked -p importer -- validate --data-dir data
cargo run --locked -p importer -- validate-content --data-dir data
cargo run --locked -p importer -- validate-games --data-dir data
cargo run --locked -p importer -- validate-pricebook --data-dir data
cargo test -p domain --test games --test games_data

# Web
npm --prefix web run typecheck
npm --prefix web run lint
npm --prefix web test -- --run src/pages/market/MarketPage.test.tsx
npm --prefix web run test:coverage
npm --prefix web run build
npm --prefix web run bundle:check

# Local CI-parity pass before pushing UI changes
make ci-plan BASE=origin/main
make check && make ci-e2e
```

What runs when:

CI is **path-aware** (`.github/workflows/ci.yml`): a `changes` job classifies
the diff via `scripts/ci/changed-suites.mjs` and selects only the affected
jobs; `CI Gate` aggregates success/skipped (with `changes` and `meta` required
to actually succeed). Unknown paths, empty diffs, `Cargo.toml`/`Cargo.lock`,
`.github/**` and `scripts/ci/**` fall back to the full suite. The mapping is
summarized in [`docs/TESTING.md`](TESTING.md#path--suite-mapping-summary); use
`make ci-plan BASE=origin/main` to see exactly which jobs a local diff would
trigger.

- **Docs-only change (`docs/TESTING.md`, etc.):** CI runs `changes`, `meta`,
  `docs`, `CI Gate` only. Locally run `make ci-docs` and `make ci-meta`
  (lightweight; `make check` is broader but still fast).
- **Guarded docs (`docs/API.md`, `docs/GAMES.md`, `docs/CATALOG.md`,
  `README.md`, `docs/ARCHITECTURE.md`, `docs/DEVELOPMENT.md`):** CI also runs
  `docs-api-guard` or `docs-generated-guard` targeted Rust tests; locally run
  the matching `cargo test` commands in `docs/TESTING.md`.
- **Backend (`crates/**`, `data/**`):** selected Rust jobs run; `make
  ci-backend` covers lint, targeted tests, validators (including
  `validate-pricebook`), determinism and the short harness (long; excludes
  `rust-engine` `fuzz_mutation`/`full_sim_invariants`, replay matrix/compare,
  audits, Postgres and E2E). Run missing gates manually when relevant: `make
  full-sim-invariants`, `cargo test --locked -p engine --test fuzz_mutation --
  --nocapture`, `cargo audit`. Add `TEST_DATABASE_URL=... make ci-postgres`
  for the three PostgreSQL integration tests.
- **Web (`web/**`):** CI runs `web` + `e2e` (+ `audit-web` and `image-web` when
  applicable); locally `make ci-web` and `make ci-e2e` (requires Chromium).
  `make ci-web` does not run npm audit; use `npm --prefix web audit
  --package-lock-only --omit=dev --audit-level=high` when auditing.
- **Images/compose (`Dockerfile`, `db/**`, compose files, `.dockerignore`):**
  CI runs `compose`/related checks and path-aware `images.yml` PR builds; use
  `make ci-compose` and inspect the `pr-build-*` jobs (image builds/Trivy are
  not run locally by `ci-*`).
- **Everything / broad local pass:** `make ci-full` runs meta/docs/backend/
  web/e2e/ops/compose sequentially (+ `ci-postgres` only when
  `TEST_DATABASE_URL` is set; long, run in the background with a log). It is
  not full CI parity: it excludes `rust-engine` (`fuzz_mutation`,
  `full_sim_invariants`), `replay-matrix`/`replay-compare` (multi-OS),
  `audit-rust`/`audit-web`, and image builds/Trivy; run those manually (see
  commands above/below) when relevant. Nightly-only long checks are not in
  `ci-full`.
- **UI/E2E changes and before merge when Playwright may be affected:** run
  `make e2e` or `make ci-e2e` (CI runs it in its path-aware `e2e` job, not an
  optional/continue-on-error job).
- **Long-running manual commands:** `make harness-long` and `make perf` are
  not part of `make test`/`make check`; `.github/workflows/nightly.yml`
  (Nightly, daily `03:17 UTC` plus `workflow_dispatch`) runs them alongside the
  ignored PostgreSQL and 30-day catch-up checks and uploads logs. Run them
  manually on a beefy host before merging balance/engine or persistence/
  snapshot changes (for example `make harness-long && make perf`).
  `make gen-content-check` and `make gen-games-check` are in `make check` and
  CI; `make build` is covered by `make test` for web and by release builds for
  containers.
- **Branch protection:** `CI Gate` (and optionally `Images Gate`) must be added
  to a `main` ruleset by the repository owner; workflow files alone do not
  block merges.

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
  `{"confirm":"RESET","seed":730}`. For the CLI reset (`vault730-server
  reset --confirm RESET ...`) stop the running API first so its in-memory
  world cannot overwrite the reset snapshot; see [`docs/DEPLOY.md`](DEPLOY.md).

## 6. Troubleshooting

| Symptom | Fix |
| --- | --- |
| `make dev-up` fails binding port `5432` | Another Postgres uses host `5432`. Set `DB_PORT=5433` in `.env` (or env) and rerun; for host `make dev-api`, also export `DATABASE_URL=postgres://vault:vault@localhost:5433/vault`. |
| `make dev-up` fails binding port `8080` | Compose `web` always publishes `8080:80` locally. Stop the conflicting service or use the host hybrid flow (`make dev-db`, `make dev-api`, `make dev-web` on `5173`) after stopping any compose web. `make dev-up DEV_UP_ARGS="--no-web"` (or `scripts/dev-up.sh --no-web`) stops/removes an existing `web` container and starts db+api only. |
| Readiness timeout / `API ready=false` | First build compiles Rust release + web and happens before the readiness wait. If containers started but never healthy, run `make dev-logs`; check `db` is healthy, `DATABASE_URL` matches `POSTGRES_PASSWORD`/`DB_PORT`, and raise `DEV_READY_TIMEOUT` only if the host is very slow. |
| `/api/health` shows `database: "unavailable"` | The API falls back to memory if Postgres is unreachable. Check `docker compose ps`, `make dev-logs`, credentials and the `pgdata` volume; fix env and restart `make dev-up`. |
| Seed says profile session is active / `409 session_active` | Only one session can be active. Open the web UI, leave the playing profile (or use the picker's replace flow), then rerun `make dev-seed`. Use `make dev-reset` for a fresh world. |
| `rustc`/`cargo` version mismatch | Install Rust `1.98.1`: `rustup toolchain install 1.98.1 && rustup default 1.98.1`; in the devcontainer rebuild/reopen or check `post-create.sh`. CI and the devcontainer pin `1.98.1`; `Dockerfile` uses the `rust:1.98-slim` minor-line tag. |
| `node`/`npm` version mismatch | Install Node `26` with npm 11 (e.g. `nvm install 26`) and re-run `npm --prefix web ci`. Restart the devcontainer if its Node feature is stale. |
| `docker: Cannot connect to the Docker daemon` in devcontainer | Docker-in-Docker needs a privileged/nested-capable devcontainer host; check Docker feature status/rebuild the container. Host-Docker socket workaround and caveats are in `.devcontainer/README.md`. |
| `jq`/`curl` missing | Install them (devcontainer `postCreateCommand` does this; on host use your package manager). |
| `/api/test/*` returns 404 | Expected on default builds and the compose stack (`make dev-up`): helpers are compiled only with `--features test-helpers`, `compose.yaml` does not forward `TEST_HELPERS`, and `make dev-api` builds without the feature. To exercise them on a disposable local API, run `TEST_HELPERS=1 cargo run -p server --features test-helpers` (or use `make e2e`'s isolated API, which builds with the feature and sets `TEST_HELPERS=1` internally). Never enable on shared/public deployments. |
| Playwright E2E missing browser | `cd web && npx playwright install chromium` (add `--with-deps` on Linux/CI). Ensure port `8080`/`5173` are free of the dev stack (E2E overrides via `E2E_API_PORT`/`E2E_WEB_URL` exist but defaults expect those ports free). |
