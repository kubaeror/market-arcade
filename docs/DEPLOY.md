# VAULT730 Deployment & Operations (Coolify)

This document is the operator runbook for the production instance at
`http://market.local` on the existing single-server Coolify host
(Coolify 4.7.x, Docker Compose v5.x, Traefik 3.8.x). The production resource
uses [`compose.coolify.yaml`](../compose.coolify.yaml) from this repository.

> Related docs: [`README.md`](../README.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) ·
> [`docs/API.md`](API.md) · [`docs/BALANCE.md`](BALANCE.md) ·
> [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md) ·
> [`docs/DEPENDENCIES.md`](DEPENDENCIES.md)

## Production topology — split Coolify services (2026-12-22)

Production runs as **three independent Coolify resources** in project `vault730`
(environment `production`, server `localhost`, destination `coolify`):

| Resource | Coolify type | Source / build | Exposure & networking | State |
| --- | --- | --- | --- | --- |
| `vault730-db` | standalone PostgreSQL database | image `postgres:18.7-alpine3.25` | private only; container UUID `dup3hj8fihrygbfdyhyikjzt` is the internal DNS hostname on the `coolify` network | Coolify-managed persistent volume |
| `vault730-api` | standalone application | Git `kubaeror/market-arcade` branch `main`, build pack Dockerfile, `/Dockerfile` | container port `8080`; **no public domain**; custom network alias `api` on the `coolify` network; health check `GET /api/health` | durable world snapshot in `vault730-db`; catalog/content/images baked into image `/data` |
| `vault730-web` | standalone application | Git `kubaeror/market-arcade` branch `main`, build pack Dockerfile, `/web/Dockerfile` | Traefik domain `http://market.local` → container port `80`; joins the `coolify` network so Caddy reaches `api:8080` (override with `API_UPSTREAM` env if needed) | stateless; SPA + Caddy baked into image |

Required `vault730-api` environment variables: `DATABASE_URL` (point at
`postgres://vault:<POSTGRES_PASSWORD>@<vault730-db-uuid>:5432/vault`),
`OPERATOR_KEY`, `SESSION_SECRET`, `DATA_DIR=/data`, `PORT=8080`,
`TEST_HELPERS=0`, `WORLD_SEED` (optional; only for a brand-new empty DB),
`RUST_LOG=info`. `vault730-web` needs no required env; optional
`API_UPSTREAM=api:8080`. The database resource stores `POSTGRES_USER`,
`POSTGRES_PASSWORD`, `POSTGRES_DB` (defaults `vault`/`vault`/`vault`).

Networking notes:

- Standalone Coolify application containers join the server's `coolify`
  Docker network; standalone database containers are reachable there by their
  resource UUID. Setting `API`'s custom network alias to `api` lets the
  unchanged `Caddyfile` proxy `/api/*`, `/api/events`, `/events*` and
  `/images/*` to `api:8080` without exposing the API through Traefik.
- The legacy single-resource Docker Compose production file
  [`compose.coolify.yaml`](../compose.coolify.yaml) (services `web`, `api`,
  `db` in one application) remains supported for local-equivalent single-app
  deployments and as a rollback reference; the standalone split resources are
  the production default after 2026-12-22.
- The 2026-12-22 split started from a fresh `vault730-db` (project not yet in
  real use; no data migration required); the legacy single compose
  application and its volume were retired after the split smoke passed. Keep
  `WORLD_SEED` stable if reproducible initial worlds are desired. Postgres
  data lives on Coolify's database volume; a daily local Coolify backup
  schedule (`0 3 * * *`, 7 backups retained) is configured on `vault730-db` —
  add S3/offsite storage and run restore drills before relying on it for
  disaster recovery.
- Container images can also be built/pushed to GHCR by the repository's
  GitHub Actions image workflow (see `.github/workflows/images.yml`). To
  deploy those images, create/update the Coolify applications with build pack
  Docker Image pointing at the `api`/`web` tags (public packages work without
  registry credentials; private packages need `manage_registry`). The
  existing Dockerfile build pack remains the default until the image workflow
  is merged and published.

## Topology

| Service | Image / build | Exposure | Persistence | Notes |
| --- | --- | --- | --- | --- |
| `web` | `web/Dockerfile` (Node build → Caddy 2 built from source with Go 1.27 on Alpine 3.25) | Traefik `Host(market.local)` → container port `80`; no host port published | none (SPA built into image) | Serves SPA fallback, proxies `/api/*`, `/api/events` (SSE), `/events*`, `/images/*`; adds CSP/security headers and cache headers |
| `api` | `Dockerfile` (Rust 1.98 release build → Debian slim, non-root `vault` uid 10001; build stage runs `vault730-importer validate` and `validate-content` before baking catalog/content/images into `/data`) | none (internal `api:8080` only) | None at runtime for catalog data (immutable copy in image); durable world state lives in `pgdata` | Auto-applies SQLx migrations at startup; validates catalog/content/runtime invariants and snapshot schema/migrations; initializes a new world when the DB is empty; graceful SIGTERM drains the coalesced tick persistence worker, saves the final snapshot and releases the writer lock. Local dev `compose.yaml` still bind-mounts `./data:/data:ro` for live iteration |
| `db` | `db/Dockerfile` (`golang:1.27-alpine` gosu build → `postgres:18-alpine` with upgraded packages and rebuilt `gosu`) | none (no host port in production; only `db:5432` on the internal network) | named volume `pgdata` → `/var/lib/postgresql` | PostgreSQL 18 layout; healthcheck `pg_isready` |

Production hardening in `compose.coolify.yaml`:

- Only `web` has a Traefik route; `api` and `db` have **no** host port
  mappings. `web` only `expose`s port 80 to the Docker/Traefik network.
- `api` joins only the private `internal` network; `db` joins only
  `internal`; `web` joins `internal` + external `coolify` (Traefik) network.
- `TEST_HELPERS` is pinned to `"0"` in the `api` environment; `/api/test/*`
  is a plain `404 not_found` in production.
- Secrets have no defaults (`POSTGRES_PASSWORD`, `DATABASE_URL`,
  `OPERATOR_KEY`, `SESSION_SECRET` use required interpolation), so deploying
  without them fails fast instead of starting with dev defaults.
- `restart: unless-stopped`, healthchecks for `api` (`curl /api/ready`) and
  `web` (`wget /`), `stop_grace_period` 30 s for `api`/`db` (final snapshot
  drain), `security_opt: no-new-privileges:true` on all services, JSON log
  rotation `10m × 3` per container, and resource limits (`api` 2 CPU / 2 GiB,
  `db` 1 CPU / 512 MiB, `web` 0.5 CPU / 128 MiB).
- `db` is built from `db/Dockerfile` instead of pulling `postgres:18-alpine`
  directly: it rebuilds `gosu` with the current Go toolchain
  (`golang:1.27-alpine`) and runs `apk upgrade --no-cache` on the runtime
  image, keeping fixable CVEs out of Coolify's image vulnerability scan gate.
  It remains a drop-in PostgreSQL 18 image (base entrypoint/cmd, Postgres 18
  data layout under `/var/lib/postgresql`).
- `web` is built from source in `web/Dockerfile` too: the Caddy 2.11.9
  binary is compiled with `golang:1.27-alpine` and pinned Go dependencies
  (`klauspost/compress v1.21.0`, `golang.org/x/net v0.65.0`, OpenTelemetry
  `v1.48.0`) on a fresh `alpine:3.25` runtime with `apk upgrade --no-cache`,
  instead of the prebuilt `caddy:2-alpine` image whose bundled Go/stdlib and
  Alpine packages trip Coolify's fixable-CVE scan gate.
- All Dockerfile base images (including the CI PostgreSQL service) are pinned
  by tag plus manifest-list digest, and workflow actions are pinned by commit
  SHA; `.github/dependabot.yml` opens weekly grouped update PRs for Cargo,
  npm, GitHub Actions and Docker bases.
- `Caddyfile` sets CSP (`default-src 'self'`, inline styles allowed for React
  style props, images `self`/`data:`/`blob:`), `X-Content-Type-Options`,
  `X-Frame-Options`, `Referrer-Policy`, `Permissions-Policy`, disables proxy
  buffering on `/api/events` and `/events*` for SSE (`flush_interval -1`),
  caches `/assets/*` immutably while serving `index.html` with `no-cache`,
  and applies edge timeouts (`read_header 10s`, `read_body 30s`, `idle 120s`;
  `write` is left disabled at `0s` so long-lived SSE streams are not cut off)
  plus a 1 MiB `request_body` ceiling. The Caddyfile trusts only the explicit
  `CADDY_TRUSTED_PROXIES` list (loopback-only default; set exact Traefik
  container IP/CIDR(s) in Coolify for the production chain) with
  `trusted_proxies_strict`, and overwrites `X-Forwarded-For` with the resolved
  `{client_ip}` while honoring trusted Traefik `X-Forwarded-Proto`. The API
  applies its own structured 64 KiB JSON limit, read/mutation rate limits,
  30s safe GET/HEAD timeout, operator-auth throttling and SSE subscriber cap
  as defense-in-depth. Caddy/Traefik must not cache `/api/*`: read endpoints
  emit their own revalidation headers (`ETag`, `Cache-Control:
  public/private, no-cache`, `Vary: Cookie`) and 304 handling; SSE streams
  emit `Cache-Control: no-cache` and `id:`/`Last-Event-ID` replay/resync
  frames, so buffering or response caching at the edge would break live
  updates. Keep exactly one `api` replica/writer so world state, ticker, SSE
  sequence ids and replay ring have a single authoritative producer (enforced
  by the PostgreSQL writer advisory lock; see `docs/ARCHITECTURE.md` and
  below).
- `/images/*` is proxied to the API, which streams bounded chunks (≤32 KiB
  per read, capped to `Content-Length`) and sets a quoted `ETag` (length +
  mtime) plus `Cache-Control: public, max-age=86400,
  stale-while-revalidate=604800` (`304 Not Modified` via `If-None-Match`).
  Catalog filenames are not content-hashed, so the API does not mark them
  `immutable`. Caddy's `reverse_proxy` forwards those headers, but its global
  `encode zstd gzip` can compress compressible media such as SVG and may
  alter representation headers/validators; verify/exclude `/images/*` from
  `encode` and align edge cache policy with the API as a follow-up. ETag
  validation is metadata-based (same-length same-mtime replacements can
  collide); production media is baked read-only.

`compose.yaml` remains the **local development** stack (`make up`: publishes
`web` on host port `8080` mapped to container port `80` on all interfaces,
reachable at `http://localhost:8080`, and `db` on loopback `127.0.0.1:5432`
for `make dev-db`/`make dev-api`). Because `web` is bound on all interfaces
in `compose.yaml`, do not deploy that file as-is on Coolify.

## Single-writer enforcement and deployment order

The API enforces **one writer process per PostgreSQL database** at runtime:

- On startup with `DATABASE_URL`, the server acquires a session-level
  PostgreSQL advisory lock with fixed key `VAULT730`
  (`0x5641554C54373330`, i64 `6215342747066774320`) on a dedicated pooled
  connection held for the process lifetime. PostgreSQL advisory locks are
  database-scoped (not schema-scoped), so a separate schema/search_path still
  contends while a separate database is isolated.
- If another API server or CLI reset already holds the lock, startup fails
  fast before migrations/world load with an actionable error starting
  `another vault730-server instance already holds the PostgreSQL writer
  advisory lock (key 6215342747066774320); only one API writer may run per
  database — stop the other server or reset process and retry`. Stop the
  duplicate/old writer; never run overlapping API instances.
- In-memory mode (`ALLOW_MEMORY_STORE=1` without `DATABASE_URL`) has no
  advisory lock and is single-process local dev/E2E only (`/api/ready`
  reports `writer_lock: "not_applicable"`).
- A 5 s keepalive and `/api/ready` verify the held connection and `pg_locks`
  ownership (bounded probe; startup probes before load/both boot saves and
  before serving). Loss is sticky/fail-closed: if the lock connection/session
  is lost, `/api/ready` returns HTTP 503 with `writer_lock: "lost"` and
  `reason: "writer_lock_lost"` (plus `catchup_worker_failed` if a catch-up
  worker exits while its session is stuck), mutating calls return HTTP 503
  `writer_lock_lost`, and tick/idle/catch-up workers stop advancing. Confirm
  no other writer is running, then restart `api`; `/api/health` remains
  liveness-only (HTTP 200 while the process serves). Readiness DB and lock
  probes run concurrently under bounded timeouts (~2 s worst case), below the
  5 s Compose healthcheck timeout. Do not run multiple API replicas or expect
  read-only replicas to be writable (v1 has no leader election/horizontal API
  scale-out).
- **Split Coolify deploy order** (`vault730-db` → migrations → `vault730-api` →
  `vault730-web`):
  1. `vault730-db` is healthy.
  2. Stop the old `api` first (brief downtime in v1), then apply migrations
     with `vault730-server migrate` (SQLx's own migration lock/transaction; it
     does not take the API writer lock) or let the new API startup auto-migrate.
     Online-compatible migrations can technically be applied while the old API
     serves, but stopping first keeps deployment ordering deterministic.
  3. Start/redeploy **exactly one** `vault730-api` instance. No horizontal
     replicas, autoscaling or overlapping old/new API writers: if the new
     process starts while the old one holds the lock it exits with the error
     above. Wait for `/api/ready` with `writer_lock: "ok"` (and `ready: true`)
     before routing traffic.
  4. Start/route `vault730-web` (`api:8080` upstream via Caddy alias).
  The legacy `compose.coolify.yaml` stack follows the same `db` → `api` →
  `web` order and single-writer rule.

## Production environment variables

Set these in Coolify's resource → Environment Variables UI (never commit
values; only `.env.example` is tracked).

| Variable | Required | Example / default | Purpose |
| --- | --- | --- | --- |
| `POSTGRES_PASSWORD` | **yes** (secret) | generated, see below | Postgres `vault` role password; must match `DATABASE_URL` |
| `DATABASE_URL` | **yes** | `postgres://vault:<POSTGRES_PASSWORD>@db:5432/vault` | API connection string inside the compose network (`db:5432`). SQLx/libpq query keys are allowlisted (`sslmode`, `host`/`hostaddr`, `port`, `dbname`, `user`, `password`, `application_name`, `ssl*`, `options`, `options[...]`); unknown query parameters abort startup without reaching SQLx warning logs or echoing values |
| `OPERATOR_KEY` | **yes** (secret) | generated, see below | Bearer token for `/api/operator/*` (Control Room, codes, retire, delete, reset). Min **16 bytes**, ≥6 distinct byte values; use `openssl rand -hex 32` |
| `SESSION_SECRET` | **yes** (secret) | generated, see below | HMAC key for the signed `vault_session` cookie. Min **32 bytes**, ≥6 distinct byte values; use `openssl rand -hex 32` |
| `POSTGRES_USER` | no | `vault` | Postgres role name (change `DATABASE_URL` to match if overridden) |
| `POSTGRES_DB` | no | `vault` | Postgres database name (change `DATABASE_URL` to match if overridden) |
| `WEB_DOMAIN` | no (legacy) | `market.local` | Unused by the compose file with Coolify-managed labels; domain is set via `docker_compose_domains` for `web` (see step 4) |
| `TRAEFIK_ENTRYPOINT` | no (legacy) | `http` | Unused with Coolify-managed labels; Coolify chooses the router entrypoint from the per-service domain URL |
| `COOLIFY_NETWORK` | no | `coolify` | Existing external Docker network shared with Traefik (web attaches to this network; must match the host's Coolify proxy network) |
| `RUST_LOG` | no | `info` | API tracing filter (`info` normally; `debug` for local troubleshooting only — access logs omit query strings, cookies, auth headers, bodies and voucher codes; operator code paths are normalized/redacted and `debug` request spans redact the operator revoke voucher code to `<redacted>` but log URIs, so do not enable `debug` on shared logs). Validated as a tracing env-filter directive at startup |
| `LOG_FORMAT` | no | `human` | API log format: `human` (default) or `json` (newline-delimited structured JSON with request/span fields such as `request_id`, `method`, `path`, `status`, `latency_ms`). Unknown values fall back to `human` |
| `CADDY_TRUSTED_PROXIES` | no | `127.0.0.1/32 ::1` (web service) | Space-separated exact proxy IPs/CIDRs Caddy trusts for `X-Forwarded-*`. Default loopback-only ignores spoofed XFF/XFP from direct private/LAN peers. Behind Traefik set the exact Traefik container IP/CIDR (e.g. `172.18.0.2/32`; multiple values space-separated) so real client IP/Secure TLS detection work; never use broad `private_ranges`/LAN subnet. Without it Traefik headers are ignored (per-client limits see Traefik IP; TLS proto not honored), but spoofing stays blocked |
| `TICK_PERSIST_INTERVAL_MS` | no | `15000` | Coalesced background tick snapshot interval (positive integer ms; invalid/0 fails startup). Bounds tick-only snapshot write cadence; mutations/session commands/catch-up checkpoints and shutdown remain immediately durable. Lower for a smaller tick-only crash window, raise to reduce DB write amplification |
| `STARTUP_CATCHUP_MAX_TICKS` | no | `32` | Maximum restart-recovery catch-up ticks applied synchronously during bootstrap before remaining progress is deferred to the background catch-up worker (unsigned 64-bit integer; empty/unset uses the engine default 32 ticks = 160 game minutes). Deferred progress persists revision-neutrally and resumes across restarts; `0` defers all recovery ticks |
| `WORLD_SEED` | no | unset (random) | Optional u64 seed used only when initializing a brand-new empty world; ignored when a snapshot already exists |
| `SSE_REPLAY_EVENTS` | no | `256` | Bound of the in-memory SSE replay ring for `Last-Event-ID` reconnects (max 4096; `0` disables replay). Bounded memory; a larger ring widens replay catch-up, not durable event storage. Event ids are `<boot-epoch>-<seq>` so stale ids from a prior process always resync |
| `TEST_HELPERS` | **must stay disabled** | `"0"` pinned in compose | Non-production `/api/test/*` helpers; do not override |
| `DATA_DIR` | fixed in compose | `/data` | Catalog/content/images root; in production this is the read-only copy baked into the `api` image by `Dockerfile` (local dev compose bind-mounts `./data:/data:ro`) |
| `PORT` | fixed in compose | `8080` | Internal API listen port; not published. Must be an integer `1..=65535` when set (invalid values abort startup; unset defaults to 8080) |
| `VAULT_ENV` | no | `production` pinned in `compose.coolify.yaml` | `development` (default when unset) or `production`. Production enforces absolute `DATA_DIR`, `DATABASE_URL`, `TEST_HELPERS=0` and `ALLOW_MEMORY_STORE=0`; invalid values abort startup |
| `ALLOW_MEMORY_STORE` | no (production must be `0`) | unset / `0` | Local dev/E2E opt-in for the ephemeral in-memory store when no `DATABASE_URL` is configured; rejected in `VAULT_ENV=production` and never has a cross-process writer guard |
| `TRUST_PROXY_HEADERS` | no | `1` | `1` trusts `X-Forwarded-Proto` and the authoritative rightmost `X-Forwarded-For` from the edge chain (Caddyfile trusts only explicit `CADDY_TRUSTED_PROXIES`, default loopback, with `trusted_proxies_strict`, and overwrites XFF with `{client_ip}`; configure exact Traefik IP/CIDR for real client IP/Secure TLS detection and per-client limits). `0` ignores forwarding headers and uses the real TCP peer (`ConnectInfo`) and request URI scheme. Only enable with an edge proxy that strips/overwrites client-supplied headers; API is internal-only |
| `SESSION_MAX_AGE_HOURS` | no | `168` | Signed `vault_session` cookie maximum lifetime (7 days; 1–8760 hours). Server rejects older/future-skewed `issued_at_ms`; active heartbeat rolls cookies forward after half-life |
| `REQUEST_TIMEOUT_SECS` | no | `30` | Read timeout for read-only `GET`/`HEAD` requests (1–3600s); returns `504 request_timeout`. Exempt: `/api/events` SSE, `GET /api/items/{instance_id}/pedigree` (lazy provenance commit), and all mutating methods (atomic commit safety; mutations rely on DB/store/client timeouts). Mutation request-body reads are bounded by Caddy edge `read_body 30s`, not API timeout |
| `RATE_LIMIT_MUTATIONS_PER_MINUTE` | no | `120` | Per-client `POST`/`PUT`/`PATCH`/`DELETE` budget per 60s window; excess returns `429 rate_limited` + `Retry-After` |
| `RATE_LIMIT_READS_PER_MINUTE` | no | `1200` | Separate per-client `GET`/`HEAD` budget per 60s window (generous; bounds expensive public read loops); excess returns `429 rate_limited` + `Retry-After` |
| `OPERATOR_AUTH_MAX_FAILURES` | no | `10` | Failed operator-auth attempts allowed per client per window; excess returns `429 rate_limited` + `Retry-After`. Valid key is unaffected and resets the client count |
| `OPERATOR_AUTH_GLOBAL_MAX_FAILURES` | no | `50` | Global failed operator-auth budget per window across clients |
| `OPERATOR_AUTH_WINDOW_SECS` | no | `300` | Window for operator-auth failure budgets (1–86400s) |
| `SSE_MAX_SUBSCRIBERS` | no | `64` | Maximum concurrent `/api/events` SSE streams; excess returns `503 sse_unavailable` JSON. Permits release on disconnect/drop |

`make`-only local variables (`DB_PORT`, dev defaults `OPERATOR_KEY=dev-…`,
`SESSION_SECRET=dev-…`) do not apply to the production compose file.

`TICK_PERSIST_INTERVAL_MS` and `STARTUP_CATCHUP_MAX_TICKS` are passed through
both `compose.yaml` and `compose.coolify.yaml` on the `api` service. Tick-only
state can lag up to
this interval on a hard crash; committed mutations, session ends, catch-up
checkpoints and graceful shutdown persist immediately. Failed coalesced tick
saves mark `/api/ready` persistence failed and retry with bounded exponential
backoff (the first retry waits one configured cadence — 15 s by default — then
doubles up to 30 s) while readiness stays degraded until a save succeeds;
warnings log once per failure streak, then at debug.
Persistence counters are available on server state for logs/health and the
`/api/metrics` hook.

### Generating secrets

Run locally or on the Coolify host; copy values straight into Coolify and do
not paste them into shell history/commits/chat logs.

```sh
# Hex output avoids URL-encoding issues in DATABASE_URL (48 hex chars).
openssl rand -hex 24        # POSTGRES_PASSWORD
openssl rand -hex 32        # SESSION_SECRET
openssl rand -hex 32        # OPERATOR_KEY
```

Minimum secret strength is validated at startup: `SESSION_SECRET` needs at
least 32 bytes and `OPERATOR_KEY` at least 16 bytes, each with at least 6
distinct byte values (no value is ever logged). The generated 48/64-character
hex values above satisfy this comfortably. Then set:

```text
POSTGRES_PASSWORD=<hex from first command>
DATABASE_URL=postgres://vault:<same hex password>@db:5432/vault
SESSION_SECRET=<hex from second command>
OPERATOR_KEY=<hex from third command>
VAULT_ENV=production
RUST_LOG=info
```

`DATA_DIR` is fixed to `/data` (absolute) by `compose.coolify.yaml`;
`DATABASE_URL` is syntax-checked (postgres scheme, SQLx-supported host/socket
and query forms, allowlisted query keys) at startup without echoing
credentials or passing unknown query keys/values to SQLx logging. `RUST_LOG` is validated as a tracing filter (invalid
values abort startup; default `info`).

Then configure the per-service domain in Coolify (step 4): service `web` →
`http://market.local`.

If you choose a password with special characters (`@`, `/`, `:`, `#`, `%`,
etc.), percent-encode it inside `DATABASE_URL` or use a hex password as above.

## Coolify deployment runbook

1. **Repository/branch:** controller pushes `feat/v1` to
   `github.com/kubaeror/market-arcade` (and fast-forwards `main` after the
   final review). The deployment source is that repo/branch, commit recorded
   by Coolify.
2. **Create the resource:** in Coolify open the existing project/environment
   (create a `VAULT730` project if the owner prefers separation) → **Add New
   Resource** → **Docker Compose** from Git repository → select
   `kubaeror/market-arcade` and the branch → set **Compose file** to
   `compose.coolify.yaml` (base directory `/`). Build pack is Docker Compose;
   the three Dockerfiles (`Dockerfile`, `db/Dockerfile`, `web/Dockerfile`) are
   referenced by the compose file and are built with the repository checkout
   as build context (use the Git-based resource, not a paste-only raw compose,
   so those files, `Caddyfile` and `data/` are present).
3. **Environment variables:** add the keys from the table above in the
   Environment Variables tab (secrets as secret/runtime values; no build-time
   args are required). Explicitly leave `TEST_HELPERS` unset (compose pins it
   to `0`), and do not set dev defaults.
4. **Domain routing (Coolify-managed Traefik labels):**
   `compose.coolify.yaml` attaches `web` to the external
   `${COOLIFY_NETWORK:-coolify}` network and deliberately carries **no custom
   `traefik.*` labels**. For Docker Compose applications, Coolify injects the
   Traefik labels from the application's `docker_compose_domains`, mapping
   service `web` to `http://market.local`. After the compose file has been
   parsed by a first deployment (Coolify requires `docker_compose_raw` to
   exist before domains can be set), configure it via the UI or API:

   - **UI:** application → **General/Domains** (per-service domains for
     Compose) → service `web` → `http://market.local` → Save, then redeploy.
   - **API (used for this deployment):**

     ```sh
     curl -fsS -X PATCH "$COOLIFY_URL/api/v1/applications/$APP_UUID" \
       -H "Authorization: Bearer $COOLIFY_API_TOKEN" \
       -H "Content-Type: application/json" \
       -d '{"docker_compose_domains":[{"name":"web","domain":"http://market.local"}]}'
     ```

     The GET response shows `docker_compose_domains` as
     `{"web":{"domain":"http:\/\/market.local"}}`. Re-deploy after changing it
     so Coolify recreates the `web` container with the generated labels.
   - Coolify's Traefik normally exposes entrypoints `http` and `https` and
     joins the external `coolify` network. If the host uses a different
     external Traefik network, set `COOLIFY_NETWORK=<that-network>` in Coolify
     (the compose network name follows it). Old `WEB_DOMAIN` /
     `TRAEFIK_ENTRYPOINT` variables are unnecessary with managed labels.
   - `market.local` uses plain HTTP on the LAN because a public CA cannot
     issue a certificate for `.local`; if the owner wants TLS on an internal
     name, terminate TLS at Traefik/Coolify with an internal/self-signed
     certificate and adjust the per-service domain/middleware accordingly.
   - Read-only host checks if routing misbehaves: `docker network ls | grep -i
     coolify`, `docker ps --format '{{.Names}}\t{{.Image}}' | grep -i
     traefik`, `docker inspect <web-container>` (Traefik labels generated by
     Coolify), and `docker inspect <traefik-container> --format '{{json
     .NetworkSettings.Networks}}'`.
5. **Volumes:** `pgdata` is created as a named Docker volume and mounted at
   `/var/lib/postgresql` (Postgres 18 image layout; `db/Dockerfile` keeps the
   base image's entrypoint, cmd and data layout). Catalog/content/images
   are baked read-only into the `api` image at `/data` by `Dockerfile` (no
   host bind mount in `compose.coolify.yaml`, avoiding Coolify helper
   artifact-path mount issues); rebuild/redeploy the `api` image to refresh
   catalog or content data. Local dev `compose.yaml` still bind-mounts
   `./data:/data:ro`. Do not change the Postgres mount target after the first
   deploy.
6. **Deploy:** start the deployment and watch build logs (first Rust release
   build takes several minutes). Compose starts `db` → `api` (migrations +
   new world initialization or snapshot load) → `web`. On an empty database
   the API initializes a fresh world using `WORLD_SEED` or a random seed.
7. **Network check:** verify only Traefik publishes public ports (80/443)
   and `web` has no host port mapping:

   ```sh
   ss -ltnp | grep -E ':(80|443|8080|5432)\b' || true
   docker ps --format 'table {{.Names}}\t{{.Ports}}' | grep -E 'vault|postgres|caddy' || true
   ```

   `api` should show no host port; `db` no host port; `web` only an internal
   `80/tcp` exposure (Coolify's Traefik container owns host 80/443).

## Host mapping for `market.local`

`.local` is not a public DNS name (and may be handled by mDNS on some
networks). Map it to the Coolify host on any machine used for verification or
browsing:

```sh
# On the Coolify host itself (verification):
echo "127.0.0.1 market.local" | sudo tee -a /etc/hosts

# On the owner's workstation (replace with the Coolify host LAN IP):
echo "<coolify-host-ip> market.local" | sudo tee -a /etc/hosts
```

Without editing hosts files, verify with a Host header or curl `--resolve`
against Traefik's HTTP port:

```sh
curl -fsS -H 'Host: market.local' http://127.0.0.1/api/health
curl -fsS --resolve market.local:80:127.0.0.1 http://market.local/api/health
# From another machine, replace 127.0.0.1 with the Coolify host IP.
```

## Post-deploy verification

1. **Health and data:**

   ```sh
   curl -fsS http://market.local/api/health | jq .
   curl -fsS http://market.local/api/ready | jq .
   ```

   Expect `"status": "ok"`, `"database": "ok"`, `catalog_counts.base_items`
   17969, `skus` 38330, `containers` 473, and `content_counts.quests` 271. On `/api/ready` expect
   `"ready": true`, `"persistence": "ok"` and `"writer_lock": "ok"` for
   PostgreSQL (`"not_applicable"` in explicit memory mode). If `database` is
   `"unavailable"`, check `db` health/logs and `DATABASE_URL` /
   `POSTGRES_PASSWORD` consistency.

2. **Automated smoke (recommended):** from a checkout of this repo on a
   machine that can reach the target:

   ```sh
   OPERATOR_KEY='<operator key from Coolify>' \
   BASE_URL=http://market.local \
   scripts/post-deploy-smoke.sh
   ```

   The script requires `bash`, `curl`, `jq`; it never prints secrets and
   passes the operator key to curl via a `0600` temp header file. It checks:

   - `/api/health` status/database and exact release catalog counts
     (17,969 base items / 38,330 SKUs / 473 containers);
   - `/api/bootstrap` difficulties and categories;
   - SPA root + `/market` fallback HTML and CSP/security headers;
   - catalog listing (with display name distinct from raw SKU), a real catalog
     image (`Content-Type: image/*`), and `404` for an unknown image;
   - release population/agent directory (`/api/agents` total ≥ 1,000) and
     account-backed executable sample book depth (bids/asks + market-maker
     quantity) on the top Market SKU;
   - `/api/test/status` returns `404 not_found` (TEST_HELPERS disabled);
   - operator auth + `/api/operator/economy/metrics` invariant check
     (conservation_ok, ≥ 1,000 active agents, executable SKUs > 0, 250 ms tick
     deadline, numeric volatility sample), no active session, disposable
     `Smoke-*` profile creation, session select (waiting for deferred catch-up
     if needed), operator voucher create + redeem with exact recipient market
     balance delta (+500 cents), Market limit buy order + cancel, VAULT730
     sticker purchase, session leave, operator retire cleanup and explicit
     purge of the disposable smoke profile.

   Options: `SMOKE_READ_ONLY=1` runs only read-only checks (no operator key
   needed, no mutations); `SMOKE_HOST=market.local` sends a `Host` header when
   `BASE_URL` points at an IP; `SMOKE_ALLOW_MEMORY_DB=1` for local in-memory
   APIs; `SMOKE_SKIP_SPA=1` for a raw API target.

   ```sh
   # Read-only check against the raw compose stack (no host mapping):
   SMOKE_READ_ONLY=1 BASE_URL=http://localhost:8080 scripts/post-deploy-smoke.sh
   # Full smoke using a Host header:
   SMOKE_HOST=market.local BASE_URL=http://127.0.0.1 \
     OPERATOR_KEY="$OPERATOR_KEY" scripts/post-deploy-smoke.sh
   ```

   The smoke retires and then purges its disposable `Smoke-*` profile (no
   retired smoke profile row remains in world state on success; terminal
   ledger/tape history stays by design); one exhausted voucher code remains in
   world history by design. If another profile has an active session the
   mutating smoke refuses to run (use `SMOKE_READ_ONLY=1` or wait until the
   player leaves).

3. **Manual/browser check:** open `http://market.local` in a browser with the
   hosts entry; confirm the profile picker loads, create a profile, Market
   cards show real images, VAULT730 add-to-cart/checkout works, Control Room
   accepts the operator key (stays in React memory for this tab session by
   default; the explicit "Remember in this tab" checkbox opts into
   `sessionStorage` until the tab closes — never `localStorage` or URLs), and
   no console errors appear. Verify SSE live updates (ticker/status changes)
   with the Network tab or `curl -N http://market.local/api/events`.

4. **Logs:** Coolify Logs for `api`, `db`, `web` show no startup/panic
   errors. API startup logs the data counts and listening address; image
   builds show `cargo build --release` + `npm run build`. Each API request
   emits an `INFO` access line with `request_id`, `method`, normalized
   `path`, `status` and `latency_ms` (see Observability below).

## Observability

### Structured logs, request IDs and redaction

- Set `LOG_FORMAT=json` in Coolify (or `.env` for local compose) for
  newline-delimited JSON logs; the default `human` format is unchanged.
  `RUST_LOG` still controls the filter (`info` recommended).
- Every response includes an `x-request-id` header. A client-supplied value
  is accepted only when it is 1–64 bytes of `[A-Za-z0-9._-]`; missing or
  invalid values are replaced with a generated id. The id is attached to the
  request span (`request_id=...`) and the access log.
- Access logs at `INFO` contain `request_id`, `method`, normalized route
  template (for example `/api/items/{instance_id}/pedigree`,
  `/api/operator/codes/{code}/revoke`), `status` and `latency_ms`. Unmatched
  paths are sanitized/redacted (segments after `codes` become `<redacted>`
  and length is bounded). Query strings, cookies, `Authorization` headers,
  request/response bodies and operator keys are never logged. Voucher codes
  are redacted in both route templates and unmatched code paths.
- `LOG_FORMAT=json` and `human` share the same fields; JSON is useful for
  shipping `api` logs to a collector or alerting on structured fields.

### Metrics endpoint (`GET /api/metrics`)

Public read-only JSON on the private LAN (same exposure model as
`/api/health`), `Content-Type: application/json`, no auth. Counters are
process-local and reset on restart; schema and field semantics are documented
in [`docs/API.md`](API.md#observability). It exposes only bounded counters and
world scalars (revision, `world_time_ms`, ticks, active session/speed/catch-up,
profiles/booms/campaigns/promos/bots counts; persistence timings/counts;
HTTP counters/latency; SSE subscribers/events; client error counters) — never
profile names/ids, cookies or secrets.

```sh
curl -fsS http://market.local/api/metrics | jq .
curl -fsS http://market.local/api/metrics | jq '.persistence, .http, .world'
```

Suggested alert hooks (no bundled alert manager; scrape via
Coolify/curl/log collector or add an external Prometheus-format shim later):

- **Persistence failures:** `persistence.save_failure_total` (or
  `persistence.save_failed`) increases, `persistence.last_save_failure_ms`
  becomes newer than `last_save_success_ms`, or
  `persistence.tick_persist_coalesced` grows while `tick_persist_flushes`
  stalls; API logs also show `persist failed` / 500s.
- **Database/readiness:** `/api/health` reports `database: "unavailable"`;
  alert on `/api/ready` returning `503` (persistence failures, catch-up worker
  failure, writer-lock loss or stopped writer probe) and keep the persistence
  counters above as a complementary signal.
- **Error spikes / latency:** watch deltas of `http.responses_5xx_total`,
  `http.responses_4xx_total`, `http.latency_ms_max` and `http.latency_ms_sum`
  relative to `http.requests_total`.
- **Catch-up stalls:** `world.active_session` true with
  `world.catching_up` true for an extended period, or `world.world_time_ms`
  not advancing while a session is active; check API logs for catch-up
  persist/worker errors.
- **World lock contention:** high `persistence.world_lock_wait_ms_max` /
  `persistence.max_world_lock_wait_ms` (persistence wait for the world lock)
  alongside rising latency.
- **SSE/client health:** unexpected drop in `sse.subscribers`, rising
  `sse.resyncs_total` (slow clients/evictions/restarts), unexpected
  `sse.replayed_events_total` growth, `sse.events_broadcast_total` stagnation
  with active sessions, or jumps in `client_errors.accepted_total` /
  `client_errors.rate_limited_total`.

### Client error reporting

The web `ErrorBoundary` posts sanitized reports to `POST /api/client-errors`
(public, 16 KiB body limit, 10 accepted reports per 60 s window per process,
`204 No Content` on success, `429 rate_limited` past the limit). Only the
truncated message/stack/component stack and a query/fragment-free path are
sent with `credentials: "omit"` — no cookies, storage, operator keys or
headers. The server strips control characters, truncates fields, redacts code
segments and logs at `WARN` with the request id; nothing is stored or echoed.
The endpoint is configurable at Vite build time with
`VITE_CLIENT_ERROR_ENDPOINT` (default `/api/client-errors`; `off` disables
client reporting).

### Privacy and exposure

- Private LAN deployment remains mandatory (see Security notes); both
  `/api/metrics` and `/api/client-errors` are public read/write diagnostics
  with no profile data. Redaction is enforced by tests (no secret strings,
  cookies, operator keys or voucher/code paths in logs).
- Metrics read `AppState::persistence_metrics()` (the shared coalescing and
  readiness persistence counters) plus the SSE hub stats; `/api/ready` remains
  the readiness contract and is not duplicated by `/api/metrics`.

## Operator tasks

### Operator key

The key is generated once with `openssl rand -hex 32` and stored only in
Coolify env (`OPERATOR_KEY`) and the owner's password manager. Rotate by
changing the Coolify value and redeploying/restarting `api`; clients using the
old key get `403 forbidden`. The Control Room UI keeps the entered key in
React memory for the current tab session by default; checking **Remember in
this tab** explicitly persists it in `sessionStorage` (cleared when the tab
closes). It is never embedded in the frontend bundle, URLs, logs or
`localStorage`. Repeated failed attempts are throttled with `429` +
`Retry-After` (per-client and global budgets, default 10/50 per 5 minutes);
credentials are never logged.
Example authenticated request:

```sh
curl -fsS http://market.local/api/operator/world \
  -H "Authorization: Bearer $OPERATOR_KEY" | jq .
```

### Permanently delete a trader (retire + purge, preserve public history)

Use the Control Room → **Profiles & delete** → **Delete** action (typed profile
name confirmation) or the operator API. Unlike **Retire** (soft delete, keeps
the profile row until retention purge), Delete runs retire cleanup and permanent
purge atomically in one request: ends any active session, cancels/refunds open
orders/offers/ads/lots/quiet/credit/predictions, removes inventory and private
profile state, and preserves terminal public history (Global Tape, ledger
records, Wanted fills, Lot records/bid/settlement history, prediction tape).
The display name becomes reusable and the profile leaves the picker/rankings.

```sh
# Confirm the exact profile display name (trimmed, case-sensitive).
curl -fsS -X POST "http://market.local/api/operator/profiles/p_0001/delete" \
  -H "Authorization: Bearer $OPERATOR_KEY" \
  -H 'Content-Type: application/json' \
  -d '{"confirm_name":"Alice"}' | jq .
```

- `400 profile_confirmation_mismatch`: `confirm_name` does not match the
  profile name; nothing changed.
- `404 profile_not_found`: unknown or already-deleted profile (repeat delete
  is not success; use `GET /api/operator/profiles` to verify).
- `409 profile_delete_blocked` with `blockers`: open references remain after
  cleanup (for example inconsistent legacy state with an active session on a
  retired profile); nothing changed. Retry after resolving the blocker.
- Already-retired profiles can be deleted directly; batch
  `POST /api/operator/profiles/purge` remains available for retention/smoke
  cleanup and applies the same history-preservation policy.
- Back up first (`pg_dump`, see Backups) if the world snapshot may be needed;
  permanent delete is irreversible.

### Reset world

Preferred (in-process, safe while `api` is running; broadcasts `session`
event with `reason: "world_reset"`, discards active session, wipes profiles,
codes, ledger and snapshot; optionally deterministic `seed`):

```sh
curl -fsS -X POST http://market.local/api/operator/world/reset \
  -H "Authorization: Bearer $OPERATOR_KEY" \
  -H 'Content-Type: application/json' \
  -d '{"confirm":"RESET","seed":730}' | jq .
```

Back up first (`pg_dump`, below) if the previous world may ever be needed.
CLI alternative for a stopped stack: `reset` now acquires the same exclusive
PostgreSQL writer advisory lock before migrations and atomically replaces the
stored snapshot (`WorldStore::replace`, no clear-then-save window), releasing
the lock on success and on failure. While a live `api` still holds the lock,
reset fails clearly with the held-lock error and leaves the stored snapshot
untouched; after `api` stops it replaces the snapshot and releases the lock.
Keeping the stop/reset/start sequence below is still recommended:

```sh
docker compose -f compose.coolify.yaml stop api
docker compose -f compose.coolify.yaml run --rm --no-deps api \
  reset --confirm RESET --seed 730 --data-dir /data
docker compose -f compose.coolify.yaml up -d api
```

(Inside a Coolify-managed project, locate containers via Coolify UI or
`docker ps` and use the same `reset --confirm RESET` command against the
`api` image after stopping the running `api` container.)

#### Economy-depth release reset/wipe checklist (seed 730, 1,000 agents)

1. Record the current revision and optional `pg_dump` backup (see Backups);
   the full reset/wipe is destructive and irreversible.
2. Stop the old `api` container/resource before starting the new image when
   the release changes schema/runtime state: only one API writer may hold the
   PostgreSQL advisory lock (key `6215342747066774320`). The new API fails
   closed with the held-lock error if the old container is still running.
3. Deploy the new API (and web if changed) from the release commit; wait for
   `/api/ready` (`ready=true`, `writer_lock=ok`, `persistence=ok`).
4. Reset to the release world: `POST /api/operator/world/reset` with
   `{"confirm":"RESET","seed":730}` (or the stopped-CLI sequence above).
   This wipes profiles/codes/ledger/journal state and seeds catalog/content
   seed 730; the committed generated `data/content/config.json` enables the
   1,000-agent population (`simulation.population.enabled=true`).
5. Verify with `scripts/post-deploy-smoke.sh` (operator key required for the
   full run) and `GET /api/operator/economy/metrics`: active agents ≥ 1,000,
   conservation residual zero, executable market depth present, catalog
   counts 17,969/38,330/473, and healthy runtime deadlines/persistence.
6. Clean up temporary build/backup artifacts after verification; keep the
   release Cargo target directory within the 250 GB budget documented in
   [`docs/TESTING.md`](TESTING.md) and report cleanup sizes.

## Backups

The canonical verified backup/restore tooling and runbook are
[`docs/BACKUP.md`](BACKUP.md) and `scripts/backup-db.sh` /
`scripts/restore-db.sh` (checksums, `pg_restore --list` verification,
retention, offsite/encrypted hook, restore drills). The manual commands below
remain a fallback.

Only the PostgreSQL database holds mutable world state (single `BYTEA`
compressed snapshot row plus SQLx migrations); the catalog/content/images are
committed under `data/` and mounted read-only, so they are reproducible from
git. Secrets live in Coolify env and are not in the dump. Snapshot sizes are
codec- and state-dependent: the compact `V730SNAP` zstd envelope (`state
BYTEA`) is the stored representation; full-catalog release harness worlds
measured ~39.0 MB logical JSON / ~3.24 MB compressed in T58 and the
production seed-730 checkpoint measured ~6.7 MB serialized / ~0.66 MB stored
(see [`docs/BALANCE.md`](BALANCE.md)), so full `pg_dump` backups remain cheap.

1. Find the runtime `db` container name (Coolify resource → db container, or
   `docker ps --format '{{.Names}}\t{{.Label "com.docker.compose.service"}}'`):

   ```sh
   umask 077
   export DB_CONTAINER=<coolify-vault730-db-container-name>
   export BACKUP_DIR=/var/backups/vault730   # host path outside the repo
   mkdir -p "$BACKUP_DIR"
   chmod 700 "$BACKUP_DIR"
   ```

2. Dump in compressed custom format (uses the in-container `POSTGRES_USER` /
   `POSTGRES_DB` env, so no credentials appear in the command):

   ```sh
   docker exec "$DB_CONTAINER" sh -c \
     'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Fc' \
     > "$BACKUP_DIR/vault730-$(date +%F-%H%M).dump"
   test -s "$BACKUP_DIR/vault730-$(date +%F-%H%M).dump"
   ```

   Schedule this nightly (Coolify Scheduled Task or host cron, e.g. `15 3 * *
   *`), retain several daily/weekly copies, restrict permissions (`chmod
   600`), and copy off-host. Example retention check: keep files newer than
   7 days, or implement 7 daily / 4 weekly rotation explicitly; verify a
   restore periodically from a copy, not only that the file exists.

3. To back up catalog overrides in addition (only if you change `./data`):
   `tar czf vault730-data-$(date +%F).tgz data/`.

## Restore

Use a dump compatible with the release you are running (schema changes are
forward-only; restore a pre-upgrade dump before rolling back to an older
image). Prefer `scripts/restore-db.sh` as documented in
[`docs/BACKUP.md`](BACKUP.md) for checksum/archive verification and safety
guards.

1. Stop the API so no writes can race the restore (Coolify stop `api`, or
   `docker stop <api-container>`; `web` may remain up briefly returning 502).
2. Recreate the database and load the dump:

   ```sh
   export DB_CONTAINER=<coolify-vault730-db-container-name>
   export DUMP=/var/backups/vault730/vault730-2026-12-21-0315.dump
   test -s "$DUMP"

   docker exec "$DB_CONTAINER" sh -c \
     'dropdb -U "$POSTGRES_USER" --force "$POSTGRES_DB" && createdb -U "$POSTGRES_USER" "$POSTGRES_DB"'
   docker exec -i "$DB_CONTAINER" sh -c \
     'pg_restore -U "$POSTGRES_USER" -d "$POSTGRES_DB" --no-owner' < "$DUMP"
   ```

   `dropdb --force` terminates any remaining sessions and removes the old
   snapshot; `createdb` recreates an empty database and `pg_restore` restores
   the SQLx migrations table + `world_state` snapshot row (`BYTEA` envelope as
   of T46; a pre-T46 dump restores JSONB and must be followed by the matching
   older image or the T46 migration wipe/rebuild).
3. Start/redeploy `api` (Coolify restart or start). Startup runs any pending
   migrations, loads the restored snapshot, clears any stale active session,
   catches up offline time at x1, and persists recovery.
4. Verify `/api/health` (`database: "ok"`, counts match), then run the
   read-only full smoke (or full smoke if no player session is active).
   Check API logs for migration/load errors.

## Upgrades and rollback

**Upgrade:**

1. Ensure CI on the branch is green; take a fresh `pg_dump` backup (above).
2. Merge/push the change to the deployment branch (owner/controller manages
   GitHub; branch `main` recommended).
3. In Coolify trigger **Deploy** / **Redeploy** on the compose resource so it
   builds the new `api` and `web` images and recreates containers. The `api`
   image build validates the baked catalog/content pack before publishing the
   image. `pgdata` survives; `api` startup applies pending SQL migrations,
   runs ordered snapshot schema migrations, validates loaded data and hydrates
   older snapshots per subsystem. **T46 full-wipe migration:** SQLx migration
   `0002_world_state_bytes.sql` clears any legacy JSONB `world_state` row,
   drops the JSONB column and recreates it as `BYTEA` for the compressed
   `V730SNAP` envelope; deployments upgrading from the JSONB schema therefore
   start from a fresh world snapshot (approved full-wipe policy) and old JSONB
   rows are not converted. Legacy snapshots without `snapshot_meta` are
   accepted with metadata attached in memory and persisted on the next
   snapshot write (idle clean restarts stay revision-neutral and may log the
   legacy warning again until a write occurs); catalog/content/config
   fingerprint drift is logged as a startup warning while the hydrated world
   is validated against the loaded catalog. Missing/future `schema_version` or
   corrupt data fails startup with a clear error instead of serving a broken
   world. Ensure only one API writer starts at a time (stop the old API before
   starting the replacement if necessary; a new API started while the old one
   holds the writer lock exits fast by design).
4. Watch `api` health, confirm `http://market.local/api/health` reflects the
   new version/counts, run `scripts/post-deploy-smoke.sh` (or read-only if a
   player is active), and check logs for migration/hydration or metadata drift
   warnings. A restart clears the active session and catches up elapsed time
   at x1; confirmed commands are persisted. Snapshot schema/version bump and
   golden-fixture policy is documented in `docs/ARCHITECTURE.md` ("Snapshot
   schema versioning and migrations").

**Rollback:**

1. Prefer Coolify's rollback to the previous deployment/commit (or redeploy
   the previous commit) if the database schema/snapshot is unchanged.
2. If the new release upgraded the snapshot schema (`schema_version`, via an
   explicit migration step in `SNAPSHOT_MIGRATIONS`) or the persisted envelope
   format/SQL column (`BYTEA` migration `0002_world_state_bytes.sql`), the old
   binary will reject newer envelopes/snapshots (for example `unsupported
   snapshot schema version` or malformed envelope). Stop `api`, restore the
   pre-upgrade dump from before the upgrade, then redeploy/start the previous
   image. Preserve the failed deployment's dump for inspection. Metadata
   fingerprint drift alone is warning-only and does not require a dump restore
   during a forward upgrade.
3. Re-run `/api/health` and smoke verification after rollback.

## Prebuilt GHCR images (optional)

The repository's `Container Images` workflow (`.github/workflows/images.yml`)
builds the three Dockerfiles and, on pushes to `main`, `v*` tags and
`workflow_dispatch`, publishes:

- `ghcr.io/<owner>/<repo>-api` (`Dockerfile`)
- `ghcr.io/<owner>/<repo>-web` (`web/Dockerfile`)
- `ghcr.io/<owner>/<repo>-db` (`db/Dockerfile`)

Pull requests are path-aware: only touched images are built by the
read-only `pr-build-api` / `pr-build-web` / `pr-build-db` jobs (no GHCR login
or push, `load: true`, Trivy scan) and aggregated by `Images Gate`; pushes to
`main`, `v*` tags and `workflow_dispatch` run the `publish` job, which builds
and pushes all three images (SBOM + Trivy) with `packages: write` limited to
that job. Tags include `latest`
(default branch), `main`/branch tags on branch pushes, `sha-<short>` and
semver tags from `v*` releases (`workflow_dispatch` on a non-default branch
produces `sha-*`; on the default branch it also updates `latest`). GHCR
packages are private by default: to let Coolify pull them, add registry
credentials for `ghcr.io` in Coolify (a token with `read:packages`) or make the
packages public on a suitably restricted host. For the legacy
`compose.coolify.yaml` deployment, replace each service's `build:` block with
the matching `image:` pinned to a semver or `sha-*` tag (keeping build contexts
as fallback). For the split Coolify resources, switch each standalone
application's build pack to Docker Image instead (see split-deploy docs); this
repository's compose file still builds from source and no Coolify change is
made here. See [`docs/DEPENDENCIES.md`](DEPENDENCIES.md) for the full
action/base-image audit.

Pull requests load each touched image into the runner's Docker daemon and
run a Trivy vulnerability scan that fails on fixable HIGH/CRITICAL findings
(no push). Publish builds attach an SBOM attestation (`sbom: true`) and are
scanned after publication; workflow actions are pinned by commit SHA. The
path-aware `CI` workflow also runs PostgreSQL integration tests
(`persistence/tests/postgres_store.rs`,
`crates/server/tests/postgres_bootstrap.rs` and
`crates/server/tests/postgres_single_writer.rs`) against a Postgres 18
service when `postgres` changes are selected, path-aware `cargo audit` (with
documented ignores for two optional SQLx drivers not enabled in this
workspace) and `npm audit --omit=dev --audit-level=high`; see
[`docs/DEPENDENCIES.md`](DEPENDENCIES.md) for details.

Remaining container hardening is intentionally not applied here and should be
coordinated with the split-deploy topology change: `web` still runs Caddy as
root on port 80, compose services do not yet set `read_only`, `cap_drop: [ALL]`,
`security_opt: [no-new-privileges:true]` or `pids_limit`, and a built-image
smoke test (health/SPA/Caddy headers/media) is not yet part of CI.

## Local production-like check (optional)

To exercise the production compose before Coolify (Docker available):

```sh
# Env file only for local rehearsal; do not commit it.
umask 077
cat > .env <<'EOF'
POSTGRES_PASSWORD=local-rehearsal-pass
DATABASE_URL=postgres://vault:local-rehearsal-pass@db:5432/vault
OPERATOR_KEY=local-rehearsal-operator-key
SESSION_SECRET=local-rehearsal-session-secret-32bytes-min
VAULT_ENV=production
RUST_LOG=info
EOF
docker compose -f compose.coolify.yaml build
# compose.coolify's web uses the external coolify network and no host port.
# For a local rehearsal without Coolify, either create a dummy network:
docker network create coolify 2>/dev/null || true
docker compose -f compose.coolify.yaml up -d
# Smoke through the web container/Caddy over its internal network:
docker compose -f compose.coolify.yaml exec -T web \
  wget -qO- http://127.0.0.1/api/health
# Or run the smoke script from the host by publishing a temporary port, or
# against the local dev stack (`make up`, BASE_URL=http://localhost:8080).
docker compose -f compose.coolify.yaml down
rm -f .env
```

For day-to-day local development use `compose.yaml` (`make up`, web on
`http://localhost:8080`); production hardening/labels live only in
`compose.coolify.yaml`.

## Security notes

- **Private instance:** there are no in-game passwords or accounts; anyone
  who can reach the web origin can create profiles and play. Keep it on a
  trusted LAN/VPN or restrict access at the edge (Coolify/Traefik Basic Auth
  middleware attached to the `vault730-web` router, IP allowlist/firewall,
  or a private tunnel). This is independent of in-game profiles; do not
  expose the host publicly without edge controls and HTTPS.
- **Only web is public:** `api` and `db` have no published ports in
  production; Postgres/pgdata and env secrets stay inside the compose
  project. Do not add `ports:` for `db`/`api` on Coolify.
- **TEST_HELPERS disabled:** `/api/test/*` must remain 404 in production.
  The smoke script asserts this. The compose file pins `TEST_HELPERS: "0"`;
  never set it to `1` on the deployed resource.
- **Secrets hygiene:** `POSTGRES_PASSWORD`, `DATABASE_URL`, `OPERATOR_KEY`,
  `SESSION_SECRET` only in Coolify env / password manager; `.env*` is
  git-ignored except `.env.example`; no secrets are inside Docker images,
  logs or `.dockerignore` build contexts. Operator key is compared in
  constant time and never sent to the browser bundle. Voucher codes are never
  logged at the default `info` level; at `debug` the request trace span
  redacts the code segment in `POST /api/operator/codes/{code}/revoke` to
  `<redacted>`. Backups contain
  profiles/ledger (not env secrets) — store them with `chmod 600` and encrypt
  or restrict host access.
- **Headers/CSP/CORS:** Caddy serves the SPA and API same-origin with CSP and
  security headers; no CORS configuration is required or enabled. The API
  listens on `0.0.0.0:8080` inside the private Docker network only.
- **Trusted proxy/network boundary:** the API container speaks plain HTTP on
  the private `internal` network; TLS is never terminated inside the API
  container. `TRUST_PROXY_HEADERS=1` assumes only the Traefik -> Caddy -> API
  chain is reachable. Caddy trusts **only** the explicit
  `CADDY_TRUSTED_PROXIES` list (`trusted_proxies static ...`); the checked-in
  default is loopback-only (`127.0.0.1/32 ::1`), so direct private/LAN peers
  cannot spoof `X-Forwarded-For`/`X-Forwarded-Proto` (probe: spoofed headers
  ignored, upstream sees real peer + http). For the production chain set
  `CADDY_TRUSTED_PROXIES` in Coolify to the exact Traefik container IP/CIDR(s)
  (space-separated; inspect the Traefik container address/network, e.g.
  `172.18.0.2/32`), **never** a broad private range. With that exact entry
  configured, `trusted_proxies_strict` parses XFF right-to-left (spoofed
  leftmost values and private real clients resolve correctly), trusted
  `X-Forwarded-Proto: https` yields `Secure` cookies, and every
  `reverse_proxy` block overwrites XFF with `{client_ip}`. Without configuring
  it, Traefik headers are ignored safely (no spoofing, but per-client limits
  collapse to Traefik's IP and TLS proto is not honored). The API uses the
  rightmost XFF value when it parses as an IP (or the real TCP peer via
  `ConnectInfo` when headers are absent/invalid or `TRUST_PROXY_HEADERS=0`).
  If the proxy topology changes, update `CADDY_TRUSTED_PROXIES`/overwrites or
  set `TRUST_PROXY_HEADERS=0`.
  Keep the deployment on private LAN/VPN or an edge auth/firewall; Caddy
  timeouts/body limit and the API's rate limits/timeouts/SSE caps are
  defense-in-depth, not public-internet protections.
- **Cookies:** `vault_session` is HttpOnly/SameSite=Lax, HMAC-signed with
  explicit `Max-Age` from `SESSION_MAX_AGE_HOURS` (default 7 days); the server
  rejects expired/future-skewed `issued_at_ms`, heartbeat rolls active
  sessions forward, and `Secure` is set when `X-Forwarded-Proto: https` is
  trusted. Rotate `SESSION_SECRET` (and redeploy `api`) to invalidate all
  cookies; active sessions are re-established through the picker and world
  state is unaffected.
- **Rate limits/timeouts/validation:** JSON request bodies are capped at
  64 KiB in the API (Caddy edge ceiling 1 MiB); read-only `GET`/`HEAD`
  requests time out after `REQUEST_TIMEOUT_SECS` (30s) while SSE, the lazy
  `GET /api/items/{instance_id}/pedigree` commit and mutating methods are
  excluded (mutations remain bounded by DB/store/lock timeouts and atomic
  commit semantics; mutation request-body reads rely on Caddy's `read_body
  30s` edge bound since the API is internal-only); mutating requests are rate-limited per client
  (`RATE_LIMIT_MUTATIONS_PER_MINUTE`, 120/min), reads have a separate generous
  budget (`RATE_LIMIT_READS_PER_MINUTE`, 1200/min; `429` + `Retry-After`);
  operator-auth failures are throttled per client and globally (only the
  first throttled transition warns; subsequent denials log at debug to avoid
  log amplification); and `/api/events` is capped at `SSE_MAX_SUBSCRIBERS`
  (64) concurrent streams with `503` JSON for excess, permits released on
  disconnect/drop. Limit maps are bounded in memory (max 4096 tracked clients
  per limiter) and per-process, assuming the single API writer deployment;
  horizontal API replicas would require shared/edge rate limiting. Remaining
  M-6 limits: no per-profile concurrent-request cap, no max SSE stream
  lifetime (idle clients can hold a slot until disconnect; cap bounds count),
  and reads rely on the generous per-client budget plus Caddy/network edge.
  The API container does not terminate TLS itself (TLS must be terminated at
  Traefik/Caddy with internal certificates for HTTPS; `.local` remains plain
  HTTP on a private LAN/VPN). Engine and DTO validation reject malformed
  ranges, and unique single-world commands serialize behind the world mutex.
  Edge restriction (LAN/VPN/BasicAuth/firewall) remains mandatory for this
  private instance.
- **Logs & SSE:** container logs use JSON-file rotation (10 MB × 3) via
  compose; API `RUST_LOG` never prints secrets, cookies, operator keys or
  voucher code strings (debug request spans redact the operator revoke code
  path). Voucher codes are returned only to the authenticated operator API
  caller/Control Room and redeemer HTTP response, and are never broadcast in
  public SSE events or stored in profile notification/journal text. Public
  `/api/events` notification frames are generic invalidation hints only (no
  private title/message/target/item content); private inbox data is fetched
  through authenticated `/api/me`. Coolify
  build/deploy logs may show env variable names but not values.
- **Shared Coolify host:** resource limits and log rotation in
  `compose.coolify.yaml` keep `api`/`db`/`web` bounded alongside other
  projects; the Rust release build is the most memory-hungry step (build
  happens in Coolify's builder, runtime limits apply to containers).

## Troubleshooting

| Symptom | Checks |
| --- | --- |
| `503` / `502` / `404` from Traefik for `market.local` | Confirm `curl --resolve market.local:80:<ip> http://market.local/api/health` reaches Traefik; check `web` container logs/health. Verify the application's `docker_compose_domains` maps `web` to `http://market.local` (GET `/api/v1/applications/<uuid>`), redeploy after changing it, and inspect `docker inspect <web-container>` for Coolify's generated `traefik.*` labels plus `docker inspect <traefik-container>` networks (`COOLIFY_NETWORK`). |
| API container exits at startup | Logs name the failing variable (e.g. `DATABASE_URL: must be set and non-empty`, `SESSION_SECRET: ...`, `PORT: ...`, `DATA_DIR ...`, or writer-lock errors) without printing secret values. Check `db` is healthy and `DATABASE_URL` password matches `POSTGRES_PASSWORD` (URL-encode special chars or use hex). |
| API container exits at startup: log says `already holds the PostgreSQL writer advisory lock` | Another `api` or `reset` process still writes to the same database. Check Coolify replicas/old API containers and `vault730-server` reset jobs, stop duplicates so exactly one API writer remains, then start/redeploy the API. Never run two API replicas horizontally. |
| `/api/health` shows `database: "unavailable"` or `/api/ready` returns 503 | Check `db` health/logs and volume mount `/var/lib/postgresql`; verify credentials; startup is fail-closed and retries the configured database up to 5 times (0.5s–4s backoff) before aborting rather than falling back to memory. Fix env and restart `api`; `/api/ready` failing while `/api/health` is 200 indicates DB/persistence degradation. |
| `/api/ready` returns 503 with `writer_lock: "lost"` / `reason: "writer_lock_lost"` | The dedicated advisory-lock connection/session was lost (loss is sticky until restart). Mutations return 503 `writer_lock_lost`. Confirm no other writer is running, restart `api`, and wait for `/api/ready` `writer_lock: "ok"`; do not keep serving writes from an unguarded process. |
| `/api/ready` returns 503 with `reason: "catchup_worker_failed"` | The chunked catch-up worker exited while the active session is still marked `catching_up` or restart recovery progress is still pending. Reads still work; restart `api` so startup recovery finishes catch-up from persisted progress before serving writes/readiness. |
| `429 rate_limited` responses | Client exceeded the mutation budget (`RATE_LIMIT_MUTATIONS_PER_MINUTE`, default 120/min), read budget (`RATE_LIMIT_READS_PER_MINUTE`, default 1200/min) or operator-auth failure budget (`OPERATOR_AUTH_*`). Honor `Retry-After`; with `TRUST_PROXY_HEADERS=1` verify `CADDY_TRUSTED_PROXIES` lists the exact Traefik IP/CIDR and XFF overwrite yield real client IPs (or check `ConnectInfo` peer when 0). |
| `503 sse_unavailable` on `/api/events` | Concurrent SSE subscriber cap reached (`SSE_MAX_SUBSCRIBERS`, default 64). Check for leaked/reconnecting browser tabs; raise the cap only after confirming memory/connection headroom. |
| `504 request_timeout` | Read-only `GET`/`HEAD` request exceeded `REQUEST_TIMEOUT_SECS` (default 30s), e.g. slow catch-up or host saturation; SSE, lazy pedigree GET and mutating requests are exempt. Check API logs/readiness and increase only with care. |
| Startup aborts with config error | Check the named env var: `PORT` must be 1–65535; `SESSION_SECRET` ≥32 bytes / `OPERATOR_KEY` ≥16 bytes with ≥6 distinct values; `DATABASE_URL` must be a valid `postgres://` URL with allowlisted query keys; `VAULT_ENV=production` requires absolute `DATA_DIR`, `DATABASE_URL`, `TEST_HELPERS=0`; `RUST_LOG` must be a valid filter. Secret values are never printed. |
| CLI `reset` fails with the held writer advisory lock error | A live `api` still owns the world. Use the in-process operator reset endpoint while it runs, or stop `api` first and rerun CLI `reset`; the refused reset did not modify the stored snapshot. |
| Browser can't resolve `market.local` | Add `/etc/hosts` entry as above; `.local` can collide with mDNS — use `curl --resolve`/Host header for tests or a real DNS name with TLS if exposed beyond LAN. |
| SSE stream buffered/disconnects | Caddyfile has explicit `/api/events` and `/events*` routes with `flush_interval -1`; verify Traefik not buffering (Coolify Traefik default streaming works) and check `web` logs. Ensure the API emits `Content-Type: text/event-stream` / `Cache-Control: no-cache` and no edge cache; reconnect uses `Last-Event-ID` `<boot-epoch>-<seq>` (bounded by `SSE_REPLAY_EVENTS`) and emits `resync_required` on eviction/lag/epoch mismatch (`RUST_LOG=debug` logs emitted resyncs). Keep one `api` process; a restart gets a new boot epoch, so stale ids from the previous process receive `resync_required`. |
| Smoke fails `test helpers disabled` | `TEST_HELPERS` was enabled or a dev build with helpers is deployed; production compose pins `TEST_HELPERS: "0"` — redeploy with the production compose file. |
| Smoke fails `active session` | A profile is currently playing; wait for session leave/timeout or run `SMOKE_READ_ONLY=1`. |
| Build fails/OOM on Rust API | Coolify builder needs several GB RAM for release compile; retry or configure build resources/swap on the host; runtime limits in compose do not apply to builds. |
| Lost/corrupt world | Stop `api`, restore latest `pg_dump` backup per **Restore**, restart `api`, verify health/smoke. |
