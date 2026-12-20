# VAULT730 developer entry points.

.PHONY: dev-db dev-api dev-web test lint build up down logs validate-catalog validate-content gen-content

# Local dev: Postgres only (http://localhost:5432).
dev-db:
	docker compose up -d db

# Local dev: Rust API on localhost:8080 (proxied by the Vite dev server).
dev-api:
	DATA_DIR=$${DATA_DIR:-data} \
	OPERATOR_KEY=$${OPERATOR_KEY:-dev-operator-key-change-me} \
	SESSION_SECRET=$${SESSION_SECRET:-dev-session-secret-change-me} \
	DATABASE_URL=$${DATABASE_URL:-postgres://vault:vault@localhost:5432/vault} \
	RUST_LOG=$${RUST_LOG:-debug} \
	cargo run -p server

# Local dev: Vite dev server on localhost:5173 (/api, /images proxied to :8080).
dev-web:
	npm --prefix web run dev

# All workspace and frontend tests.
test:
	cargo test --workspace
	cargo run -p importer -- validate --data-dir data
	cargo run -p importer -- validate-content --data-dir data
	npm --prefix web test -- --run

# Validate the committed catalog JSON and cached images.
validate-catalog:
	cargo run -p importer -- validate --data-dir data

# Validate the committed content data pack against the catalog.
validate-content:
	cargo run -p importer -- validate-content --data-dir data

# Regenerate the deterministic content data pack (validates before writing).
gen-content:
	cargo run -p importer -- gen-content --data-dir data

# Format check, clippy with warnings as errors, frontend typecheck + lint.
lint:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	npm --prefix web run typecheck
	npm --prefix web run lint

# Release build of everything (containers use the same Dockerfiles).
build:
	cargo build --release --workspace
	npm --prefix web run build

# Full stack via compose: api + db + web, web published on localhost:8080.
up:
	docker compose up -d --build

down:
	docker compose down

logs:
	docker compose logs -f
