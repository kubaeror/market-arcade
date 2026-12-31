#!/usr/bin/env bash
# Exit 0 iff crates/server/Cargo.toml declares a `test-helpers` feature.
# The feature is added by the backend runtime/snapshot-codec work; on the
# current 5-crate baseline server tests must run without `--features test-helpers`.
# Optional first argument overrides the manifest path (for tests).
set -euo pipefail

manifest="${1:-crates/server/Cargo.toml}"
if [ ! -f "$manifest" ]; then
  echo "server-has-test-helpers: manifest not found: $manifest" >&2
  exit 2
fi

awk '
  /^[[:space:]]*\[/ {
    in_features = ($0 ~ /^[[:space:]]*\[features\][[:space:]]*$/)
    next
  }
  in_features && /^[[:space:]]*("test-helpers"|test-helpers)[[:space:]]*=/ {
    found = 1
  }
  END { exit(found ? 0 : 1) }
' "$manifest"
