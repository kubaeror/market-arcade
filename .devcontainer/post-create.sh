#!/usr/bin/env bash
# VAULT730 devcontainer post-create: install missing CLI tools, verify the
# pinned Rust/Node/Docker toolchain and install web dependencies.
# Runs as the container user (vscode, passwordless sudo) on Ubuntu 24.04.
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

log() {
  echo "==> $*"
}

fail() {
  echo "post-create: $*" >&2
  exit 1
}

packages=()
command -v curl >/dev/null 2>&1 || packages+=(curl)
command -v git >/dev/null 2>&1 || packages+=(git)
command -v jq >/dev/null 2>&1 || packages+=(jq)
command -v psql >/dev/null 2>&1 || packages+=(postgresql-client)

if ((${#packages[@]} > 0)); then
  if [[ "${EUID}" -eq 0 ]]; then
    sudo_cmd=()
  elif command -v sudo >/dev/null 2>&1; then
    sudo_cmd=(sudo -n)
  else
    fail "missing ${packages[*]} and sudo is unavailable"
  fi
  log "Installing ${packages[*]}"
  "${sudo_cmd[@]}" apt-get update
  "${sudo_cmd[@]}" env DEBIAN_FRONTEND=noninteractive \
    apt-get install -y --no-install-recommends "${packages[@]}"
  "${sudo_cmd[@]}" rm -rf /var/lib/apt/lists/*
fi

log "Verifying toolchain"
command -v rustc >/dev/null 2>&1 || fail "rustc is missing (expected Rust 1.98.1)"
command -v cargo >/dev/null 2>&1 || fail "cargo is missing (expected Rust 1.98.1)"
rust_version="$(rustc --version)"
[[ "${rust_version}" == "rustc 1.98.1 "* ]] || fail "Rust 1.98.1 is required (matches CI/devcontainer pin), got: ${rust_version}"

command -v node >/dev/null 2>&1 || fail "node is missing (expected Node 26.13.1)"
node_version="$(node --version)"
[[ "${node_version}" == "v26.13.1" ]] || fail "Node 26.13.1 is required (pinned in devcontainer), got: ${node_version}"
command -v npm >/dev/null 2>&1 || fail "npm is missing"
command -v docker >/dev/null 2>&1 || fail "docker CLI is missing"
docker compose version >/dev/null 2>&1 || fail "docker compose plugin is missing"
command -v gh >/dev/null 2>&1 || fail "gh CLI is missing"
command -v curl >/dev/null 2>&1 || fail "curl is missing"
command -v jq >/dev/null 2>&1 || fail "jq is missing"
command -v psql >/dev/null 2>&1 || fail "psql (postgresql-client) is missing"

log "Verifying Docker daemon (Docker-in-Docker)"
docker_ready=0
docker_deadline=$((SECONDS + 30))
while ((SECONDS < docker_deadline)); do
  if docker info >/dev/null 2>&1; then
    docker_ready=1
    break
  fi
  sleep 1
done
if [[ "${docker_ready}" != 1 ]]; then
  fail "docker info failed: Docker-in-Docker daemon is not reachable (requires a privileged/nested-capable host; see .devcontainer/README.md)"
fi

log "rustc: ${rust_version}"
log "node: ${node_version}, npm: $(npm --version)"
log "docker: $(docker --version), compose: $(docker compose version)"

[[ -f web/package-lock.json ]] || fail "web/package-lock.json is missing"
log "Installing web dependencies (npm ci)"
npm --prefix web ci --no-audit --no-fund

log "Devcontainer ready. Start the stack with: make dev-up"
