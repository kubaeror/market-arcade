#!/usr/bin/env bash
# Starts the dedicated deterministic E2E API server (in-memory store, fixed
# seed, non-production TEST_HELPERS=1 routes). Never use these settings in
# production. Playwright starts and stops this process per run.
#
# `env -i` below is an explicit allowlist: ambient shell/compose variables such
# as DATABASE_URL are intentionally dropped so the E2E API can never connect to
# a PostgreSQL database or mutate a real snapshot.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
cargo build -p server --features test-helpers >/dev/null 2>&1 || cargo build -p server --features test-helpers
exec env -i \
  PATH="${PATH:-/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin}" \
  HOME="${HOME:-/tmp}" \
  DATA_DIR="$ROOT/data" \
  ALLOW_MEMORY_STORE=1 \
  TEST_HELPERS=1 \
  WORLD_SEED=730 \
  OPERATOR_KEY="${E2E_OPERATOR_KEY:-e2e-operator-key}" \
  SESSION_SECRET="${E2E_SESSION_SECRET:-e2e-session-secret-change-me-32-bytes-min}" \
  RATE_LIMIT_MUTATIONS_PER_MINUTE=100000 \
  RATE_LIMIT_READS_PER_MINUTE=1000000 \
  OPERATOR_AUTH_MAX_FAILURES=1000 \
  OPERATOR_AUTH_GLOBAL_MAX_FAILURES=10000 \
  RUST_LOG=warn \
  PORT="${E2E_API_PORT:-8080}" \
  "$ROOT/target/debug/vault730-server" serve
