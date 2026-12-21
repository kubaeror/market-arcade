# VAULT730 Dependencies, Container Bases and CI Actions

Audit date: **2026-12-21**. Tool versions used: Rust `1.98.1` / Cargo `1.98.1`,
Node `26.13.1` / npm `11.20.0`, Docker 29.

This document is the dependency baseline for the repository: direct Rust crates,
web packages, Docker base images and GitHub Actions. It records the audit
findings, the safe updates applied, and the ordered plan for major-version
migrations that were intentionally deferred. `Cargo.lock` and
`web/package-lock.json` are the reproducible lock sources of truth.

## Policy

- Stay on the workspace MSRV (`rust-version = "1.98"`) and CI toolchain
  `1.98.1`; keep the API build image on the same `1.98.1` patch line.
- Apply compatible patch/minor updates and trivial major updates only when the
  full Rust and web checks pass.
- Defer risky major migrations until they are scheduled and tested as their own
  change; record them in the migration plan below.
- Never commit secrets or generated build artifacts.

## Rust dependencies

Workspace requirements live in `Cargo.toml`; crate-specific direct dependencies
live in `crates/*/Cargo.toml`. Latest versions were checked against the
crates.io API on 2026-12-21.

| Crate | Requirement | Locked (after audit) | Latest stable | Status |
| --- | --- | --- | --- | --- |
| `anyhow` | `1` | `1.0.105` | `1.0.105` | up to date |
| `thiserror` | `2` | `2.0.21` | `2.0.21` | up to date |
| `serde` | `1` (+ derive) | `1.0.230` | `1.0.230` | up to date |
| `serde_json` | `1` | `1.0.157` | `1.0.157` | up to date |
| `tokio` | `1` | `1.55.0` | `1.55.0` | **updated** `1.54.2 → 1.55.0` |
| `axum` | `0.8` | `0.8.9` | `0.8.9` | up to date |
| `tower-http` | `0.7` | `0.7.1` | `0.7.1` | **updated** `0.6.11 → 0.7.1` (low-risk major; only `trace` feature used) |
| `tracing` | `0.1` | `0.1.45` | `0.1.45` | up to date |
| `tracing-subscriber` | `0.3` | `0.3.24` | `0.3.24` | up to date |
| `sqlx` | `0.8` | `0.8.6` | `0.9.1` | **major pending** (see plan) |
| `clap` | `4` | `4.6.10` | `4.6.10` | up to date |
| `tempfile` (dev) | `3` | `3.27.0` | `3.27.0` | up to date |
| `tower` (dev) | `0.5` | `0.5.3` | `0.5.3` | up to date |
| `http-body-util` (dev) | `0.1` | `0.1.5` | `0.1.5` | up to date |
| `rand` (domain) | `0.10.5` | `0.10.5` | `0.10.5` | up to date |
| `rand_chacha` (domain) | `0.10.1` | `0.10.1` | `0.10.1` | up to date |
| `sha2` (importer/server) | `0.11.3` | `0.11.3` (plus `0.10.9` via sqlx) | `0.11.3` | up to date |
| `time` (importer) | `0.3.55` | `0.3.55` | `0.3.55` | up to date |
| `ureq` (importer) | `3.6.0` | `3.6.0` | `3.6.0` | up to date |
| `async-trait` (persistence/server dev) | `0.1.92` | `0.1.92` | `0.1.92` | up to date |
| `hmac` (server) | `0.13.0` | `0.13.0` | `0.13.0` | up to date |
| `base64` (server) | `0.23.1` | `0.23.1` | `0.23.1` | up to date |
| `subtle` (server) | `2.6.1` | `2.6.1` | `2.6.1` | up to date |
| `futures-util` (server) | `0.3` | `0.3.34` | `0.3.34` | up to date |
| `tokio-stream` (server) | `0.1` | `0.1.19` | `0.1.19` | up to date |

`generic-array` (`0.14.7`, latest `0.14.9`) and `matchit` (`0.8.4`, latest
`0.8.6`) remain at their locked versions because upstream crates pin them
exactly (`crypto-common 0.1.7` via `sqlx-mysql 0.8.6`, and `axum 0.8.9`
respectively); they can only move after those upstream releases change their
pins. Duplicate transitive versions of `rand`/`rand_chacha`, `sha2`, `hmac`
and `base64` come from `sqlx-macro`/older ecosystems and are not direct
dependencies.

### `tower-http` 0.7 note

Only `tower_http::trace::TraceLayer` (feature `trace`) is used
(`crates/server/src/main.rs`). The `0.7.0` breaking changes are limited to
compression negotiation/size threshold, removed no-op `tokio`/
`async-compression` features, gRPC classify/trace output and redirect extension
forwarding; the `trace` events now parent explicitly to the request span, which
is the intended behavior for the server trace layer. `cargo check/clippy/test`
pass after the update.

### Rust major migration plan

1. **`sqlx` `0.8 → 0.9`** (latest `0.9.1`, MSRV `1.94`, compatible with Rust
   `1.98`). **Risk: high.** `0.9` is a major release with macro/runtime feature
   changes and PostgreSQL type/migration behavior differences. **Approach:** in
   a dedicated branch bump the workspace requirement, run `cargo update -p sqlx`,
   fix compile errors (likely feature names / macro attribute changes), run the
   persistence and full server integration tests against PostgreSQL (compose
   `db`) and in-memory tests, and verify migrations and snapshot round-trips.
   **Order:** after locking the current release; then re-audit `sha2`/`hmac`/
   `generic-array` duplicates that may disappear.
2. **Rust toolchain `1.98 → 1.100`** (latest stable `1.100.1`; workspace MSRV
   `1.98`, CI and API image pinned `1.98.1`). **Risk: medium** — new stable
   lint sets can break `clippy -D warnings` and image rebuilds pick up newer
   toolchain behavior. **Approach:** update `rust-version` in `Cargo.toml`, CI
   toolchain pins in `.github/workflows/*.yml`, and `Dockerfile` `FROM
   rust:...` together; run fmt/clippy/tests and a release Docker build. Keep
   the toolchain pinned to one patch until the next planned upgrade.
3. **`axum`/`tower-http`/`serde` next majors** as they appear: re-audit when
   `cargo update --dry-run` reports newer majors; not pending today.

## Web dependencies (`web/`)

All web packages are on their latest published versions as of the audit date.
`npm outdated` after the updates returns no findings and `npm audit` reports
**0 vulnerabilities**.

| Package | Declared | Locked | Status |
| --- | --- | --- | --- |
| `@fontsource-variable/inter` | `^5.3.2` | `5.3.2` | up to date |
| `@tailwindcss/vite` | `^4.3.5` | `4.3.5` | up to date |
| `@tanstack/react-query` | `^5.108.9` | `5.108.9` | up to date |
| `lucide-react` | `^1.94.0` | `1.94.0` | up to date |
| `react` / `react-dom` | `^19.3.1` | `19.3.1` | up to date |
| `react-router-dom` | `^7.18.8` | `7.18.8` | up to date |
| `tailwindcss` | `^4.3.5` | `4.3.5` | up to date |
| `@axe-core/playwright` | `^4.14.1` | `4.14.1` | up to date |
| `@playwright/test` | `^1.66.1` | `1.66.1` | up to date |
| `@testing-library/jest-dom` | `^8.0.0` | `8.0.0` | up to date |
| `@testing-library/react` | `^16.3.3` | `16.3.3` | up to date |
| `@testing-library/user-event` | `^14.6.15` | `14.6.15` | up to date |
| `@types/node` | `^26.6.12` | `26.6.12` | up to date |
| `@types/react` | `^19.3.3` | `19.3.4` | up to date |
| `@types/react-dom` | `^19.3.0` | `19.3.0` | up to date |
| `@vitejs/plugin-react` | `^6.3.1` | `6.3.1` | up to date |
| `jsdom` | `^31.3.0` | `31.3.0` | up to date |
| `oxlint` | `^1.97.0` | `1.99.0` | **updated** `1.98.0 → 1.99.0` |
| `typescript` | `~7.1.2` | `7.1.2` | **updated** `7.0.2 → 7.1.2` (range bumped) |
| `vite` | `^8.4.3` | `8.4.5` | **updated** `8.4.4 → 8.4.5` |
| `vitest` | `^5.1.2` | `5.1.2` | up to date |

Lockfile-only patch refreshes within existing ranges also occurred for the
transitive `@types/react` resolution and `@oxlint/*` platform binaries. Always
use npm (`web/package-lock.json`); do not switch to pnpm.

### Web major migration plan

- No major web upgrades are pending; when a new major appears, upgrade one
  toolchain package at a time (TypeScript → Vite/plugin → Vitest/Playwright →
  React), run `npm run typecheck`, `npm test -- --run`, `npm run lint`,
  `npm run build`, and keep the Playwright E2E suite green.
- Keep Node on the current major (`26`) in CI and `web/Dockerfile`; Node 26 is
  the active line and matches local development.

## Docker base images

Tags were verified via Docker Hub on 2026-12-21.

| Image | File | Current tag | Latest stable | Action |
| --- | --- | --- | --- | --- |
| `rust` (build) | `Dockerfile` | `1.98.1-slim` | `1.100.1-slim` (stable line) | **updated** `1.98-slim → 1.98.1-slim` to match workspace/CI patch line; `1.100` tracked in toolchain migration above |
| `debian` (runtime) | `Dockerfile` | `bookworm-slim` | `trixie-slim` (Debian 13 stable) | **major deferred** (see plan; note the Rust 1.98 build image itself is already Debian 13 trixie) |
| `node` (build) | `web/Dockerfile` | `26-alpine` | `26-alpine` (26.15.1) | current |
| `golang` (Caddy build) | `web/Dockerfile` | `1.27-alpine` | `1.27-alpine` (1.27.5) | current |
| Caddy source | `web/Dockerfile` | `v2.11.9` | `v2.11.9` | current (latest release) |
| `alpine` (runtime) | `web/Dockerfile` | `3.25` | `3.25` (3.25.1) | current |
| `golang` (gosu build) | `db/Dockerfile` | `1.27-alpine` | `1.27-alpine` (1.27.5) | **updated** `1.26-alpine → 1.27-alpine` (matches web build image) |
| `gosu` source | `db/Dockerfile` | commit `ac5dd1d` | same (latest commit) | current |
| `postgres` (runtime) | `db/Dockerfile` | `18-alpine` | `18-alpine` (18.7) / `19-alpine` (19.0) | **major deferred** (see plan) |

### Docker migration plan

1. **Debian runtime `bookworm-slim → trixie-slim`** (also consider adding
   `--platform` pin if needed). **Risk: low–medium.** The release binary is
   compiled on `rust:1.98.1-slim`, which is Debian 13 trixie; running on
   bookworm (glibc 2.36) is an older runtime than the build base (glibc 2.41).
   **Approach:** switch the runtime stage to `debian:trixie-slim`, build the
   `api` image, run the container with a smoke `/api/health` check and verify
   `curl`/CA certificates and non-root behavior. Do this as its own small PR
   with a Docker build check.
2. **PostgreSQL `18 → 19`.** **Risk: high for production data.** The compose
   volume mounts `/var/lib/postgresql`; PostgreSQL major upgrades require
   `pg_upgrade`/dump-and-restore and a verified backup. **Approach:** wait for
   the controller's production window, test `db/Dockerfile` on `postgres:19-alpine`
   with a fresh volume and a restored dump, update `docs/DEPLOY.md`, and keep
   `18-alpine` for the deployed world until verified.
3. **Refresh rolling base tags** (`alpine:3.25`, `node:26-alpine`,
   `golang:1.27-alpine`, `postgres:18-alpine`) only via CI image builds;
   major base upgrades are separate planned changes.

## GitHub Actions

Workflow actions were checked via the GitHub releases API and `git ls-remote`
on 2026-12-21. `ci.yml` jobs now also declare `permissions: contents: read`,
explicit `timeout-minutes`, and a `workflow_dispatch` trigger.

| Action | Used in | Previous | Current | Notes |
| --- | --- | --- | --- | --- |
| `actions/checkout` | CI, Images | `@v4` | `@v7` | latest release `v7.0.1`; v7 is the current stable major |
| `actions/setup-node` | CI | `@v4` | `@v7` | latest release `v7.2.0`; Node 26 cached via npm lock |
| `actions/upload-artifact` | CI (E2E failure) | `@v4` | `@v7` | latest release `v7.0.2` |
| `Swatinem/rust-cache` | CI | `@v2` | `@v2` | v2 is latest major; latest release `v2.9.3` |
| `dtolnay/rust-toolchain` | CI | `@stable` with `toolchain: 1.98.1` | unchanged | action branch `stable`; Rust toolchain pinned to `1.98.1` (matches `rust-version = "1.98"` and local `rustc 1.98.1`) |
| `docker/setup-buildx-action` | Images (new) | — | `@v4` | latest release `v4.4.1` |
| `docker/login-action` | Images (new) | — | `@v4` | latest release `v4.8.0` |
| `docker/metadata-action` | Images (new) | — | `@v6` | latest release `v6.2.0` |
| `docker/build-push-action` | Images (new) | — | `@v7` | latest release `v7.4.0` |

Toolchain tradeoff: Rust stable is `1.100.1`, but the workspace declares
`rust-version = "1.98"`. CI, local tooling and the API build image are kept on
`1.98.1` so `clippy -D warnings` and reproducible builds do not drift; the
upgrade to `1.100` is planned as a dedicated change (see Rust migration plan).

## Container image workflow (`.github/workflows/images.yml`)

Added a matrix workflow that builds all three Dockerfiles:

- `api` → `Dockerfile` → `ghcr.io/<owner>/<repo>-api`
- `web` → `web/Dockerfile` → `ghcr.io/<owner>/<repo>-web`
- `db` → `db/Dockerfile` → `ghcr.io/<owner>/<repo>-db`

Behavior:

- **Pull requests:** builds all images with push disabled (validation only).
- **Push to `main`:** builds and pushes to GHCR with branch tag `main`, `latest`
  on the default branch, `sha-<short>`, and semver tags for `v*` tags.
- **`workflow_dispatch`:** builds/pushes on demand from the selected ref;
  non-default branches produce `sha-*` (plus `latest` when dispatched on the
  default branch), while branch-name tags come from branch pushes.
- Uses `docker/setup-buildx-action`, `docker/login-action` (GHCR with
  `GITHUB_TOKEN` via `packages: write` permission), `docker/metadata-action`
  and `docker/build-push-action` with GitHub Actions cache (`type=gha`, one
  scope per image), `fail-fast: false`, and 45-minute job timeout.

### How Coolify can consume GHCR images

For the legacy single-resource Coolify Compose deployment, set each service's
`image:` in `compose.coolify.yaml` to the matching GHCR tag (e.g.
`ghcr.io/kubaeror/market-arcade-api:main`, `...-web:main`, `...-db:main`)
while keeping build contexts as fallback. For the split standalone Coolify
resources (`vault730-api`, `vault730-web`, `vault730-db`), change each
application's build pack to Docker Image pointing at the matching GHCR tag
(and pin the database resource image), as documented in `docs/DEPLOY.md` once
the split-deploy PR is merged. GHCR packages are private by default: either
add registry credentials for `ghcr.io` in Coolify (a PAT with `read:packages`
or a GitHub App token) or make the three packages public if the host is
appropriately restricted. Pin production to a semver tag or `sha-*` digest
rather than `latest` for rollback clarity.

## Commands

```sh
# Rust
cargo update --dry-run
cargo update
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --quiet
cargo run --locked -p importer -- validate --data-dir data
cargo run --locked -p importer -- validate-content --data-dir data
cargo run --locked -p importer -- gen-content --data-dir data
git diff --exit-code -- data/content
cargo run --locked -p importer -- harness --data-dir data

# Web
cd web
npm outdated
npm audit
npm update
npm install --save-dev typescript@~7.1.2
npm run typecheck
npm test -- --run
npm run lint
npm run build

# Workflows / compose
python3 -c "import yaml; [yaml.safe_load(open(f)) for f in ['.github/workflows/ci.yml','.github/workflows/images.yml']]"
docker compose config -q
DATABASE_URL=postgres://u:p@db:5432/u OPERATOR_KEY=x SESSION_SECRET=x \
  POSTGRES_PASSWORD=x docker compose -f compose.coolify.yaml config -q
```

## Verification

The audit run verified the following locally:

- `cargo update` regenerated `Cargo.lock` cleanly; `cargo update --dry-run`
  reports only upstream-pinned transitives and the deferred `sqlx` major.
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo test --workspace --quiet` pass.
- Catalog/content validation, content determinism check and short harness pass.
- Web `npm outdated` is clean, `npm audit` reports 0 vulnerabilities,
  `npm run typecheck`, `npm test -- --run`, `npm run lint` and `npm run build`
  pass.
- Both compose manifests validate with `docker compose config -q`.
- Both workflow YAML files parse with PyYAML and pass `actionlint 1.7.12`.
- Local `docker build` of all three images (`api`, `web`, `db`) succeeded; the
  `api` image started with no database and returned `status: "ok"` from
  `/api/health` on the Debian bookworm runtime.
- Playwright E2E was not run in this audit; the new `Container Images` workflow
  runs the Docker builds on PRs and the controller runs the final gate.

## Risks and follow-ups

- **Debian build/runtime mismatch:** `rust:1.98.1-slim` is trixie while the
  runtime is `bookworm-slim`; plan the trixie runtime migration and validate
  the API image build.
- **Deferred majors:** `sqlx 0.9`, Rust `1.100`, PostgreSQL `19`, and Debian
  trixie runtime need dedicated PRs with the checks above.
- **GHCR packages:** private by default; Coolify image consumption needs
  registry credentials or public packages and is not changed here.
- **First image workflow run:** Docker actions `@v4`/`@v6`/`@v7` are current
  stable majors but should be watched on the first GitHub Actions run (the local
  audit validates YAML only).
- **Audit H-5/H-7 follow-ups (separate CI/security PR):** pin container image
  digests and GitHub Actions by SHA, make Caddy `go get` pins reproducible
  (remove `@latest`), add `cargo audit` / `npm audit` / image vulnerability
  scans / SBOM, add a CI PostgreSQL service running
  `persistence/tests/postgres_store.rs`, add built-image smoke tests, and add
  Dependabot/Renovate. See `docs/AUDIT-2026-12-22-PLAN.md` (P0-4).
