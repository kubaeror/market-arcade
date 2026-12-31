# VAULT730 Dependencies, Container Bases and CI Actions

Audit date: **2026-12-21**; CI/security baseline extended **2026-12-22**;
economy-depth release dependency review extended **2026-12-28**; path-aware CI
rework documented **2026-12-30**.
Tool versions used: Rust `1.98.1` / Cargo `1.98.1`, Node `26.13.1` /
npm `11.20.0`, Docker 29, Trivy `0.77.0`, actionlint `1.7.12`.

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
| `time` (domain/importer) | `0.3.55` | `0.3.55` | `0.3.55` | up to date |
| `ureq` (importer, `brotli` feature) | `3.6.0` | `3.6.0` | `3.6.0` | up to date |
| `async-trait` (persistence/server dev) | `0.1.92` | `0.1.92` | `0.1.92` | up to date |
| `hmac` (server) | `0.13.0` | `0.13.0` | `0.13.0` | up to date |
| `base64` (server) | `0.23.1` | `0.23.1` | `0.23.1` | up to date |
| `subtle` (server) | `2.6.1` | `2.6.1` | `2.6.1` | up to date |
| `futures-util` (server) | `0.3` | `0.3.34` | `0.3.34` | up to date |
| `tokio-stream` (server) | `0.1` | `0.1.19` | `0.1.19` | up to date |
| `zstd` (persistence/importer, T46 codec v2) | `0.14.6` | `0.14.6` | `0.14.6` | added for compact snapshot compression (`zstd-safe` `8.5.0`, `zstd-sys` `2.2.1+zstd.1.6.0`); no unsafe code in workspace, pure-Rust/FFI C build via cc |

The `brotli` feature on `ureq` (importer only, used by `import-pricebook`)
pulls the transitive `brotli-decompressor` `5.0.3`, `alloc-no-stdlib`
`2.0.4` and `alloc-stdlib` `0.2.4` crates. The feature is required for the
Skinport public API's Brotli-encoded responses (see `docs/PRICEBOOK.md`).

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
| `@vitest/coverage-v8` | `^5.1.2` | `5.1.2` | **added** 2026-12-22 for coverage thresholds (see `docs/TESTING.md`) |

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

Tags were verified via Docker Hub on 2026-12-21. On 2026-12-22 every Dockerfile
base image (and the CI PostgreSQL service) was additionally pinned by
manifest-list digest (`tag@sha256:...`) verified with
`docker buildx imagetools inspect` and local builds:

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
| `postgres` (runtime) | `db/Dockerfile`, CI service | `18-alpine` | `18-alpine` (18.7) / `19-alpine` (19.0) | **major deferred** (see plan) |

Digest pins (2026-12-22):

- `rust:1.98.1-slim@sha256:4cd829461bd5c4d511c32e269da9cb8929223b666519d8004e35fc8d1d771ab7`
- `debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c`
- `node:26-alpine@sha256:5f34ae846dc28d3666d2929d94301a3cf79ca946c36f467525ee869dfb171e33`
- `golang:1.27-alpine@sha256:8a75a689dd0c842764e6df05ff6d8a06fd2c2824f3668352f747bef28e6b39fa`
- `alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e`
- `postgres:18-alpine@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5`

### Caddy Go dependency pins (`web/Dockerfile`)

Caddy v2.11.9 is built from source with `go get`; the six previously unpinned
`@latest` upgrades are now pinned to the current stable module versions
(checked against `proxy.golang.org/<module>/@latest` on 2026-12-22) so rebuilds
do not drift:

| Go module | Pinned version |
| --- | --- |
| `github.com/klauspost/compress` | `v1.21.0` |
| `golang.org/x/net` | `v0.65.0` |
| `go.opentelemetry.io/otel` | `v1.48.0` |
| `go.opentelemetry.io/otel/sdk` | `v1.48.0` |
| `go.opentelemetry.io/otel/trace` | `v1.48.0` |
| `go.opentelemetry.io/otel/sdk/log` | `v1.48.0` |

These embedded `go get` pins are not visible to Dependabot; review them with
the Go module proxy (and rebuild `web/Dockerfile`) during dependency maintenance
or when upgrading Caddy.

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
3. **Refresh pinned base digests** (`alpine:3.25`, `node:26-alpine`,
   `golang:1.27-alpine`, `postgres:18-alpine`, `rust:1.98.1-slim`,
   `debian:bookworm-slim`) via Dependabot's weekly docker updates or CI image
   builds; major base upgrades are separate planned changes.

## GitHub Actions

Workflow actions were checked via the GitHub releases API and `git ls-remote`
on 2026-12-21; on 2026-12-22 every `uses:` was pinned to its full commit SHA
(release tag kept in the inline comment). The 2026-12-30 path-aware rework
keeps the same pins (no new Actions): `ci.yml` and `images.yml` declare
top-level `permissions: contents: read`, explicit job `timeout-minutes`,
concurrency (cancel only on pull requests), `persist-credentials: false` on
checkouts that do not push, sparse checkouts for light jobs, and no
`pull_request_target`. Job-level `packages: write` is limited to the images
`publish` job. `scripts/ci/check-workflow-pins.mjs` (run in `meta`) enforces
full-SHA pins, permissions, timeouts, Postgres/Rust/Node pin consistency and
that every action SHA appears below.

| Action | Used in | Previous | Current | Pinned commit | Notes |
| --- | --- | --- | --- | --- | --- |
| `actions/checkout` | CI (all jobs), Images (PR builds, publish), Nightly | `@v4` | `@v7` | `3d3c42e5aac5ba805825da76410c181273ba90b1` | release `v7.0.1`; sparse checkout in light jobs, `persist-credentials: false` except Nightly |
| `actions/setup-node` | CI (`changes`, `meta`, `docs`, `web`, `e2e`, `ops-scripts`, `audit-web`), Images (`changes`), Nightly (`fuzz-analytics`) | `@v4` | `@v7` | `8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce` | release `v7.2.0`; Node 26; npm cache in web/e2e via `web/package-lock.json` |
| `actions/upload-artifact` | CI (`web-coverage`, E2E failure report, replay matrix), Nightly (logs) | `@v4` | `@v7` | `cf430e030ddbb5b0abf93d22962f4752f3646cd9` | release `v7.0.2` |
| `actions/download-artifact` | CI (`replay-compare`) | — | `@v8` | `9000827ccba6bdab643e8b6fd33ac0654aef8333` | release `v8.0.2`; downloads cross-platform replay fingerprint artifacts |
| `Swatinem/rust-cache` | CI (docs guards, `rust-lint`, `rust-tests`, `rust-engine`, `rust-data`, `postgres`, `replay-matrix`, `e2e`), Nightly | `@v2` | `@v2` | `d1527c8f67ef9af357290475d4af4b0fab8f12e0` | release `v2.9.3` |
| `dtolnay/rust-toolchain` | CI (docs guards, `rust-lint`, `rust-tests`, `rust-engine`, `rust-data`, `postgres`, `replay-matrix`, `e2e`, `audit-rust`), Nightly | `@stable` | `stable` branch commit | `e3de266d830a87de7ef0d2a8fd0427848d6e58f1` | toolchain input pinned to `1.98.1` (matches `rust-version = "1.98"`) |
| `taiki-e/install-action` | CI (`audit-rust`) | — | `@v2` | `cb21635faa06ceaf680d847699fdb2eecaf38b39` | release `v2.91.6`; installs `cargo-audit` only (does **not** support actionlint) |
| `docker/setup-buildx-action` | Images (PR builds, publish) | — | `@v4` | `f87e5991a6d7451dcb8d9637bfbc97413f497069` | release `v4.4.1` |
| `docker/login-action` | Images (`publish` only; never PR) | — | `@v4` | `8aa5831fb8d48d8f76594c7ddde61ae58019f550` | release `v4.8.0` |
| `docker/metadata-action` | Images (PR builds, publish) | — | `@v6` | `dc802804100637a589fabce1cb79ff13a1411302` | release `v6.2.0` |
| `docker/build-push-action` | Images (PR builds, publish) | — | `@v7` | `c3c9e263c25d99ce0380d002d59b67737d91b0dc` | release `v7.4.0`; PR `push: false`/`load: true`/`sbom: false`, publish `push: true`/`load: false`/`sbom: true` |
| `aquasecurity/trivy-action` | Images (PR builds, publish) | — | `@v0.36.0` | `ed142fd0673e97e23eac54620cfb913e5ce36c25` | scans built images with Trivy `v0.77.0` |

### Pinned non-Action tooling (`actionlint`)

`taiki-e/install-action` does not support `actionlint`, so the `meta` job
installs the official pinned binary release directly (no new GitHub Action):

- Version: `actionlint v1.7.12` (`linux_amd64`).
- Release URL:
  `https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz`
- SHA-256:
  `8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8`
- The workflow downloads the tarball, verifies it with `sha256sum -c -`,
  extracts only the `actionlint` binary to `$RUNNER_TEMP/actionlint` and adds
  it to `$GITHUB_PATH` before linting `ci.yml`, `images.yml` and `nightly.yml`.
- Locally, install `actionlint v1.7.12` on `PATH` to have `make ci-meta` run
  the same lint; otherwise `make ci-meta` prints an instruction and skips only
  that step (CI always runs it). Update this row and the `meta` job together
  when bumping the version.

Toolchain tradeoff: Rust stable is `1.100.1`, but the workspace declares
`rust-version = "1.98"`. CI, local tooling and the API build image are kept on
`1.98.1` so `clippy -D warnings` and reproducible builds do not drift; the
upgrade to `1.100` is planned as a dedicated change (see Rust migration plan).

## Container image workflow (`.github/workflows/images.yml`)

The path-aware workflow builds the three Dockerfiles:

- `api` → `Dockerfile` → `ghcr.io/<owner>/<repo>-api`
- `web` → `web/Dockerfile` → `ghcr.io/<owner>/<repo>-web`
- `db` → `db/Dockerfile` → `ghcr.io/<owner>/<repo>-db`

Behavior (path-aware PR builds, full publish on non-PR):

- **Triggers:** `pull_request`, push to `main` and `v*` tags,
  `workflow_dispatch`. Its own `changes` job runs the same classifier
  (`scripts/ci/changed-suites.mjs`) over a sparse `scripts` checkout and emits
  `image_api` / `image_web` / `image_db`.
- **Pull requests:** `pr-build-api`, `pr-build-web` and `pr-build-db` run only
  when the matching `image_*` flag is true. They declare `contents: read` (no
  `packages: write`), sparse checkout only the image inputs (`crates`+`data`,
  `web`, `db`), do not log in to GHCR and do not push; `build-push-action`
  uses `push: false`, `load: true`, `sbom: false`, then Trivy scans the loaded
  image. Fork PRs stay read-only.
- **Non-PR (`push` `main`/tags, dispatch):** the `publish` job has no `needs`
  on `changes` and always builds/pushes all three images (matrix), with
  `permissions: contents: read` + `packages: write`, GHCR login via
  `GITHUB_TOKEN`, `push: true`, `load: false`, `sbom: true`, then Trivy scan.
  `pr-build-*` jobs remain skipped. Tags include branch `main`, `latest` on
  the default branch, `sha-<short>`, and semver tags for `v*` tags; dispatch
  on non-default refs produces `sha-*` (plus `latest` on the default branch).
- **Vulnerability gate:** `aquasecurity/trivy-action` runs Trivy `v0.77.0`
  with `severity: HIGH,CRITICAL`, `ignore-unfixed: true`, `scanners: vuln`
  and `exit-code: '1'`, so fixable HIGH/CRITICAL findings fail the image job.
  No additional secrets are required beyond the workflow `GITHUB_TOKEN`.
- **`Images Gate`** (`if: always()`): requires `changes` success; on PRs
  accepts `pr-build-*` success/skipped and requires `publish` skipped; on
  non-PR requires `publish` success and `pr-build-*` skipped; any failed,
  cancelled or timed-out job fails the gate. The owner must add `Images Gate`
  to the `main` ruleset if image builds should be required for merges.
- Uses `docker/setup-buildx-action`, `docker/login-action`,
  `docker/metadata-action` and `docker/build-push-action` with GitHub Actions
  cache (`type=gha`, one scope per image), `fail-fast: false`, and 45-minute
  job timeout. `nightly.yml` is unchanged and has no image builds.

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

## CI security baseline (P0-4, H-5/H-7; path-aware rework 2026-12-30)

- **Path-aware classifier and `CI Gate`:** `scripts/ci/changed-suites.mjs`
  (zero dependencies, tested by `scripts/tests/test-ci-changed-suites.mjs`)
  maps changed paths to suite flags; unknown paths, empty diffs, invalid
  refs/events, git/manifest errors, `Cargo.toml`/`Cargo.lock`, `.github/**`
  and `scripts/ci/**` fall back to `full=true` (all suites). `CI Gate`
  requires `changes` and `meta` to succeed and accepts `success` or `skipped`
  for the other jobs; any failure/cancel/timeout fails the gate. Workflow
  files do **not** configure branch protection: the owner must add `CI Gate`
  (and optionally `Images Gate`) to a `main` ruleset.
- **Meta checks (`meta` job, always runs):** `test-ci-changed-suites.mjs`,
  `test-workflow-pins.mjs`, `test-docs-links.mjs`, `test-doc-targets.mjs`,
  `check-workflow-pins.mjs` (40-hex pins, permissions, timeouts,
  Rust/Node/Postgres pin consistency, documented action SHAs, no
  `pull_request_target`), `check-docs-links.mjs`, `check-doc-targets.mjs`,
  pinned `actionlint v1.7.12` (release + SHA-256 above) and PyYAML parsing of
  `ci.yml`, `images.yml`, `nightly.yml` and `.github/dependabot.yml`. Light
  jobs (`changes`, `meta`, `docs`, `web`, `audit-web`, `replay-compare`,
  image PR builds) use sparse checkouts (`replay-compare` sparse `scripts`);
  code/Postgres/E2E/ops/compose jobs use full checkouts with
  `persist-credentials: false`. No repository secrets are used in PR jobs and
  `pull_request_target` is forbidden.
- **PostgreSQL integration job (`postgres` in `ci.yml`, when `postgres` is
  selected):** service container `postgres:18-alpine@sha256:8b91ad...`
  (matches `db/Dockerfile` production Postgres 18 base) with
  `pg_isready -U vault -d vault` health options and
  `TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault`. It runs
  three env/ignore-gated PostgreSQL tests sequentially because each clears
  `world_state`:
  - `cargo test --locked -p persistence --test postgres_store -- --ignored --nocapture`
  - `cargo test --locked -p server --test postgres_bootstrap -- --ignored --nocapture`
  - `cargo test --locked -p server --test postgres_single_writer -- --ignored --nocapture --test-threads=1`

  `postgres_bootstrap` connects via `ServerConfig.database_url`, verifies
  `/api/health` reports `database: "ok"`, creates a profile (persisted
  snapshot), drops the state, re-bootstraps from the same database and asserts
  the profile/revision survive, then creates another profile and checks the
  revision advances before clearing the row. `postgres_single_writer` exercises
  the PostgreSQL advisory single-writer lock; it was previously never run in
  CI. All remain ignored by default in their normal local commands
  (`cargo test -p persistence`, `cargo test -p server --features test-helpers`;
  the server tests are not run by `cargo test --workspace --exclude server`).
  The job has a 20-minute timeout, Rust cache and no secrets beyond the
  throwaway service credentials.
- **Rust dependency audit (`audit-rust` in `ci.yml`, when `audit_rust` is
  selected):** installs current `cargo-audit` via `taiki-e/install-action` and
  runs `cargo audit`, which reads `.cargo/audit.toml`. Two advisories are
  ignored because they affect optional SQLx driver crates that are not enabled
  by this workspace's PostgreSQL-only SQLx feature set (they remain in
  `Cargo.lock` because Cargo resolves optional dependency metadata):
  `RUSTSEC-2026-0459` (`libsqlite3-sys 0.30.1` via optional `sqlx-sqlite`) and
  `RUSTSEC-2023-0071` (`rsa 0.9.10` via optional `sqlx-mysql`). Both disappear
  with the planned SQLx 0.9 migration; new advisories still fail the job.
- **Web dependency audit:** the `web` job runs
  `npm audit --omit=dev --audit-level=high` after `npm ci` only when
  `audit_web` is selected; the standalone path-aware `audit-web` job runs
  `npm audit --package-lock-only --omit=dev --audit-level=high` over a sparse
  `web` checkout (verified locally without `node_modules`; reports
  0 vulnerabilities at this baseline).
- **Dependabot (`.github/dependabot.yml`):** weekly grouped updates for
  `cargo` (`/`), `npm` (`/web`), `github-actions` (`/`) and `docker` (`/`,
  `/web`, `/db`), with a 5-PR limit per ecosystem. Cargo/npm group minor and
  patch updates (majors stay individual for review/toolchain coordination);
  GitHub Actions and per-Dockerfile base digests are grouped; PRs run the
  path-aware CI gate and relevant image builds/scans before merge.
- **Local image scan results (historical baseline, 2026-12-22):** built `api`,
  `web` and `db` images locally from the pinned Dockerfiles and scanned each
  with Trivy `0.77.0` using the CI flags; all three reported 0 fixable
  HIGH/CRITICAL vulnerabilities. The `web` image bundled Go dependencies and
  `db` rebuilt `gosu` also reported 0 findings.

## Commands

```sh
# Rust
cargo update --dry-run
cargo update
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p server --all-features --all-targets -- -D warnings
cargo clippy -p runtime --all-features --all-targets -- -D warnings
cargo test -p server --features test-helpers --quiet
cargo test --workspace --exclude server --quiet
cargo run --locked -p importer -- validate --data-dir data
cargo run --locked -p importer -- validate-content --data-dir data
cargo run --locked -p importer -- validate-games --data-dir data
cargo run --locked -p importer -- validate-pricebook --data-dir data
cargo run --locked -p importer -- gen-content --data-dir data
git diff --exit-code -- data/content
cargo run --locked -p harness -- --data-dir data

# Web
cd web
npm outdated
npm audit
npm update
npm install --save-dev typescript@~7.1.2
npm run typecheck
npm test -- --run
npm run test:coverage
npm run lint
npm run build
npm run bundle:check

# Workflows / compose / local CI parity
cargo audit
npm audit --package-lock-only --omit=dev --audit-level=high
make ci-meta
make ci-docs
make ci-plan BASE=origin/main
make ci-backend
make ci-web
make ci-e2e
make ci-ops
make ci-compose
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  make ci-postgres
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  cargo test --locked -p persistence --test postgres_store -- --ignored
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  cargo test --locked -p server --test postgres_bootstrap -- --ignored
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  cargo test --locked -p server --test postgres_single_writer -- --ignored --test-threads=1
python3 -c "import yaml; [yaml.safe_load(open(f)) for f in ['.github/workflows/ci.yml','.github/workflows/images.yml','.github/workflows/nightly.yml','.github/dependabot.yml']]"
actionlint .github/workflows/ci.yml .github/workflows/images.yml .github/workflows/nightly.yml
docker compose config -q
DATABASE_URL=postgres://u:p@db:5432/u OPERATOR_KEY=x SESSION_SECRET=x \
  POSTGRES_PASSWORD=x docker compose -f compose.coolify.yaml config -q
```

The three PostgreSQL tests expect a dedicated database (`world_state` is
cleared); run them sequentially as in CI (single-writer with
`--test-threads=1`). `make ci-meta` runs actionlint only if a local
`actionlint` (v1.7.12) is on `PATH`; CI installs the pinned release binary.

## Verification

Historical audit verification (2026-12-21/22/28) verified the following
locally:

- `cargo update` regenerated `Cargo.lock` cleanly; `cargo update --dry-run`
  reports only upstream-pinned transitives and the deferred `sqlx` major.
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo clippy -p server --all-features --all-targets -- -D warnings`,
  `cargo test -p server --features test-helpers --quiet` and
  `cargo test --workspace --exclude server --quiet` pass.
- Catalog/content validation, content determinism check and short harness pass.
- Web `npm outdated` is clean, `npm audit` reports 0 vulnerabilities,
  `npm run typecheck`, `npm test -- --run`, `npm run lint` and `npm run build`
  pass.
- Both compose manifests validate with `docker compose config -q`.
- Workflow YAML files parse with PyYAML and pass `actionlint 1.7.12`.
- Local `docker build` of all three images (`api`, `web`, `db`) succeeded; the
  `api` image started with no database and returned `status: "ok"` from
  `/api/health` on the Debian bookworm runtime.
- Playwright E2E was not run in this audit; the `Container Images` workflow
  ran the Docker builds on PRs and the controller runs the final gate.

CI/security baseline addendum (2026-12-22, same branch):

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo clippy -p server --all-features --all-targets -- -D warnings`,
  `cargo test -p server --features test-helpers --quiet` and
  `cargo test --workspace --exclude server --quiet` pass. One concurrent local
  run first hit the timing-sensitive engine catch-up budget test (20.57 s vs
  20 s debug budget); it passed alone in 7.35 s and a clean full rerun of
  both test commands passed completely (only the 3 expected ignored tests:
  PostgreSQL x2, release perf).
- Local `postgres:18-alpine` container: both ignored tests passed
  (`postgres_roundtrip_conflict_and_clear` and
  `postgres_bootstrap_persists_world_and_restarts`).
- `cargo audit` passes with the documented optional-SQLx ignores;
  `npm audit --omit=dev --audit-level=high` reports 0 vulnerabilities;
  web typecheck, 225 Vitest tests, lint and build pass.
- Workflow/dependabot YAML parses with PyYAML and workflows pass
  `actionlint 1.7.12`.
- Local builds of all three images from the pinned Dockerfiles succeeded; Trivy
  `0.77.0` scans of each image with the CI flags returned 0 fixable
  HIGH/CRITICAL findings.
- Playwright E2E was not rerun; GitHub Actions runs were not triggered
  (no push from this branch).

Path-aware CI rework verification (2026-12-30, local branch):

- `node scripts/tests/test-ci-changed-suites.mjs`,
  `test-workflow-pins.mjs`, `test-docs-links.mjs` and `test-doc-targets.mjs`
  pass; `check-workflow-pins.mjs`, `check-docs-links.mjs` and
  `check-doc-targets.mjs` pass on the repository (pin checker no longer
  reports the old images `packages: write` violation).
- `ci.yml`, `images.yml`, `nightly.yml` and `.github/dependabot.yml` parse with
  PyYAML and pass `actionlint v1.7.12`; the `meta` job's actionlint tarball
  SHA-256 was verified against the official release
  (`8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8`).
- `npm audit --package-lock-only --omit=dev --audit-level=high` reports 0
  vulnerabilities without `node_modules`.
- `make -n ci-*` targets, `make ci-docs` and `make ci-meta` pass locally
  (actionlint conditional when not on `PATH`).
- Not verified in this rework: actual GitHub Actions runs, branch
  protection/ruleset, full Rust/web/E2E/Postgres/container builds and nightly
  P0 stabilization/scheduled audit follow-ups (see Risks and follow-ups).

## Risks and follow-ups

- **Debian build/runtime mismatch:** `rust:1.98.1-slim` is trixie while the
  runtime is `bookworm-slim`; plan the trixie runtime migration and validate
  the API image build.
- **Deferred majors:** `sqlx 0.9`, Rust `1.100`, PostgreSQL `19`, and Debian
  trixie runtime need dedicated PRs with the checks above.
- **GHCR packages:** private by default; Coolify image consumption needs
  registry credentials or public packages and is not changed here.
- **First image workflow run with scans:** Trivy and the SBOM attestation were
  validated locally (image scans and Docker builds); watch the first GitHub
  Actions run of the updated workflow, especially GHCR scan pull auth on
  push events.
- **Remaining container hardening (P0-4 residual):** `web` Caddy still runs as
  root on port 80; run it non-root (port 8080/reverse-proxy mapping or
  `setcap`), add compose `read_only` with writable tmpfs paths for Caddy
  (`/config`, `/data`), `cap_drop: [ALL]`, `security_opt:
  [no-new-privileges:true]` and `pids_limit`, and add a CI built-image smoke
  test (health/SPA/Caddy headers/media) — coordinate these with the
  `chore/coolify-split`/compose changes and rerun the pre-deploy smoke.
- **Branch protection/ruleset (owner action):** the path-aware workflows
  produce `CI Gate` and `Images Gate`, but `main` rulesets/required status
  checks are not created by workflow files; the owner configures required
  `CI Gate` (and optionally `Images Gate`) after merge.
- **Nightly follow-ups:** `fuzz-analytics` (256-iteration release fuzz) and
  `rust-slow` (server perf) are currently red on `main` and need a separate
  stabilization fix; periodic scheduled `cargo audit`/`npm audit` in nightly
  remains a P1 follow-up. `nightly.yml` was not changed by the CI rework.
- **No new action dependencies:** actionlint is a checksum-verified binary
  download, not a GitHub Action; keep its version/URL/SHA-256 row above in
  sync with the `meta` job when upgrading.
- **Dependency audit follow-up:** `.cargo/audit.toml` ignores two advisories
  from optional SQLx MySQL/SQLite crates that are not built with the
  PostgreSQL-only feature set; remove the ignores when SQLx 0.9 lands. Caddy's
  `go get` pins are manual (Dependabot does not cover them); review them with
  the Go module proxy periodically or move to a versioned Caddy build module.
