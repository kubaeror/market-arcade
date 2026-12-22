# VAULT730 devcontainer

Ubuntu 24.04 devcontainer with the toolchain pinned to match CI (Rust
1.98.1, Node 26.13.1) and the Dockerfiles' major lines. It is for local
development only; no secrets are baked in.

## Included

- Rust **1.98.1** (`rustc`/`cargo`, matches CI `toolchain: 1.98.1`);
  `Dockerfile` build stage pins `rust:1.98.1-slim` by digest and the API
  runtime pins `debian:trixie-slim` (matching the Debian 13 build stage);
  workspace `rust-version = 1.98`)
- Node **26.13.1** + npm (pinned in devcontainer; CI uses `node-version: 26`
  and `web/Dockerfile` uses `node:26-alpine`)
- Docker-in-Docker feature with Docker Compose v2+ (nested Docker daemon)
- `git`, `gh`, `curl`, `jq`, `psql` (postgresql-client)
- Web dependencies installed by `.devcontainer/post-create.sh` (`npm --prefix
  web ci`); the script verifies Rust/Node, the Docker CLI/Compose plugin and
  the nested daemon (`docker info`, up to 30 s) before finishing

Reproducibility: the base image is pinned by digest
(`mcr.microsoft.com/devcontainers/base:ubuntu-24.04@sha256:d94c97dd…`) and
features are pinned to exact versions (`rust:1.6.1`, `node:2.1.2`,
`docker-in-docker:4.1.4`, `github-cli:1.1.3`). Remaining moving parts are the
Docker/Moby and Compose versions installed by the Docker-in-Docker feature's
defaults and Ubuntu apt package patch versions (`jq`, `postgresql-client`,
`git`, `curl`) resolved at build time.

Forwarded ports:

| Port | Service |
| --- | --- |
| `8080` | Compose stack web + API proxy (`make dev-up`) or host API (`make dev-api`) |
| `5173` | Vite dev server (`make dev-web`) |
| `5432` | PostgreSQL on loopback (`make dev-db` / compose `db`) |

## Usage

Open the workspace in VS Code Dev Containers (or `devcontainer up
--workspace-folder .`), wait for `postCreateCommand`, then:

```sh
make dev-up     # db + api + web; waits for health and seeds a demo profile
```

Open the forwarded `http://localhost:8080` URL and pick the seeded profile
(`Demo Trader`, no password). See
[`docs/DEVELOPMENT.md`](../docs/DEVELOPMENT.md) for flags, URLs, local dev
secrets/operator key handling, reset/teardown and tests.

Optional Playwright browser (not installed by `postCreateCommand`):

```sh
cd web && npx playwright install --with-deps chromium
```

## Host Docker socket vs Docker-in-Docker

The default configuration uses the **Docker-in-Docker** feature: the
devcontainer runs its own Docker daemon inside a privileged/nested-capable
container. Compose runs inside the same container as the workspace, so the
local-dev bind mount `./data:/data:ro` resolves correctly, and `make dev-up`
works out of the box.

Caveats:

- The devcontainer must be allowed to run privileged / nested containers
  (Docker-in-Docker, or a VM-backed container runtime). On hosts that forbid
  this, use the host toolchain workflow in `docs/DEVELOPMENT.md`.
- Docker images, containers and named volumes (including the local
  `vault730_pgdata` dev volume) live inside the devcontainer and are lost when
  the container is rebuilt. That is intentional for disposable local data; do
  not store anything valuable there.
- Compose starts its own Rust/web/Postgres images inside the nested daemon;
  the first `make dev-up` build takes several minutes.

**Alternative — host Docker socket** (not the default): replace the
`docker-in-docker` feature with a host socket mount / `docker-outside-of-docker`
feature so the container talks to the host Docker daemon. Caveats:

- The host daemon is shared (and root-equivalent) with every process in the
  container; only use it on a trusted machine.
- Compose bind mounts are resolved by the **host** daemon, not inside the
  devcontainer. The workspace path inside the container usually does not exist
  on the host, so `./data:/data:ro` in `compose.yaml` can point at an empty or
  unintended host directory. Use a host path-style workspace mount or avoid
  compose bind mounts in that setup; the default Docker-in-Docker feature
  avoids this mismatch.
- Local dev containers/volumes created through the host socket persist on the
  host; clean them with `make dev-down` (and explicitly `--volumes` only if
  you want to delete the local `pgdata` volume).
