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
cargo build -p server >/dev/null 2>&1 || cargo build -p server
exec env -i \
  PATH="${PATH:-/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin}" \
  HOME="${HOME:-/tmp}" \
  DATA_DIR="$ROOT/data" \
  ALLOW_MEMORY_STORE=1 \
  TEST_HELPERS=1 \
  WORLD_SEED=730 \
  OPERATOR_KEY="${E2E_OPERATOR_KEY:-e2e-operator-key}" \
  SESSION_SECRET="${E2E_SESSION_SECRET:-e2e-session-secret}" \
  RUST_LOG=warn \
  PORT="${E2E_API_PORT:-8080}" \
  "$ROOT/target/debug/vault730-server" serve
