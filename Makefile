# VAULT730 developer entry points.

.PHONY: dev-db dev-api dev-web dev-up dev-down dev-logs dev-reset dev-seed test check e2e lint build bundle-check up down logs validate-data validate-catalog validate-content validate-games validate-pricebook gen-content gen-content-check gen-games gen-games-check harness harness-long full-sim-invariants full-sim-soak perf backup-db restore-db restore-drill test-scripts sim-analytics ci-meta ci-docs ci-backend ci-web ci-e2e ci-postgres ci-ops ci-compose ci-full ci-plan

DEV_UP_ARGS ?=
DEV_DOWN_ARGS ?=
CONFIRM_RESET ?=
BASE ?= origin/main
HEAD ?= HEAD

# Local dev: Postgres only (http://localhost:5432).
dev-db:
	docker compose up -d db

# Local dev: Rust API on localhost:8080 (proxied by the Vite dev server).
dev-api:
	DATA_DIR=$${DATA_DIR:-data} \
	OPERATOR_KEY=$${OPERATOR_KEY:-dev-operator-key-change-me} \
	SESSION_SECRET=$${SESSION_SECRET:-dev-session-secret-change-me-32bytes-min} \
	DATABASE_URL=$${DATABASE_URL:-postgres://vault:vault@localhost:5432/vault} \
	RUST_LOG=$${RUST_LOG:-debug} \
	cargo run -p server

# Local dev: Vite dev server on localhost:5173 (/api, /images proxied to :8080).
dev-web:
	npm --prefix web run dev

# One-command local stack: db + api + web, readiness wait, demo profile seed.
# Flags: make dev-up DEV_UP_ARGS="--no-seed" (or --no-web).
dev-up:
	scripts/dev-up.sh $(DEV_UP_ARGS)

# Stop the local stack; preserves pgdata unless DEV_DOWN_ARGS=--volumes --yes.
dev-down:
	scripts/dev-down.sh $(DEV_DOWN_ARGS)

dev-logs:
	docker compose logs -f

# DANGER (local dev only): prompt to delete vault730_pgdata, then start fresh.
# Interactive: confirm at the prompt. Non-interactive requires CONFIRM_RESET=1.
dev-reset:
	@if [ "$${CONFIRM_RESET:-}" = "1" ]; then \
		scripts/dev-down.sh --volumes --yes; \
	else \
		scripts/dev-down.sh --volumes; \
	fi
	scripts/dev-up.sh $(DEV_UP_ARGS)

# Re-create the disposable demo profile via the public API (no secrets).
dev-seed:
	scripts/dev-seed.sh

# Rust/frontend tests (server with `test-helpers` feature, remaining crates without it;
# excludes fmt/clippy lint, gen-content determinism, E2E, long harness/perf).
test:
	@if bash scripts/ci/server-has-test-helpers.sh; then \
		cargo test -p server --features test-helpers; \
	else \
		echo "crates/server has no test-helpers feature on this branch; running server tests without it"; \
		cargo test -p server; \
	fi
	cargo test --workspace --exclude server
	cargo run --locked -p importer -- validate --data-dir data
	cargo run --locked -p importer -- validate-content --data-dir data
	cargo run --locked -p importer -- validate-games --data-dir data
	cargo run --locked -p importer -- validate-pricebook --data-dir data
	$(MAKE) gen-games-check
	cargo run --locked --release -p harness -- --data-dir data
	npm --prefix web run typecheck
	npm --prefix web run lint
	npm --prefix web test -- --run
	npm --prefix web run build

# Fast local checks (subset of CI, excludes E2E): lint + test + content
# determinism + both compose configs. Playwright E2E stays in `make e2e`;
# `make ci-full` is a broader local pass but still excludes audits, engine
# fuzz/invariants, replay matrix and image builds (see docs/DEVELOPMENT.md).
check: lint test gen-content-check
	docker compose config -q
	DATABASE_URL=postgres://u:p@db:5432/u OPERATOR_KEY=x SESSION_SECRET=x \
		POSTGRES_PASSWORD=x docker compose -f compose.coolify.yaml config -q

# Playwright E2E against a disposable in-memory API with TEST_HELPERS=1.
# Requires Chromium once: `cd web && npx playwright install chromium`.
e2e:
	npm --prefix web run e2e

# Local CI helper targets approximating the path-aware GitHub Actions jobs;
# see docs/DEVELOPMENT.md for exact scope/exclusions.
# Meta: classifier/pin/docs/helper-script tests, pin check, docs checks,
# actionlint when installed locally, and workflow/dependabot YAML parse when
# PyYAML exists.
ci-meta:
	node scripts/tests/test-ci-changed-suites.mjs
	node scripts/tests/test-workflow-pins.mjs
	node scripts/tests/test-docs-links.mjs
	node scripts/tests/test-doc-targets.mjs
	node scripts/tests/test-server-has-test-helpers.mjs
	node scripts/ci/check-workflow-pins.mjs
	node scripts/ci/check-docs-links.mjs
	node scripts/ci/check-doc-targets.mjs
	@if command -v actionlint >/dev/null 2>&1; then \
		actionlint .github/workflows/ci.yml .github/workflows/images.yml .github/workflows/nightly.yml; \
	else \
		echo "actionlint not installed (CI installs pinned v1.7.12; see docs/TESTING.md); skipping workflow lint"; \
	fi
	@if command -v python3 >/dev/null 2>&1 && python3 -c "import yaml" >/dev/null 2>&1; then \
		python3 -c "import yaml; [yaml.safe_load(open(f)) for f in ['.github/workflows/ci.yml','.github/workflows/images.yml','.github/workflows/nightly.yml','.github/dependabot.yml']]"; \
	else \
		echo "python3/PyYAML not available; skipping YAML parse"; \
	fi

# Docs light job: link/anchor and documented make-target validation.
ci-docs:
	node scripts/ci/check-docs-links.mjs
	node scripts/ci/check-doc-targets.mjs

# Long backend checks for fmt/clippy/workspace+server tests/validators/
# determinism/short harness (rust-lint + rust-tests style + rust-data, NOT
# rust-engine fuzz_mutation/full_sim_invariants). Excludes Postgres, replay
# matrix/compare, audits, E2E and image builds. Runtime clippy runs when the
# crate exists; server `--features test-helpers` is added only when declared
# in crates/server/Cargo.toml (backend B2+); full-sim-invariants stays
# `make full-sim-invariants`.
ci-backend:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy -p server --all-features --all-targets -- -D warnings
	@if [ -f crates/runtime/Cargo.toml ]; then \
		cargo clippy -p runtime --all-features --all-targets -- -D warnings; \
	else \
		echo "crates/runtime not present on this branch; skipping runtime clippy"; \
	fi
	@if bash scripts/ci/server-has-test-helpers.sh; then \
		cargo test -p server --features test-helpers; \
	else \
		echo "crates/server has no test-helpers feature on this branch; running server tests without it"; \
		cargo test -p server; \
	fi
	cargo test --workspace --exclude server
	cargo run --locked -p importer -- validate --data-dir data
	cargo run --locked -p importer -- validate-content --data-dir data
	cargo run --locked -p importer -- validate-games --data-dir data
	cargo run --locked -p importer -- validate-pricebook --data-dir data
	$(MAKE) gen-content-check gen-games-check
	cargo run --locked --release -p harness -- --data-dir data

# Web job checks: typecheck, lint, single coverage Vitest run, build, bundle
# budget (no npm audit; run `npm --prefix web audit --omit=dev --audit-level=high`
# or `audit-web`'s lockfile-only audit manually when auditing).
ci-web:
	npm --prefix web run typecheck
	npm --prefix web run lint
	npm --prefix web run test:coverage
	npm --prefix web run build
	npm --prefix web run bundle:check

# Playwright E2E (Chromium required; same command as CI `e2e`).
ci-e2e:
	npm --prefix web run e2e

# PostgreSQL integration tests against a dedicated disposable database
# (shared world_state is cleared; run sequentially, single-writer last).
ci-postgres:
	@test -n "$(TEST_DATABASE_URL)" || { echo "TEST_DATABASE_URL is required (dedicated disposable database)"; exit 2; }
	cargo test --locked -p persistence --test postgres_store -- --ignored --nocapture
	cargo test --locked -p server --test postgres_bootstrap -- --ignored --nocapture
	cargo test --locked -p server --test postgres_single_writer -- --ignored --nocapture --test-threads=1

# Ops script tests (same suite as CI `ops-scripts`).
ci-ops: test-scripts

# Compose config validation (local + production with dummy env values).
ci-compose:
	docker compose config -q
	DATABASE_URL=postgres://u:p@db:5432/u OPERATOR_KEY=x SESSION_SECRET=x \
		POSTGRES_PASSWORD=x docker compose -f compose.coolify.yaml config -q

# Broad local CI pass (long: builds Rust/web, runs E2E): meta/docs/backend/
# web/e2e/ops/compose, plus ci-postgres only when TEST_DATABASE_URL is set.
# Not full CI parity: excludes rust-engine fuzz_mutation/full_sim_invariants,
# replay-matrix/replay-compare (multi-OS), audit-rust/audit-web and image
# builds/Trivy (run those manually; see docs/DEVELOPMENT.md).
ci-full:
	$(MAKE) ci-meta
	$(MAKE) ci-docs
	$(MAKE) ci-backend
	$(MAKE) ci-web
	$(MAKE) ci-e2e
	@if [ -n "$(TEST_DATABASE_URL)" ]; then $(MAKE) ci-postgres; else echo "TEST_DATABASE_URL not set; skipping ci-postgres"; fi
	$(MAKE) ci-ops
	$(MAKE) ci-compose

# Show which CI suites the local diff (BASE...HEAD) would trigger.
ci-plan:
	node scripts/ci/changed-suites.mjs --event local --base "$(BASE)" --head "$(HEAD)" --json

# Validate the committed catalog JSON and cached images.
validate-catalog:
	cargo run --locked -p importer -- validate --data-dir data

# Validate the committed content data pack against the catalog.
validate-content:
	cargo run --locked -p importer -- validate-content --data-dir data

# Validate the committed games artifact against catalog, PriceBook, content and economics.
validate-games:
	cargo run --locked -p importer -- validate-games --data-dir data

# Validate the committed offline PriceBook snapshot against the catalog.
validate-pricebook:
	cargo run --locked -p importer -- validate-pricebook --data-dir data

# Validate all data layers (the API Docker build runs catalog/content/games).
validate-data: validate-catalog validate-content validate-games validate-pricebook

# Regenerate the deterministic content data pack (validates before writing).
gen-content:
	cargo run --locked -p importer -- gen-content --data-dir data

# Verify gen-content reproduces the committed data/content/*.json byte-for-byte.
gen-content-check: gen-content
	git diff --exit-code -- data/content

# Regenerate data/games.json and docs/GAMES.md from the committed blueprint.
gen-games:
	cargo run --locked -p importer -- gen-games --data-dir data --docs-dir docs

# Verify gen-games reproduces data/games.json and docs/GAMES.md byte-for-byte.
gen-games-check: gen-games
	git diff --exit-code -- data/games.json docs/GAMES.md

# Headless balance harness (short CI suite: 1 game day per difficulty).
harness:
	cargo run --locked --release -p harness -- --data-dir data

# Long balance harness (2 simulated weeks per difficulty).
harness-long:
	cargo run --locked --release -p harness -- --long --data-dir data

# Full-sim invariant matrix (fast release PR/nightly gate).
full-sim-invariants:
	cargo test --locked --release -p engine --test full_sim_invariants -- --nocapture

# Nightly release probes: soak/scale/x1000 + boom/1k-2k snapshots/JSON matrix.
full-sim-soak:
	cargo test --locked --release -p engine --test full_sim_soak -- --ignored --nocapture --test-threads=1
	cargo test --locked --release -p harness --test full_harness -- --ignored --nocapture --test-threads=1

# Release performance check: snapshot encode/decode, 7-day catch-up, x1000 day.
perf:
	cargo test --release -p server --test perf -- --ignored --nocapture

# Format check, clippy with warnings as errors, frontend typecheck + lint (warnings fail).
lint:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy -p server --all-features --all-targets -- -D warnings
	cargo clippy -p runtime --all-features --all-targets -- -D warnings
	npm --prefix web run typecheck
	npm --prefix web run lint

# Release build of everything (containers use the same Dockerfiles).
build:
	cargo build --release --workspace
	npm --prefix web run build

# Verify the built SPA against the JS/CSS bundle-size budgets.
bundle-check:
	npm --prefix web run build
	npm --prefix web run bundle:check

# Full stack via compose: api + db + web, web published on localhost:8080.
up:
	docker compose up -d --build

down:
	docker compose down

logs:
	docker compose logs -f

# Verified, checksummed PostgreSQL backup (see docs/BACKUP.md).
# Honors DATABASE_URL or PG* env vars, BACKUP_DIR, BACKUP_RETENTION_DAYS,
# BACKUP_RETENTION_COUNT and BACKUP_OFFSITE_CMD.
backup-db:
	./scripts/backup-db.sh

# Restore a dump into an explicitly configured target. Example:
#   make restore-db DUMP=/var/backups/vault730/vault730-db-....dump RESTORE_ARGS=--yes
# Stop the API first (single writer); see docs/BACKUP.md.
restore-db:
	@test -n "$(DUMP)" || { echo "usage: make restore-db DUMP=path [RESTORE_ARGS='--yes']"; exit 2; }
	./scripts/restore-db.sh $(RESTORE_ARGS) "$(DUMP)"

# Automated restore drill into an explicit scratch target:
#   make restore-drill DUMP=/path/to.dump DRILL_TARGET_URL=postgres://... DRILL_ARGS=--yes
restore-drill:
	@test -n "$(DUMP)" || { echo "usage: make restore-drill DUMP=path DRILL_TARGET_URL=url [DRILL_ARGS='--yes']"; exit 2; }
	@test -n "$(DRILL_TARGET_URL)" || { echo "DRILL_TARGET_URL is required (disposable scratch database)"; exit 2; }
	./scripts/restore-drill.sh --dump "$(DUMP)" --target-url "$(DRILL_TARGET_URL)" $(DRILL_ARGS)

# Backup/restore/restore-drill/replay/analytics script tests (no database/network needed).
test-scripts:
	bash scripts/tests/test-backup-restore.sh
	bash scripts/tests/test-restore-drill.sh
	bash scripts/tests/test-replay-fingerprint.sh
	node scripts/tests/test-sim-analytics.mjs

# Deterministic simulation analytics report on committed fixture data (T63).
sim-analytics:
	node scripts/sim_analytics.mjs --input scripts/fixtures/sim_analytics/short_seed730.json --input scripts/fixtures/sim_analytics/long_seed730.json
