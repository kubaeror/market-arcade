# VAULT730 API

Conventions shared by every endpoint; the core bootstrap, session, world,
code, operator, SSE and media contracts anchor the route sections below.

## Conventions

- Base path: everything lives under `/api` (served same-origin through Caddy
  and the Vite dev proxy). Static catalog images live under `/images/{file}`.
- Requests and responses are JSON (`Content-Type: application/json`). Bodies
  are capped at **64 KiB**; larger bodies return `413 payload_too_large`
  (`code: "payload_too_large"`). Malformed JSON returns `400
  invalid_request`; JSON that parses but fails request-field validation returns
  `422 invalid_request`; a missing/incorrect content type returns `415
  unsupported_media_type`.
- **Errors** always use the envelope:

  ```json
  { "error": { "code": "snake_case", "message": "human readable" } }
  ```

  Unknown routes under `/api/*` return `404` with `code: "not_found"`.
  `409 session_active` adds `error.active_profile` next to `code`/`message`:

  ```json
  {
    "error": {
      "code": "session_active",
      "message": "This world is already being played by Alice",
      "active_profile": {
        "id": "p_0001",
        "name": "Alice",
        "avatar": { "initials": "A", "color": "#a34d7a" },
        "difficulty": "standard"
      }
    }
  }
  ```
- Lists return an object with `items` and `total`.
- **Projected idle time:** public promotion/campaign reads (`GET /api/vault/promos`,
  `/api/vault/campaigns`, `/api/vault/deals`), `/api/world/status`, its
  `campaign_summary` and `active_booms`/`active_event_kinds`, and
  `/api/bootstrap.campaign_summary` are evaluated at the effective projected
  world time (stored `world_time_ms` plus idle elapsed real time at x1 when no
  session is active) and report that same `world_time_ms`. Projection is
  read-only: it never mutates or persists world state, and expired campaigns,
  promos or booms disappear from the projected responses as soon as their
  `ends_at_ms` passes.
- Mutations return at least `revision` plus their result. The returned
  `revision` is the revision actually persisted by the atomic commit/persist
  step (see **Idempotency, atomicity and optimistic concurrency**).
- **Idempotency keys (opt-in):** mutating `POST /api/market/orders`,
  `POST /api/exchange/offers`, `POST /api/wanted`, `POST/GET/PATCH/DELETE`
  `/api/me/auto-buy-rules*`, `POST /api/codes/redeem` and `POST /api/vault/checkout`
  accept an optional `X-Idempotency-Key: <1..=128
  visible ASCII characters (no spaces)>` header (leading/trailing whitespace is
  trimmed; internal whitespace is rejected). `POST /api/exchange/shop/execute`
  **requires** the same `X-Idempotency-Key` header (scope
  `exchange.shop_trade.execute`); missing/invalid keys return
  `400 invalid_request`. Retrying the same request body with the same
  key/profile/route replays the original HTTP status and JSON body (including
  its original `revision`) without applying the command again; the cache is
  persisted atomically with the world snapshot and bounded to 256 entries.
  Reusing a key with a different body returns `409 idempotency_key_reused`; an
  invalid header returns `400 invalid_request`. Read-only preview endpoints
  (including `POST /api/exchange/shop/preview`) never read or write
  idempotency cache entries. Request bodies are hashed verbatim after JSON
  decoding, so cosmetic variants such as voucher-code case/whitespace
  differences count as a different body (send the same normalized payload on
  retry). Only mutating successes are cached (all wired endpoints mutate on
  success); a hypothetical no-op success is returned without cache insertion.
  Requests without the header keep the domain-guard retry behavior below.
- **Required games idempotency keys:** every VAULT730 Games Arcade mutation
  (`POST /api/games/cases/{case_id}/open`, `PATCH /api/games/preferences`,
  `POST /api/games/progression/claim`, `POST /api/games/upgrader/execute`,
  `POST /api/games/battles`, `POST /api/games/result-actions/sell-to-vault`)
  requires `X-Idempotency-Key`; missing or invalid headers return `400
  invalid_request`. Scopes are `games.cases.open`,
  `games.preferences.patch`, `games.progression.claim`,
  `games.upgrader.execute`, `games.battles.execute` and
  `games.result_actions.sell_to_vault`. Canonical request hashes include the
  path case id and optional qty, the preference patch fields (distinguishing
  an absent field from explicit `null`, especially
  `auto_sell_threshold_cents`), the decoded canonical
  `ClaimGameProgressionRequest` (`season_index` plus `target` kind
  `pass_tier`/`tier` or `mission`/`mission_id`), the decoded canonical
  `UpgradeRequest` (`instance_ids`, ordered `stacks`, single `target_sku` or
  ordered `steps`), the decoded canonical `BattleRequest` (ordered `case_ids`,
  `opponents`, `mode`) and ordered result item refs (`kind`, `item_id`, qty
  presence/value) plus threshold. Successful responses replay the original
  body/revision after
  restart without recharging, rerolling, double-consuming stake, duplicating
  items, double-claiming or double-crediting; validation failures are never
  cached; same key with a different canonical body returns
  `409 idempotency_key_reused`. `POST /api/games/upgrader/targets`,
  `POST /api/games/upgrader/preview` and
  `POST /api/games/battles/quote` are read-only and need no idempotency
  key.
- Amounts are integer USD cents. Percentages are basis points. The frontend
  formats only (see `web/src/lib/format.ts`); the engine never uses floats in
  economic rules.
- **Timestamps:** fields ending in `_ms` are either real UTC milliseconds
  since the Unix epoch (`created_at_ms`, `last_played_at_ms`, code
  `expires_at_ms`, `server_time_ms`) or virtual game time (`world_time_ms`,
  `started_at_ms` is real UTC). The virtual world clock starts at the world
  creation real time and advances by elapsed real time × active speed while a
  session is active, or ×1 while catching up offline.
- **Revision:** the world has a monotonic `revision` bumped by every command
  that changes state and by tick boundaries. Snapshots are persisted after
  mutations and on tick boundaries; the store rejects non-increasing
  revisions (optimistic concurrency).

### Conditional GET (ETag / 304)

High-value read endpoints support strong, deterministic ETag revalidation via
`If-None-Match`:

- `GET /api/market/items` (normalized filters/search/sort/page/per_page),
- `GET /api/market/items/{sku}`,
- `GET /api/market/movers` (`limit`),
- `GET /api/vault/items` (normalized filters/search/sort/page/per_page),
- `GET /api/vault/items/{sku}`,
- `GET /api/exchange/shop/items` (normalized filters/search/sort/page/per_page),
- `GET /api/catalog/lookup` (parsed, deduplicated `skus` order),
- `GET /api/collections` (viewer-scoped ownership progress),
- `GET /api/collections/{id}` (collection id and viewer-scoped ownership),
- `GET /api/hall-of-fame` (`limit` and optional viewer standing),
- `GET /api/market/facets` (catalog-derived body hash),
- `GET /api/games/overview` and alias `GET /api/games/cases` (normalized
  family/season/available/rarity/pool_type/event_tag/sort/order query),
- `GET /api/games/cases/{case_id}` (case id),
- `GET /api/games/feed` (`limit`),
- `GET /api/games/leaderboards` (normalized `scope`, `board` and effective
  `limit`).

Except `/api/market/facets` (which hashes its catalog-derived response body),
each `200 OK` carries a strong quoted `ETag` hashed from the route namespace,
world `revision` and `world_time_ms`, catalog/content versions, every
normalized query parameter that affects the body, and the resolved active
viewer profile id for optional-cookie reads. A matching `If-None-Match` returns
**304 Not Modified** with the same `ETag`, `Cache-Control` and `Vary` headers
and an empty body. Comparison is weak per RFC 9110 (`W/` prefixes ignored) and
accepts `*`, comma-separated lists, surrounding whitespace and duplicate
`If-None-Match` headers; malformed tokens never match. `HEAD` is supported on
the same routes (matching `HEAD` returns 304; mismatch returns 200 with no
body).

Headers: anonymous public reads send `Cache-Control: public, no-cache,
must-revalidate`; optional-cookie reads always send `Vary: Cookie` and send
`Cache-Control: private, no-cache` when a valid active-session viewer is
attached (public policy otherwise). Session/profile validation (cookie
signature, active session match, retired profile) always runs before the
conditional check; request validation and lookup errors (400/404 etc.) are
returned even when `If-None-Match: *` is present and never become 304. The
conditional check happens before expensive read-model work (top-of-book
snapshots, catalog scans, quoting and card materialization), so a 304 avoids
that work while `200` bodies remain byte-identical to unconditional GETs.
`If-None-Match` is ignored on mutations.

### Shared read pagination, projections and rollups (T49)

List reads share one additive envelope and validation contract (implemented in
`crates/server/src/routes/pagination.rs`):

- Response fields: `items`, `total` (matching rows ignoring the cursor),
  `limit` (effective capped page size) and `next_cursor` (opaque; omitted/null
  when exhausted), alongside any legacy `page`/`per_page`/`total_pages`/
  `before_id` fields. Routes that already used value/id cursors (`/api/agents`,
  `/api/actors`, `/api/exchange/partners`, `/api/leaderboard`, `/api/rivals`)
  keep stable deterministic key tie-breakers; offset routes use the opaque
  `p:<offset>` cursor (deterministic given the documented sort tie-breakers).
- `limit`/`per_page` defaults are route-specific and capped (`<=100`/`<=200`;
  `limit=0` or non-integers return `400 invalid_request` with code
  `invalid_request`). Oversized or malformed cursors (including non-ASCII/
  whitespace cursors; opaque list cursors `<=160` bytes, rich leaderboard value
  cursors `<=200` bytes) return structured `400 invalid_request` (`message:
  "invalid cursor"`). Free-text filters (`query`/`q`/`search`/catalog search
  and taxonomy strings, news `q`/filters, contact `path`/`service`,
  notification `kind`, exchange search/filter ids) are capped at 100 UTF-8
  bytes with structured `400 invalid_request` (`"<param> must be at most 100
  bytes"`).
- Covered reads include market books/list/detail/trades/candles, vault list/
  detail, tape, leaderboard, directory/actors, rivals/challenges, exchange
  partners/offers/desks/OTC history, Quiet indications/counterparties/deals/
  history, Wanted, lots, predictions list/positions/history, news/gazette/
  wires, notifications (`GET /api/me/notifications`), portfolio history,
  trade journal, Vault intake and exchange Trade items (with additive
  `limit`/`next_cursor`). `GET /api/tape` (and `/trades`) accepts
  `cursor` as an alias for `before_id` (`<id>`, `b:<id>` or `id:<id>`) and
  optional `rollup_ms` (a multiple of the base 5-minute bucket up to 7 days)
  returning additive `limit`, `rollup_bucket_ms` and exact `rollups[]` buckets
  (`prints`, `trades`, `qty`, `gross_cents`, `fee_cents`, `big_prints`,
  `buy_qty`, `sell_qty`, OHLC `open/high/low/close_price_cents`,
  `bucket_start_ms`, `bucket_ms`). Unfiltered requests read the bounded
  4,032-bucket (5-minute) persisted base ring and stay exact after the
  5,000-print tape tail evicts older prints; filtered requests (`sku`, `venue`,
  `actor`, `big_only`, `from_ms`/`to_ms` inclusive print-time, `before_id`)
  aggregate the retained bounded print ring with the identical filter scope so
  rollups always match the filtered `items` page (legacy snapshots that
  predate rollups start with empty rollups until new prints arrive; the
  planned full DB wipe removes legacy state).
- `GET /api/market/items/{sku}/candles` preserves OHLCV chart semantics and
  accepts additive `cursor` (`t:<tick>`/numeric exclusive upper tick) and
  `bucket_ticks`/`rollup_ticks` (1..=10000 exact rollup multiple; conflicting
  values return `400 invalid_request`) with additive `limit`, `next_cursor`,
  `rollup_bucket_ticks`, `source_count`, `volume_qty`, `volume_gross_cents`
  and `trades` totals. `rollup_bucket_ticks` is expressed in base-interval
  units (world ticks for `5m`/`1h` where `1h` native = `3600000/tick_ms`, day
  index for `1d`).
- Projection reads never clone or serialize the full `World`: serialized list
  projections are cached by `(route/filter/viewer, revision, world_time_ms)`
  in a bounded 128-entry / 4 MiB cache (`serialization` outside the world
  lock). `GET /api/metrics` exposes additive `projection` counters (`cache_hits`,
  `cache_misses`, `builds`, `evictions`, `invalidations`, `serializations`,
  `bytes_serialized`, `entries`, `cached_bytes`).

### Authentication

- **Session cookie:** `vault_session` is an HMAC-SHA256 signed, HttpOnly,
  `SameSite=Lax`, `Path=/` cookie carrying `{ profile_id, session_id,
  issued_at_ms }` (opaque base64url value). It is set by `POST
  /api/session/select` and cleared by `POST /api/session/leave`. `Max-Age` is
  explicit and configurable via `SESSION_MAX_AGE_HOURS` (default 168h / 7
  days, so `Max-Age=604800`). The server rejects cookies whose `issued_at_ms`
  is older than that lifetime or implausibly future-dated (>60s clock skew)
  with `401 unauthorized`; `POST /api/session/heartbeat` rolls the cookie
  forward once it is at least half its lifetime old while the session is
  active. `Secure` is added when the request arrived through HTTPS according
  to `X-Forwarded-Proto` **only when `TRUST_PROXY_HEADERS=1`** (default,
  compatible with the Traefik -> Caddy -> API chain when Caddy's
  `CADDY_TRUSTED_PROXIES` lists the exact Traefik IP/CIDR; the checked-in
  default is loopback-only so direct private/LAN peers cannot spoof headers).
  With `TRUST_PROXY_HEADERS=0` the header is ignored and only the actual
  request URI scheme counts (plain HTTP in the API container => no `Secure`).
  The cookie only grants access while it matches the single active session; a
  missing/tampered/expired cookie returns `401 unauthorized`, a stale-but-valid
  cookie returns `409 session_mismatch` or `409 no_active_session`.
- **Operator bearer:** `/api/operator/*` requires `Authorization: Bearer
  <OPERATOR_KEY>`, compared in constant time (SHA-256 digests). Missing or
  malformed Authorization returns `401 unauthorized`; a wrong token returns
  `403 forbidden`. Failed operator-auth attempts are throttled per client and
  globally (`OPERATOR_AUTH_MAX_FAILURES` default 10 per client,
  `OPERATOR_AUTH_GLOBAL_MAX_FAILURES` default 50, `OPERATOR_AUTH_WINDOW_SECS`
  default 300); excess attempts return `429 rate_limited` with `Retry-After`.
  A valid key is never blocked by the failure budget and resets that client's
  failure count. Failures log an audit warning with client key, reason
  (`missing_bearer`, `malformed_bearer` or `invalid_key`) and retry metadata
  only — never the operator key, Authorization header or JWT/bearer value.
  Repeated denied attempts after a client/global budget is already throttled
  log at `debug` (only the first transition warns) to avoid log amplification. Operator mutations are logged with `tracing::info!` (never
  logging the key). `OPERATOR_KEY` and `SESSION_SECRET` are required env vars
  at process startup (minimum 16/32 bytes, at least 6 distinct byte values;
  validated by the server; see `docs/DEPLOY.md`).

### Abuse protection, timeouts and limits

Runtime hardening is configured by environment variables (defaults in
parentheses; all validated at startup by the server):

- **Request timeout (exact policy):** the API timeout (`REQUEST_TIMEOUT_SECS`,
  30, returning `504 request_timeout`) applies to read-only `GET`/`HEAD`
  endpoints **except**:
  - `/api/events` (SSE long-lived stream), and
  - `GET /api/items/{instance_id}/pedigree` (public lazy provenance
    activation performs an atomic commit/persist on first eligible read).
  All mutating methods (`POST`/`PUT`/`PATCH`/`DELETE`, including operator
  reset) and those two lazy/long-lived GET exceptions bypass the timeout
  because dropping a handler mid-commit/save could break the atomic snapshot
  persistence contract. Mutations and pedigree activation are bounded
  by database/store/client timeouts; the API timeout does not bound slow
  request-body reads on mutations when the API is reached directly (Caddy's
  edge `read_body 30s` and the private internal network bound this in
  production). The SSE/lazy-GET exemptions match the full nested `/api/...`
  path via `OriginalUri` even when middleware sees the stripped path.
- **Request body size:** JSON bodies are capped at 64 KiB (`413
  payload_too_large`); Caddy adds a coarser 1 MiB edge `request_body` limit.
- **Request rate limits:** `POST`/`PUT`/`PATCH`/`DELETE` requests are limited
  per client to `RATE_LIMIT_MUTATIONS_PER_MINUTE` (120) per 60s fixed window;
  `GET`/`HEAD` requests (including one count per `/api/events` connection) use
  a separate generous budget `RATE_LIMIT_READS_PER_MINUTE` (1200) per 60s
  window to bound expensive public read loops. Excess returns `429
  rate_limited` with `Retry-After`; `OPTIONS` is not counted. Client identity
  is the rightmost `X-Forwarded-For` value when it parses as an IP and
  `TRUST_PROXY_HEADERS=1` (the Caddyfile trusts only explicit
  `CADDY_TRUSTED_PROXIES` — loopback by default — with
  `trusted_proxies_strict`, and overwrites XFF with the resolved `{client_ip}`;
  configure the exact Traefik IP/CIDR for the production chain so a
  client-supplied leftmost spoofed value cannot survive while direct private
  peers stay untrusted; an invalid/absent header falls back to the real TCP
  peer). With `TRUST_PROXY_HEADERS=0` the real TCP peer address from
  `ConnectInfo<SocketAddr>` is always used.
- **Operator-auth failure budget:** see the Authentication section
  (`429 rate_limited` + `Retry-After`).
- **SSE subscriber cap:** `SSE_MAX_SUBSCRIBERS` (64) concurrent
  `/api/events` streams; excess connections return `503 sse_unavailable` JSON
  before the stream starts. Permits are RAII and released on disconnect/drop.
- **Trusted proxy headers:** `TRUST_PROXY_HEADERS=1|0` (default `1`). When 1,
  the API trusts `X-Forwarded-Proto` and the authoritative rightmost
  `X-Forwarded-For` value supplied by the edge proxy; the proxy must strip or
  overwrite client-supplied values. Caddy only trusts explicitly listed
  `CADDY_TRUSTED_PROXIES` (loopback default; set exact Traefik IP/CIDR(s) for
  the production chain; never broad private ranges). When 0, forwarded headers
  are ignored and the real TCP connection peer (`ConnectInfo`) and actual
  request URI scheme are used.
- All limiters are bounded in-memory (max 4096 tracked clients per limiter)
  and per-process, matching the single API writer deployment (horizontal API
  replicas would need shared/edge limiting); Caddy edge timeouts/size limits
  and private LAN/VPN restriction remain defense-in-depth (see
  `docs/DEPLOY.md`). The Control Room frontend keeps the operator key in React
  memory by default with an explicit per-tab `sessionStorage` remember opt-in
  (never `localStorage`/URLs).

#### Session lifecycle and auth/session flow

1. `POST /api/profiles` creates a profile (no session may be active; otherwise
   `409 session_active` with `error.active_profile`). Profiles are private: no
   password/login exists and only the local single world is shared.
2. `POST /api/session/select` starts the single active session. If another
   profile is playing, `replace: true` is required (otherwise `409
   session_active` with the active profile summary). Selection sets
   `speed = default_speed` (x1), records `session_ended_at_ms = null`, computes
   offline elapsed real time since the last clock anchor and either performs
   zero/sub-tick or 1–2 tick catch-up synchronously or starts deferred chunked
   x1 catch-up (`session.catching_up = true`, `offline_report_pending = true`).
   The response sets the signed HttpOnly `vault_session` cookie.
3. While a session is active, every writable route requires the cookie;
   `POST /api/session/heartbeat` refreshes liveness (every 10 s expected).
   `POST /api/world/speed` changes the allowed speed preset for the active
   session only. The 30 s idle watchdog ends an idle session at x1 and records
   `session_ended_at_ms`. While deferred `catching_up` is true, writable
   mutations and concurrent select/leave return `409 catching_up`, while
   read-only GETs stay available; progress is exposed by
   `/api/world/status.catchup_progress` and SSE `catchup_progress` events.
4. `POST /api/session/leave` ends the active session, advances the clock to
   now, sets speed x1 and clears the cookie. A stale cookie then yields `409
   no_active_session` (or `409 session_mismatch` for a different live session).
5. Operator `POST /api/operator/profiles/{id}/retire` soft-deletes a profile,
   ends its session if active, cancels/refunds open Market, Exchange, Wanted,
   Quiet, Lot House, credit and prediction state, keeps bounded history under
   the stable id and frees the display name. Operator
   `POST /api/operator/profiles/{id}/delete` permanently deletes a profile
   atomically (with typed `confirm_name`) after the same retire cleanup and
   purge, preserving terminal public history.
   `POST /api/operator/profiles/purge` removes quiesced retired profiles older
   than the retention cutoff (default 30 days) in bounded batches.
   `POST /api/operator/world/reset` requires `{"confirm":"RESET"}` (and
   optional `seed`) and replaces the world.
6. Restart recovery: startup loads the persisted snapshot, clears any
   persisted active session, advances at most the bounded startup budget
   (default 32 ticks = 160 game minutes; `STARTUP_CATCHUP_MAX_TICKS`) offline at
   x1 through the exact catch-up pipeline and persists the checkpoint. Any
   remainder is reported by `/api/world/status` with `catching_up: true`,
   `active_session: null` and `catchup_progress`, and is processed by the
   background catch-up worker (resumable across another restart, extending the
   offline target to the new boot time). Public read-only GETs (world status,
   bootstrap, profiles picker/list, public market/catalog/regime reads, health,
   static images) stay available; session-scoped GETs that require an active
   session cookie (for example credit, predictions positions, offline report,
   inventory/wanted/Exchange/Lot/Quiet session reads) return
   `409 no_active_session` because restart recovery clears the active session.
   Profile creation, session select/leave, heartbeats and writable-session
   mutations return `409 catching_up` until recovery completes and clears
   progress. Final ticks/state equal the unbounded synchronous recovery path.

### Idempotency, atomicity and optimistic concurrency

- **Atomic mutation persistence:** HTTP mutation handlers call
  `AppState::commit_mutation` / `commit_mutation_if` (or
  `commit_idempotent_mutation`), which holds the commit/save lock, clones the
  world into a trial under the world mutex, releases the world mutex, applies
  the engine operation, serializes the snapshot off the lock and async
  executor (Tokio blocking pool), writes it to the store, and only then swaps
  the trial into the in-memory world. Operator profile retire uses
  `commit_mutation`; operator profile delete uses `commit_mutation` (single
  atomic retire-cleanup-plus-purge trial); operator profile purge uses
  `commit_mutation_if` so a true no-op (no purge and no cleanup revision
  change) skips serialization while any cleanup/purge mutation persists
  atomically, and a failed save rolls the purge back. If snapshot
  serialization or `WorldStore::save` fails,
  the trial is discarded: balances, inventory, escrow, orders, profiles,
  votes/tape, revision and tick state remain identical to the pre-request
  snapshot, the response is the structured `500 internal_error`, and
  `GET /api/ready` reports `503` with `persistence: "failed"` until a later
  store save succeeds. Read-only, preview, dry-run and no-op paths never take
  the clone/persist/swap path: `GET /api/items/{instance_id}/pedigree` serves
  already-activated instances under a plain read lock (only the one-time lazy
  activation commits), `POST /api/inventory/rules/apply` with `dry_run: true`
  uses the read-only engine preview, and no-op trade-journal updates/deletes,
  missing-message read marks, already-read notification marks, no-op lot
  watch toggles and ack-without-offline-report return without saving or
  flushing pending volatile clock/heartbeat changes. Tick-boundary saves are
  coalesced: a single-flight latest-wins worker flushes at most once per
  `TICK_PERSIST_INTERVAL_MS` (env, default 15000 ms), so the tick save rate is
  bounded and pending memory is O(1); mutations, idle-session end, catch-up
  checkpoints (every 200 ticks), catch-up completion, operator reset and
  shutdown still persist immediately. A failed coalesced tick save marks
  `persistence: "failed"` in `/api/ready` and retries with bounded exponential
  backoff (base cadence doubling up to 30 s; repeated failures log at debug
  after the first warning); readiness stays failed until a save succeeds. A
  coalesced save that loses an optimistic revision race is dropped as stale
  and retried with the latest world without surfacing an error to clients.
  The PostgreSQL snapshot store enforces
  `stored_revision < new_revision` (optimistic concurrency) and rejects stale
  writes. Concurrent mutations are totally ordered, and each response returns
  the revision that was actually persisted for that commit. Persistence
  counters (`save_attempted`/`save_succeeded`/`save_failed`/`save_skipped_stale`/
  tick coalescing, last duration, serialized bytes and lock wait/hold stats)
  are exposed on `AppState::persistence_metrics()` for logs/health and the
  `/api/metrics` endpoint. Operator
  `POST /api/operator/world/reset` uses `WorldStore::replace` (single atomic
  row upsert regardless of prior revision), so a failed reset leaves both the
  old stored snapshot and old in-memory world intact.
- **Client idempotency keys:** supported on `POST /api/market/orders`,
  `POST /api/exchange/offers`, `POST /api/wanted`, `/api/me/auto-buy-rules`
  mutations, `POST /api/codes/redeem` and `POST /api/vault/checkout` via the optional `X-Idempotency-Key` header
  (trimmed 1–128 visible non-space ASCII characters); **required** on
  `POST /api/exchange/shop/execute` (scope `exchange.shop_trade.execute`;
  missing/invalid returns `400 invalid_request`; preview never caches).
  Successful responses are cached in the persisted
  `World.idempotency` table (bounded to 256 entries, oldest evicted, keyed by
  profile + route scope + key) inside the same atomic snapshot save. A retry
  with the same key/profile/route and identical request body returns the
  original status/body verbatim, even if the underlying domain state would
  now reject a fresh command (for example an exhausted voucher code or a
  changed shop promo), without mutating or broadcasting again. Reusing the key
  with a different request body returns `409 idempotency_key_reused`; an
  invalid/empty/overlong key returns `400 invalid_request`. Cache hits are
  checked before cloning the world, so a replay never pays the
  trial-clone/serialize cost. Only mutating successes are cached; a failed
  save never caches a response, so retrying the same key after a persistence
  failure executes the command once. Other mutating endpoints do not yet
  accept keys (follow-up rollout).
- **Retries without a key:** duplicate HTTP retries of other creating
  mutations (basket legs, quest rewards, armory redemptions, predictions,
  etc.) are distinct commands unless the domain explicitly guards them.
  Domain guards are: code redemption per-profile/limit/revoked checks, quest
  claim/choice once per cycle, armory credits/pass slots and redemption
  limits, challenge claim once, retire once, league join once, certification
  once per instance, and collection endpoints that require an existing
  pending/open state (`offer_not_pending`, `quiet_deal_not_pending`,
  `order_not_open`, `wanted_ad_closed`, `lot_not_open`).
- **Atomicity inside a command:** Market order placement matches/fills and
  rests escrow atomically; Vault checkout revalidates all lines and returns
  `409 vault_checkout_conflict` with `changed_lines`/`new_total_cents` without
  partial charge unless `accept_changed: true`; buyback and basket legs follow
  documented per-command scopes (baskets are sequential, not cross-SKU
  atomic); Exchange/Wanted/OTC/Quiet/Lot settlements move cash and items only
  after validation; credit borrow/repay/collateral mutations roll back on
  failure; predictions trade fees/pool/position updates are atomic.
- **Locking:** Platform 1 is the Market order book; Platform 2 is VAULT730
  and every other venue (Vault checkout/buyback, Shop trade, Exchange/Trade,
  OTC, Quiet Desk, Lot House, Wanted Board, Credit, rewards/quests,
  containers, trade-up, Armory and Games). Every active lock carries a
  `lock_scope` of `market` (blocks Market actions), `non_market` (blocks
  Platform 2 actions) or `both` (legacy/generic default for snapshots missing
  the field). Acquisition on a platform writes the opposite-platform scope:
  Market acquisitions lock `non_market` (purchase duration: 30 game minutes ×
  active trade-lock multiplier); Platform 2 acquisitions lock `market` with
  the source duration/kind (purchase or reward/container/trade-up/Armory 6
  game hours × multiplier). Same-platform trades/transfers remain unlocked;
  transfers re-lock the receiver for the opposite platform without inheriting
  the seller's opposite-platform lock. Seeded partner/quiet/desk showcase
  locks stay `both`. Games prizes remain unlocked. Expired locks are inert and
  non-tradable items stay rejected regardless of lock state. Items/cash
  locked or escrowed cannot be double-spent; expired offers/blocks release
  escrow on expiry or tick. Internal moves (lockers, partial stack splits,
  stickers, certification, Market Maker consolidation) preserve the lock
  record, and every venue escrow return (order/iceberg stacks, Lot House,
  Quiet Desk, Credit collateral) restores the exact per-stack scope/kind/
  expiry. Inventory DTOs expose `lock_scope`, `locked_market`,
  `locked_non_market`, `lock_kind`, `unlock_at_ms` and legacy `locked`;
  Trade/partner read models expose the same per-platform fields, and
  container outputs carry `lock_scope: market`. `item_locked` responses
  include `item_id`, `unlock_at_ms` and `lock_scope` so clients can name the
  blocked platform.
- **Read purity:** GET endpoints are read-only (including lazy repairs that do
  not bump revision except documented provenance activation); they never
  mutate economic state. Deferred catch-up progress is reported through
  `GET /api/world/status`; clients should poll it while `catching_up` is true.

### Shared summary shapes

`SessionInfo` (embedded in status/bootstrap/select/heartbeat responses):

```json
{
  "session_id": "s_000001_1a2b3c4d",
  "profile_id": "p_0001",
  "profile_name": "Alice",
  "speed": 1,
  "started_at_ms": 1766210000000,
  "last_heartbeat_ms": 1766210010000,
  "catching_up": false,
  "action_count": 0
}
```

`ProfileSummary` (picker/select/create):

```json
{
  "id": "p_0001",
  "name": "Alice",
  "avatar": { "initials": "A", "color": "#a34d7a" },
  "difficulty": "standard",
  "created_at_ms": 1766210000000,
  "last_played_at_ms": null,
  "net_worth_cents": 70000
}
```

`difficulty` is one of `casual`, `standard`, `hardcore`. Wallets are
`market` or `vault`. The 30 s idle watchdog ends a session automatically
(speed returns to x1, `session_ended_at_ms` is recorded); heartbeats are
expected every 10 s.

## Route inventory index

Every route registered by the Axum router (`crates/server/src/app.rs` plus
`crates/server/src/routes/*.rs`) appears below with its method, path, auth
requirement and handler. Detailed request/response/error contracts follow in
the per-domain sections. Auth legend: **public** = no cookie required;
**optional cookie** = public, but a valid active-session cookie adds viewer
fields (own-order markers, quota, profile-specific state); **session cookie**
= active `vault_session` required (missing/tampered → `401 unauthorized`,
stale/closed → `409 no_active_session`/`session_mismatch`); **Bearer operator**
= constant-time `Authorization: Bearer <OPERATOR_KEY>`; **TEST_HELPERS=1** =
non-production route registered only when the server starts with that env
variable (otherwise `404 not_found`).

| Method | Path | Auth | Handler |
| --- | --- | --- | --- |
| `GET` | `/api/actors` | public | `routes::actors::list_actors` |
| `GET` | `/api/agents` | public | `routes::directory::list_agents` |
| `GET` | `/api/agents/{id}` | public | `routes::directory::agent_profile` |
| `GET` | `/api/narratives` | public | `routes::narratives::narratives` |
| `GET` | `/api/legacy-hall` | public | `routes::narratives::legacy_hall` |
| `GET` | `/api/analyst/consensus` | public | `consensus` |
| `GET` | `/api/analyst/sentiment` | public | `sentiment` |
| `GET` | `/api/analyst/track-records` | public | `track_records` |
| `GET` | `/api/realism/overview` | public | `overview` |
| `GET` | `/api/event-markets` | public | `event_markets` |
| `GET` | `/api/armory` | optional cookie | `status` |
| `GET` | `/api/armory/challenges` | optional cookie | `challenges` |
| `GET` | `/api/armory/history` | optional cookie | `history` |
| `GET` | `/api/armory/offers` | optional cookie | `offers` |
| `POST` | `/api/armory/offers/{id}/redeem` | session cookie | `redeem` |
| `GET` | `/api/armory/passes` | optional cookie | `passes` |
| `POST` | `/api/armory/passes` | session cookie | `buy_pass` |
| `GET` | `/api/armory/rotation` | public | `rotation` |
| `GET` | `/api/bootstrap` | public | `routes::world::bootstrap` |
| `GET` | `/api/calendar` | public | `calendar` |
| `GET` | `/api/catalog/lookup` | optional cookie | `lookup` |
| `POST` | `/api/certify/execute` | session cookie | `certify_execute` |
| `POST` | `/api/certify/preview` | session cookie | `certify_preview` |
| `POST` | `/api/client-errors` | public | `report_client_error` |
| `GET` | `/api/challenges` | optional cookie | `list_challenges` |
| `POST` | `/api/challenges/offer` | session cookie | `offer_challenge` |
| `POST` | `/api/challenges/{id}/accept` | session cookie | `accept_challenge` |
| `POST` | `/api/challenges/{id}/claim` | session cookie | `claim_challenge` |
| `POST` | `/api/challenges/{id}/decline` | session cookie | `decline_challenge` |
| `POST` | `/api/codes/redeem` | session cookie | `routes::codes::redeem_code` |
| `GET` | `/api/collections` | public (optional session) | `routes::collections::list` |
| `GET` | `/api/collections/{id}` | public (optional session) | `routes::collections::detail` |
| `GET` | `/api/contacts` | public | `list_contacts` |
| `GET` | `/api/contacts/{id}` | public | `contact_detail` |
| `POST` | `/api/contacts/{id}/messages/{message_id}/read` | session cookie | `mark_message_read` |
| `POST` | `/api/containers/open` | session cookie | `containers_open` |
| `POST` | `/api/containers/preview` | session cookie | `containers_preview` |
| `POST` | `/api/contracts/{id}/accept` | session cookie | `accept_quest` |
| `GET` | `/api/credit` | session cookie | `get_summary` |
| `POST` | `/api/credit/borrow` | session cookie | `borrow` |
| `GET` | `/api/credit/collateral` | session cookie | `get_collateral` |
| `POST` | `/api/credit/collateral/add` | session cookie | `collateral_add` |
| `POST` | `/api/credit/collateral/remove` | session cookie | `collateral_remove` |
| `GET` | `/api/credit/history` | session cookie | `get_history` |
| `GET` | `/api/credit/interbank` | session cookie | `get_interbank` |
| `POST` | `/api/credit/interbank/draw` | session cookie | `draw_interbank_loan` |
| `POST` | `/api/credit/interbank/offer` | session cookie | `open_interbank_offer` |
| `POST` | `/api/credit/interbank/offer/cancel` | session cookie | `cancel_interbank_offer` |
| `POST` | `/api/credit/interbank/repay` | session cookie | `repay_interbank_loan` |
| `GET` | `/api/credit/limit` | session cookie | `get_limit` |
| `GET` | `/api/credit/loan` | session cookie | `get_loan` |
| `POST` | `/api/credit/preview` | session cookie | `preview` |
| `GET` | `/api/credit/rates` | public | `get_rates` |
| `POST` | `/api/credit/repay` | session cookie | `repay` |
| `GET` | `/api/events` | public | `crate::sse::events` |
| `GET` | `/api/exchange/offers` | session cookie | `list_offers` |
| `POST` | `/api/exchange/offers` | session cookie | `create_offer` |
| `GET` | `/api/exchange/offers/{id}` | session cookie | `offer_detail` |
| `POST` | `/api/exchange/offers/{id}/accept` | session cookie | `accept_offer` |
| `POST` | `/api/exchange/offers/{id}/cancel` | session cookie | `cancel_offer` |
| `POST` | `/api/exchange/offers/{id}/counter` | session cookie | `counter_offer` |
| `POST` | `/api/exchange/offers/{id}/decline` | session cookie | `decline_offer` |
| `GET` | `/api/exchange/partners` | public | `list_partners` |
| `GET` | `/api/exchange/partners/{id}` | public | `partner_detail` |
| `GET` | `/api/exchange/trade/items` | public | `trade_items` |
| `GET` | `/api/exchange/shop/items` | public | `shop::shop_items` |
| `POST` | `/api/exchange/shop/preview` | session cookie | `shop::shop_preview` |
| `POST` | `/api/exchange/shop/execute` | session cookie | `shop::shop_execute` |
| `POST` | `/api/exchange/trade/suggest` | public (optional session) | `trade_suggest` |
| `POST` | `/api/exchange/trade/select-budget` | public (optional session) | `trade_select_budget` |
| `GET` | `/api/exchange/trade/favorites` | session cookie | `trade_favorites` |
| `POST` | `/api/exchange/trade/favorites` | session cookie | `toggle_trade_favorite` |
| `POST` | `/api/exchange/preview` | session cookie | `preview_offer` |
| `GET` | `/api/float/{sku}` | public | `get_float` |
| `GET` | `/api/games/overview` | public | `overview` |
| `GET` | `/api/games/cases` | public | `overview` |
| `GET` | `/api/games/cases/{case_id}` | public | `case_detail` |
| `POST` | `/api/games/cases/{case_id}/open` | session cookie | `open_case` |
| `GET` | `/api/games/history` | session cookie | `history` |
| `GET` | `/api/games/stats` | session cookie | `stats` |
| `GET` | `/api/games/preferences` | session cookie | `preferences` |
| `PATCH` | `/api/games/preferences` | session cookie | `patch_preferences` |
| `GET` | `/api/games/feed` | public | `feed` |
| `GET` | `/api/games/progression` | session cookie | `progression` |
| `POST` | `/api/games/progression/claim` | session cookie | `progression_claim` |
| `GET` | `/api/games/leaderboards` | public | `leaderboards` |
| `POST` | `/api/games/upgrader/targets` | public (optional session) | `upgrader_targets` |
| `POST` | `/api/games/upgrader/preview` | session cookie | `upgrader_preview` |
| `POST` | `/api/games/upgrader/execute` | session cookie | `upgrader_execute` |
| `POST` | `/api/games/battles/quote` | session cookie | `battle_quote` |
| `POST` | `/api/games/battles` | session cookie | `battle_execute` |
| `POST` | `/api/games/result-actions/sell-to-vault/preview` | session cookie | `result_action_preview` |
| `POST` | `/api/games/result-actions/sell-to-vault` | session cookie | `result_action_execute` |
| `GET` | `/api/gazette` | public | `list_gazette` |
| `GET` | `/api/gazette/{issue}` | public | `gazette_detail` |
| `GET` | `/api/booms` | public | `routes::booms::booms` |
| `GET` | `/api/hall-of-fame` | public (optional cookie) | `routes::hall_of_fame::get_hall_of_fame` |
| `GET` | `/api/health` | public | `routes::health::health` |
| `GET` | `/api/ready` | public | `routes::health::ready` |
| `GET` | `/api/inventory` | session cookie | `list::inventory` |
| `GET` | `/api/inventory/groups` | session cookie | `list::inventory_groups` |
| `POST` | `/api/inventory/lockers` | session cookie | `tools::create_locker` |
| `PATCH` | `/api/inventory/lockers/{id}` | session cookie | `tools::update_locker` |
| `DELETE` | `/api/inventory/lockers/{id}` | session cookie | `tools::delete_locker` |
| `POST` | `/api/inventory/move` | session cookie | `tools::move_inventory` |
| `GET` | `/api/inventory/rules` | session cookie | `tools::list_rules` |
| `POST` | `/api/inventory/rules` | session cookie | `tools::create_rule` |
| `POST` | `/api/inventory/rules/apply` | session cookie | `tools::apply_rules` |
| `POST` | `/api/inventory/rules/reorder` | session cookie | `tools::reorder_rules` |
| `DELETE` | `/api/inventory/rules/{id}` | session cookie | `tools::delete_rule` |
| `PUT` | `/api/inventory/rules/{id}` | session cookie | `tools::update_rule` |
| `POST` | `/api/inventory/watchlist` | session cookie | `watchlist::toggle_inventory_watchlist` |
| `GET` | `/api/items/{instance_id}/pedigree` | session cookie | `pedigree` |
| `POST` | `/api/items/{instance_id}/stickers/apply` | session cookie | `stickers_apply` |
| `POST` | `/api/items/{instance_id}/stickers/preview` | session cookie | `stickers_preview` |
| `POST` | `/api/items/{instance_id}/stickers/scrape` | session cookie | `stickers_scrape` |
| `POST` | `/api/jobs/{id}/accept` | session cookie | `accept_quest` |
| `GET` | `/api/journal` | session cookie | `journal` |
| `GET` | `/api/leaderboard` | public | `leaderboard` |
| `GET` | `/api/league` | public | `get_league` |
| `POST` | `/api/league/join` | session cookie | `join_league` |
| `POST` | `/api/league/leave` | session cookie | `leave_league` |
| `GET` | `/api/lots` | public | `list_lots` |
| `POST` | `/api/lots/auctions` | session cookie | `create_auction` |
| `POST` | `/api/lots/bundles` | session cookie | `create_bundle` |
| `GET` | `/api/lots/my` | session cookie | `my_lots` |
| `POST` | `/api/lots/preview` | session cookie | `preview_bundle` |
| `GET` | `/api/lots/{id}` | public | `lot_detail` |
| `POST` | `/api/lots/{id}/bids` | session cookie | `place_bid` |
| `POST` | `/api/lots/{id}/buy-now` | session cookie | `buy_now` |
| `POST` | `/api/lots/{id}/cancel` | session cookie | `cancel_lot` |
| `POST` | `/api/lots/{id}/watch` | session cookie | `watch_lot` |
| `POST` | `/api/market/baskets/execute` | session cookie | `advanced::execute_basket` |
| `POST` | `/api/market/baskets/preview` | session cookie | `advanced::preview_basket` |
| `GET` | `/api/market/facets` | public | `read::facets` |
| `GET` | `/api/market/items` | public | `read_list::list_items` |
| `GET` | `/api/market/items/{sku}` | public | `read::item_detail` |
| `GET` | `/api/market/items/{sku}/book` | public | `read::item_book` |
| `GET` | `/api/market/items/{sku}/book/stream` | public | `stream::book_stream` |
| `GET` | `/api/market/items/{sku}/candles` | public | `read::item_candles` |
| `GET` | `/api/market/items/{sku}/trades` | public | `read::item_trades` |
| `POST` | `/api/market/ladders` | session cookie | `advanced::create_ladder` |
| `POST` | `/api/market/ladders/preview` | session cookie | `advanced::preview_ladder` |
| `DELETE` | `/api/market/ladders/{id}` | session cookie | `advanced::cancel_ladder` |
| `GET` | `/api/market/movers` | public | `read::movers` |
| `GET` | `/api/market/order-profile` | public | `read::order_profile` |
| `GET` | `/api/market/rfq` | session cookie | `rfq::rfq_view` |
| `POST` | `/api/market/rfq/quotes/{id}/accept` | session cookie | `rfq::accept_rfq_quote` |
| `POST` | `/api/market/rfq/quotes/{id}/cancel` | session cookie | `rfq::cancel_rfq_quote` |
| `POST` | `/api/market/rfq/requests` | session cookie | `rfq::create_rfq_request` |
| `POST` | `/api/market/rfq/requests/{id}/cancel` | session cookie | `rfq::cancel_rfq_request` |
| `POST` | `/api/market/rfq/requests/{id}/quotes` | session cookie | `rfq::submit_rfq_quote` |
| `POST` | `/api/market/sor/preview` | optional cookie | `rfq::sor_preview` |
| `GET` | `/api/market-data/status` | public | `routes::market_data::status` |
| `GET` | `/api/market/orders` | session cookie | `orders::my_orders` |
| `POST` | `/api/market/orders` | session cookie | `orders::place_order` |
| `POST` | `/api/market/orders/preview` | session cookie | `orders::preview_order` |
| `DELETE` | `/api/market/orders/{id}` | session cookie | `orders::cancel_order` |
| `GET` | `/api/me` | session cookie | `routes::world::me` |
| `GET` | `/api/me/auto-buy-rules` | session cookie | `auto_buy::list_rules` |
| `POST` | `/api/me/auto-buy-rules` | session cookie | `auto_buy::create_rule` |
| `PATCH` | `/api/me/auto-buy-rules/{id}` | session cookie | `auto_buy::update_rule` |
| `DELETE` | `/api/me/auto-buy-rules/{id}` | session cookie | `auto_buy::delete_rule` |
| `POST` | `/api/me/auto-buy-rules/{id}/toggle` | session cookie | `auto_buy::toggle_rule` |
| `GET` | `/api/me/economy/ledger` | session cookie | `player_ledger` |
| `GET` | `/api/me/notifications` | session cookie | `routes::world::notifications` |
| `POST` | `/api/me/notifications/read` | session cookie | `routes::world::mark_notifications_read` |
| `GET` | `/api/me/preferences` | session cookie | `profile_preferences::preferences` |
| `PATCH` | `/api/me/preferences` | session cookie | `profile_preferences::patch_preferences` |
| `POST` | `/api/me/notifications/{id}/read` | session cookie | `routes::world::mark_notification_read` |
| `GET` | `/api/metrics` | public | `routes::metrics::metrics` |
| `GET` | `/api/news` | public | `list_news` |
| `GET` | `/api/news/{id}` | public | `news_detail` |
| `POST` | `/api/news/{id}/read` | session cookie | `mark_read` |
| `GET` | `/api/office` | session cookie | `get_office` |
| `PUT` | `/api/office/layout` | session cookie | `put_layout` |
| `GET` | `/api/office/public/{profile_id}` | public | `public_office` |
| `POST` | `/api/office/refresh-guestbook` | session cookie | `refresh_guestbook` |
| `POST` | `/api/office/visit` | session cookie | `visit_office` |
| `GET` | `/api/offline-report` | session cookie | `get_offline_report` |
| `POST` | `/api/offline-report/ack` | session cookie | `ack_offline_report` |
| `GET` | `/api/operator/codes` | Bearer operator | `list_codes` |
| `POST` | `/api/operator/codes` | Bearer operator | `create_code` |
| `POST` | `/api/operator/codes/{code}/revoke` | Bearer operator | `revoke_code` |
| `GET` | `/api/operator/economy/ledger` | Bearer operator | `routes::economy::operator_ledger` |
| `GET` | `/api/operator/economy/metrics` | Bearer operator | `routes::economy::metrics` |
| `POST` | `/api/operator/economy/pause` | Bearer operator | `routes::economy::pause` |
| `POST` | `/api/operator/economy/population` | Bearer operator | `routes::economy::population` |
| `POST` | `/api/operator/economy/scenarios/run` | Bearer operator | `routes::scenario::run` |
| `POST` | `/api/operator/economy/step` | Bearer operator | `routes::economy::step` |
| `GET` | `/api/operator/economy/summary` | Bearer operator | `routes::economy::summary` |
| `POST` | `/api/operator/economy/telemetry/export` | Bearer operator | `routes::scenario::export_telemetry` |
| `GET` | `/api/operator/economy/trace` | Bearer operator | `routes::economy::event_trace` |
| `POST` | `/api/operator/lots/{id}/cancel` | Bearer operator | `crate::routes::lots::operator_cancel_lot` |
| `GET` | `/api/operator/profiles` | Bearer operator | `list_profiles` |
| `POST` | `/api/operator/profiles/purge` | Bearer operator | `purge_retired_profiles` |
| `POST` | `/api/operator/profiles/{id}/delete` | Bearer operator | `delete_profile` |
| `POST` | `/api/operator/profiles/{id}/retire` | Bearer operator | `retire_profile` |
| `GET` | `/api/operator/quiet/summary` | Bearer operator | `crate::routes::quiet::operator_quiet_summary` |
| `GET` | `/api/operator/world` | Bearer operator | `world_summary` |
| `POST` | `/api/operator/world/reset` | Bearer operator | `reset_world` |
| `GET` | `/api/otc/desks` | public | `list_desks` |
| `POST` | `/api/otc/execute` | session cookie | `execute_otc` |
| `GET` | `/api/otc/history` | session cookie | `otc_history` |
| `POST` | `/api/otc/quote` | session cookie | `quote_otc` |
| `GET` | `/api/paths` | optional cookie | `list_paths` |
| `POST` | `/api/paths/declare` | session cookie | `declare_path` |
| `GET` | `/api/portfolio/history` | session cookie | `portfolio::history` |
| `GET` | `/api/predictions` | public | `list_markets` |
| `GET` | `/api/predictions/positions` | session cookie | `my_positions` |
| `POST` | `/api/predictions/trade` | session cookie | `execute_trade` |
| `POST` | `/api/predictions/trade/preview` | session cookie | `preview_trade` |
| `GET` | `/api/predictions/{id}` | public | `market_detail` |
| `GET` | `/api/predictions/{id}/history` | public | `market_history` |
| `GET` | `/api/profiles` | public | `routes::profiles::list_profiles` |
| `POST` | `/api/profiles` | public | `routes::profiles::create_profile` |
| `GET` | `/api/profiles/{id}/public` | public | `routes::profiles::public_profile` |
| `GET` | `/api/quests` | session cookie | `list_quests` |
| `GET` | `/api/quests/{id}` | session cookie | `quest_detail` |
| `POST` | `/api/quests/{id}/accept` | session cookie | `accept_quest` |
| `POST` | `/api/quests/{id}/choice` | session cookie | `choose_quest` |
| `POST` | `/api/quests/{id}/choose` | session cookie | `choose_quest` |
| `POST` | `/api/quests/{id}/claim` | session cookie | `claim_quest` |
| `POST` | `/api/quests/{id}/decline` | session cookie | `decline_quest` |
| `POST` | `/api/quests/{id}/track` | session cookie | `track_quest` |
| `GET` | `/api/quiet/counterparties` | session cookie | `counterparties` |
| `GET` | `/api/quiet/deals` | session cookie | `deals` |
| `GET` | `/api/quiet/deals/{id}` | session cookie | `deal_detail` |
| `POST` | `/api/quiet/deals/{id}/accept` | session cookie | `accept_deal` |
| `POST` | `/api/quiet/deals/{id}/cancel` | session cookie | `cancel_deal` |
| `POST` | `/api/quiet/deals/{id}/counter` | session cookie | `counter_deal` |
| `POST` | `/api/quiet/deals/{id}/decline` | session cookie | `decline_deal` |
| `POST` | `/api/quiet/execute` | session cookie | `execute` |
| `GET` | `/api/quiet/exposure` | session cookie | `exposure` |
| `GET` | `/api/quiet/history` | session cookie | `history` |
| `GET` | `/api/quiet/indications` | session cookie | `indications` |
| `POST` | `/api/quiet/offers` | session cookie | `create_offer` |
| `POST` | `/api/quiet/preview` | session cookie | `quote` |
| `POST` | `/api/quiet/quote` | session cookie | `quote` |
| `GET` | `/api/regime` | public | `get_regime` |
| `GET` | `/api/rivals` | optional cookie | `list_rivals` |
| `GET` | `/api/rivals/{firm_id}` | session cookie | `rival_profile` |
| `POST` | `/api/rivals/{firm_id}/challenges` | session cookie | `offer_challenge_by_rival` |
| `GET` | `/api/screener` | optional cookie | `routes::screener::query` |
| `POST` | `/api/session/heartbeat` | session cookie | `routes::session::heartbeat` |
| `POST` | `/api/session/leave` | session cookie | `routes::session::leave_session` |
| `POST` | `/api/session/select` | public | `routes::session::select_session` |
| `GET` | `/api/tape` | public | `tape::tape` |
| `POST` | `/api/test/armory` | TEST_HELPERS=1 | `grant_armory_credits_route` |
| `POST` | `/api/test/campaign` | TEST_HELPERS=1 | `set_campaign` |
| `POST` | `/api/test/contacts` | TEST_HELPERS=1 | `set_contact` |
| `POST` | `/api/test/events` | TEST_HELPERS=1 | `set_events` |
| `POST` | `/api/test/fast-forward` | TEST_HELPERS=1 | `fast_forward` |
| `POST` | `/api/test/funds` | TEST_HELPERS=1 | `grant_funds` |
| `POST` | `/api/test/items` | TEST_HELPERS=1 | `grant_items` |
| `POST` | `/api/test/quests` | TEST_HELPERS=1 | `set_quest_state` |
| `GET` | `/api/test/status` | TEST_HELPERS=1 | `test_status` |
| `POST` | `/api/test/ticks` | TEST_HELPERS=1 | `advance_ticks` |
| `POST` | `/api/tradeups/execute` | session cookie | `tradeups_execute` |
| `GET` | `/api/trade-journal` | session cookie | `list_notes` |
| `PUT` | `/api/trade-journal/{entry_id}` | session cookie | `put_note` |
| `DELETE` | `/api/trade-journal/{entry_id}` | session cookie | `delete_note` |
| `POST` | `/api/tradeups/preview` | session cookie | `tradeups_preview` |
| `POST` | `/api/vault/buyback` | session cookie | `trade::buyback_execute` |
| `POST` | `/api/vault/buyback/preview` | session cookie | `trade::buyback_preview` |
| `POST` | `/api/vault/cart/revalidate` | session cookie | `trade::checkout_preview` |
| `POST` | `/api/vault/checkout` | session cookie | `trade::checkout_execute` |
| `POST` | `/api/vault/checkout/preview` | session cookie | `trade::checkout_preview` |
| `GET` | `/api/vault/campaigns` | public | `read::campaigns` |
| `GET` | `/api/vault/deals` | public | `read::deals` |
| `GET` | `/api/vault/intake` | public | `read::intake` |
| `GET` | `/api/vault/items` | public | `read::list_items` |
| `GET` | `/api/vault/items/{sku}` | public | `read::item_detail` |
| `GET` | `/api/vault/promos` | public | `read::promos` |
| `GET` | `/api/wanted` | public | `list_ads` |
| `POST` | `/api/wanted` | session cookie | `create_ad` |
| `GET` | `/api/wanted/my` | session cookie | `my_ads` |
| `GET` | `/api/wanted/{id}` | public | `ad_detail` |
| `POST` | `/api/wanted/{id}/cancel` | session cookie | `cancel_ad` |
| `POST` | `/api/wanted/{id}/fulfill` | session cookie | `fulfill_ad` |
| `GET` | `/api/wanted/{id}/matches` | session cookie | `ad_matches` |
| `GET` | `/api/watchlist` | session cookie | `watchlist::get_watchlist` |
| `POST` | `/api/watchlist` | session cookie | `watchlist::toggle_watchlist` |
| `GET` | `/api/watchlist/alerts` | session cookie | `watchlist::get_price_alerts` |
| `POST` | `/api/watchlist/alerts` | session cookie | `watchlist::set_price_alert` |
| `DELETE` | `/api/watchlist/alerts/{sku}` | session cookie | `watchlist::remove_price_alert` |
| `DELETE` | `/api/watchlist/{sku}` | session cookie | `watchlist::remove_watchlist` |
| `GET` | `/api/wires` | public | `list_wires` |
| `POST` | `/api/world/speed` | session cookie | `routes::world::set_speed` |
| `GET` | `/api/world/status` | public | `routes::world::world_status` |
| `GET` | `/images/{file}` | public | `crate::media::serve_image` |

## Error code index

All non-2xx responses (including JSON extractor failures and unknown routes)
use `{ "error": { "code", "message", ...extras } }`. Codes are stable
snake_case identifiers. Extras such as `active_profile`, `required_cents`,
`available_cents`, `item_id`, `unlock_at_ms`, `lock_scope`, `contact`, `required`, `current`,
`max`, `scope`, `sku`, `changed_lines`, `new_total_cents`, `ltv_bps`,
`max_ltv_bps`, `exposure` and `resume_below` are attached where documented in
the domain sections. FastAPI-style validation is not used; malformed/missing
JSON bodies return `400 invalid_request`, structurally invalid request payloads
(required field missing or wrong type) return `422 invalid_request`, wrong
`Content-Type` returns `415 unsupported_media_type`, and bodies over 64 KiB
return `413 payload_too_large`. Internal 500 failures return the generic
`internal_error` code with a generic message; full details are logged
server-side.

| HTTP | `error.code` values |
| --- | --- |
| 400 Bad Request | `confirmation_required`, `game_result_action_failed`, `insufficient_funds`, `insufficient_items`, `insufficient_shares`, `invalid`, `invalid_amount`, `invalid_auto_buy_rule`, `invalid_auto_file_rule`, `invalid_avatar`, `invalid_basket`, `invalid_business_request`, `invalid_channel`, `invalid_choice`, `invalid_code_definition`, `invalid_collateral`, `invalid_credit_amount`, `invalid_credits`, `invalid_difficulty`, `invalid_distribution`, `invalid_event_kinds`, `invalid_game_preferences`, `invalid_game_request`, `invalid_group_by`, `invalid_iceberg`, `invalid_instrument`, `invalid_insurance_request`, `invalid_interbank_request`, `invalid_interval`, `invalid_issue`, `invalid_ladder`, `invalid_locker`, `invalid_lot`, `invalid_market_event_request`, `invalid_name`, `invalid_offer`, `invalid_office_layout`, `invalid_offset`, `invalid_order_kind`, `invalid_path`, `invalid_prediction`, `invalid_price`, `invalid_profile_preferences`, `invalid_qty`, `invalid_quiet_deal`, `invalid_realism_request`, `invalid_event_log`, `invalid_request`, `invalid_rfq_request`, `invalid_scenario`, `invalid_side`, `invalid_sort`, `invalid_sort_dir`, `invalid_speed`, `invalid_sticker_craft`, `invalid_sticker_scrape`, `invalid_ticks`, `invalid_trade_journal`, `invalid_trade_up`, `invalid_trust_level`, `invalid_upgrade_plan`, `invalid_venue`, `invalid_wallet`, `invalid_wanted_ad`, `item_locked`, `lot_bid_too_low`, `lot_self_bid`, `missing_keys`, `no_liquidity`, `office_item_not_owned`, `otc_min_ticket`, `otc_price_out_of_range`, `profile_confirmation_mismatch`, `provenance_ineligible`, `scenario_limit_exceeded`, `self_match`, `upgrade_chance_too_low`, `upgrade_item_unavailable`, `upgrade_target_invalid`, `upgrade_target_too_cheap`, `upgrade_too_many_items`, `wanted_criteria_mismatch`, `wanted_no_match` |
| 401 Unauthorized | `unauthorized` |
| 403 Forbidden | `contact_locked`, `forbidden`, `path_locked`, `prerequisites_not_met`, `trust_too_low` |
| 404 Not Found | `agent_not_found`, `armory_offer_not_found`, `auto_buy_rule_not_found`, `challenge_not_found`, `code_not_found`, `collection_not_found`, `contact_not_found`, `container_not_openable`, `event_not_found`, `game_case_not_found`, `gazette_not_found`, `image_not_found`, `instance_not_found`, `instrument_not_found`, `insurance_policy_not_found`, `interbank_loan_not_found`, `interbank_offer_not_found`, `ladder_not_found`, `locker_not_found`, `lot_not_found`, `news_not_found`, `not_found`, `offer_not_found`, `order_not_found`, `otc_desk_not_found`, `partner_not_found`, `prediction_market_not_found`, `profile_not_found`, `quest_not_found`, `quiet_deal_not_found`, `rfq_quote_not_found`, `rfq_request_not_found`, `rival_not_found`, `rule_not_found`, `sku_not_found`, `stream_disabled`, `trace_revision_unavailable`, `trace_tick_unavailable`, `wanted_ad_not_found` |
| 409 Conflict | `already_certified`, `already_in_league`, `already_redeemed`, `armory_insufficient_credits`, `armory_offer_value_limit`, `armory_pass_limit`, `armory_redeem_limit`, `business_disabled`, `catching_up`, `certification_limit`, `challenge_limit`, `challenge_not_available`, `choice_required`, `code_exists`, `collateral_locked`, `credit_loan_exists`, `credit_no_loan`, `daily_contract_limit`, `game_case_unavailable_event`, `game_case_unavailable_season`, `house_credit_budget_exceeded`, `idempotency_key_reused`, `insufficient_battle_bots`, `insufficient_shop_value`, `instrument_cap_exceeded`, `instrument_disabled`, `insurance_disabled`, `insurance_insolvent`, `interbank_disabled`, `item_not_tradable`, `job_limit`, `limit_reached`, `locker_limit`, `lot_has_bids`, `lot_limit`, `lot_not_open`, `ltv_exceeded`, `margin_grace_active`, `market_closed`, `market_events_disabled`, `market_quote_stale`, `no_active_session`, `not_in_league`, `offer_not_pending`, `office_item_locked`, `order_limit`, `order_not_open`, `otc_limit`, `paused_required`, `population_already_initialized`, `population_disabled`, `population_not_initialized`, `prediction_cap_exceeded`, `pricebook_busy`, `profile_already_retired`, `profile_delete_blocked`, `profile_limit`, `profile_name_taken`, `profile_retired`, `quest_not_available`, `quest_not_completed`, `quiet_cooling_off`, `quiet_deal_not_pending`, `quiet_limit`, `realism_disabled`, `rfq_disabled`, `rfq_not_open`, `scenario_disabled`, `session_active`, `session_mismatch`, `shop_trade_conflict`, `stale_season_claim`, `telemetry_disabled`, `tracker_full`, `vault_buyback_suspended`, `vault_checkout_conflict`, `vault_intake_full`, `vault_offer_stale`, `vault_out_of_stock`, `vault_quota_exceeded`, `vault_reserve_low`, `wanted_ad_closed` |
| 410 Gone | `armory_offer_expired`, `code_revoked`, `expired` |
| 413 Payload Too Large | `payload_too_large` |
| 415 Unsupported Media Type | `unsupported_media_type` |
| 422 Unprocessable Entity | `invalid_request` (JSON decoded but required field/type invalid) |
| 429 Too Many Requests | `rate_limited` (read/mutation rate limit, client-error reporting or operator-auth throttling; includes `Retry-After`) |
| 500 Internal Server Error | `cookie_error`, `image_unavailable`, `internal_error`, `telemetry_export_too_large` |
| 503 Service Unavailable | `games_unavailable`, `sse_unavailable` (concurrent `/api/events` subscriber cap reached), `writer_lock_lost` (mutating API calls after this process lost the PostgreSQL writer lock; `/api/ready` also uses HTTP 503 with its readiness JSON shape) |
| 504 Gateway Timeout | `request_timeout` (safe non-SSE `GET`/`HEAD` request exceeded `REQUEST_TIMEOUT_SECS`; mutations are not cancelled) |

## Health

### `GET /api/health`

Liveness, database reachability and loaded data versions/counts. No auth.

**200 OK**

```json
{
  "status": "ok",
  "version": "0.1.0",
  "database": "ok",
  "catalog_version": "1.0.0",
  "content_version": "1.0.0",
  "catalog_counts": { "categories": 17, "rarities": 19, "collections": 110, "base_items": 17969, "skus": 38330, "containers": 473 },
  "content_counts": { "contacts": 12, "quests": 271, "titles": 28, "world_events": 5, "flash_events": 19, "macro_events": 6, "predictions": 12, "rival_challenges": 8, "firms": 28, "office_items": 28 }
}
```

`database` is `"ok"` when the last bounded `SELECT 1` probe succeeded and
`"unavailable"` when no database is configured or the probe failed. `status`
is `"ok"` while the process serves requests; `/api/health` is a liveness
probe and always returns HTTP 200 while the process is serving.
`catalog_version`, `content_version`, `catalog_counts` and `content_counts`
mirror the loaded `DATA_DIR` files; `/api/bootstrap` exposes the same
versions/counts with the public config subset.

### `GET /api/ready`

Readiness probe for container orchestration and deploy gates. No auth.
Returns **200 OK** only when the configured snapshot store/database is
reachable, the most recent snapshot save has not failed, (in PostgreSQL mode)
this process still holds its exclusive writer advisory lock, and no chunked
catch-up worker exited while leaving a session stuck `catching_up` or restart
recovery progress pending; otherwise
returns **503 Service Unavailable** with the same JSON shape and
`ready: false`. Database and writer-lock probes run concurrently under bounded
timeouts (worst case ~2 s, below the 5 s Compose healthcheck timeout).

**200 OK (PostgreSQL)**

```json
{
  "status": "ready",
  "ready": true,
  "version": "0.1.0",
  "store": "postgres",
  "database": "ok",
  "persistence": "ok",
  "writer_lock": "ok"
}
```

**200 OK (in-memory dev/E2E mode)**

```json
{
  "status": "ready",
  "ready": true,
  "version": "0.1.0",
  "store": "memory",
  "database": "not_configured",
  "persistence": "ok",
  "writer_lock": "not_applicable"
}
```

**503 Service Unavailable** (for example database probe failed and/or the last
snapshot save failed)

```json
{
  "status": "not_ready",
  "ready": false,
  "version": "0.1.0",
  "store": "postgres",
  "database": "unavailable",
  "persistence": "failed",
  "writer_lock": "lost",
  "reason": "database_unavailable,persistence_failed,writer_lock_lost"
}
```

Fields: `store` is `"postgres"` or `"memory"`; `database` is `"ok"`,
`"unavailable"` (configured PostgreSQL probe failed) or `"not_configured"`
(explicit memory mode); `persistence` is `"ok"` or `"failed"` (the most
recent snapshot save failed); `writer_lock` is `"ok"` (the dedicated
PostgreSQL advisory-lock connection is healthy and still owns the lock),
`"lost"` (the lock connection/probe failed or the lock is no longer owned), or
`"not_applicable"` (in-memory single-process mode, no cross-process guard);
`reason` is omitted when ready. Possible reasons are `database_unavailable`,
`persistence_failed`, `writer_lock_lost` and `catchup_worker_failed`
(comma-separated). After a failed
save the `persistence: "failed"` marker clears only on the next successful
store save (a committed mutation, coalesced tick save, catch-up checkpoint,
shutdown save or operator reset) — probing `/api/ready`, idempotent replays
and no-op requests do not clear it. A failed coalesced tick save re-arms the
pending flag and retries with bounded exponential backoff (`TICK_PERSIST_INTERVAL_MS`
doubling up to 30 s) while readiness remains failed. In a fully quiescent world
(no active session/ticks and no writes) readiness can stay 503 after database
recovery until the next retry/write succeeds; this is deliberate fail-closed
behavior. Losing the writer lock is sticky/fail-closed: `/api/ready` returns
`503` with `writer_lock: "lost"` (the probe re-checks `pg_locks` on the held
connection within a 2 s bound and never flips the guard healthy again),
mutating endpoints fail closed with HTTP `503` `writer_lock_lost` without
changing the stored or in-memory world, and background tick/idle/catch-up
workers stop; `/api/health` remains liveness-only (HTTP 200 while serving).
The server does not auto-reacquire a lost lock — restart it after confirming
no other API writer is running. If the catch-up worker exits while its
session is still `catching_up` or restart recovery progress is still pending,
`/api/ready` reports `reason: "catchup_worker_failed"` until restart recovers
catch-up from the persisted progress. Production
startup is fail-closed: when `DATABASE_URL` is set, an unreachable database,
a writer lock already held by another API/reset process (`WriterLockHeld`) or
a migration error aborts startup instead of falling back to memory. With
`DATABASE_URL` set, the API takes the fixed database-scoped advisory lock
before migrations/world load, probes it before load, before both direct
bootstrap snapshot saves and before serving, and holds it until shutdown
after the final snapshot save; operational details are in
[`docs/DEPLOY.md`](DEPLOY.md). The in-memory store requires no `DATABASE_URL`
**and** explicit `ALLOW_MEMORY_STORE=1` (local dev/E2E only).

## Observability

Public read-only diagnostics for operators on the private LAN. These endpoints
never expose profile names/ids, balances, cookies, operator keys, voucher codes
or request headers. `/api/health` remains the process liveness probe and
`/api/ready` reports readiness (persistence, catch-up and writer-lock state).

### `GET /api/metrics`

Bounded process-local counters and public world scalars. No auth; JSON
(`Content-Type: application/json`). Counters are in-memory and reset on process
restart. World scalars are copied under a short world lock and the lock is
released before the response is built; no game state is mutated.

**200 OK**

```json
{
  "status": "ok",
  "version": "0.1.0",
  "started_at_ms": 1766200000000,
  "uptime_ms": 123456,
  "http": {
    "requests_total": 42,
    "responses_4xx_total": 2,
    "responses_5xx_total": 0,
    "in_flight": 1,
    "latency_ms_sum": 310,
    "latency_ms_max": 85
  },
  "world": {
    "revision": 17,
    "world_time_ms": 1766200000000,
    "ticks_processed": 0,
    "active_session": false,
    "speed": 1,
    "catching_up": false,
    "active_profiles": 3,
    "active_booms": 1,
    "active_campaigns": 1,
    "active_promos": 2,
    "bots": 12
  },
  "persistence": {
    "store": "postgres",
    "last_saved_revision": 17,
    "save_success_total": 18,
    "save_failure_total": 0,
    "last_save_duration_ms": 14,
    "last_save_success_ms": 1766200123000,
    "last_save_failure_ms": null,
    "world_lock_wait_ms_last": 0,
    "world_lock_wait_ms_max": 3,
    "save_attempted": 20,
    "save_succeeded": 18,
    "save_failed": 0,
    "save_skipped_unchanged": 2,
    "save_skipped_stale": 0,
    "tick_persist_requests": 55,
    "tick_persist_coalesced": 40,
    "tick_persist_flushes": 15,
    "last_serialize_ms": 2,
    "last_store_save_ms": 11,
    "last_serialized_bytes": 248320,
    "last_stored_bytes": 57012,
    "last_save_lock_wait_ms": 0,
    "max_save_lock_wait_ms": 4,
    "last_world_lock_wait_ms": 0,
    "max_world_lock_wait_ms": 3,
    "last_world_lock_hold_ms": 1,
    "max_world_lock_hold_ms": 2
  },
  "sse": {
    "subscribers": 1,
    "connections_total": 4,
    "resyncs_total": 0,
    "replayed_events_total": 2,
    "events_broadcast_total": 25
  },
  "client_errors": {
    "accepted_total": 0,
    "rate_limited_total": 0
  },
  "read_model_builds": 0
}
```

- `http.requests_total` counts requests started (including the current metrics
  scrape); `in_flight` includes the current scrape until its response
  completes. `responses_4xx_total`/`responses_5xx_total` count completed error
  responses and `latency_ms_sum`/`latency_ms_max` cover completed requests.
- `world.active_profiles` counts non-retired profiles; `active_campaigns`
  counts campaigns whose window is active at the stored `world_time_ms`;
  `active_promos` counts active promo records; `active_booms` and `bots` count
  stored records. No profile-scoped data is returned.
- `persistence.store` is `"postgres"` when a database pool is configured and
  `"memory"` otherwise. `save_success_total`/`save_failure_total` and
  `last_save_duration_ms` are the compatibility view of
  `save_succeeded`/`save_failed`/`last_save_duration_ms` from the shared
  `PersistenceStats` snapshot; `save_success_total` counts persisted commits
  after bootstrap and `last_saved_revision` includes the bootstrap snapshot.
  `world_lock_wait_ms_last`/`world_lock_wait_ms_max` mirror
  `last_world_lock_wait_ms`/`max_world_lock_wait_ms`. The remaining `save_*`,
  `tick_persist_*`, lock wait/hold and serialization/store-duration fields
  expose the full bounded tick-coalescing and readiness persistence counters
  (same source as `AppState::persistence_metrics()`).
  `last_serialized_bytes` is the uncompressed canonical JSON length and
  `last_stored_bytes` is the compressed encoded snapshot envelope length
  persisted to `world_state.state`.
- `sse.subscribers` and `sse.connections_total` come from the SSE hub
  (`SseHub::subscriber_count()`/`connections_total()`), not the legacy raw
  broadcast channel; `resyncs_total` counts emitted `resync_required` events,
  `replayed_events_total` counts events replayed to reconnecting clients and
  `events_broadcast_total` counts broadcast events emitted.
- `read_model_builds` counts expensive read-model builds executed after
  conditional-`GET` misses (a cached `304` does not increment it).

### `POST /api/client-errors`

Best-effort client crash/error reporting used by the web `ErrorBoundary`. No
auth or cookie required; JSON bodies are capped at **16 KiB** (larger bodies
return `413 payload_too_large`).

**Request body**

```json
{
  "message": "boom from render",
  "stack": "Error: boom from render\n    at ...",
  "component_stack": "at Component ...",
  "path": "/market"
}
```

`message` is required and must be non-empty after trimming/sanitizing. Server
sanitization strips control characters (including newlines), truncates
`message` to 500 characters and `stack`/`component_stack` (accepted as
`component_stack` or `componentStack`) to 2,000 characters, strips any query
string/fragment from `path`, redacts path segments following a `codes` segment
and bounds `path` to the access-log path limit. Reports are logged at `warn`
level with the sanitized fields and the request id, never stored or echoed.
The endpoint is rate limited to **10 accepted reports per 60 s window per
process**; further reports return `429 rate_limited`.

**204 No Content** (empty body) on success. **400 `invalid_request`** for an
empty message; **429 `rate_limited`** when rate limited; standard extractor
errors apply for malformed JSON (`400 invalid_request`), missing/wrong field
types (`422 invalid_request`), wrong content type (`415
unsupported_media_type`) and oversized bodies (`413 payload_too_large`).

The web client sends only the sanitized payload with `credentials: "omit"`,
strips query/hash from the path and does not include cookies, storage or
headers. `VITE_CLIENT_ERROR_ENDPOINT` overrides the endpoint (default
`/api/client-errors`; set `off` to disable client reporting at build time).

## Bootstrap & world

### `GET /api/bootstrap`

Public config subset for the app shell and profile picker. No auth.

**200 OK**

```json
{
  "catalog_version": "1.0.0",
  "content_version": "1.0.0",
  "catalog_counts": {
    "categories": 17,
    "rarities": 19,
    "collections": 110,
    "base_items": 17969,
    "skus": 38330,
    "containers": 473
  },
  "content_counts": {
    "contacts": 12,
    "quests": 271,
    "titles": 28,
    "world_events": 5,
    "flash_events": 19,
    "macro_events": 6,
    "predictions": 12,
    "rival_challenges": 8,
    "firms": 28,
    "office_items": 28
  },
  "categories": [
    { "id": "knives", "name": "Knives", "slug": "knives", "order": 1 }
  ],
  "difficulties": [
    {
      "id": "casual",
      "name": "Casual",
      "description": "Gentler bots and bigger promos.",
      "starting_market_cents": 100000,
      "starting_vault_cents": 100000,
      "seller_fee_tiers": [{ "below_gross_cents": null, "rate_bps": 300 }],
      "vault_base_markup_bps": 1000,
      "vault_base_buyback_margin_bps": 1200
    }
  ],
  "clock": {
    "tick_ms": 300000,
    "speed_presets": [1, 5, 10, 25, 100, 250, 1000],
    "offline_catchup_speed": 1,
    "heartbeat_seconds": 10,
    "inactive_end_seconds": 30
  },
  "active_session": null,
  "server_time_ms": 1766210000000,
  "campaign_summary": {
    "active_campaigns": 5,
    "upcoming_campaigns": 1,
    "active_promos": 29,
    "active_boom_kinds": ["sticker_boom"],
    "headline": {
      "id": "camp_00000001", "kind": "sticker_boom", "title": "Sticker Boom",
      "badge": "UP TO -50%", "theme": "sticker_boom", "accent": "#38bdf8",
      "discount_bps": 5120, "ends_at_ms": 604886400000, "countdown_ms": 43200000
    }
  },
  "games": {
    "available": true,
    "version": "1.0.0",
    "case_count": 100,
    "season_count": 4
  }
}
```

`active_session` is either `null` or a `SessionInfo`. Exact catalog/content
counts reflect the loaded data files. `campaign_summary` is the Batch P shell
ticker summary (active/upcoming hero campaigns, active promo count, active
boom kinds and the headline campaign). `games` reports the optional
`DATA_DIR/games.json` artifact loaded fail-closed at bootstrap: `available` is
`false`, `version` is `null`, and counts are `0` when the file is absent;
otherwise `version` is the artifact games version with loaded case and season
counts.

### `GET /api/world/status`

Public clock/revision/session summary; polled as an SSE fallback and during
catch-up. No auth.

**200 OK**

```json
{
  "world_time_ms": 1766210000000,
  "revision": 5,
  "server_time_ms": 1766210000500,
  "active_session": null,
  "active_profile_id": null,
  "active_profile_name": null,
  "speed": 1,
  "session_ended_at_ms": 1766210000000,
  "catching_up": false,
  "ticks_processed": 2,
  "catalog_version": "1.0.0",
  "content_version": "1.0.0",
  "last_catchup": {
    "elapsed_real_ms": 0,
    "game_ms": 0,
    "ticks": 0,
    "completed_at_ms": 1766210000000,
    "world_time_ms": 1766210000000
  }
}
```

Batch P adds `active_boom_kinds` (e.g. `["sticker_boom"]`), `active_booms`
(BoomView rows with `id`, `template_id`, `kind`, `title`, `description`,
`target_mode`, `categories`, `collections`, `targets`, `phase`
(`rise|unwind`), `started_at_ms`, `ends_at_ms`, `countdown_ms`,
`progress_bps`, `reference_rise_bps`, `demand_rise_bps`,
`reference_applied_bps`, `demand_applied_bps`, `attention_bps`,
`supply_wave_qty`, `supply_injected_qty`, `promo_campaign_id`, `is_bust`,
`active`) and `campaign_summary` (same shape as `/api/bootstrap`). Active boom
events also appear in `active_events` (tier `boom`) and their kinds appear in
`active_event_kinds`. `active_boom_kinds`, `active_booms`, `active_event_kinds`,
`active_events`, `campaign_summary`, `week_index`, `day_index` and
`index_summary` are all computed at the effective projected time; an ended
boom drops out of every one of them immediately.

`speed` is the active session speed or `1` while idle. While a session is
active, `world_time_ms` is the stored clock; while idle (no active session),
`world_time_ms` (along with `week_index`, `day_index`, active events and
`index_summary`) is a read-only projection adding elapsed real time at the
offline x1 speed since `last_clock_real_ms`, without mutating world state.
The actual offline catch-up still runs on the next session select or restart
(active-session restart recovery only; an idle snapshot is not caught up).
`last_catchup` is `null` until an offline catch-up has run. `catching_up` is `true` while
session-owned deferred catch-up or bounded startup/restart recovery is running
(`active_session` is `null` during restart recovery); `catchup_progress` carries
`{profile_id, total_ticks, processed_ticks, progress_bps, world_time_ms,
target_world_time_ms, elapsed_real_ms, game_ms, start_real_ms,
target_real_ms}` (or `null` when idle). Task 11 also adds `regime`,
`regime_probabilities_bps` and `index_summary`.

## Profiles

### `GET /api/agents`

Public generated/registered agent directory (no auth; no private account,
order, balance or raw actor-id fields). Query parameters: `query` (optional
case-insensitive search over id/slug/name/archetype/tagline/bio/initials, max
100 chars), `archetype` (optional canonical archetype id), `status` (optional
`active` | `former` | `bankrupt` | `retired` | `all`; `former` matches every
archived non-active agent), `limit` (default 20, clamped to 100), and `cursor`
(exclusive id cursor, max 160 chars, for stable id-ascending tie-break
pagination). Invalid parameters return `400 invalid_request`.

**200 OK** — `items` holds public agent profiles: `id, slug, name, archetype,
archetype_label, initials, avatar_color, tagline, bio, strategy_traits,
home_categories, risk_profile, capital_tier, status, is_former, is_analyst,
joined_at_ms, became_former_at_ms, tenure_ms, public_stats {prints,
volume_cents, buy_cents, sell_cents, last_print_ms, skus[<=12]}` and
`recent_prints[<=8]` (`tape_id, world_time_ms, sku, item_name, qty,
unit_price_cents, gross_cents, venue, role, counterparty_name`). T32 additive
public metadata fields: `strategy_style, risk_tolerance_bps, horizon_ticks,
career_tier, promotions, demotions, reputation, trust_bps, parent_firm_id,
lineage_root_id, aliases[<=16], rebrand_history[<=8], career_history[<=8],
npc_rivalries[<=6], npc_challenges[<=6]`, plus T33 `faction_id/faction_name`
when narratives are enabled. Old names/slugs in `aliases` resolve back to the
stable firm id/actor and archived public stats; alias history evicts oldest
entries past the bounded 8-per-type cap (DTO cap 16). Response
envelope is `{items, total, limit, next_cursor, revision, world_time_ms}`.
Archived former/bankrupt/retired agents remain listed and resolvable via
bounded `FormerAgent` tombstones (capped by
`simulation.population.max_archived`, deterministic oldest-first pruning).
Pruned tombstones leave a compact durable frozen marker so their actor/status
stays inactive and never falls back to static content; residual account cash
and inventory are swept to House Treasury / House Liquidation with matching
ledger transfers at prune time.

### `GET /api/agents/{id}`

Public agent profile for any active or archived agent id (no auth; same
non-private fields as the directory item, flattened under the response root
with `revision` and `world_time_ms`). Unknown ids return
`404 agent_not_found`; retired/bankrupt agents return their archived status,
`is_former: true` and bounded public tape history.

### `GET /api/narratives`

Public config-gated faction/syndicate metadata read model (Task T33, no auth).
Response fields: `enabled, factions[{id, name, kind, motto, alignment_traits,
member_ids[<=64], archived_member_ids[<=128], member_count, active_member_count,
archived_member_count, member_accounts, leader_id, public_volume_cents,
public_prints, trade_count, influence_bps, created_at_ms, updated_at_ms}]`,
`inter_faction_flows[{key, faction_a, faction_b, faction_a_name, faction_b_name,
volume_cents, trade_count, last_trade_ms}]`, `arcs[{id, season_index, title,
theme, rotation, campaign, leader_faction_id, leader_faction_name, summary,
started_at_ms, updated_at_ms}]`, `legacy_entry_count, revision, world_time_ms`.
Factions are metadata only: each member keeps its own separate ledger account
(no shared/pooled wallet); stats are derived deterministically from the real
public tape. With `simulation.narratives_enabled=false` returns
`enabled:false` and empty arrays without mutating state or revision.

### `GET /api/legacy-hall`

Public legacy hall read model (Task T33, no auth): `enabled, entries[<=128]
{firm_id, slug, name, archetype, status, career_tier, reputation, trust_bps,
public_volume_cents, public_prints, aliases, parent_firm_id, archived_at_ms,
obituary, faction_id, faction_name}`, `obituaries[<=200]`, `seasonal_arcs[<=32]`
(same shape as `/api/narratives` arcs), `generated_at_ms, revision,
world_time_ms`. Archived former stats and old aliases remain resolvable through
`/api/agents/{id}`. Disabled config returns `enabled:false` with empty arrays
and no state/API/revision delta.

### `GET /api/actors`

Public actor display-name directory used by frontend feeds (Global Tape, Whale
Watch, Prediction Tape, Pedigree, Wanted/Exchange history) so raw actor ids
never need to be rendered as primary copy. No auth. Lists non-retired profiles,
active and archived bot/former firms, contacts (`contact_*`), house desks
(`vault_trade_desk` / `trade_desk`, `vault_retail`, `vault_buyback`,
`vault_treasury`, `vault_liquidation_desk`) and the legacy venue bots. The
retired backed market maker (`market_maker_core`) is never seeded or listed.
Retired profiles and unknown actors are
never included. Entries are sorted by id. Bounded query params: `limit`
(default 100, clamped to 200), `cursor` (exclusive id), `query` (id/name
search) and `kind` (`profile` | `bot` | `contact` | `venue`). Responses carry
a strong `ETag` with `Cache-Control: public, no-cache, must-revalidate` and
honor `If-None-Match` with `304 Not Modified` (no viewer-specific fields, no
`Vary: Cookie`).

**200 OK**

```json
{
  "items": [
    { "id": "contact_mara_voss", "name": "Mara Voss", "kind": "contact" },
    { "id": "p_0001", "name": "Alice", "kind": "profile" },
    { "id": "vault_retail", "name": "VAULT730 Store", "kind": "venue" }
  ],
  "total": 3,
  "limit": 100,
  "next_cursor": null,
  "revision": 2,
  "world_time_ms": 1766210000000
}
```

### `GET /api/profiles`

Lists non-retired profiles for the picker in creation order. No auth; retired
profiles are excluded (operator endpoints list them).

**200 OK**

```json
{
  "items": [
    {
      "id": "p_0001",
      "name": "Alice",
      "avatar": { "initials": "A", "color": "#a34d7a" },
      "difficulty": "standard",
      "created_at_ms": 1766210000000,
      "last_played_at_ms": null,
      "net_worth_cents": 70000
    }
  ],
  "total": 1,
  "active_session": null,
  "revision": 2,
  "server_time_ms": 1766210000000
}
```

### `GET /api/profiles/{id}/public`

Public trader profile/showcase read model (no auth). Returns the profile's
display name/avatar/difficulty, earned titles (name/description/kind),
achievement count, live net worth and realized P&L, check-in streak, league
division, cosmetic office theme/visits, showcased office items and up to eight
recent public Global Tape prints involving the profile (Quiet Desk never
appears on the tape). Never returns private balances history, orders,
watchlists, notifications or quiet data. Errors: `404 profile_not_found`.

### `POST /api/profiles`

Creates a profile with difficulty starting balances, default lockers and
contact trust state. Allowed only when **no session is active**; when another
profile is playing, returns `409 session_active` with `error.active_profile`.
No auth.

**Request**

```json
{
  "name": "Alice",
  "difficulty": "standard",
  "avatar": { "initials": "A", "color": "#a34d7a" }
}
```

- `name`: trimmed, 1–24 characters, no control characters; must not match a
  non-retired profile's name case-insensitively (names become reusable after
  retirement).
- `difficulty`: `casual` | `standard` | `hardcore` (immutable).
- `avatar`: optional; `initials` 1–2 alphanumeric characters, `color`
  `#rrggbb`. Derived deterministically from the name when omitted.

**201 Created**

```json
{ "revision": 3, "profile": { "id": "p_0001", "name": "Alice", "net_worth_cents": 70000 } }
```

**Errors:** `400 invalid_name`, `400 invalid_avatar`, `400
invalid_difficulty`, `400 invalid_request`; `409 profile_name_taken`, `409
profile_limit` (12 non-retired profiles), `409 session_active` (+
`active_profile`); `413 payload_too_large`; `500 internal_error`.

## Sessions

### `POST /api/session/select`

Starts the single active session for a profile, enforces the one-session
rule, applies offline catch-up at exactly **x1** from the last persisted clock
anchor, resets online speed to the default (`1`), sets the signed
`vault_session` cookie and persists the snapshot. No cookie required (a
browser can switch profiles).

**Request**

```json
{ "profile_id": "p_0001", "replace": false }
```

- `replace` defaults to `false`. When another profile is playing and
  `replace` is `false`, the call fails with `409 session_active` (plus
  `error.active_profile`). With `replace: true`, the previous session ends
  first (its cookie becomes stale) and the new session starts immediately in
  the same world.

**200 OK** (also sends `Set-Cookie: vault_session=...; Path=/; HttpOnly;
SameSite=Lax; Max-Age=<SESSION_MAX_AGE_HOURS*3600>[; Secure]`; default
`Max-Age=604800`)

```json
{
  "revision": 4,
  "session": {
    "session_id": "s_000001_1a2b3c4d",
    "profile_id": "p_0001",
    "profile_name": "Alice",
    "speed": 1,
    "started_at_ms": 1766210000000,
    "last_heartbeat_ms": 1766210000000,
    "catching_up": false
  },
  "profile": { "id": "p_0001", "name": "Alice", "net_worth_cents": 70000 },
  "offline": {
    "elapsed_real_ms": 120000,
    "game_ms": 120000,
    "ticks": 0,
    "world_time_ms": 1766210120000
  },
  "world_time_ms": 1766210120000,
  "offline_report": null,
  "offline_report_pending": false
}
```

Task 11 adds `offline_report` (compact summary when catch-up completed
synchronously) and `offline_report_pending` (`true` when deferred catch-up is
running and the full report will be available from `GET /api/offline-report`
after `catching_up` becomes `false`). While `catching_up` is true, session
mutations, `POST /api/profiles`, `POST /api/session/leave`/`select`/`heartbeat`,
speed changes, code redemption, trading/preview mutations and other
writable-session endpoints return `409 catching_up`. During session-owned
catch-up the active session still exists, so public and session-scoped reads
remain available; during startup/restart recovery `active_session` is `null`,
so only public read-only GETs (`/api/world/status`, `/api/profiles`,
`/api/bootstrap`, public market/catalog/regime reads, `/api/health`, images)
remain available, while session-scoped GETs (`GET /api/credit*`,
`GET /api/predictions/positions`, `GET /api/offline-report`, inventory/wanted/
Exchange/Lot/Quiet session reads) return `409 no_active_session`. A concurrent
select/leave during catch-up is rejected with `409 catching_up`; session
progress is bound to the owning session token, startup progress is persisted
for restart resume, and stale progress is cleared on restart.

**Errors:** `404 profile_not_found`; `409 session_active` (+
`active_profile`), `409 profile_retired`; `500 internal_error`.

### `POST /api/session/leave`

Ends the active session, advances the world clock at the current speed up to
the request time, sets `session_ended_at_ms`, returns speed to `1`, persists,
broadcasts a `session` event and clears the cookie (`Max-Age=0`). Cookie auth
required and must match the active session.

**200 OK** (sends `Set-Cookie: vault_session=; ...; Max-Age=0`)

```json
{ "revision": 6, "session_ended_at_ms": 1766210000000, "world_time_ms": 1766210000000 }
```

**Errors:** `401 unauthorized`; `409 no_active_session`, `409
session_mismatch`, `409 profile_retired`; `500 internal_error`.

### `POST /api/session/heartbeat`

Records a heartbeat for the active session; the idle watchdog ends the
session after `session.inactive_end_seconds` (30 s) without one and returns
speed to x1. Cookie auth required; expired beyond the configured session
lifetime returns `401 unauthorized`. When the presented cookie is at least
half of `SESSION_MAX_AGE_HOURS` old, the response also sends a refreshed
`Set-Cookie` with the same profile/session and a new `issued_at_ms` (rolling
refresh during an active session). Does not change `revision` or persist by
itself.

**200 OK**

```json
{
  "ok": true,
  "revision": 4,
  "world_time_ms": 1766210000000,
  "session": { "session_id": "s_000001_1a2b3c4d", "last_heartbeat_ms": 1766210010000 },
  "server_time_ms": 1766210010000
}
```

**Errors:** `401 unauthorized`; `409 no_active_session`, `409
session_mismatch`, `409 profile_retired`.

## Speed & profile detail

### `POST /api/world/speed`

Changes the active session speed preset (affects the whole world). Requires a
valid active-session cookie. Allowed presets come from `config.json`:
`1, 5, 10, 25, 100, 250, 1000`. Persists and broadcasts a `session` event.

**Request:** `{ "speed": 25 }`

**200 OK:** `{ "revision": 7, "speed": 25, "world_time_ms": 1766210000000 }`

**Errors:** `401 unauthorized`; `400 invalid_speed`; `409 no_active_session`,
`409 session_mismatch`, `409 profile_retired`; `500 internal_error`.

### `GET /api/me`

Full summary of the profile bound to the active session cookie. Requires the
valid active-session cookie.

**200 OK**

```json
{
  "id": "p_0001",
  "name": "Alice",
  "avatar": { "initials": "A", "color": "#a34d7a" },
  "difficulty": "standard",
  "created_at_ms": 1766210000000,
  "last_played_at_ms": 1766210000000,
  "retired": false,
  "balances": { "market_cents": 35500, "vault_cents": 35000 },
  "escrow": { "market_cents": 0, "vault_cents": 0 },
  "net_worth_cents": 70500,
  "external_inflow_cents": 70500,
  "inventory_fvm_cents": 0,
  "inventory_cost_basis_cents": 0,
  "unrealized_pnl_cents": 0,
  "realized_profit_cents": 0,
  "debt_cents": 0,
  "settings": {},
  "flags": [],
  "titles": [],
  "achievements": [],
  "lockers": [
    { "id": "locker_1", "name": "Main Shelf", "icon": "shelf", "color": "#8b5a2b" }
  ],
  "auto_file_rules": [],
  "lock_rules": {
    "purchase_lock_ms": 1800000,
    "reward_lock_ms": 21600000,
    "offer_expiry_ms": 43200000,
    "trade_lock_multiplier_default_bps": 10000
  },
  "contacts": {
    "mara_voss": { "xp": 0, "level": 1, "unlocked": true }
  },
  "login_streak_days": 1,
  "best_login_streak_days": 1,
  "last_login_day": 7000,
  "price_alerts": [
    { "sku": "sticker-34_stack", "above_cents": 5000, "below_cents": 2500, "above_triggered": false, "below_triggered": false }
  ],
  "recent_notifications": [
    {
      "id": 1,
      "at_ms": 1766210000000,
      "world_time_ms": 1766210000000,
      "kind": "code_redeemed",
      "title": "Code redeemed",
      "message": "Voucher code credited to your market balance.",
      "read": false,
      "read_at_ms": null
    }
  ],
  "recent_journal": [
    {
      "id": 1,
      "at_ms": 1766210000000,
      "world_time_ms": 1766210000000,
      "kind": "profile_created",
      "text": "Profile created"
    }
  ]
}
```

`login_streak_days` / `best_login_streak_days` track consecutive game-day
session check-ins (cosmetic titles `title_streak_week` at 7 and
`title_streak_month` at 30; no cash stipend); `last_login_day` is the last
credited game day index; `price_alerts` mirrors the watchlist target rules.
`net_worth_cents` is available wallets + escrow + live inventory FVM + live
prediction value − debt. `inventory_fvm_cents` and `unrealized_pnl_cents` use
live marks (not cached profile fields); `inventory_cost_basis_cents` is the
inventory cost basis; `unrealized_pnl_cents = inventory_fvm_cents −
inventory_cost_basis_cents`; `realized_profit_cents` is the lifetime realized
trading P&L. `recent_notifications` and `recent_journal` keep up to 20 newest
entries (engine bounds full histories to 100/200 per profile). Notification
rows include `read` (server-persisted) and `read_at_ms` (real UTC ms or
`null`); `trade_lock_expired` rows additionally include optional `lock_scope`
(`market|non_market|both`), omitted for unrelated kinds. `contacts` is keyed
by the twelve fixed contact ids. `lock_rules` are
the active game-time lock durations: `purchase_lock_ms` is the effective
selected trade-hold duration from `world.purchase_lock_ms()` (30 game minutes
for default `game_30m`, or `realism_trade_hold_ms` / 7 days when
`trade_hold_profile` is `realism_7d`, including the active trade-lock
multiplier), plus reward 6 game hours, offer expiry 12 game hours and the
default trade-lock multiplier in bps.

**Errors:** `401 unauthorized`; `409 no_active_session`, `409
session_mismatch`, `409 profile_retired`.

### `GET /api/me/preferences`

Session cookie. Returns `RevisionEnvelope<ProfilePreferences>` — the profile's
bounded T25/T26 bulk action presets and basket templates:
`{ "schema_version": 1, "bulk_presets": [...], "basket_templates": [...] }`.
Defaults are `schema_version: 1` with both arrays empty; unknown profiles return
`404 profile_not_found`, retired profiles `409 profile_retired`, and missing
sessions `401 unauthorized`. Preferences are per profile, carry no secrets, and
never execute economic actions. Defaults are omitted from world snapshots so
legacy snapshot bytes remain unchanged.

- Bulk preset shape: `{id, name, kind: "listing"|"vault_sell",
  price_offset_bps (-5000..=5000), sku_filters (≤20 unique safe SKUs, each
  ≤96 chars), group_qty_cap (1..=10000), sort_by:
  "value"|"float"|"rarity"|"liquidity", sort_dir: "asc"|"desc"}`.
  `id` is `[A-Za-z0-9_-]{1,48}`; `name` is trimmed 1–48 characters; ids and
  names per kind are unique. Applying a preset only fills bulk modal fields
  (price offset, SKU filter, group qty cap, deterministic group sort) and still
  requires the normal preview and explicit execution confirmation.
- Basket template shape: `{id, name, legs: [{sku, qty (1..=1_000_000),
  price_cents (1..=MAX_PRICE_CENTS)}]}` with `1..=10` unique-SKU legs. Each leg
  is a guarded Market limit sell request that the client previews then executes
  sequentially only after explicit confirmation; failures stop/report per leg.
- Caps: max `20` presets and `10` templates per profile, max `32,768` serialized
  bytes, all referenced SKUs validated against the loaded catalog.
- Malformed/malformed-stored documents are rejected by snapshot validation; the
  web client disables preset controls when the preference payload is malformed
  rather than guessing.

### `PATCH /api/me/preferences`

Session cookie + required `X-Idempotency-Key` (scope
`profile.preferences.patch`; canonical hash from the decoded patch). Accepts
`ProfilePreferencesPatch` with optional `schema_version`, `bulk_presets`, and
`basket_templates`; absent fields leave stored arrays unchanged, explicit JSON
`null` is treated the same as absent (no change), and `[]` clears an array.
Unknown fields return `422 invalid_request`; schema, cap, shape,
size or unknown-catalog-SKU violations return `400
invalid_profile_preferences` and are not cached. Success returns
`RevisionEnvelope<ProfilePreferences>`, bumps revision and broadcasts
`profile_preferences_patch`; replays return the original body/revision and key
reuse with a different body returns `409 idempotency_key_reused`.

### `POST /api/me/notifications/read`

Session-protected mutation marking profile notifications read. Body:
`{ "ids": [1, 2], "all": false }` — either a non-empty `ids` list (max 100
ids) or `"all": true` to mark every notification read. Unknown ids are
ignored; notifications that are already read are left unchanged (`read` stays
`true` and their existing `read_at_ms` is preserved). Newly marked
notifications get `read: true` and `read_at_ms` set to the request time
(persisted in the world snapshot, profile-scoped, and broadcast as a `revision`
SSE event `reason: "notifications_read"`). When `all: true` any supplied `ids`
are ignored (no 100-id limit applies).
Faza 4 notification kinds include `watchlist_target_alert` (price target
above/below), `event_started`, `boom_started` / `boom_bust_started`,
`promo_started`, `auto_buy_fill`, `auction_ending_soon` / `liquidation_ending_soon`,
`exchange_offer_received` and `daily_streak`; the web inbox classifies them
under Alerts and deep-links to the owning page. Public SSE `notification`
frames are **generic invalidation hints only**:
`{ type: "notification", revision, world_time_ms }` — no title, message,
profile_id or target/item details ever appear on the public broadcast. Clients
fetch their own private inbox through authenticated `GET /api/me` (the cookie
session).
Response `{ "revision", "world_time_ms", "marked_read", "unread_count" }`;
with `all: false`, `400 invalid_request` when `ids` is empty or longer than 100
entries (with `all: true` the `ids` list is ignored). The single-notification
route parses `id` as unsigned integer and returns the same structured `400
invalid_request` envelope for non-numeric ids (unknown numeric ids return
`200` with `marked_read: 0`). Errors also include the shared session
auth/persistence errors.

### `POST /api/me/notifications/{id}/read`

Session-protected convenience route marking the single notification `id` read
(id numeric). Same response/error contract as above; an unknown id returns
`200` with `marked_read: 0`.

## Auto-Buy (Sniper) rules

Player-scoped persistent rules let a profile automatically buy resting Market
asks that match its predicates and limits. Rules are stored in the world
snapshot (`World.auto_buy`; the field is omitted when no rules exist so legacy
snapshot shape is unchanged) and evaluated deterministically once per tick
boundary after the Market Maker requote. Only executable Market sell limit
orders (including supported bot asks) are eligible; own orders,
Vault, auctions, Exchange and Wanted liquidity are never touched. Purchases
settle through the normal Market matching pipeline: buyer Market balance is
debited atomically, the seller pays the normal fee, items transfer into the
buyer's inventory with the standard Market-scoped purchase lock (`lock_scope: non_market`) and cost basis, and a Global
Tape print plus buyer/seller notifications and journal entries are written. An
additional `auto_buy_fill` profile notification and journal entry are emitted
for each trigger. Insufficient funds, no qualifying ask, cooldown or price /
discount limits never mutate state.

**Rule fields** (`AutoBuyRule`, all amounts integer USD cents; game-time
milliseconds):

- `id` (`abr_000001`), `label` (1–80 printable chars), `enabled`,
  `status` (derived: `active`, `paused`, `expired`, `filled`,
  `budget_exhausted`), `target_name` (resolved display name).
- Selector: exactly one of `sku` (exact SKU) or `base_id` (all variant SKUs of
  the base item).
- Predicates (all supplied predicates are ANDed): `wear` (`fn|mw|ft|ww|bs`),
  `edition` (`normal|stattrak|souvenir`), `float_min_micro` /
  `float_max_micro` (`0..=1000000`, min ≤ max),
  `float_percentile_max_bps` (`1..=10000`; percentile is
  `(float - sku_min) / (sku_max - sku_min) * 10000`, 0 is the lowest/best
  float, e.g. top 1% ≤ 100), `pattern_tier` (`ruby|sapphire|black_pearl|
  emerald|blue_gem|fade|crimson_web|gold`), `phase` (case-insensitive exact
  pattern label e.g. `Ruby` or `Phase 2`), `min_stickers` / `max_stickers`
  (`0..=5`, min ≤ max), `required_sticker_sku` (validated existing sticker
  SKU), optional `required_sticker_slot` (`0..=4`), `certified_only`, `featured_only`, `crafted_only`. Unique-only
  predicates never match stackable SKUs; stackable rules match by SKU.
- Limits: `max_unit_price_cents` (1..=100000000000), optional
  `min_discount_bps` (1..=9000 versus the effective SKU reference price),
  `max_qty_per_fill` (1..=1000; must be 1 for unique SKUs),
  `total_qty` (1..=1000000), `budget_cents` (1..=100000000000), `cooldown_ms`
  (0..=7 game days), optional absolute `expires_at_ms` (future and within 30
  game days of validation).
- Runtime counters/history: `spent_cents`, `filled_qty`,
  `last_trigger_at_ms`, `trigger_count`, bounded newest-last `triggers` (max
  20) with `at_ms`, `tick_index`, `sku`, `qty`, `unit_price_cents`,
  `gross_cents`, `order_id`, `maker_order_id`, `tape_id`, `trade_id`.
  `remaining_budget_cents` and `remaining_qty` are derived in responses.
  Max 20 rules per profile. Rules auto-disable when budget, quantity or expiry
  is exhausted; re-enabling requires raising the relevant limit. Deleting the
  last rule omits the subsystem from future snapshots. Replay of the same tick
  is idempotent across snapshot hydration/restart (`last_tick_index` guard).

**Endpoints** (all require an active session cookie; mutations accept an
optional `X-Idempotency-Key` and return `{ revision, world_time_ms, total,
items, rule?, removed? }`, broadcasting a `revision` SSE event with reason
`auto_buy_rule_*`):

- `GET /api/me/auto-buy-rules` — list current profile rules (sorted by id).
- `POST /api/me/auto-buy-rules` — create from an `AutoBuyRuleRequest` body
  with the configurable fields above (`label`, `enabled=true`, selector,
  predicates, `max_unit_price_cents`, `max_qty_per_fill=1`, `total_qty=1`,
  `budget_cents`, optional `min_discount_bps`, `cooldown_ms`,
  `expires_at_ms`). Errors: `400 invalid_auto_buy_rule`, `400 invalid_price`,
  `404 sku_not_found`, `409 item_not_tradable` (non-tradable target),
  `400 invalid_auto_buy_rule` for limit overflow.
- `PATCH /api/me/auto-buy-rules/{id}` — partial update; omitted fields keep
  their value, nullable fields accept `null` to clear. Same validation;
  `404 auto_buy_rule_not_found`.
- `POST /api/me/auto-buy-rules/{id}/toggle` — body `{}` or
  `{ "enabled": true|false }`; `400 invalid_auto_buy_rule` when enabling an
  exhausted/expired rule, `404 auto_buy_rule_not_found`.
- `DELETE /api/me/auto-buy-rules/{id}` — remove and return its final view
  with `removed: true`; `404 auto_buy_rule_not_found`.

## Portfolio history

### `GET /api/portfolio/history`

Session-protected public-session read (read remains available while deferred
offline catch-up is running). Query `limit` defaults to 90 and is clamped to
`1..=90`. Returns the profile's bounded net-worth history samples, oldest-first:

```json
{
  "profile_id": "p_0001",
  "items": [
    {
      "world_time_ms": 1766210000000,
      "net_worth_cents": 70000,
      "market_balance_cents": 35000,
      "vault_balance_cents": 35000,
      "inventory_value_cents": 0,
      "prediction_value_cents": 0,
      "liabilities_cents": 0,
      "realized_pnl_cents": 0
    }
  ],
  "count": 1,
  "limit": 90,
  "realized_profit_cents": 0,
  "inventory_cost_basis_cents": 0,
  "inventory_value_cents": 0,
  "unrealized_pnl_cents": 0,
  "revision": 2,
  "world_time_ms": 1766210000000
}
```

Samples are recorded at profile creation and at each game day boundary (engine
hook `record_portfolio_day_history`), bounded to the newest 90 per profile.
Inventory FVM and prediction marks are computed live (from current inventory
and market/prediction marks) when recording samples and when serving `/api/me`
and `/api/portfolio/history`, so cached profile marks are never served stale.
`realized_pnl_cents` is the profile's lifetime realized P&L at that sample;
`inventory_value_cents` is inventory FVM and `liabilities_cents` is debt.
**Errors:** session auth errors. **Accepted v1 limitations:** per-item realized
P&L is not stored (portfolio/inventory views expose aggregate realized and
unrealized P&L only), leaderboard ROI/drawdown series and historical
order-book depth are not provided.

## Voucher codes (player)

### `POST /api/codes/redeem`

Redeems an operator voucher code for the profile in the active session.
Requires the valid active-session cookie. The code is trimmed and uppercased;
checks run in order: format/existence, revoked, real-UTC expiry
(`expires_at_ms`), profile non-retired, per-profile once, global redemption
limit. On success the nominal amount is credited in full (no fee) to the
code's wallet, a `CodeRedeem` ledger entry is appended, a notification and
journal entry are recorded, `external_inflow_cents` grows, the snapshot is
persisted and a `notification` SSE event is broadcast. The stored
notification and journal messages are generic and never include the voucher
code string; the code is returned only in the authenticated HTTP response and
never appears in public SSE events.

**Request:** `{ "code": "  vault-abcd-2345 " }`

**200 OK**

```json
{
  "revision": 9,
  "code": "VAULT-ABCD-2345",
  "wallet": "market",
  "amount_cents": 500,
  "balance_cents": 35500,
  "net_worth_cents": 70500,
  "remaining_redemptions": 0,
  "ledger_entry_id": 3,
  "notification_id": 1
}
```

**Errors:**

| Status | `error.code` | When |
| --- | --- | --- |
| 400 | `invalid` | Malformed or unknown code (no details about other profiles) |
| 401 | `unauthorized` | Missing or tampered session cookie |
| 409 | `no_active_session`, `session_mismatch`, `profile_retired` | Cookie is not the active session / profile retired |
| 409 | `already_redeemed` | `per_profile_once` code already used by this profile |
| 409 | `limit_reached` | Global `max_redemptions` reached |
| 410 | `expired` | Real UTC time reached `expires_at_ms` |
| 410 | `code_revoked` | Operator revoked the code |
| 500 | `internal_error` | Snapshot could not be saved |

## Operator

All routes below require `Authorization: Bearer <OPERATOR_KEY>`. Auth
failures return `401 unauthorized` (missing/malformed header) or `403
forbidden` (wrong key) before the handler runs.

### Code view shape

```json
{
  "code": "VAULT-ABCD-2345",
  "wallet": "market",
  "amount_cents": 500,
  "max_redemptions": 1,
  "redemptions": 0,
  "remaining_redemptions": 1,
  "per_profile_once": true,
  "redeemed_by": [],
  "expires_at_ms": null,
  "note": "launch promo",
  "created_at_ms": 1766210000000,
  "revoked": false,
  "revoked_at_ms": null,
  "status": "active"
}
```

`status` is derived at real UTC time: `active`, `expired`, `exhausted` (global
limit reached), or `revoked`.

### `GET /api/operator/codes`

Lists all codes newest-first.

**200 OK:** `{ "items": [CodeView], "total": 1, "revision": 9,
"server_time_ms": 1766210000000 }`

### `POST /api/operator/codes`

Creates a voucher code; generates a unique `VAULT-XXXX-XXXX` string (no
ambiguous `0/O/1/I`) when `code` is omitted. Returns `201 Created`.

**Request**

```json
{
  "code": "GIFT-VAULT",
  "wallet": "vault",
  "amount_cents": 1000,
  "max_redemptions": 2,
  "per_profile_once": false,
  "expires_at_ms": 1766814800000,
  "note": "launch promo"
}
```

- `code`: optional; trimmed/uppercased, 4–32 chars `A–Z`, `0–9`, `-` (no
  leading/trailing or consecutive dashes), at least one alphanumeric.
- `wallet`: `market` | `vault`.
- `amount_cents`: integer `1..=10_000_000` ($0.01–$100,000.00).
- `max_redemptions`: optional default `1`, range `1..=10_000`.
- `per_profile_once`: optional default `true`.
- `expires_at_ms`: optional real UTC milliseconds, must be in the future.
- `note`: optional trimmed plain text ≤200 chars, no control characters.

**201 Created:** `{ "revision": 10, "code": CodeView }`

**Errors:** `400 invalid_wallet`, `400 invalid_amount`, `400
invalid_code_definition`; `409 code_exists`; `500 internal_error`.

### `POST /api/operator/codes/{code}/revoke`

Revokes a code (case-insensitive, normalized). Idempotent; returns the code
with `revoked: true` and `status: "revoked"`. Broadcasts a `revision` event.

**200 OK:** `{ "revision": 11, "code": CodeView }`

**Errors:** `400 invalid` (malformed code string), `404 code_not_found`;
`500 internal_error`.

### `GET /api/operator/profiles`

Lists **all** profiles including retired ones in creation order, with
balances, net worth and `is_playing`.

**200 OK**

```json
{
  "items": [
    {
      "id": "p_0001",
      "name": "Alice",
      "avatar": { "initials": "A", "color": "#a34d7a" },
      "difficulty": "standard",
      "created_at_ms": 1766210000000,
      "last_played_at_ms": 1766210000000,
      "retired": true,
      "retired_at_ms": 1766210000000,
      "balances": { "market_cents": 35000, "vault_cents": 35000 },
      "escrow": { "market_cents": 0, "vault_cents": 0 },
      "net_worth_cents": 70000,
      "is_playing": false
    }
  ],
  "total": 1,
  "active_session": null,
  "revision": 12,
  "server_time_ms": 1766210000000
}
```

### `POST /api/operator/profiles/{id}/retire`

Soft-deletes a profile atomically through a single deterministic engine
cleanup path: ends its session if active (speed → x1, `session_ended_at_ms`
set), cancels every open order/ladder/iceberg and returns their escrow, cancels
open Exchange offers involving the profile (Exchange holds no escrow), cancels
Wanted ads and refunds remaining Vault escrow, cancels open Quiet deals and
releases private item/cash escrow (synthetic Quiet indications are
platform-managed), cancels live Lot House lots/refunds their highest bidder/
returns items, refunds the profile's active bids and drops its lot watches,
settles open prediction positions at current CPMM mark from pool cash then
reserved house bankroll and removes all position rows, closes any credit loan
by repaying from available Vault Balance, booking bounded House bad debt and
releasing all collateral (no liquidation/notification), removes office state,
league membership and active rival assignments/challenges, and clears
watchlist alerts and price-alert targets. Residual escrow is refunded,
`retired` and `retired_at_ms` are set, the profile leaves the public
picker/ranking/leaderboard and the
display name becomes reusable. Bounded history (profile journal, bounded world
ledger tail, public tape, Wanted/Lot records) stays under the stable id while
retired; a later delete/purge removes private profile state but preserves
terminal public history (see delete/purge below). A second retire returns
`409 profile_already_retired` without mutating state.
If the ended session was in deferred catch-up, the real-clock anchor is rebased
by the unprocessed interval so the next session processes the remaining ticks
exactly once; stale catch-up progress is cleared. Broadcasts a `session` event
when the active session ended, otherwise a `revision` event.

**200 OK**

```json
{
  "revision": 13,
  "profile": {
    "id": "p_0001",
    "name": "Alice",
    "retired": true,
    "retired_at_ms": 1766210000000,
    "is_playing": false
  },
  "session_ended": true
}
```

**Errors:** `404 profile_not_found`; `409 profile_already_retired`; `500
internal_error`.

### `POST /api/operator/profiles/{id}/delete`

Permanently deletes one profile atomically (retire cleanup + purge). This is
the Control Room **Delete** action; no player-facing delete exists in the
profile picker. The request body requires typed confirmation:

```json
{ "confirm_name": "Alice" }
```

`confirm_name` is trimmed and must match the profile display name exactly
(case-sensitive); a mismatch returns `400 profile_confirmation_mismatch` and
mutates nothing. Missing/unknown profile ids return `404 profile_not_found`
(also for repeating a delete after the profile was removed). Deleting an
already-retired profile is supported; it skips retirement and directly
re-cleans, verifies quiescence and purges.

If the profile holds the active session, it is ended with the same semantics
as retire (speed → x1, `session_ended_at_ms` set, deferred catch-up window
preserved). The complete retirement cleanup runs first (cancel/refund open
Market orders/ladders/icebergs, Exchange offers, Wanted ads, Quiet deals, Lot
House lots/bids, prediction positions, credit loans/collateral, office/league
rival state and residual escrow; any remaining profile Market/Vault Balance is
remitted back to the external sector with explicit ledger entries so total
cash stays equal to tracked external net inflow). If any open reference still remains after
cleanup the endpoint fails closed with `409 profile_delete_blocked` and a
`blockers` array (for example `["active_session"]`, `["market_orders"]`,
`["wanted_ads"]`, `["live_lots_or_bids"]`) without partial mutation. On
success it removes the profile row and private per-profile state (inventory,
progression, credit account, office/guestbook authorship, trade journal,
offline report, league/rival records, Quiet deals/ledger/exposure/depth,
private Exchange desk offers, private OTC history, rolling vault intake
quotas, idempotency cache entries, MIB signals, code redemption links) and
bumps the revision.

**History policy:** terminal public history is preserved under the deleted
stable id and remains readable: Global Tape prints and public market recent
trades, ledger records, terminal Wanted ads and fills, Lot House
records/bids/settlements, prediction tape entries and active
`profile_upper_half` subject references (resolved/voided markets scrub the
subject). Terminal Exchange offers shared with another local profile are kept
for that counterparty's history. Public actor ids with no remaining profile
row render through the `/api/actors` fallback (`Trader`); leaderboards,
picker, Hall of Fame and active rankings exclude the deleted profile. The
display name remains reusable.

The handler runs through `commit_mutation` (trial clone + atomic snapshot
save). A blocker, validation error, serialization failure or store failure
rolls back completely with no in-memory or persisted mutation. Broadcasts a
`session` event with `reason: "profile_deleted"` when the active session
ended, otherwise a `revision` event.

**200 OK**

```json
{
  "revision": 15,
  "deleted_profile_id": "p_0001",
  "deleted_profile_name": "Alice",
  "session_ended": true,
  "history_preserved": true
}
```

**Errors:** `400 profile_confirmation_mismatch`; `404 profile_not_found`;
`409 profile_delete_blocked` (+ `blockers`); `500 internal_error` (plus
standard `401 unauthorized`/`403 forbidden`). Unlike retire, deleting an
already-deleted profile returns `404 profile_not_found` rather than being
idempotent success; the missing profile is also absent from
`/api/operator/profiles`.

### `POST /api/operator/profiles/purge`

Bounded retention/purge for **retired** profiles (smoke cleanup / retention
sweep). Each selected profile is re-quiesced with the same retirement cleanup
and removed only when it has no remaining open references (orders, offers,
ads, Quiet deals, live lots/bids, credit loan/collateral, prediction
positions, league membership or active rival challenge); non-quiesced
candidates are skipped silently and remain listed.
Removes the profile row plus private per-profile state: owned inventory,
progression, office/guestbook authorship, credit account, trade journal,
offline report, league/rival records, Quiet history/exposure/depth, private
Exchange desk offers, private OTC history, rolling vault intake quotas,
idempotency cache entries and MIB signals. Active profiles are never removed.
Batch purge applies the same
history policy as delete: Global Tape, public market recent trades, ledger
records, terminal Wanted ads/fills, Lot House records/bids/settlements,
prediction tape entries and terminal Exchange offers shared with another
local profile remain by design. Active `profile_upper_half` subject markets
keep their `params.profile_id` reference so a purged profile resolves `NO`
(missing rank) rather than `VOID` (missing parameter); resolved or voided
markets have the reference scrubbed.

The handler runs through `AppState::commit_mutation_if`: skipped/no-op calls
with no cleanup mutation do not serialize or write a snapshot, while any
cleanup or purge mutation is saved atomically before the in-memory world is
swapped. A serialization/store failure rolls the trial back and returns
`500 internal_error` with no in-memory or persisted mutation.

**Request:** `{ "before_ms": 1766210000000, "limit": 100,
"profile_ids": ["p_0001"] }` — all fields optional. Without `before_ms` the
cutoff defaults to `server_time_ms - 30 days`
(`DEFAULT_RETIRED_PROFILE_RETENTION_MS`); `limit` defaults to 100 and is
capped at 500. When `profile_ids` is non-empty only those explicit ids are
considered: ids are deduplicated/sorted by id, and `limit` counts only
successfully purged (retired and quiesced) profiles, so active/missing ids do
not consume the limit (which is used by smoke cleanup). Batch purges without
explicit ids sort by `retired_at_ms` then id.

**200 OK**

```json
{
  "revision": 14,
  "before_ms": 1763618000000,
  "limit": 100,
  "purged_profile_ids": ["p_0001"],
  "purged_count": 1,
  "remaining_retired_profile_count": 0,
  "server_time_ms": 1766210000000
}
```

**Errors:** `500 internal_error` (plus standard `401 unauthorized`/`403
forbidden`). Idempotent: a second call purges nothing and returns `200`.

### `POST /api/operator/world/reset`

Dangerous **dev/test only** reset: verifies `confirm == "RESET"`, builds a
brand-new world (fresh seed unless `seed` is supplied; empty profiles/codes/
ledger; revision `1`, or `2` when the loaded offline PriceBook is applied),
atomically replaces the stored snapshot row
(`WorldStore::replace`, single upsert regardless of prior revision) and swaps
the in-memory world, then broadcasts a `session` event with
`reason: "world_reset"`. Any active session is discarded. A failed store
replacement leaves both the old stored snapshot and old in-memory world
intact (no clear-then-save window).

**Request:** `{ "confirm": "RESET", "seed": 999 }` (`seed` optional u64)

**200 OK:** `{ "revision": 1, "seed": 999, "world_time_ms": 1766210000000,
"server_time_ms": 1766210000000 }`

**Errors:** `400 confirmation_required`; `500 internal_error`.

### `GET /api/operator/economy/summary`

Read-only operator money-supply and macro-ledger summary. Requires
`Authorization: Bearer <OPERATOR_KEY>`. Reports the total cash in profile,
agent/venue and house wallets (including escrow), wallet splits, tracked
external-sector net inflow/issuance/remittance, house fees, minted capital
categories, prediction-pool, config-gated instrument escrow (`instrument_pools_cents`)
and credit-issuance tracking, conservation residual (`total_cents - external_net_inflow_cents`,
zero for a conserved fresh world), wallet/active-agent counts and macro-account
mirrors. No secrets, profile names or PII are included.

**200 OK** (fields flattened at top level)

```json
{
  "revision": 5,
  "world_time_ms": 1766210000000,
  "server_time_ms": 1766210000000,
  "conservation_ok": true,
  "macro_accounts": { "external_sector": -131820000, "vault_treasury": 20000000 },
  "total_cents": 131820000,
  "by_wallet": { "market_cents": 74300000, "vault_cents": 57520000 },
  "profiles_cents": 0,
  "agents_cents": 104820000,
  "prediction_pools_cents": 0,
  "instrument_pools_cents": 0,
  "house_cents": 27000000,
  "escrow_cents": 0,
  "external_net_inflow_cents": 131820000,
  "external_issuance_cents": 131820000,
  "external_remittance_cents": 0,
  "external_sector_balance_cents": -131820000,
  "house_fees_cents": 0,
  "minted_entrant_capital_cents": 0,
  "minted_entrant_inventory_basis_cents": 0,
  "minted_player_capital_cents": 0,
  "minted_venue_seed_capital_cents": 104820000,
  "minted_house_capital_cents": 27000000,
  "credit_net_issuance_cents": 0,
  "minted_investor_capital_cents": 0,
  "investor_buybacks_cents": 0,
  "conservation_residual_cents": 0,
  "wallet_count": 38,
  "active_agent_count": 0
}
```

**Errors:** `401 unauthorized`, `403 forbidden`, `429 rate_limited` (operator
auth failures), `500 internal_error`.

### `GET /api/operator/economy/ledger`

Operator-auth full ledger view. Query parameters: `limit` (default 50, capped
200; `0`/malformed → `400 invalid_request`), opaque offset `cursor`
(`p:<offset>`), `kind` (stable `snake_case` ledger kind from the error/index
vocabulary; unknown → `400 invalid_request`), `wallet` (`market|vault`), and
`profile_id` (bounded 64-byte profile filter). Returns `{revision,
world_time_ms, items, total, limit, next_cursor, has_more}` sorted newest id
first. Each item is `{id, at_ms, world_time_ms, wallet, amount_cents,
balance_after_cents, kind, note, counterparty, profile_id, profile_name}`:
operator rows include the profile id and public profile name, public
counterparty labels and structured USD cents (transfer notes include USD;
some system notes are label-only), but never raw ledger references,
session cookies, secrets or private actor ids. The endpoint is behind the
operator bearer middleware; player-facing reads use the session-scoped
`GET /api/me/economy/ledger` below.

### `GET /api/operator/economy/metrics`

Operator-auth (`Authorization: Bearer <OPERATOR_KEY>`) revision-keyed aggregate
economy observability read model. The response is cached in a bounded
two-entry in-memory cache keyed by `(revision, world_time_ms)` (same pattern as
the Screener cache); repeated reads in one revision return `cache.hit: true`
without rebuilding and without incrementing `read_model_builds`. World resets
clear the cache. Heavy aggregation is bounded (touched SKU states, retained
tape, aggregate counters) and executes while holding the world lock only on a
cache miss. Auth class is explicit (`auth_class: "operator_bearer"`) and the
payload is aggregate-only (`redaction: "aggregate_only_no_pii"`): no profile
names/ids, account labels, private profiles, cookies or secrets are returned.
`runtime.snapshot` byte/save/persistence counters are part of the cached
snapshot and are keyed by `(revision, world_time_ms)`; counters that advance
on a same-revision coalesced save/checkpoint can therefore lag in repeated
cached reads until the world enters a new revision/time cache entry (fresh
`controls`, `server_time_ms`, tick/commit latency on a new step, and alerts
still follow the cache contract).

Top-level sections (all integers in cents/bps/counts; `server_time_ms` and
`controls` are fresh per request, the rest is cached):

- `cache`: `{ key, hit, max_entries: 2 }`; `controls`: `{ paused, tick_ms,
  max_step_ticks: 240, active_session, catching_up, catchup_failed,
  writer_lock_healthy, last_persistence_failed }`.
- `population`: profile counts (`active`, `retired`, `total`) and agents
  (`active`, `archived`, `known`, `by_status`, `by_archetype`,
  `births_total`, `deaths_total`, `bankruptcies_total`,
  `pending_replenishes`). Archived counts uniquely union retained former
  tombstones and frozen markers; lifecycle birth/death counters are additive
  persisted counters.
- `money`: `conservation_ok` plus the full live money-supply snapshot
  (`total_cents`, wallet split, external net inflow/issuance/remittance,
  house fees, minted capital categories, credit net issuance, conservation
  residual, wallet/active-agent counts).
- `fees`: `house_fees_cents`, `profile_fees_cents`, `agent_fees_cents`,
  `predictions_fees_cents`, `tape_seller_fees_cents`.
- `wealth`: aggregate wealth/PnL distribution over non-retired profiles and
  active agents (`participants`, `profiles`, `agents`, `total/mean/min/p10/
  p25/p50/p75/p90/p99/max_net_worth_cents`, `gini_bps` 0..10000 over
  nonnegative net worth, `top_1_share_bps`, `top_10_share_bps`,
  `total/mean_realized_pnl_cents`, `total_unrealized_pnl_cents`,
  `profitable_count`, `losing_count`). Percentiles are nearest-rank over
  sorted nonnegative net worth.
- `venues`: `{ window: "retained_tape", total_fills, total_volume_cents,
  by_venue }` where each venue has `{ fills, qty, volume_cents, fees_cents }`.
  All canonical venues are present; Market/Vault/other public fills come from
  the retained tape window and `quiet` aggregates settled Quiet deals (count,
  max side value, cut fees).
- `market_quality`: catalog/tradable SKU counts, `coverage_bps` (tradable /
  catalog), touched/quoted/executable SKU counts, offer count, aggregate
  bid/ask executable depth units, regime `avg_spread_bps`, median/max spread
  across executable touched SKUs, T40 `volatility_bps`, `depth_score_bps`, and
  V730 index `index_value_micros/change_24h_bps/change_7d_bps/breadth_bps/regime`.
- `supply`: supply-ledger summary flattened (`skus`, `minted_units`,
  `burned_units`, `live_units`, ownership buckets, escrow/locked/collateral,
  `float_units`) plus `float_estimate_skus` and `estimated_float_units`.
- `activity`: `rivalry` (NPC pair stats, rivalry actions/challenges/messages/
  bankrupt firms), `news` (articles, wires, rumors, Gazette issues, active
  events/booms, pending wires/triggers, daily recaps, signal diffusion
  retained/pending/delivered/dropped), `npc_games` (T54 game-demand counters
  flattened with `last_tick`/`tick_actions`), and `seasonality` (deterministic
  calendar/season multiplier fields, burst state and schedule fingerprint).
- `runtime`: `snapshot` (schema version, codec `zstd` format/header bytes,
  32 MiB target, last serialized/stored/journal bytes, compression ratio bps,
  serialize/store/save ms, save/journal/tick-persist counters), `latency`
  (`tick` batch counters `batches_total/ticks_total/last_ms/max_ms/
  latency_ms_sum`, journal `commit_last_ms/max_ms`, save/serialize last ms,
  and additive `histograms`: `{ tick_batch_total_ms, tick_wait_save_lock_ms,
  tick_wait_world_lock_ms, tick_work_ms, ticks_per_batch, tick_backlog_ticks,
  persist_save_lock_wait_ms, persist_serialize_ms, persist_store_save_ms,
  persist_total_ms }`, each an object `{ count, sum, min, max, p50, p95, p99 }`
  of u64 nearest-rank histogram snapshots over fixed bounded buckets; ms
  histograms use millisecond bounds, `ticks_per_batch` and
  `tick_backlog_ticks` use count bounds; tick histograms are recorded per
  bounded lock slice (ticks processed per slice lock hold and due ticks pending
  before it) while `tick.batches_total/ticks_total` count whole `tick_once`
  passes; empty histograms are all zeros),
  `scheduler` (T30/T48 cumulative counters flattened plus `active_agents`,
  per-venue counters and last-tick stats), `deadlines` (T48 stage runs/late/
  missed counters, per-stage ticks, last tick stages/deadline and configured
  tick/catch-up deadlines/fairness window).
- `alerts`: constant thresholds (`conservation_residual_cents: 0`,
  `gini_bps_warn: 6500`, `snapshot_stored_bytes_warn: 33554432`,
  `scheduler_starvation_bps_warn: 1000` with `scheduler_min_actions: 100`,
  `avg_spread_bps_warn: 1500`, `deadline_skips_warn: 1`,
  `save_failure_total_warn: 1`) and sorted active `items`
  (`{ code, severity, metric, observed, threshold, message }`). Alert codes:
  `conservation_residual` (critical), `wealth_gini_high`,
  `snapshot_size_high`, `scheduler_starvation_high`, `market_spread_wide`,
  `deadline_pipeline_skips`, `tick_deadline_exceeded` (max tick latency over
  configured `tick_deadline_ms`), `persistence_save_failed`.

**Errors:** `401 unauthorized`, `403 forbidden`, `429 rate_limited` (operator
auth failures), `500 internal_error`.

### `POST /api/operator/economy/pause`

Operator-auth pause/resume control. Request `{ "paused": true|false, "confirm":
"PAUSE"|"RESUME" }` with the typed confirmation matching `paused` (mismatch
returns `400 confirmation_required`); optional `X-Idempotency-Key` replays the
original response (same key + different body returns `409
idempotency_key_reused`). Pausing persists the world flag, freezes wall-clock
tick advance, offline catch-up and idle timeout while reads remain safe, and
resets the wall-clock anchor/heartbeat so resuming does not leap forward.
Returns `{ revision, world_time_ms, paused, changed }`. Rejected with `409
catching_up` while catch-up is in progress and `503 writer_lock_lost` when the
single-writer guard is unhealthy. Broadcasts a `revision` SSE event with
`reason: "operator_economy_pause"` and logs an audit line (no key/token).

### `POST /api/operator/economy/step`

Operator-auth bounded manual tick step while paused. Request `{ "ticks":
1..=240, "confirm": "STEP" }` with optional `X-Idempotency-Key`. Invalid
confirmation returns `400 confirmation_required`; out-of-range ticks return
`400 invalid_ticks`; stepping while not paused returns `409 paused_required`;
catch-up returns `409 catching_up`; writer-lock loss returns `503
writer_lock_lost`. Advances exactly the requested ticks atomically, persists a
new revision, records tick latency, refreshes the wall-clock anchor/heartbeat
and broadcasts a `tick` SSE event with `reason: "operator_economy_step"`.
Response: `{ revision, world_time_ms, ticks, ticks_processed, paused }`.

### `POST /api/operator/economy/population`

Operator-auth T28a-bounded population control. Request `{ "mode":
"seed"|"scale", "stress": false, "confirm": "SEED"|"SCALE" }` with optional
`X-Idempotency-Key`. Confirmation must match the mode (`400
confirmation_required`); unknown mode returns `400 invalid_request`; `stress`
is seed-only (`400 invalid_request` for scale). `seed` requires the
configured `simulation.population.enabled` flag (`409 population_disabled`),
an uninitialized population (`409 population_already_initialized`) and valid
T28a bands/stress/max_active bounds (validated with `try_population_targets`,
invalid config returns `400 invalid_request`); it initializes configured bands
and respects `max_active`. `scale` requires an initialized enabled population
(`409 population_not_initialized`) and runs bounded replenishment up to band
targets, `max_births_per_tick` and `max_active`. Existing agents are never
wiped; response includes a `warning` that destructive full wipe requires the
separate guarded `POST /api/operator/world/reset` with `confirm: "RESET"`.
Catch-up returns `409 catching_up`; writer-lock loss returns `503
writer_lock_lost`. Response: `{ revision, world_time_ms, mode, stress,
active_agents_before, active_agents_after, active_delta, by_archetype, warning
}`. Broadcasts a `revision` SSE event with `reason:
"operator_economy_population"` and logs an audit line.

### `GET /api/operator/economy/trace`

Operator-auth bounded event/command trace and time-travel replay debugger
(T51). The engine records every committed mutation/operator command into a
bounded structured log (`crates/engine/src/event_log/`): monotonic `seq`,
`revision`, `tick`, `world_time_ms`, sanitized `command`, optional
`agent_id`/`account_id`/`venue`/`amount_cents`, sanitized `refs` (sensitive
keys such as tokens, cookies, sessions, secrets, passwords and keys are stored
as `<redacted>`), per-command `account_deltas` from the new ledger rows,
deterministic entry `fingerprint` and the deterministic top-level world patch
used for replay. Entries are capped by count (default 512, max 4096) and
serialized bytes (default 24 MiB, max 64 MiB, checkpoint excluded); when caps
are exceeded the oldest entries are pruned deterministically, their patches
advance the embedded checkpoint, and an entry whose patch alone exceeds the
cap deterministically rebases the checkpoint instead of retaining an oversized
patch. T47 journal/snapshot durability remains unchanged. Server capture derives
account deltas from newly appended ledger rows; `venue` from an explicit route
metadata hint or inferred from changed world partitions; `agent_id` when a
profile/account or new tape actor resolves to an autonomous agent; SKU refs
from new tape prints and explicit operator/player command metadata (for example
`market.order.create` records `sku`, catalog-enriched `base_id`, kind/side and
integer-cent amount); optional fields may be absent for commands that do not
have them. Log validation checks checkpoint revision/schema/fingerprint,
checkpoint tick vs embedded `ticks_processed`, hydrated checkpoint invariant
validity, entry seq/revision/tick/world-time monotonicity, delta chain, entry
fingerprints, retained byte total and caps.

Query parameters (`BTreeMap` query parsing through the shared pagination
helpers): `limit` (default 50, cap 200), offset `cursor` (`p:<offset>`),
`command` exact case-insensitive filter, `venue`, `profile_id`, and exactly
one of `revision` or `tick` for reconstruction (`revision=<n>` reconstructs the
exact retained/checkpoint revision; `tick=<n>` replays to the last retained
entry with `tick <= n`, falling back to the checkpoint outcome when no retained
entry has `tick <= n` and `n == checkpoint_tick`). Both `revision` and `tick`
together or malformed numbers return `400 invalid_request`; unavailable
reconstruction targets return `404 trace_revision_unavailable` or
`404 trace_tick_unavailable`; corrupt or invalid logs return
`400 invalid_event_log`. The response is read-only and
operator-auth (`auth_class: "operator_bearer"`,
`redaction: "aggregate_trace_no_secrets"`) with:

- `revision`, `world_time_ms`, `server_time_ms`, `total`, `limit`,
  `next_cursor`, `has_more` and the incremental aggregate `projection`
  (`entry_count`, `by_command`, `by_venue`, `total_amount_cents`,
  `account_delta_count`, `account_delta_total_cents`, `last_seq`,
  `last_revision`, `first_revision`).
- `reconstruction`: `{ requested_revision, requested_tick, revision, tick,
  world_time_ms, state_fingerprint, matches_live_world, entries_replayed }`;
  `state_fingerprint` is the deterministic 16-hex FNV-1a snapshot fingerprint
  of the reconstructed world and `matches_live_world` is true only when both
  the fingerprint and revision equal the live world.
- `items` newest-first: sanitized metadata, `account_name`/`agent_name`
  resolved from profiles/firms, `refs` plus `resolved_refs` (SKU/base/container
  catalog display names and profile/firm names), `amount_cents`/`amount_usd`
  (`$` formatted USD) and `account_deltas` with `profile_id`, `profile_name`,
  `wallet`, `kind`, `amount_cents`, `amount_usd`, `balance_after_cents`,
  `balance_after_usd`. Raw world patches/deltas, cookies, session ids,
  operator/session secrets and log checkpoint snapshots are never returned.

Offline CLI debugging reads the same bounded log format:
`vault730-server trace --log <replay-log.json> [--data-dir data] [--revision N]
[--tick T] [--json]` replays the log deterministically, resolves names/USD and
refuses invalid/non-monotonic/corrupt logs with a nonzero exit and structured
error text. `cargo test -p engine --test replay_debugger` covers
checkpoint+log identical fingerprints, invalid/non-monotonic/corrupt
rejection, retention caps, redaction, incremental projections and 64-bit
integer money.

**Errors:** `400 invalid_request`, `400 invalid_event_log`,
`404 trace_revision_unavailable`, `404 trace_tick_unavailable`,
`401 unauthorized`, `403 forbidden`, `429 rate_limited`.

### `POST /api/operator/economy/scenarios/run`

Config-gated multi-world offline scenario runner (T52) mounted only when
`simulation.scenario.enabled` is true in the loaded content config; without
the flag the route is absent (404) and default API/state/metrics are
unchanged. Each scenario builds an isolated deterministic in-memory world from
the loaded catalog/content/config at a fixed scenario epoch and advances the
requested days; the live production world and persistence store are never
locked, mutated or saved (`live_world_untouched: true`), and production remains
single-writer. Request body is a strict `ScenarioBatch` JSON object
`{ "scenarios": [ScenarioSpec, ...] }` with `deny_unknown_fields` at every
level: `ScenarioSpec { id, seed, days, speed?, population?, volatility?,
rules? }`. `id` is 1..=64 safe ASCII chars and unique per batch; `days` is
1..=`simulation.scenario.max_days` (hard cap 365); effective `speed`
(`speed` override or `clock.default_speed`) must be an allowed
`clock.speed_presets` entry and `clock.default_speed` itself must also be an
allowed preset; effective `clock.tick_ms` (including a `rules.tick_ms`
override) must be positive and divide `86,400,000` ms (one game day) exactly
(no floor rounding); `population` overrides `enabled`,
`include_founders`, `bands` (canonical archetype keys, positive counts merged
over defaults), `stress_multiplier_bps`, `max_active`, `max_archived`;
`volatility` overrides `daily_drift_max_bps`, `daily_mean_reversion_bps`,
`tick_mean_reversion_bps`, `max_tick_move_bps`, `event_shock_max_bps`,
`momentum_weight_bps`, `speed_amplification_max_bps`; `rules` overrides
`tick_ms`, `max_profiles`, `max_order_units`, `max_pending_orders`,
`trade_lock_multiplier_default_bps`. The effective cloned config must pass the
full config validator (otherwise `400 invalid_scenario`). Batch limit is
`simulation.scenario.max_scenarios` (exceeding returns `400
scenario_limit_exceeded`); empty/duplicate ids/unknown fields/bad ranges/unknown
archetypes return `400 invalid_scenario`. The runner is sequential/deterministic
(offline `max_concurrent_runs` is a future concurrency cap; no shared worlds or
threads are used).

Response: `{ count, redaction: "aggregate_only_no_pii",
live_world_untouched: true, results: [{ scenario_id, seed, days, speed,
metrics }] }` in request order. `metrics` contains deterministic integer
`ticks_processed`, `world_time_ms`, `active_agents`, `population_bands`,
`total_money_cents`, `external_net_inflow_cents`,
`conservation_residual_cents`, `conservation_ok`, `house_fees_cents`,
`tape_fills`, `tape_volume_cents`, `predictions_resolved`, `volatility_bps`,
`index_value_micros`, `index_change_24h_bps` and
`metrics.state_fingerprint`. Telemetry is omitted from this response.

**Errors:** `400 invalid_scenario`, `400 scenario_limit_exceeded`,
`409 scenario_disabled` (defensive check if flag changes), `401 unauthorized`,
`403 forbidden`, `429 rate_limited`, `500 internal_error`.

### `POST /api/operator/economy/telemetry/export`

Config-gated telemetry export (T52) mounted only when both
`simulation.scenario.enabled` and `simulation.telemetry.enabled` are true;
otherwise the route is absent (404). Request body has the same strict
`ScenarioBatch` schema and validation as `scenarios/run`. Each scenario runs in
an isolated world and returns a bounded, redacted telemetry document. Sampling
uses `simulation.telemetry.{sample_interval_ticks, retention_ticks}`: one
aggregate sample at most per sampled tick (so `max_events_per_tick >= 1` is
respected with the fixed 11-field aggregate series schema; `max_series` remains
a validated upper bound for future wider series and does not shrink this fixed
schema), retained samples are `retention_ticks / sample_interval_ticks` capped
at 512 and by `simulation.scenario.max_events_per_run`; older samples are
dropped deterministically when retention is exceeded (`samples_total`,
`samples_retained`, `truncated`). Each export has fixed field ordering and
only aggregate integer fields: `format_version: 1`, `redaction:
"aggregate_only_no_pii"`, `scenario_id`, `seed`, `days`, `speed`,
`sample_interval_ticks`, `samples_total`, `samples_retained`, `truncated`,
`state_fingerprint` and ascending-`tick` `samples` with `tick`,
`world_time_ms`, `total_money_cents`, `external_net_inflow_cents`,
`conservation_residual_cents`, `active_agents`, `tape_fills`,
`tape_volume_cents`, `volatility_bps`, `index_value_micros`,
`index_change_24h_bps`. No profile names/ids, accounts, labels, cookies,
sessions, tokens, operator keys, raw actor ids or secrets are included.
`TelemetryExport::to_json_string_bounded` deterministically drops the oldest
samples until the JSON fits the 256 KiB per-export byte cap (or returns `500
telemetry_export_too_large` if even metadata cannot fit). Response:
`{ count, format_version: 1, redaction: "aggregate_only_no_pii", exports:
[...] }` (maximum `max_scenarios` × per-export cap). Offline equivalent:
`vault730-importer scenario --data-dir data --input scenarios.json
[--telemetry] [--pretty]` prints the same metrics/telemetry JSON and fails
with `scenario_disabled`/`telemetry_disabled`/`invalid_scenario` structured
errors when the config gate is off or validation fails.

**Scenario editor scope decision:** T52's optional web `ScenarioEditor.tsx`
operator UI is intentionally not shipped (engine + CLI + operator routes only).
Rationale: the feature is an offline/operator test tool disabled by default,
must not change the default web bundle/routes, and the existing operator
workflow already has authenticated HTTP/CLI access; adding a new frontend
route and dependency surface for a config-gated P2 tool is outside the minimal
risk scope. The strict schema/validation, deterministic runner, caps and
redaction contracts above are the complete supported surface.

**Errors:** `400 invalid_scenario`, `400 scenario_limit_exceeded`,
`409 scenario_disabled`, `409 telemetry_disabled`,
`500 telemetry_export_too_large`, `401 unauthorized`, `403 forbidden`,
`429 rate_limited`, `500 internal_error`.

### `GET /api/operator/world`

Operator summary of the single world.

**200 OK**

```json
{
  "revision": 5,
  "schema_version": 2,
  "seed": 730,
  "world_time_ms": 1766210000000,
  "created_at_ms": 1766210000000,
  "server_time_ms": 1766210000000,
  "ticks_processed": 0,
  "active_session": null,
  "session_ended_at_ms": null,
  "active_profile_count": 1,
  "retired_profile_count": 0,
  "profile_count": 1,
  "code_count": 0,
  "active_code_count": 0,
  "ledger_entries": 2,
  "catalog_version": "1.0.0",
  "content_version": "1.0.0",
  "last_catchup": null
}
```

`active_profile_count` counts non-retired profiles; `profile_count` includes
retired ones. `active_code_count` counts codes with derived status `active`
(not revoked, expired or exhausted). Like `/api/world/status`, `world_time_ms`
is a read-only projection of elapsed offline time at x1 while idle (no active
session); it does not mutate the stored world clock.

## Market data status

### `GET /api/market-data/status`

Public status for the optional offline PriceBook artifact
`DATA_DIR/pricebook.json`. The server loads and validates the file once at
bootstrap (a missing file is valid; a present malformed/invalid file fails
bootstrap closed), applies it to the world at boot/reset, and persists the
applied version/hash plus compact mapped virtual supply-tier metadata in the
world snapshot. The endpoint performs no file reads and never reloads/hot-swaps
the artifact at request time. `world_time_ms` reports the stored deterministic
world game time used for PriceBook age/staleness (it does not project idle
wall time). `age_seconds` is the applied artifact `fetched_at` age against that
game time (falling back to the loaded artifact only when no PriceBook is
applied) and `stale` is true when that game-time age is strictly older than the
shared 7-day threshold (`stale_after_seconds` 604800), matching the indicative
Market Maker confidence verdict on Market detail/book reads; wall-clock
server time is only reported in `server_time_ms`. `supply_tier_counts` reports mapped catalog SKUs per
PriceBook quantity tier (`tier_0` quantity 0/finite through `tier_5` 501+;
`total` is the mapped count and is zero when no PriceBook is applied in the
current world). No secrets are returned.

**200 OK (loaded and applied)**

```json
{
  "revision": 2,
  "world_time_ms": 1766210000000,
  "server_time_ms": 1766210000000,
  "available": true,
  "filename": "pricebook.json",
  "loaded_version": "1.0.0",
  "loaded_sha256": "…64 lowercase hex…",
  "source": {
    "name": "Skinport public API",
    "base_url": "https://api.skinport.com/v1",
    "attribution": "…",
    "caveats": "…"
  },
  "fetched_at": "2026-12-22T00:00:00Z",
  "applied_version": "1.0.0",
  "applied_sha256": "…64 lowercase hex…",
  "applied_fetched_at": "2026-12-22T00:00:00Z",
  "applied_schema_version": 1,
  "up_to_date": true,
  "coverage": {
    "total_entries": 38021,
    "live_listing": 24989,
    "suggested_only": 12870,
    "unavailable": 162,
    "illiquid_entries": 13032,
    "with_history": 21742,
    "with_24h_history": 3689,
    "with_7d_history": 9961,
    "with_30d_history": 16129,
    "with_90d_history": 21742
  },
  "entry_counts": {
    "total": 38021,
    "live_listing": 24989,
    "suggested_only": 12870,
    "unavailable": 162,
    "illiquid": 13032,
    "with_history": 21742,
    "catalog_skus": 38330,
    "mapped_skus": 36204,
    "resolved_entries": 31593,
    "applied_live": 23953
  },
  "fallback_counts": {
    "missing_market_hash_name": 2142,
    "missing_entry": 4611,
    "suggested_only": 7479,
    "unavailable": 161,
    "invalid_reference": 0,
    "total": 14393
  },
  "confidence_counts": {
    "pricebook_live_median": 23953,
    "catalog_heuristic_fallback": 14393
  },
  "supply_tier_counts": {
    "tier_0": 7640,
    "tier_1": 7957,
    "tier_2": 6862,
    "tier_3": 5485,
    "tier_4": 2225,
    "tier_5": 1424,
    "total": 31593
  },
  "age_seconds": 3600,
  "stale": false,
  "stale_after_seconds": 604800,
  "market_maker": {
    "enabled": true,
    "indicative_levels": 3,
    "executable": false,
    "source": "indicative_market_maker",
    "backed": {
      "enabled": false,
      "source": "backed_market_maker",
      "seeded": false,
      "actor_id": null,
      "status": "disabled",
      "active_skus": 0,
      "open_orders": 0,
      "cash_cents": 0,
      "escrow_cash_cents": 0,
      "reserve_cents": 5000000,
      "inventory_value_cents": 0,
      "inventory_basis_cents": 0,
      "exposure_cents": 0,
      "category_max_exposure_cents": 0,
      "drawdown_bps": 0,
      "high_water_equity_cents": 0,
      "equity_cents": 0,
      "initial_capital_cents": 0,
      "requote_interval_ticks": 1,
      "quote_ttl_ticks": 5,
      "last_requote_tick": 0
    }
  }
}
```

`market_maker.executable` always refers to the display-only indicative ladder
and stays `false`. `market_maker.backed` summarizes the retired legacy
single-actor MM-2 venue (`market_maker_core`): it always reports
`enabled:false`, `seeded:false`, `status:"disabled"`, `actor_id:null` and
zeroed order/inventory counters (the former `backed_enabled` config flag and
backed anchors are retained for schema compatibility only and never activate
the venue). The summary shape is unchanged and contains no secrets or per-SKU
quote maps.

When no artifact exists, `available` is `false`, `source`/`fetched_at`/
`coverage`/`applied_*` are `null` unless a snapshot previously persisted an
applied PriceBook (then `applied_*` and `coverage` still report the persisted
application), `entry_counts`/`fallback_counts` are zero/zeroed, `up_to_date`
is `false`, `age_seconds` is `null` and `stale` is `false` without fetched
metadata. `entry_counts` catalog/mapping fields are zero when nothing has been
applied in the current world yet; `supply_tier_counts` is similarly zeroed.
Supply tiers are derived from mapped listing quantities (`quantity == 0` ->
tier 0 finite through `501+` -> tier 5), drive virtual/large-catalog VAULT730
stock and feed the display-only indicative spread/quantity baseline
(`docs/PRICEBOOK.md`).

## Market (Task 5)

All Market **reads** are public (no session cookie required); when a valid
active-session cookie is present on a read that accepts own markers
(`/api/market/items`, detail, `/book`), it is used for own-quote-excluded FVM
and own-order markers, while invalid/stale cookies are treated as anonymous.
All **preview and mutation** routes require the active-session cookie (the same
auth errors as `/api/me`: `401 unauthorized`, `409 no_active_session`,
`409 session_mismatch`, `409 profile_retired`). Successful mutations persist the
snapshot, broadcast a public `revision` SSE event, and include `revision` and
`world_time_ms` alongside their result. Preview routes do not mutate or persist.

Amounts are integer USD cents; prices/quantities are validated server-side
(no floats). After the catalog loads, all 38,330 SKUs already report seed,
reference and FVM prices even with an empty book.

### Market error codes

In addition to the shared auth/session/persistence codes:

| Status | `error.code` | When |
| --- | --- | --- |
| 404 | `sku_not_found` | Unknown SKU on any Market route/preview/order, or non-tradable SKU on Market read routes (`/items/{sku}`, `/book`, `/trades`, `/candles`) |
| 404 | `order_not_found` | Unknown order or order owned by another profile |
| 404 | `ladder_not_found` | Unknown ladder or ladder owned by another profile |
| 409 | `order_not_open` | Cancelling an already filled/cancelled order (or skipped preview) |
| 409 | `order_limit` | Owner reached `risk_caps.max_pending_orders` (ladder checks all children) |
| 409 | `market_quote_stale` | Selected account-backed liquidity quote/level id or selection guard is expired, unknown, revision/generation-mismatched or outside the requested price/slippage cap; adds `quote_id`, `reason` (`expired`, `revision_mismatch`, `unknown_quote`, `side_mismatch`, `liquidity_disabled`, `generation_mismatch`, `price_limit_exceeded`, `slippage_exceeded`) |
| 400 | `invalid_price` | Missing/non-positive/overflowing price or missing market confirm price |
| 400 | `invalid_qty` | Zero/negative/excess quantity, malformed instance selection |
| 400 | `invalid_side`, `invalid_order_kind`, `invalid_distribution` | Unknown vocabulary keyword |
| 400 | `invalid_iceberg`, `invalid_ladder`, `invalid_basket` | Malformed advanced order request |
| 400 | `insufficient_funds` | Buyer lacks cash; adds `required_cents`, `available_cents` |
| 400 | `insufficient_items` | Seller lacks unlocked/un-escrowed units; adds `sku`, `requested`, `available` |
| 400 | `item_locked` | Selected item is under a trade lock blocking the attempted platform; adds `item_id`, `unlock_at_ms`, `lock_scope` (`market\|non_market\|both`) |
| 400 | `self_match` | Market IOC order would only match the same owner's resting orders |
| 400 | `no_liquidity` | Market IOC confirm cap matches no resting liquidity |
| 400 | `invalid_sort` | Unknown `sort` on `/api/market/items` |
| 400 | `invalid_interval` | Candles `interval` is not `5m`, `1h` or `1d` |
| 400 | `invalid_venue` | Unknown `venue` filter on tape/trades |
| 409 | `item_not_tradable` | Non-tradable SKU on Market preview/order/ladder/basket/auto-buy or another trading mutation (keys, all collectibles and souvenir-only stickers); adds `sku` |
| 413/415 | `payload_too_large`/`unsupported_media_type` | Shared body/content-type rules |

### Executable account-owned Market depth and selection (T36)

All Market card/list/detail summaries add real executable depth fields:
`bulk_purchasable` (`stackable || floatless`), `best_bid_cents`,
`best_bid_qty`, `best_bid_source`, `best_ask_cents`, `best_ask_qty`,
`best_ask_source`, `bid_depth_units`, `ask_depth_units`, `bid_level_count`,
`ask_level_count` and `offer_count` (bounded executable offers in the capped
top depth; `null` sources when a side is empty). `GET /api/market/items/{sku}`
and `GET /api/market/items/{sku}/book` include `executable_book`:

| Field | Meaning |
| --- | --- |
| `sku`, `executable`, `source` | SKU id; executable flag; primary source tag (`liquidity_desk`, `order_book` or `none`; derived desk quotes merge with real resting orders) |
| `generation`, `revision` | Deterministic liquidity quote generation and world revision |
| `mid_cents`, `spread_bps` | Derived mid/spread from best executable levels |
| `bids[]`, `asks[]` | Up to 20 price levels per side (`level`, `price_cents`, `qty`, `cumulative_qty`, `order_count`, `offers[]`) |
| `offers[]` | Up to 8 offers per level / 64 per book: `quote_id` (derived) or `order_id` (real), `owner_actor_id`, `owner_label` (public display label), `source`, `price_cents`, `qty`, `executable`, `generation`, `revision`, `issued_tick`, `expires_tick`, `ttl_ticks`, `expires_at_ms`, `level` |

`indicative_book` is omitted whenever simulation-backed account liquidity is
enabled; the non-executable display-only fallback remains only in degraded
config and is always `executable:false`.

`POST /api/market/orders/preview` and `POST /api/market/orders` keep the
legacy request shape and add optional `quote_id`, `expected_generation`,
`max_slippage_bps`, `max_price_cents` (buy cap) and `min_price_cents` (sell
floor). Supplying `quote_id` binds execution to that concrete derived quote
(price-time/self-trade/promo guards still apply; IOC remainder cancels).
Previews walk account-owned depth with weighted-average/slippage/partial fills
and add `weighted_average_price_cents`, `partial_fill`, `unfilled_qty`,
`selected_quote_id`, `quote_generation`, `book_source` (derived from the actual
matched fills: `liquidity_desk` when derived quotes filled, `order_book` when
only resting orders filled), and per-level `level`, `cumulative_qty`,
`owner_labels`, `quote_ids` and `sources`. `partial_fill`/`unfilled_qty` apply
only to IOC `market` orders (remainder cancelled); resting limit/iceberg
remainders are reported via `resting_qty`/`resting_notional_cents` with
`partial_fill: false` and `unfilled_qty: 0`. Fills add public
`buyer_label`/`seller_label` (tape entries already expose the same labels).
Stale/expired/generation-mismatched or price/slippage-capped selections return
`409 market_quote_stale` with `quote_id` and `reason`.
`?depth=N` clamps to `1..=20` and payload caps above keep responses bounded.

### Non-tradable items (keys, collectibles and souvenir-only stickers)

Catalog classification is single-sourced in `domain::catalog` (and mirrored in
the engine catalog index): keys (`item_type == "key"` or `category == "keys"`),
every collectible (`item_type == "collectible"` or `category == "collectibles"`,
604 base items/SKUs regardless of `kind`) and souvenir-only stickers
(`souvenir_only == true` / SKU tag `souvenir_only`, 924 base items/SKUs) are
**non-tradable** (1,567 total with keys). Normal skins, stickers, containers and
pins remain tradable. Policy:

- Market (`/api/market/*`, `/api/catalog/lookup`, `/api/screener`,
  `/api/analyst/consensus`) excludes all non-tradables from lists, facets/
  mover/total/count calculations, consensus rows and cached snapshot rows.
  Direct `/api/market/items/{sku}`, `/book`, `/trades` and `/candles` reads for
  a non-tradable SKU return `404 sku_not_found` (never 304);
  `/api/catalog/lookup` reports non-tradable known SKUs in `missing`; direct
  `/api/analyst/consensus?sku=<non-tradable>` returns `404 sku_not_found`.
  Market order/ladder/basket preview/placement, auto-buy rules and auto-buy
  fills reject non-tradables with `409 item_not_tradable` (`sku` extra).
- VAULT730 excludes collectibles and souvenir-only stickers completely: they
  are hidden from `/api/vault/items`, detail (`404 sku_not_found`), intake rows,
  promos, campaigns and deals, cannot be acquired from Vault/Armory/quests/
  containers/events/bot seeds, and buyback/checkout reject them. **Keys remain
  visible and purchasable in Vault at normal price only** — no promotions, no
  buyback (`buyback_available: false`, `buyback_cents: null`) and no trading.
  Vault detail for a key returns `tradable: false`; ordinary items return
  `true`. Non-tradable collectibles may still be delivered as passive game
  prize rewards (for example `collectible-5110_stack` in `data/games.json`);
  they are never Upgrader stakes/targets or game favorites.
- `/api/exchange/*` trade inventory/partner books/suggestions/budget and
  favorites exclude non-tradables (favorites hide legacy entries and reject new
  favorite toggles with `409 item_not_tradable`); OTC quotes/execution reject
  non-tradables with `409 item_not_tradable`. Open legacy Exchange/Quiet deals,
  open Wanted ads and live Lot House lots containing or targeting non-tradables
  are hidden from read models (`404 offer_not_found`/`quiet_deal_not_found`/
  `wanted_ad_not_found`/`lot_not_found` on direct reads) and rejected at use.
  Terminal history (Wanted fills/terminal ads and non-live Lot House lots)
  remains visible.
- Inventory keeps legacy owned non-tradables and adds `tradable: bool` (false
  for keys, collectibles and souvenir-only stickers) on entries; Vault item
  cards/detail add `tradable: bool`.
- Hydration runs deterministic, idempotent, revision-neutral cleanup
  (`World::sanitize_non_tradable_state()`) after rebuilding the catalog index:
  open Market orders/icebergs/ladders on non-tradables are cancelled with the
  standard escrow refunds; auto-buy rules targeting them are removed; legacy
  Vault promos/overhangs/campaign featured SKUs are removed/pruned; open
  Exchange offers/Quiet deals/indications/Wanted ads/live lots are
  cancelled/expired/returned with refunds; legacy game favorite target SKUs
  that are non-tradable are dropped. Profile-owned items are never removed
  (legacy owned items remain owned until a reset), and clean snapshots hydrate
  byte-identically. Legacy non-tradable credit collateral remains fail-closed
  (liquidation blocked, remove/repay available) until reset.

### `GET /api/market/facets`

Public filter vocabulary derived from the loaded catalog for frontend filter
panels. Non-tradable SKUs (keys, collectibles and souvenir-only stickers) are
excluded from every count and from `total_skus`. **200 OK** returns `{ "categories": [{ "id", "name", "slug", "order",
"count" }], "rarities": [{ "id", "name", "color", "tier", "count" }],
"collections": [{ "id", "name", "count" }], "wears": [{ "id", "name",
"count" }], "editions": [{ "id", "name", "count" }], "sticker_types": [{ "id",
"name", "count" }], "sticker_effects": [{ "id", "name", "count" }],
"tournaments": [{ "id", "name", "count" }], "teams": [{ "id", "name",
"count" }], "total_skus", "catalog_version" }`; `wears` is `fn/mw/ft/ww/bs`
with display names and `editions` is `normal/stattrak/souvenir`, and counts are
SKU counts. The four sticker taxonomy arrays are derived dynamically from
catalog SKU tags (`sticker_type:`, `effect:`, `tournament:`, `team:`) with
humanized display labels, sorted by descending count then id; they contain all
observed vocabulary (bounded by the catalog: 4 types, 7 effects, 26
tournaments, 132 teams in the shipped data) and are empty when no tagged
stickers exist. Responses include a strong `ETag` (SHA-256 of the response
body) and public revalidation headers (`Cache-Control: public,
no-cache, must-revalidate`); a matching `If-None-Match` (including `*`, weak
`W/` tags, comma-separated/whitespace lists and duplicate headers) returns
**304 Not Modified** with an empty body.

### `GET /api/market/movers`

Public top movers for the ticker; non-tradable SKUs are excluded. Query `limit` defaults to 6 and clamps to
`1..=20`. **200 OK** returns `{ "limit", "gainers": [MarketMover],
"losers": [MarketMover], "revision", "world_time_ms" }`, where each
`MarketMover` is `{ "sku", "name", "category", "rarity", "image",
"price_cents", "last_price_cents", "fvm_cents", "reference_price_cents",
"change_24h_bps", "change_7d_bps", "volume_24h_qty", "sparkline" }`. Gainers
are positive 24h-change SKUs sorted descending, losers negative SKUs sorted
most-negative first (deterministic SKU tie-break); when no SKU has a 24h
change both arrays are empty. `price_cents` is last trade price else FVM.
The handler builds one top-of-book snapshot per request and scans lightweight
quotes to pick candidates before materializing full rows for the selected
movers. Responses carry a strong public `ETag` and support `If-None-Match` 304
before the scan; the ETag includes `limit`, world revision/time and
catalog/content versions. **Errors:** `400 invalid_request` for a non-integer
`limit` (errors are never 304).

### `GET /api/market/items`

Public paginated SKU catalog + live market summary. Only tradable SKUs are
listed, filtered, sorted, counted and paginated (keys, collectibles and
souvenir-only stickers are non-tradable and excluded from `items`, `total`,
`total_pages` and every filter/search match). Query parameters:

- `search` (case-insensitive substring of SKU/base/display name),
- `category`, `rarity`, `collection` (base collection id), `wear`, `edition`,
- `sticker_type`, `sticker_effect` (alias `effect`), `tournament`, `team`:
  optional sticker taxonomy filters matching catalog SKU tags
  `sticker_type:<v>`, `effect:<v>`, `tournament:<v>`, `team:<v>`; values are
  normalized to lowercase ASCII snake_case (trimmed, case-folded, spaces/
  hyphens collapsed to `_`) and combined with AND semantics alongside all
  other filters; empty/unknown values simply match no SKUs;
- `price_min_cents`, `price_max_cents` (effective price = best ask if present,
  otherwise current reference price),
- `float_min_micro`, `float_max_micro` (range overlap; stackables excluded when set),
- `only_discounted` (best ask below reference, discount > 0),
- `only_with_orders` (best bid or ask exists),
- `only_listed` / `has_ask` (`true/1`; only SKUs with a live resting ask),
- `sort`: `best_price` (default, alias `price_asc`), `price_desc`,
  `below_steam` (deepest discount vs Steam first; only rows with a positive
  best-ask discount, excluding over-Steam/no-ask rows),
  `price_to_steam_asc` (smallest price/reference ratio first),
  `biggest_discount` (deepest positive discount vs Steam first; only rows with
  a positive best-ask discount, excluding over-Steam/no-ask rows),
  `biggest_spread`, `newly_listed`, `top_volume` (tie-break SKU ascending),
- `page` (1-based, default 1), `per_page` (default 24, max 100).

**200 OK**

```json
{
  "items": [
    {
      "sku": "sticker-34_stack",
      "base_id": "sticker-34",
      "name": "Sticker | Banana",
      "base_name": "Sticker | Banana",
      "category": "stickers",
      "category_name": "Stickers",
      "rarity": "rarity_common",
      "rarity_name": "Consumer Grade",
      "rarity_color": "#b0c3d9",
      "collection": null,
      "collection_name": null,
      "wear": null,
      "wear_name": null,
      "edition": null,
      "kind": "stackable",
      "stackable": true,
      "image": "sticker-34.webp",
      "liquidity_tier": "high",
      "tags": ["stickers", "rarity_common", "stackable"],
      "provenance_class": "none",
      "provenance_eligible": false,
      "min_float_micro": null,
      "max_float_micro": null,
      "seed_price_cents": 33,
      "reference_price_cents": 33,
      "fvm_cents": 33,
      "confidence_bps": 8000,
      "last_price_cents": null,
      "best_bid_cents": null,
      "best_bid_qty": null,
      "best_ask_cents": null,
      "best_ask_qty": null,
      "mid_cents": null,
      "spread_bps": null,
      "change_24h_bps": null,
      "change_7d_bps": null,
      "volume_24h_qty": 0,
      "volume_24h_gross_cents": 0,
      "sparkline": [],
      "discount_vs_reference_bps": null,
      "demand": { "score_bps": 10000, "label": "steady" },
      "preview_float_micro": null,
      "preview_float_percentile_bps": null,
      "preview_float_tier": null,
      "preview_float_badges": [],
      "preview_wear": null,
      "preview_edition": null,
      "preview_stickers": [],
      "sticker_slots": 0,
      "sticker_slots_free": 0,
      "delivery_lock_ms": 1800000,
      "promo_purchase": false
    }
  ],
  "total": 37945,
  "page": 1,
  "per_page": 24,
  "total_pages": 1582,
  "revision": 12,
  "world_time_ms": 1766210000000
}
```

`min_float_micro`/`max_float_micro` come from the SKU variant range. `demand`
is the live meta indicator (`score_bps` around 10 000 neutral, `label` one of
`heating`/`steady`/`cooling`) filled by the Task 6 meta tick.
`discount_vs_reference_bps = round((reference − best_ask) × 10 000 / reference)`
when an ask exists. `best_bid_qty`/`best_ask_qty` are the aggregate public
resting quantities (units) at the displayed best bid/ask level from the same
per-request top-of-book snapshot (`null` when that side is empty; same-price
orders are summed, non-limit/closed/zero-remaining orders excluded). They
appear on list, detail (flattened summary), catalog lookup and cached/ETag
responses and change when top-level public quantity changes. `sparkline` is up to 48 recent 5-minute candle closes
(oldest to newest). The server computes one top-of-book snapshot per request,
applies static search/filter predicates and lightweight sort keys before
pagination, and only builds full summary cards for the requested page; preview
enrichment is resolved from one per-request cheapest-ask pass.
Card enrichment fields: `preview_float_micro`, `preview_wear`,
`preview_edition` and `preview_stickers[]` come from the cheapest open ask's
escrowed instance (falling back to SKU wear/edition when no instance is
attached); `sticker_slots` is 5 for eligible weapon skins (including default
equipment) and 0 for knives, gloves, agents and stacks, while
`sticker_slots_free` is the remaining legal slot count for the preview
instance (or the SKU maximum when no instance is attached);
`preview_float_percentile_bps` is the half-up normalized position
within the SKU variant `[min_float_micro, max_float_micro]` range
(`0..=10_000`), `preview_float_tier` is the best rare-float tier key and
`preview_float_badges[]` carries the deterministic achievement badge ids
(`min_float`, `top_0_01_pct`, `top_0_1_pct`, `top_1_pct`, `top_5_pct`,
`top_10_pct`); all three are `null`/`[]` when no instance float is attached.
`floatless` is `true` for floatless unique SKUs (non-stackable with no authored
float bounds); their `preview_float_micro`/percentile/tier/badges are suppressed
(`null`/`[]`) so clients never render a fake `0.0000` float.
`delivery_lock_ms` is the effective purchase lock applied to fills
(`purchase_lock_ms × trade-lock multiplier`; Market fills receive
`lock_scope: non_market`, blocking Platform 2 while relisting on Market stays
allowed); `promo_purchase` is always
`false` on Market cards (capped-buyback promo marker belongs to Vault
purchases).

**Errors:** `400 invalid_sort`, `400 invalid_request`. Responses carry a
strong `ETag` keyed by normalized filters (including sticker taxonomy fields)/
page/sort/search, world revision/time, catalog/content versions and optional
viewer profile; `If-None-Match` returns 304 with `Vary: Cookie` (and `private,
no-cache` when authenticated) before any catalog scan/quoting work. Invalid
query params still return 400, never 304.

### `GET /api/catalog/lookup`

Public bounded batch lookup used by list/news/venue views instead of one
`GET /api/market/items/{sku}` request per SKU. Query `skus` is required: a
comma-separated list of SKU ids (tokens trimmed, duplicates removed preserving
first-seen order; max 100 unique SKUs and 8,192 raw bytes). Optional session
cookie applies own-quote-excluded FVM like the market summary reads. **200
OK** returns `{ "items": [MarketItemSummary], "missing": ["sku"], "revision",
"world_time_ms" }`; tradable known SKUs appear in request order, unknown ids
and non-tradable SKUs are reported in `missing` instead of failing the whole
request. Supports strong
`ETag` / `If-None-Match` 304 keyed by the parsed SKU order, viewer, revision/time
and catalog/content versions; invalid `skus` requests return 400, never 304.
**Errors:** `400 invalid_request` for a
missing/empty/blank-token/malformed/oversized `skus` list.

### `GET /api/market/items/{sku}`

Public full detail. **200 OK** is the same summary fields flattened plus:

```json
{
  "description": "Plain-text base item description.",
  "variants": [
    {
      "sku": "skin-24736fc09703_fn_normal",
      "name": "AK-47 | Black Laminate (Factory New)",
      "wear": "fn",
      "edition": "normal",
      "image": "skin-24736fc09703.webp",
      "seed_price_cents": 143,
      "reference_price_cents": 143,
      "fvm_cents": 143,
      "last_price_cents": null,
      "best_bid_cents": null,
      "best_ask_cents": null,
      "provenance_eligible": false
    }
  ],
  "recent_trades": [/* TapeEntry[] newest first, up to 10 */],
  "stats": {/* full MarketQuote: quote fields, 24h high/low, confidence, etc. */},
  "indicative_book": {
    "sku": "skin-91a429af4a60_ft_normal",
    "executable": false,
    "source": "indicative_market_maker",
    "mid_cents": 1287,
    "spread_bps": 290,
    "confidence": "heuristic",
    "liquidity_tier": "medium",
    "supply_tier": null,
    "levels": [
      { "side": "bid", "level": 1, "price_cents": 1268, "qty": 14 },
      { "side": "bid", "level": 2, "price_cents": 1261, "qty": 8 },
      { "side": "bid", "level": 3, "price_cents": 1253, "qty": 5 },
      { "side": "ask", "level": 1, "price_cents": 1306, "qty": 14 },
      { "side": "ask", "level": 2, "price_cents": 1313, "qty": 8 },
      { "side": "ask", "level": 3, "price_cents": 1321, "qty": 5 }
    ]
  },
  "revision": 12,
  "world_time_ms": 1766210000000
}
```

The legacy backed Market Maker venue (Phase MM-2, `market_maker_core`) is
retired: `market_maker_backed_enabled()` returns `false`, fresh worlds never
seed a backed MM actor/inventory/orders, and hydrated legacy stray orders are
cancelled/rejected and never match. The additive `market_maker_qty`/
`market_maker_order_count` level fields remain for schema compatibility but
always report zero for the retired backed venue; order views keep additive
`owner_kind` (`profile`, `bot`, …) and `is_market_maker` (always `false`
because the backed actor is never seeded). The `indicative_book` field remains
display-only.

`indicative_book` is display-only deterministic Market Maker depth (Phase
MM-0/1): bids then asks best-first, derived on demand with no order-book scan
from the effective FVM anchor (persisted `SkuMarketState::fvm_cents` when
materialized, else the effective seeded catalog/PriceBook price), catalog
liquidity/persisted supply tier, PriceBook confidence (`live`/`heuristic`/
`stale` against deterministic stored world game time), bounded candle/regime
volatility and inventory skew. Inventory skew scales the FVM anchor first to
form `mid_cents`; half-spread and level step offsets are then applied around
that post-skew center, and the final spread is clamped by config.
`executable` is always `false`; these levels are never resting orders and
cannot be matched, escrowed or traded. The field is omitted when
`market_maker.enabled` is false. The detail ETag still keys on SKU, world
revision/time, catalog/content versions and optional viewer; since the
indicative payload is a pure function of that world state and content config,
304 behavior is unchanged.

**Errors:** `404 sku_not_found` for unknown or non-tradable SKUs (never 304 even with `If-None-Match: *`).
Responses carry a strong `ETag` keyed by SKU, world revision/time, catalog/
content versions and optional viewer; `If-None-Match` 304 skips snapshot,
variants, trades, consensus and indicative-book work.

### `GET /api/market/items/{sku}/book`

Public aggregated order book, top `depth` levels per side (default 20, max
100), **iceberg tips only** (hidden reserves never appear). Optional session
cookie marks own quantity per level and adds `own_orders`.

**200 OK**

```json
{
  "sku": "sticker-34_stack",
  "bids": [
    { "price_cents": 50, "qty": 2, "order_count": 1, "cumulative_qty": 2, "own_qty": 0,
      "market_maker_qty": 0, "market_maker_order_count": 0 }
  ],
  "asks": [
    { "price_cents": 100, "qty": 2, "order_count": 1, "cumulative_qty": 2, "own_qty": 2,
      "market_maker_qty": 0, "market_maker_order_count": 0 }
  ],
  "best_bid_cents": 50,
  "best_ask_cents": 100,
  "mid_cents": 75,
  "spread_bps": 6666,
  "last_price_cents": null,
  "reference_price_cents": 33,
  "fvm_cents": 33,
  "own_orders": [/* OrderView[] when authenticated, else [] */],
  "indicative_book": {/* IndicativeBook (display-only, executable:false) or omitted when disabled */},
  "revision": 12,
  "world_time_ms": 1766210000000
}
```

The aggregated resting-order book (`bids`/`asks`, own markers, FVM) keeps
existing price-time ordering and fills; additive `market_maker_qty` /
`market_maker_order_count` fields are schema-compatibility fields that stay
zero because the backed MM venue is retired, and `OrderView` keeps `owner_kind`
+ `is_market_maker` (always `false` for backed MM; real bot/profile orders are
labeled normally). `indicative_book` is the same pure display-only ladder
returned on the detail endpoint and is omitted when `market_maker.enabled` is
false; it never adds orders, matches or escrow. Executable quotes come from
the account-backed sharded liquidity desks and remain visible/executable
through the normal preview/place endpoints.

**Errors:** `404 sku_not_found` for unknown or non-tradable SKUs; `400 invalid_request`.

### `GET /api/market/items/{sku}/trades`

Public recent public prints for a SKU. Accepts the same filters as
`GET /api/tape` (`venue`, `big_only`, `from_ms`, `to_ms`, `limit`, `before_id`);
`sku` is forced to the path value. Response is a `TapeResponse` envelope
(`items`, `total`, `next_cursor`, `revision`, `world_time_ms`).

**Errors:** `404 sku_not_found` for unknown or non-tradable SKUs; `400 invalid_request`, `400 invalid_venue`.

### `GET /api/market/items/{sku}/candles`

Public bounded OHLCV candles. Query: `interval` = `5m` (default) | `1h` | `1d`;
`limit` default 200 (max 500), returns the newest `limit` candles oldest-first.

```json
{
  "sku": "sticker-34_stack",
  "interval": "5m",
  "tick_ms": 300000,
  "items": [
    {
      "tick": 5666667,
      "start_ms": 1700000100000,
      "open_cents": 100,
      "high_cents": 120,
      "low_cents": 100,
      "close_cents": 120,
      "volume_qty": 3,
      "volume_gross_cents": 340,
      "trades": 2
    }
  ],
  "reference_price_cents": 34,
  "fvm_cents": 34,
  "world_time_ms": 1766210000000
}
```

`5m` buckets are ticks, `1h` aggregates 5-minute ticks, `1d` uses daily
buckets. Both are bounded (500 intraday ticks / 32 daily candles per SKU).

**Errors:** `400 invalid_interval`, `400 invalid_request`; `404 sku_not_found`.

### `POST /api/market/orders/preview`

Authenticated; computes a preview against the current book without mutating
state. Request body (`OrderRequest`; all fields optional and validated by the
engine, so missing/invalid fields return structured errors):

```json
{
  "kind": "limit",
  "side": "sell",
  "sku": "sticker-34_stack",
  "price_cents": 100,
  "qty": 2,
  "tip_qty": null,
  "instance_ids": null,
  "max_price_per_unit_cents": null,
  "min_price_per_unit_cents": null
}
```

`kind` ∈ `limit` | `market` | `iceberg`; `side` ∈ `buy` | `sell`. For market
orders `price_cents` is ignored; buy uses `max_price_per_unit_cents`, sell uses
`min_price_per_unit_cents`. Unique sells may pass explicit `instance_ids`
(length must equal `qty`); stackables sell by quantity. Icebergs require
`qty >= 2`; `tip_qty` defaults from `market.iceberg_default_tip_bps` (20%) and
must be `1..qty`.

Preview fields are flattened at the top level alongside `revision` and
`world_time_ms`:

```json
{
  "revision": 12,
  "world_time_ms": 1766210000000,
  "kind": "market",
  "side": "buy",
  "sku": "sticker-34_stack",
  "qty": 2,
  "price_cents": null,
  "tip_qty": null,
  "confirm_price_cents": 120,
  "best_price_cents": 100,
  "average_fill_price_cents": 110,
  "worst_fill_price_cents": 120,
  "slippage_bps": 1000,
  "immediate_fill_qty": 2,
  "immediate_gross_cents": 220,
  "fee_cents": 0,
  "net_proceeds_cents": 0,
  "resting_qty": 0,
  "resting_notional_cents": 0,
  "estimated_gross_cents": 220,
  "escrow_required_cents": 220,
  "escrow_required_units": 0,
  "lock_ms": 1800000,
  "unlock_at_ms": 1766210000000,
  "available_cash_cents": 100000,
  "levels": [{ "price_cents": 100, "qty": 1, "gross_cents": 100 }],
  "self_match_skipped": false
}
```

- `confirm_price_cents` is the suggested IOC confirm price (worst fill price,
  or best opposite price when no fills are possible).
- `slippage_bps` compares the average immediate fill price with the best
  opposite resting price (0 when no fills).
- `fee_cents`/`net_proceeds_cents` apply to sells only (buyer pays no fee; fee
  uses the acting profile's difficulty seller tiers per fill with half-up
  cents). `escrow_required_cents` = immediate fills + resting buy escrow at
  limit; `escrow_required_units` = sell quantity.
- `lock_ms`/`unlock_at_ms` reflect the purchase lock (`30 game minutes ×
  active trade-lock multiplier`, default 1.0 → 1,800,000 ms).

**Errors:** auth/session errors; `404 sku_not_found` for unknown SKUs; `409 item_not_tradable`; `400 invalid_price`,
`invalid_qty`, `invalid_order_kind`, `invalid_side`, `invalid_iceberg`,
`insufficient_items`, `item_locked`.

### `POST /api/market/orders`

Authenticated; places a limit, market (IOC) or iceberg order. Same request body
as preview. Market orders **require** the confirm price (`max_price_per_unit_cents`
for buys, `min_price_per_unit_cents` for sells); walking stops above/below that
cap and any IOC remainder is cancelled/returned. Limit orders can cross
immediately at resting prices (price improvement) and the remainder rests with
its own escrow. Resting sell orders escrow the selected instances/stack lots;
resting buy orders lock cash. Same-owner resting orders are skipped (never
self-matched); a market order that would only hit own quotes returns
`self_match`. Fees are charged to the seller per fill by difficulty tier.
Every public fill creates exactly one Global Tape entry (`BIG PRINT` when gross
≥ `market.big_print_threshold_cents`, default $500), updates last/mid,
candles/volume/stats, reference/FVM and MIB signals, and records
notifications/journal entries for involved profiles. Bought items receive a
purchase lock blocking Platform 2 (`lock_scope: "non_market"`,
`unlock_at_ms`); they can be relisted on Market immediately, while items
locked for Market cannot be listed or sold there until expiry.

**200 OK** (fields flattened):

```json
{
  "revision": 13,
  "world_time_ms": 1766210000000,
  "order": {
    "id": "ord_00000002",
    "owner_id": "p_0002",
    "sku": "sticker-34_stack",
    "side": "buy",
    "kind": "market",
    "price_cents": null,
    "qty": 1,
    "filled_qty": 1,
    "remaining_qty": 0,
    "status": "filled",
    "created_at_ms": 1766210000000,
    "updated_at_ms": 1766210000000,
    "ladder_id": null,
    "iceberg_id": null,
    "escrow_cash_cents": 0,
    "escrow_units": 0,
    "filled_notional_cents": 100,
    "average_fill_price_cents": 100
  },
  "iceberg": null,
  "trades": [
    {
      "tape_id": 1,
      "trade_id": 1,
      "world_time_ms": 1766210000000,
      "sku": "sticker-34_stack",
      "qty": 1,
      "unit_price_cents": 100,
      "gross_cents": 100,
      "fee_cents": 5,
      "buyer_id": "p_0002",
      "seller_id": "p_0001",
      "side": "buy",
      "order_id": "ord_00000002",
      "maker_order_id": "ord_00000001",
      "big_print": false,
      "unlock_at_ms": 1766211800000
    }
  ]
}
```

Order `status` ∈ `open` | `partially_filled` | `filled` | `cancelled`.
Market IOC leftovers keep `qty`/`filled_qty` and end `cancelled` when only
partially filled. Top-level `trades` contains every public fill produced by
this command (with `fee_cents`; tape entries carry the same fields plus venue/
flags/related ids). For `kind: "iceberg"`, `iceberg` is the group view
(`tip_qty`, `total_qty`, `filled_qty`, `hidden_qty`, `current_order_id`,
`status`, `cancelled_at_ms`); the resting `order` is the active tip.

**Errors:** auth/session errors; `404 sku_not_found` for unknown SKUs; `409 item_not_tradable`; `400 invalid_price`,
`invalid_qty`, `invalid_order_kind`, `invalid_side`, `invalid_iceberg`,
`insufficient_funds`, `insufficient_items`, `item_locked`, `self_match`,
`no_liquidity`; `409 order_limit`; `500 internal_error`.

### `DELETE /api/market/orders/{id}`

Authenticated; cancels an open order owned by the active profile, releasing
remaining cash escrow or item units. Cancelling an iceberg tip cancels the
whole iceberg group (visible tip + hidden reserve returned). Foreign/unknown
orders return `order_not_found` (no existence leak). Cancelling a ladder child
cancels that child only; use the ladder route to cancel all children.

**200 OK** (flattened):

```json
{
  "revision": 14,
  "world_time_ms": 1766210000000,
  "order": { /* cancelled OrderView */ },
  "cancelled": true,
  "released_cents": 100,
  "released_units": 0,
  "iceberg": null
}
```

**Errors:** auth/session errors; `404 order_not_found`; `409 order_not_open`;
`500 internal_error`.

### `GET /api/market/orders`

Authenticated owner view. Query `status` = `open` | `history` | `all`
(default `all`). Returns orders newest-first plus all of the owner's ladders and
iceberg groups:

```json
{
  "items": [/* OrderView[] */],
  "total": 3,
  "ladders": [/* LadderView[] */],
  "icebergs": [/* IcebergView[] */],
  "revision": 14,
  "world_time_ms": 1766210000000
}
```

`LadderView` includes `id`, `owner_id`, `sku`, `display_name?` (additive catalog
name), `side`, `total_qty`,
`start_price_cents`, `end_price_cents`, `steps`, `distribution`,
`created_at_ms`, `cancelled`, `cancelled_at_ms`, derived `status`
(`open`|`partial`|`filled`|`cancelled`), `filled_qty`,
`remaining_escrow_cents`, `remaining_escrow_units`, and `children[]`
(`order_id`, `price_cents`, `qty`, `filled_qty`, `remaining_qty`, `status`).

`LadderView` and `IcebergView` owner rows include additive `display_name?`
resolved from the catalog; `OrderView` rows in this response carry the same
additive `display_name?`.

**Errors:** auth/session errors; `400 invalid_request` for unknown status.

### `POST /api/market/ladders/preview` and `POST /api/market/ladders`

Authenticated. Request (`LadderRequest`):

```json
{
  "side": "sell",
  "sku": "sticker-34_stack",
  "total_qty": 6,
  "start_price_cents": 1000,
  "end_price_cents": 1200,
  "steps": 3,
  "distribution": "equal",
  "quantities": null,
  "prices_cents": null,
  "instance_ids": null
}
```

- `steps` must be within `market.ladder_min_steps..=market.ladder_max_steps`
  (2–10) and `total_qty >= steps`; each step quantity ≤ `risk_caps.max_order_units`.
- `distribution` ∈ `equal` | `linear` | `exponential` | `manual`. Manual
  requires `quantities` (length `steps`, positive, summing to `total_qty`).
  Linear uses weights `1..N`, exponential `2^0..2^(N-1)`; remainders are
  distributed deterministically by largest fractional remainder then index.
- Prices are linearly interpolated from `start_price_cents` to
  `end_price_cents` unless explicit `prices_cents` (length `steps`) is given.
- Sell ladders may pass explicit `instance_ids` for unique SKUs (auto-assigned
  to steps in order); otherwise instances/stack quantities are auto-selected
  deterministically (oldest unlocked first). Children are ordinary limit orders
  with their own escrow and `ladder_id`.

Preview response (`LadderPreviewResponse`, flattened): `side`, `sku`,
`total_qty`, `steps`, `distribution`, `children[]` (`index`, `price_cents`,
`qty`, `gross_cents`, `immediate_fill_qty`, `fee_cents`,
`escrow_required_cents`), `total_gross_cents`, `total_fee_cents`,
`total_escrow_required_cents`, `total_escrow_required_units` plus `revision`,
`world_time_ms`.

Ladder preview is **sequential**: each child is previewed against the book,
cash and items state produced by simulating all earlier children on a cloned
world, then that child is executed on the clone so later steps see consumed
liquidity and remaining resting orders. Thus for crossing ladders
`children[i].immediate_fill_qty`, `fee_cents` and `escrow_required_cents`
reflect earlier fills (for example a later sell step no longer fills the same
bid, and a buy step whose ask was consumed by an earlier child shows its
resting escrow at its limit). `total_gross_cents` is the sum of step limit
notionals `price × qty`; `total_fee_cents` is the sum of actual immediate
seller fees; `total_escrow_required_cents` is the sum of actual sequential
child cash requirements for buys — immediate crossing fills at resting prices
(price improvement included) plus resting limit escrow for later children —
and `0` for sells. Buy-ladder preview simulates with sufficient virtual cash
so it still returns totals when the caller cannot afford the ladder.

Creation computes the **same sequential simulation** to determine the actual
cash requirement, then is **atomic** (rolls back all child orders/escrow on
failure), returning **200 OK** with `revision`, `world_time_ms`, `ladder`,
`orders[]` (child OrderViews in step order) and `trades[]` from any immediately
crossing children. Buy ladders require available cash `>=`
`total_escrow_required_cents` from the preview/simulation (not the coarse sum
of `price × qty`), so a crossing ladder with price improvement can be
affordable even when that coarse sum exceeds the balance; if short, creation
fails with `400 insufficient_funds`, `required_cents =
total_escrow_required_cents`. Non-crossing ladders behave as before (each
child rests at its limit price).

**Errors:** auth/session errors; `404 sku_not_found` for unknown SKUs; `409 item_not_tradable`; `400 invalid_ladder`,
`invalid_distribution`, `invalid_price`, `invalid_qty`, `invalid_side`,
`insufficient_funds`, `insufficient_items`, `item_locked`; `409 order_limit`.

### `DELETE /api/market/ladders/{id}`

Authenticated; cancels every open child and returns its escrow/items; marks
the ladder `cancelled`. Idempotent: cancelling an already-cancelled ladder
returns `cancelled_orders: 0` (no state change).

**200 OK** (flattened): `revision`, `world_time_ms`, `ladder`, `cancelled_orders`,
`released_cents`, `released_units`.

**Errors:** auth/session errors; `404 ladder_not_found`; `500 internal_error`.

### `POST /api/market/baskets/preview` and `POST /api/market/baskets/execute`

Authenticated; ordered basket of 1..=`risk_caps.max_basket_legs` (10) legs:

```json
{
  "stop_on_failure": false,
  "legs": [
    { "kind": "limit", "side": "buy", "sku": "sticker-34_stack", "price_cents": 100, "qty": 1 },
    { "kind": "market", "side": "sell", "sku": "sticker-34_stack", "qty": 1, "min_price_per_unit_cents": 90 },
    { "kind": "iceberg", "side": "sell", "sku": "sticker-34_stack", "price_cents": 100, "qty": 5, "tip_qty": 2 },
    { "kind": "ladder", "ladder": { /* LadderRequest */ } },
    { "kind": "cancel_order", "order_id": "ord_00000003" },
    { "kind": "cancel_ladder", "ladder_id": "lad_00000001" }
  ]
}
```

Order-like legs (`limit`/`market`/`iceberg`) use the same fields as
`OrderRequest`. Ladders use a nested `ladder` object. Execution is
**sequential in controller order and explicitly not atomic across SKUs**: each
leg is its own atomic engine command, failures are reported per leg, and
`stop_on_failure` (default `false`) marks remaining legs `skipped` after the
first failure. Each executed leg emits its own trades/tape prints.

Preview response (flattened): `stop_on_failure`, `legs[]` (`index`, `kind`,
`sku`, `ok`, `skipped`, `error: {code,message}|null`, `order_preview`,
`ladder_preview`, `cancel_target`), `total_estimated_cost_cents`,
`total_estimated_proceeds_cents`, `total_fees_cents`, `failure_count`,
`all_ok`, `revision`, `world_time_ms`. Preview simulates legs sequentially on a
cloned world so later legs see earlier cash/item/book changes.

Execute response (flattened): `revision`, `world_time_ms`, `stop_on_failure`,
`legs[]` (`index`, `kind`, `sku`, `status` = `executed`|`failed`|`skipped`,
`error`, `order`, `ladder`, `iceberg`, `released_cents`, `released_units`,
`trades[]`), `executed`, `failed`, `skipped`.

**Errors (basket shape/before running):** auth/session errors;
`400 invalid_basket` (empty, too many legs). Per-leg errors are returned inside
`legs[].error` using the same Market error codes.

### `GET /api/market/order-profile`

Public config-gated feature/capability summary for Market tickets and panels:
`advanced_orders_enabled`, `pegged_orders_enabled`, `stop_orders_enabled`,
`trailing_stop_enabled`, `maker_fee_bps`, `taker_fee_bps`, `maker_rebate_bps`,
`latency_ticks`, `max_latency_ticks`, `max_working_orders_per_agent`,
`max_queue_depth_per_level`, `queue_ttl_ticks`, `trade_hold_profile`,
`trade_hold_ms`, `max_pegged_offset_bps`, `max_stop_slippage_bps`,
`trigger_check_interval_ticks`, `rfq_enabled`, `stream_enabled`, `rfq` caps
(`max_open_requests_per_agent`, `request_ttl_ticks`, `min_quote_size_units`,
`max_quote_size_units`, `max_quotes_per_request`, `price_improvement_cap_bps`,
`exposure_cap_cents`) and `stream` caps (`max_queue_events`,
`event_ttl_ticks`, `max_events_per_tick`, `heartbeat_ticks`). The same object
is embedded as `order_profile` on `GET /api/market/items/{sku}`. Defaults keep
all advanced/RFQ/stream flags disabled, `trade_hold_profile: "game_30m"`,
`trade_hold_ms: 1800000`, maker fee/rebate 0, taker fee 300 bps and
`latency_ticks: 0`.

### Advanced Market orders (T38, config-gated)

`POST /api/market/orders/preview` and `POST /api/market/orders` accept the
additive fields `trigger_price_cents`, `trigger_on` (`reference`|`last`|`trade`),
`trail_offset_bps` and `peg_offset_bps` with order kinds `stop`, `stop_limit`,
`trailing_stop` and `pegged` in addition to `limit`/`market`/`iceberg`. When the
corresponding `simulation.order_profile` flags are disabled (default) these
kinds return `400 invalid_order_kind` and legacy orders/fees/locks are
unchanged. When `advanced_orders_enabled` is true:

- Stops rest off-book with escrow locked (buys at the stop slippage cap, sells
  in item escrow) and trigger only on their configured observed price
  condition; the original order becomes `triggered` and an activated child
  order executes atomically (stop-limit as a limit at `price_cents`, stop and
  trailing stop as bounded-slippage market orders; failed activation releases
  escrow). Trailing stops persist and update `trail_extreme_cents` from the
  observed extreme and trigger on the configured retracement bps.
- Pegged quotes are resting limit orders with `peg_offset_bps`; they reposition
  with the reference inside `max_pegged_offset_bps` bounds without crossing the
  book (buy escrow tracks price×qty).
- Maker/taker fees use `maker_fee_bps`/`taker_fee_bps` on the maker/taker sides;
  `maker_rebate_bps` is paid to the maker from collected house fees, conserving
  cash with non-negative house net fee. Trade views add `buyer_fee_cents`,
  `seller_fee_cents`, `maker_rebate_cents` (`fee_cents` keeps seller fee).
  Previews include immediate buyer taker fees and the resting-buy maker-fee
  reserve in `escrow_required_cents`; placement requires that available cash,
  and the maker fee is checked before any fill mutation so insufficient buyer
  fee leaves the resting order/escrow untouched.
- Deterministic submission latency queues limit orders for `latency_ticks`
  (bounded by `max_latency_ticks`, `max_queue_depth_per_level` queue cap,
  `queue_ttl_ticks` expiry with escrow release) before they enter the book.
- `trade_hold_profile` selects the purchase hold duration (`game_30m` uses the
  legacy `locks.purchase_lock_ms` / 30-minute default; `realism_7d` selects
  `realism_trade_hold_ms` / 7 days) across previews, fills and item locks.
- `GET /api/market/orders` returns persisted trigger/peg/pending metadata on
  `OrderView` (`trigger_price_cents`, `trigger_reference`, `trail_offset_bps`,
  `trail_extreme_cents`, `triggered`, `activated_order_id`, `peg_offset_bps`,
  `pending_until_tick`; `status` can be `triggered`). Cancelling a pending/
  stop/pegged order clears its persisted advanced-order metadata entry;
  triggered/filled terminal history entries are pruned with order history.

### `GET /api/market/items/{sku}/book/stream` (T39, config-gated SSE)

Disabled config returns `404 stream_disabled`. When `simulation.stream.enabled`
is true this SSE endpoint (optional `depth` 1..=20) reuses the global
`<epoch>-<seq>` event ids, bounded replay ring and coalescing semantics. It
emits named `book_snapshot` frames (`type:"book_snapshot"`, `sku`, `revision`,
`world_time_ms`, `depth`, bounded `bids`/`asks` levels `{price_cents, qty,
order_count}`, `truncated`, `resync`, `resumed`), `book_delta` frames
(`type:"book_delta"`, changed/removed level lists, `resync_required:false`,
`truncated`), and `resync_required` frames (`reason`, `current_event_id`,
`revision`) followed by a fresh snapshot when the `Last-Event-ID` is
malformed/from another epoch/evicted or the client lags. `Last-Event-ID`
resume semantics are snapshot-resume, not historical delta replay: a valid
same-epoch id within the hub ring (or the latest id) produces a fresh bounded
snapshot marked `resumed:true` and advances the cursor boundary (the hub
records replay classification/metrics), while invalid/evicted/other-epoch ids
emit `resync_required`. Per-SKU historical deltas are not retained. Deltas
reconstruct the full snapshot exactly (including `truncated`); truncation-state
changes, changes over the bounded delta budget (`depth*2`, capped by
`stream.max_queue_events`) or oversized/backpressured bursts fall back to a
full snapshot; payloads are bounded (`depth` ≤ 20).

### RFQ / dark pool (T39, config-gated)

All RFQ routes require a session cookie. When `simulation.rfq.enabled` is
false every route returns `409 rfq_disabled` and creates no state or snapshot
fields.

- `POST /api/market/rfq/requests` — body `{sku, side, qty, price_cents,
  client_request_id?}`; validates tradable SKU, qty min/max, exposure cap and
  open-request cap; idempotent by trimmed `client_request_id` and
  `X-Idempotency-Key`. Expiry/prune runs first; replay lookup then resolves
  before status/cap/market validation so retries stay stable after reference
  moves, cap changes or a filled request while the keyed record is still
  retained (same key + matching body returns the existing request; a different
  body returns `400 invalid_rfq_request`). If expiry or bounded retention has
  already evicted the record, normal create validation applies instead.
  Returns `{revision, world_time_ms, request}`.
- `POST /api/market/rfq/requests/{id}/cancel` — requester cancels and releases
  all open quotes' escrow; returns the cancelled request view even when the
  just-cancelled terminal record is immediately evicted by retention pruning.
- `POST /api/market/rfq/requests/{id}/quotes` — provider submits body
  `{price_cents, qty?, client_quote_id?}`; side is opposite the request, price
  respects the request limit and `price_improvement_cap_bps` reference band,
  qty matches request, and the provider's side is escrowed upfront (items for
  sells, Market cash for buys). Idempotency by trimmed `client_quote_id` and
  `X-Idempotency-Key` resolves after expiry/prune but before
  request-status/reference-band/cap checks so retries after reference moves or
  request fills return the existing quote while it remains retained; if expiry
  or bounded retention already evicted it, normal validation applies. Returns
  `{revision, world_time_ms, quote}`.
- `POST /api/market/rfq/quotes/{id}/cancel` — provider cancels and releases
  escrow; returns the cancelled quote view even when retention pruning evicts
  the newly terminal quote immediately.
- `POST /api/market/rfq/quotes/{id}/accept` — requester executes atomically
  (`X-Idempotency-Key` supported); settles via the fill pipeline, consumes
  escrow, releases every sibling open quote for the request with terminal
  `cancelled` status and full provider escrow refund, updates supply ledger
  and tape, and returns `{revision, world_time_ms, trade, fill}`. Executed
  trades print to the Global Tape under venue `otc` with related ids
  `rfq_request:<id>`, `rfq_quote:<id>`, `rfq_trade:<id>` and receipt
  `attribution: "otc_tape_rfq_receipt"`; quote price/provider stay dark to
  unrelated accounts until execution.
- `GET /api/market/rfq` — viewer-scoped `{enabled, requests, quotes, trades,
  revision, world_time_ms}`; open requests are visible as a board, quotes only
  to the requester and provider, receipts only to buyer/seller; all lists are
  bounded to 100 entries. Persisted state is bounded too: oldest terminal
  requests (and their terminal quotes), terminal quotes and executed trades are
  pruned to `MAX_RFQ_REQUESTS=32`, `MAX_RFQ_QUOTES=64` and
  `MAX_RFQ_TRADES=32`; open/escrowed records are never pruned. Expired open
  requests/quotes are released deterministically on tick/operation.

### `POST /api/market/sor/preview`

Public read-only (optional session cookie supplies acting owner for self-trade
exclusion). Body `{sku, side, qty, limit_price_cents?, fee_bps?,
exclude_owner_id?, include_derived? (default true)}`. Walks bounded executable
book levels (real orders + optional derived account-backed quotes, max 20
levels), honors limit price and explicit fee bps (defaults to active advanced
taker fee, else 0), excludes acting-owner liquidity and returns `{revision,
world_time_ms, preview}` with `qty_requested/qty_filled/qty_unfilled`,
`fee_bps`, `gross_cents`, `fee_cents`, `net_cents`, average price/net,
`limit_price_cents`, `levels[]` (`price_cents`, `qty`, `gross_cents`,
`fee_cents`, `net_cents`, `sources`, `owner_labels`, `quote_ids`), `sources`,
`fully_routed`, `ownership_excluded`, `derived_included`.

### `GET /api/tape`

Public Global Tape with filters and cursor pagination. Query parameters:
`sku`, `venue` (one of `market`, `vault_retail`, `vault_buyback`, `exchange`,
`wanted`, `otc`, `quiet`, `bundle`, `auction`, `liquidation`), `actor`
(matches buyer or seller profile/actor id), `big_only` (or `big`;
`true/false/1/0`), `from_ms`, `to_ms` (inclusive game-time bounds), `limit`
(default 50, max 200), `before_id` cursor (only entries with `id < before_id`).

**200 OK** — entries newest-first:

```json
{
  "items": [
    {
      "id": 3,
      "world_time_ms": 1766210000000,
      "revision": 13,
      "sku": "sticker-34_stack",
      "qty": 1,
      "unit_price_cents": 100,
      "gross_cents": 100,
      "venue": "market",
      "buyer_id": "p_0002",
      "seller_id": "p_0001",
      "side": "buy",
      "trade_id": 1,
      "order_id": "ord_00000002",
      "maker_order_id": "ord_00000001",
      "related_ids": ["ord_00000002", "ord_00000001"],
      "big_print": false,
      "fee_cents": 5
    }
  ],
  "total": 3,
  "next_cursor": 2,
  "revision": 14,
  "world_time_ms": 1766210000000
}
```

`total` counts all entries matching the filters (excluding the cursor). Exactly
one tape entry is appended per public fill/leg; `BIG PRINT` uses the configured
notional threshold. Public fills also emit typed MIB signals (`TapePrint`,
`AttentionSignal` for big prints, `SupplyChange`, `DemandSignal`), and the
price/FVM/candle updates described below. Quiet Desk never appends a public
print.

**Errors:** `400 invalid_venue`, `400 invalid_request` (bad boolean/number or
`from_ms > to_ms`).

### Market engine notes (valuation, tape, MIB, candles, config)

- **Reference price (simulated Steam Price):** starts at the catalog
  `seed_price_cents`; every public print moves it toward the print price (or in
  the aggressor direction when the price equals the reference) by
  `base_impact_bps × venue_weight_bps × min(notional / (reference × size_reference_units), max_size_ratio_bps)`
  of the distance, with a minimum `min_impact_cents` (so every print has a
  non-zero effect unless clamped at the minimum price) and a per-print cap
  `max_print_impact_bps`. For `vault_buyback` prints the smaller
  `vault_buyback_size_reference_units` (high 8, medium 4, low 2) replaces
  `size_reference_units` and the venue weight is 10000 bps. Each tick pulls
  the reference toward a drifting anchor
  by `tick_mean_reversion_bps`; once per game day the anchor reverted toward
  the catalog seed and received a deterministic bounded drift. T40 replaces the
  materialized-only daily path with pure derived all-SKU dynamics driven by
  `simulation.volatility` (slow/fast noise, momentum, clustering, collars,
  per-tick caps, speed-amplified integrated phase); untouched SKUs derive
  quotes/candles/stats/Vault prices/index entries without entering `market.skus`,
  while touched SKUs keep reference/FVM precedence and evolve toward the derived
  baseline. Quote responses add additive `volatility_bps`, `spread_hint_bps`
  and `mid_offset_bps` fields. `World::apply_reference_shock(sku, delta_bps)`
  and `ExternalFlow { sku, delta_bps }` MIB signals apply event shocks clamped
  to `shock_max_bps`.
- **FVM (Fair Value Mark):** robust blend of reference, top-of-book
  microprice/mid (liquidity-tier weighted, quote deviation clamped to
  `max_quote_deviation_bps`; one-sided quotes scaled by
  `one_sided_quote_weight_bps`), and an optional Vault quote hook (absent by
  default). Excludes the viewer's own quotes when a viewer/session is supplied
  (`quote`/`market/items`), bounded within `start ± max_tick_move_bps` per
  tick; attribute premium hook clamped to `attribute_premium_cap_bps`. A lone
  own bid cannot pump FVM beyond bounds. Confidence is reported in bps.
- **Candles/stats:** each trade updates the current 5-minute tick candle,
  daily bucket, bounded recent trades, 24h/7d change, 24h volume/high/low and
  sparkline. Intraday history retains `market.tick_candle_history_ticks` (500)
  candles per active SKU; daily history retains 32 days. Untouched SKUs
  synthesize bounded derived candles/sparkline/stats from the same pure price
  process on read (zero volume/trades, no state materialization); intraday
  buckets are aligned to touched aggregation labels/timestamps (hour bucket =
  `floor(tick / ticks_per_hour) * ticks_per_hour`, `start_ms = bucket_tick *
  tick_ms`) and daily buckets use touched `tick = day_index`, `start_ms =
  day_index * day_ms`, emitting only intervals inside elapsed game time.
  Untraded touched states with empty histories fall back to the same derived
  stats/candles.
- **Config additions:** `data/content/config.json` now carries
  `market.recent_trades_limit`, `market.tape_history_entries`,
  `market.iceberg_default_tip_bps`, `market.iceberg_min_tip_qty`, and the
  `valuation` block (`reference`, `tape_impact`, `fvm`); see `docs/CONTENT.md`.
- **Engine state:** `World` adds `inventory` (unique instances, stacks,
  ownership, escrow markers, locks), `mib` (typed signal buffer/collector),
  `tape` (bounded Global Tape), `market` (seeds, per-SKU valuation/candles/
  recent trades, orders, ladders, icebergs, actor cash placeholders) and
  `active_trade_lock_multiplier_bps` (macro hook; `None` uses the rules
  default 10,000 bps). All new fields have serde defaults for older snapshots.
  Purchase locks apply `30 game minutes × multiplier` (`purchase_lock_ms`).
  Retiring a profile cancels its open orders/icebergs/ladders and releases
  escrow before marking it retired. `sim::advance_ticks` now calls the market
  tick hook per crossed tick (Task 11 replaces the pipeline while preserving
  the advanced-world-time contract).


## Screener

### `GET /api/screener`

Compact full-catalog Screener query over tradable SKUs only (keys, collectibles
and souvenir-only stickers are excluded from rows, totals, saved-screen
matches and `market_count`/`consensus_count`). Optional session cookie applies
own-quote-excluded FVM and viewer-scoped ETags like `/api/market/items`. The
server builds one compact row per tradable catalog SKU (market quote, analyst consensus
and Vault intake state) and caches the snapshot per world
revision/time/viewer (bounded cache, at most two entries); subsequent queries
in the same revision evaluate conditions/search/sort/pagination against the
cache without rebuilding all 38k rows or holding the world lock while
filtering/serializing. Cached rows are complete for the current revision;
cache entries are invalidated by revision changes and operator world reset.

Query parameters:

- `page` (1-based, default 1), `per_page` (default 50, clamp `1..=100`).
- `logic`: `and` (default) or `or` across the active condition list.
- `conditions`: JSON array of `{field, op, value}` objects (max 32 entries,
  16 KiB raw); blank `value`s are ignored, values are trimmed and max 128
  chars. `field` is one of `price_cents`, `discount_vs_reference_bps`,
  `spread_bps`, `change_24h_bps`, `change_7d_bps`, `volume_24h_gross_cents`,
  `demand_score_bps`, `consensus_expected_change_bps`, `consensus_bullish_bps`,
  `consensus_confidence_bps`, `confidence_bps` (numeric) or `intake_state`,
  `demand_label`, `category`, `rarity` (text); `op` is one of `gte`, `lte`,
  `eq`, `neq`, `contains` with numeric/text semantics matching the web
  Screener (numeric `contains` matches decimal string form; empty conditions
  return all SKUs).
- `search`: case-insensitive substring over `name`, `sku`, `category_name`
  and `rarity_name` (applied after conditions, before pagination).
- `sort`: same sort names as `/api/market/items`, default `top_volume`
  (`volume_24h_gross_cents` desc, `volume_24h_qty` desc, SKU ascending); all
  sorts end with SKU ascending tie-break. `biggest_discount` and `below_steam`
  restrict rows to positive best-ask discounts (excluding over-Steam/no-ask
  rows) before pagination, matching `/api/market/items`.
- `screens`: optional JSON array of saved-screen query summaries (max 8
  entries, 32 KiB raw) `{id, logic?, conditions, include_skus?}`; ids must be
  unique and 1–64 chars, each screen accepts up to 32 conditions. Returns one
  `screens[]` entry per request in order with `total` (matching SKU count) and,
  only when `include_skus=true`, `skus` (matching SKU ids in canonical
  `top_volume` order). Each request caps returned SKU ids across all screens at
  **5,000** (`skus_truncated: true` marks entries whose list was cut short) and
  evaluates at most **8 × catalog size** rows (bounded on the full catalog);
  the web client chunks larger saved-screen sets into multiple bounded
  requests. Used by the web Screener for saved-screen match counts and
  new-match alerts without downloading all rows.

**200 OK** (page of compact rows plus catalog/consensus counts and optional
saved-screen summaries):

```json
{
  "items": [
    {
      "sku": "sticker-34_stack",
      "name": "Sticker | Banana",
      "image": "sticker-34.webp",
      "category": "stickers",
      "category_name": "Stickers",
      "rarity": "rarity_rare",
      "rarity_name": "High Grade",
      "rarity_color": "#4b69ff",
      "price_cents": 85,
      "reference_price_cents": 85,
      "fvm_cents": 85,
      "discount_vs_reference_bps": null,
      "spread_bps": null,
      "change_24h_bps": null,
      "change_7d_bps": null,
      "volume_24h_gross_cents": 0,
      "demand_label": "steady",
      "demand_score_bps": 10000,
      "confidence_bps": 8000,
      "intake_state": "open",
      "vault_demand_label": "steady",
      "consensus_median_target_cents": 85,
      "consensus_expected_change_bps": 0,
      "consensus_bullish_bps": 1666,
      "consensus_confidence_bps": 7588,
      "consensus_low_target_cents": 82,
      "consensus_high_target_cents": 89
    }
  ],
  "total": 37945,
  "page": 1,
  "per_page": 50,
  "total_pages": 759,
  "market_count": 37945,
  "consensus_count": 37945,
  "screens": [],
  "revision": 42,
  "world_time_ms": 1790000000000
}
```

The response is wrapped with the same conditional-GET headers as other read
endpoints (`ETag` / `Cache-Control` / `Vary: Cookie`; ETag includes catalog and
content versions, world revision/time, viewer presence and normalized query
parameters/conditions/screens); matching `If-None-Match`/HEAD returns `304`
without building or scanning the read model and `400` errors are never
converted to `304`. Row fields are computed under one lock from
`quote_lite_with_book`, `analyst_consensus_list` and
`vault_effective_sku_state`, matching the existing market/analyst/intake
contracts. **Errors:** `400 invalid_request` for malformed conditions/screens/
pagination or invalid logic/field/op/limits, `400 invalid_sort` for an unknown
sort.

## Collections album

Public read-only collection album derived from full collection membership in
the loaded catalog. New catalogs carry complete bidirectional membership in
`Collection.contains_base_ids` (sorted, deduplicated base-item ids from source
collection `contains` items plus associated `crates`) and `BaseItem.collections`
(sorted, deduplicated collection ids); older catalogs without those fields fall
back to the primary `BaseItem.collection` link. All 110 catalog collections are
returned, including any empty collection with `item_count: 0`, empty
`categories`/`preview_items`, completion `0` and `completed: false`. The shipped
full catalog populates all 110 collections with 2,918 memberships over 2,907
distinct base items (2,711 source `contains` item memberships plus 207 container
crate associations; two souvenir packages belong to seven and six collections
and count in each). `BaseItem.collection` remains the single primary collection
for engine/trade-up compatibility. Optional active-session cookies attach
viewer-scoped progress using exactly the resolved active non-retired profile
(invalid/stale cookies are treated as anonymous); ownership scans only
inventory instances/stacks with `owner_id == viewer`, summing stack quantities
and counting each unique instance as one unit, so bot/house and other-profile
holdings never contribute. Collection membership is defined over base items; a
base item counts as owned when any of its SKUs is held, and progress counts
distinct base items per collection (a multi-collection item counts once in each
collection it belongs to).

### `GET /api/collections`

**200 OK** returns `{ "items": [CollectionSummary], "total": 110,
"viewer_progress": CollectionAlbumProgress | null, "revision",
"world_time_ms" }`. Each `CollectionSummary` is `{ "id", "name",
"release_date", "item_count", "categories": [{ "category", "category_name",
"count" }], "preview_items": [{ "base_id", "name", "image", "category",
"rarity", "rarity_name", "rarity_color" }], "progress": CollectionProgress |
null }`. `preview_items` is bounded to up to four representative base items
(rarest first, deterministic tie-break by name/id), `categories` follows
catalog category order, and `item_count` is the number of member base items.
`CollectionProgress` is `{ "owned_distinct", "total_distinct", "owned_units",
"completion_bps", "completed" }`; `completion_bps` is rounded half-up and `0`
for empty collections, `completed` is true only when `total_distinct > 0` and
`owned_distinct == total_distinct`. `CollectionAlbumProgress` (present only
with an active session viewer) is `{ "started_count", "completed_count",
"owned_distinct", "total_distinct", "owned_units", "completion_bps" }`
aggregated by summing per-collection progress, so a multi-collection base item
counts once in each collection it belongs to; anonymous responses return `null`
for both per-collection `progress` and `viewer_progress`. Responses carry a strong
`ETag` keyed by catalog/content versions, world revision/time and resolved
viewer, plus optional-cookie cache headers (`Vary: Cookie`; `private, no-cache`
with a viewer, public policy otherwise) and support `If-None-Match` 304 before
building the album.

### `GET /api/collections/{id}`

**200 OK** returns `{ "id", "name", "release_date", "item_count",
"categories", "progress": CollectionProgress | null, "items":
[CollectionItem], "revision", "world_time_ms" }` where each `CollectionItem`
is `{ "base_id", "name", "item_type", "category", "category_name", "rarity",
"rarity_name", "rarity_color", "image", "owned", "owned_units" }` in
deterministic category/rarity/name order. `owned`/`owned_units` are `false`/`0`
for anonymous reads. Supports the same optional viewer, ETag/304 and cache
headers as the list route (ETag also includes the collection id). **Errors:**
`404 collection_not_found` for unknown ids (never 304, even with
`If-None-Match: *`); malformed/unknown collection ids are validated before
conditional handling.

## Hall of Fame / Float Museum

Public showcase derived from concrete world inventory only (never virtual
stock offers). The endpoint is open to anonymous readers and accepts an
optional active-session cookie only to attach the viewer's own public
standing.

### Privacy policy

- **Allowlisted public owners only:** non-retired profiles (display name,
  avatar, profile id, difficulty, titles, league division), named bot firms
  from the bot ecosystem, public contacts, the four legacy partner bots and
  the VAULT730 Trade Desk showcase shelf. Owner descriptors expose a public
  handle/kind/archetype and never raw internal actor ids for bots/venues.
- **Skipped owners:** retired profiles (the only current visibility marker in
  the profile schema), private/system house books (`vault_retail`,
  `vault_treasury`) and any unknown/unlisted actor id. Future non-public actors
  therefore never leak by default.
- **No private data:** responses never include wallet balances, net worth,
  escrow, debt, cost basis, orders, watchlists, notifications or retired
  profile names. Retired/unknown-owned instances are excluded from every board
  and from statistics.
- **No invented ownership:** only concrete `inventory.instances` and
  `inventory.stacks` rows count; virtual stock offers are derived lazily and
  are not treated as collectors' holdings.

### `GET /api/hall-of-fame`

Query `limit` is an integer `1..=25` (default `10`) bounding each board.
**200 OK** returns `{ "float_museum": [HallFloatEntry], "top_crafts":
[HallCraftEntry], "top_collectors": [HallCollectorEntry], "stats":
HallStats, "viewer": HallViewer | null, "revision", "world_time_ms" }`.

- **`float_museum`** — concrete public unique skin instances ranked globally by
  raw `float_micro` ascending (lowest float = rarest), then rarity tier
  descending, display value descending and instance id ascending. The variant
  range percentile (`float_percentile_bps` = half-up `(float - min) / (max -
  min) × 10_000`, clamped `0..=10_000`) is secondary display context only and
  never changes global board order. Only variant SKUs with both authored float
  bounds contribute: floatless unique instances (no authored bounds entirely,
  e.g. vanilla knives) and instances whose SKU is missing either bound are
  excluded from float ranking, `best_float_*` stats and float display values
  (no float/pattern premiums, no invented bounds). Each entry exposes
  instance/SKU/base names, image, category, rarity metadata, collection,
  wear/edition, `float_micro`, range bounds, `float_percentile_bps`,
  `float_tier` (best tier key: `min_float` at exact variant minimum /
  percentile `0`, else `top_0_01_pct` ≤ 1 bp, `top_0_1_pct` ≤ 10,
  `top_1_pct` ≤ 100, `top_5_pct` ≤ 500, `top_10_pct` ≤ 1 000, otherwise
  `null`), pattern label/tier, bounded applied sticker previews (`slot`,
  `sticker_sku`, `name`, `image`, `value_cents`), `display_value_cents`
  (`instance_value_cents`), owner descriptor and deterministic `badges`:
  `min_float` at exact variant minimum plus the best threshold badge
  (`top_0_01_pct` ≤ 1 bp, `top_0_1_pct` ≤ 10 bps, `top_1_pct` ≤ 100,
  `top_5_pct` ≤ 500, `top_10_pct` ≤ 1 000). Thresholds and rounding come from
  the shared engine float helper used by all read DTOs.
- **`top_crafts`** — concrete public instances with at least one applied
  sticker ranked by engine `sticker_uplift_cents` descending, sticker reference
  value sum descending, sticker count descending, display value descending and
  instance id ascending. Includes sticker previews with names/values,
  `sticker_count`, `sticker_slots_total`, `sticker_total_value_cents`,
  `sticker_uplift_cents`, `sticker_premium_bps` (uplift over SKU FVM),
  `four_sticker_combo` (≥ 4 applied stickers) and `full_set_bonus` (all
  configured slots filled with the same sticker SKU). Floatless entries carry
  `floatless: true`, `float_micro: null`, `pattern_label: null` and
  `pattern_tier: null`, and their display value includes sticker uplift without
  any float/pattern premium (legacy stale float/pattern fields are suppressed
  on read).
- **`top_collectors`** — non-retired profiles with at least one owned SKU,
  ranked by `collector_score = distinct_skus + owned_instances + 10 ×
  completed_collections` descending, then owned instances, distinct SKUs,
  stack units and profile id ascending. Entries expose only public profile
  metadata (id, name, avatar, difficulty, titles, division) plus
  `owned_instances`, `distinct_skus`, `stack_units`, `started_collections` and
  `completed_collections` (non-empty collections with every member base item
  owned). No balances, net worth or cost basis are returned.
- **`stats`** — `{ "public_instances", "public_stacks", "public_owners",
  "public_profiles", "public_collectors", "sticker_instances",
  "best_float_percentile_bps", "best_float_micro", "top_value_cents" }` over
  the allowlisted public concrete inventory. `best_float_micro` /
  `best_float_percentile_bps` select the first float-museum row using the same
  raw-float/rarity-tier/value/instance-id comparator and retain that selected
  instance's own variant-range percentile. Nullable values are `null` when no
  public instance qualifies (including when only floatless/absent-bound
  instances exist).
- **`viewer`** — `null` for anonymous/invalid/retired sessions; otherwise `{
  "profile_id", "name", "avatar", "collector_score", "owned_instances",
  "distinct_skus", "stack_units", "completed_collections", "rank", "listed" }`.
  `rank` is the overall public collector rank (`null` with no owned SKU) and
  `listed` reports whether the viewer appears in the truncated returned board.

Responses carry a strong `ETag` keyed by catalog/content versions, world
revision/time, normalized `limit` and resolved viewer, plus optional-cookie
cache headers (`Vary: Cookie`; public policy for anonymous reads,
`private, no-cache` with a viewer) and support `If-None-Match` 304 before
building the read model. **Errors:** `400 invalid_request` for malformed or
out-of-range `limit`.

## VAULT730, inventory and item systems (Task 6)

Task 6 adds the VAULT730 storefront, dynamic intake/meta and promos, client
cart checkout validation, inventory tools (lockers, moves, auto-file rules,
grouping/sorting), Container Bay, Trade-Up contracts, sticker craft, public
pedigree, curator certification and profile watchlist. All amounts are integer
cents and all rates are integer bps/micro units. All mutations require the
active `vault_session` cookie, bump the world `revision`, persist a snapshot
and broadcast a revision event; public Vault reads are open and accept an
optional session cookie to select the viewer's difficulty pricing/quota and to
include viewer-scoped fields.

**Non-tradable policy:** all collectibles (604 base items/SKUs) and souvenir-only
stickers (924 base items/SKUs) are hidden completely from Vault storefront/
intake/promos/campaigns/deals and cannot be acquired or bought back; keys
remain visible and purchasable from Vault retail at **normal price only**, with
no promotions, no buyback (`buyback_available: false`, `buyback_cents: null`)
and no trading. Vault promos/campaigns/deals exclude non-tradable SKUs (keys,
collectibles and souvenir-only stickers) and campaign stock counts only
promo-eligible SKUs; hidden collectible/souvenir-only stock is excluded from
category cap accounting. Vault item cards/detail expose `tradable: bool` (false
for keys, collectibles and souvenir-only stickers; true for ordinary items).
Hydration removes legacy non-tradable promos/overhangs/campaign featured
entries and cancels related legacy venue state; legacy owned items remain owned
in inventory. Non-tradable collectibles may still be delivered as passive game
prize rewards (for example `collectible-5110_stack` in `data/games.json`) but
are not Upgrader stakes/targets or game favorites.

### Shared VAULT730 pricing and state contracts

- **Books:** `vault_retail` owns the Retail Book inventory, `vault_trade_desk`
  owns the Exchange Trade Desk assortment, and `vault_treasury` accounts for
  the shared house reserve. Curated/fallback seeded initial stock is
  deterministic from the world seed: 1–6 unique instances per skin variant and
  10–60 units per stackable tradable SKU (mapped `PriceBook` tiers and
  price/rarity caps below override this scale; the 10 classified limited
  unmapped containers always get deterministic stock `1`), plus the rich
  deterministic Trade Desk assortment (288 total positions: 232 stackables +
  56 unique variants; 284 immediately available and 4 trade-locked showcase
  instances; legacy worlds backfilled idempotently).
  The initial category caps in `config.json` are calibrated to the curated catalog
  variant counts so the storefront starts open rather than immediately FULL. In
  virtual/large-catalog mode unit caps scale with category SKU growth, FVM caps
  additionally scale with the category reference-price level (including live
  `PriceBook` medians), and share caps scale with SKU growth under an 80% ceiling.
  Virtual baseline stock is deterministic from the shared price/rarity-aware
  effective supply model: mapped `PriceBook` tiers use sticker
  `[0,8,24,64,160,400]`, other stackable `[0,4,8,16,36,80]` and unique
  `[0,2,3,4,6,10]` tables, capped for tiers `>= 1` by effective reference price
  (`>= $1,000` -> 1, `>= $100` -> 2, `>= $10` -> 8, `>= $1` -> 40, `< $1`
  uncapped) and non-sticker rarity (`R >= 6` -> 4, `R == 5` -> 6); tier 0 is a
  zero-stock finite floor (`target 1`, `soft 1`, `hard 2`) with no
  campaign/event restock. Unmapped rows use deterministic fallback ranges
  (`1..=6` unique, `10..=60` stackable/sticker), the same caps and target
  `effective + 1`; `S* = max(1, effective + 1)` everywhere so initial derived
  intake stays `Open`. The 10 unmapped/limited event/operation containers are
  classified deterministically in the catalog as finite limited supply: stock
  `1`, target `2`, soft `2`, hard `4`, tradable/listed/openable but excluded
  from restock, boom/capsule-flood/event supply, campaigns, clearance and
  promos. Discontinued containers (`case_discontinued`) also have stock
  withdrawn to zero and reject Vault buyback while held copies stay tradable
  and openable. Curated worlds below the 6,000-SKU threshold use the
  same eager fallback/cap/target rules; sticker category caps are calibrated to
  the new scale (`5000` units, `800,000` cents FVM, `4000` bps share defaults,
  scaling virtually to a ~727k-unit cap, ~$2.24M reference-FVM cap and 80%
  share ceiling). Legacy snapshots require a fresh seed-730 reset.
  Generated unique floats (seeded stock, virtual offers, container opens,
  seeded venue/partner/quiet/market-maker books, campaigns/booms and
  rewards/trade-desk items) use the shared engine deterministic generator:
  94.5% uniform within the resolved SKU/variant range and wear band plus an
  authored 5.5% low-float tail (4.5% top 1%, 0.8% top 0.1%, 0.15% top 0.01%,
  0.05% top 0.001%, with uniform overlap yielding ~6.45% top 1%, ~1.55% top
  0.1%, ~0.34% top 0.01% and ~0.08% top 0.001% aggregate). Container openings
  draw over the target row's full variant range without a wear-band clamp and
  derive wear/variant SKU from the float as before. Known floatless unique SKUs
  (non-stackable with no authored float bounds, e.g. vanilla knives) are
  normalized consistently across every mint path (seeded retail/venue books,
  container openings, game/progression rewards, campaigns/booms, market-maker
  and dev liquidity seeders): `float_micro = 0`, `pattern_seed = Some(0)`, no
  pattern tier/label, no derived wear (`wear: null`) and no float/pattern
  premium; container outcomes omit wear/range bounds/percentile/tier/badges and
  report `float_micro: null` and `pattern_label: null` (seed normalized to `0`)
  for floatless drops.
  Floatless/absent-bound bases are excluded from trade-up
  output pools. Generated
  `(sku, float_micro, pattern_seed)` pairs dedupe within pools/active offers
  via deterministic rerolls and a bounded salt phase; trade-up outputs keep the
  normalized average float mapping unchanged. Floatless/absent-bound trade-up
  output bases (for example vanilla knives) are excluded from eligible output
  pools.
- **Difficulty pricing:** anonymous reads and unknown actors use Standard
  difficulty anchors; an authenticated viewer's profile difficulty selects
  `vault_base_markup_bps`, `vault_base_buyback_margin_bps`,
  `promo_stock_multiplier_micro` and intake capacity. Quotes are integer math
  with half-up rounding and $0.01 floors where configured.
- **Sale:** `sale = reference × (1 + markup + supply/demand/volatility terms − buyback_pressure)`
  with `buyback_pressure` in bps and a 500 bps sale-bps floor. When an active
  promo targets the SKU, the promo base price is
  `reference × (1 − discount_bps)` instead of markup/pressure (promo prices are
  unaffected by buyback pressure). Unique skin
  instances add shared float/pattern/sticker premiums (computed from the
  instance and current sticker reference values) plus the bounded provenance
  premium, capped by `crafting.unique_pricing.total_premium_cap_bps` and
  provenance `total_cap`. **Container EV floor:** every Vault sale path for a
  container clamps the quote/sale price up to
  `container_sale_floor_cents = max(1, container_open_required_acquisition_cents(
  current_preview_ev, ev_house_edge_bps) − key_reference)` (key reference only
  when `requires_key`), where current EV uses `max(sku_fvm_cents,
  market_reference_price)` per drop target and includes unique wear resolution
  + conservative float/pattern premium. Promo creation clamps container
  discount so the promo sale cannot undercut the floor; campaign deals/views
  apply the same floor. The floor and EV validation use the 10% default
  house edge (`ev_house_edge_bps` 1000) at both committed PriceBook references
  and catalog seed fallbacks.
- **Buyback:** `normal = reference × clamp(1 − base_margin − overstock − buyback_pressure, 0..1)`,
  then
  multiplied by the `LIMITED` tiered multiplier and the house-reserve step-down
  multiplier. Each executed buyback line (stack or unique instance; Vault
  buyback, Shop Trade give lines and game/sim delegations through
  `execute_buyback`) adds `min(buyback_pressure_max_bps, buyback_pressure_per_unit_bps × qty)`
  to the SKU's `buyback_pressure_bps` state, clamped to the cap (300 bps/unit,
  3000 bps max by default), materializing untouched virtual SKU state.
  Liquidation prints do not add buyback pressure. The meta tick decays positive
  pressure by `max(pressure / 64, 1)` down to zero while preserving it across
  unrelated intake/target recomputes. The hard guard is always enforced with a floor:
  `buyback ≤ floor(sale_effective × (1 − min_buyback_margin_bps / 10 000))`,
  including promo prices. If the guarded cap is below the minimum buyback
  cent, buyback is suspended for that SKU (`vault_buyback_suspended`).
- **Intake states:** per-SKU and aggregated categories use
  `open`, `limited`, `full`, `reopening`. Restrictive transitions
  (`open → limited/full`, `limited → full`) are immediate; relaxing
  transitions (`limited → open`, `full → reopening`, `reopening → open`) wait
  for `state_min_duration_ms` hysteresis and the resume/category thresholds.
  State changes emit MIB `DemandSignal`/`SupplyChange`-style descriptions and
  `AttentionSignal` `vault_overflow` on FULL. Buyback availability errors are
  typed: `409 vault_intake_full`, `409 vault_quota_exceeded`,
  `409 vault_reserve_low`, `409 vault_buyback_suspended`.
- **Target stock `S*`:** base target `max(1, effective_baseline + 1)` ×
  smoothed `demand_score_bps`, exposed as `target_units_micro`;
  `soft_cap_units` and `hard_cap_units` derive from `k_soft_bps`/`k_hard_bps`.
  The meta tick
  mean-reverts popularity maps (`category_bps`, `collection_bps`,
  `family_bps`, `weapon_bps`), folds pending MIB attention/demand signals and
  smooths per-SKU demand. Category caps include unit, FVM and house-capital
  share limits.
- **Quota:** rolling `quota.window_ms` (24 game hours) per profile with total
  units, total value and per-SKU limits; `REOPENING` scales the per-SKU
  allowance by `reopen_quota_bps`. Mina Park's `Intake Priority` hook adds
  +2500 bps at trust 2 and +5000 bps at trust 4 when unlocked. The headline
  response includes `user_quota` and `quota_reset_at_ms`.
- **House treasury:** buybacks debit `reserve_cents`, sales credit it; sales
  and fees update books/P&L. When the reserve is below target and the Standard
  `recap_interval_ms` elapses, the tick recapitalizes back toward the target as
  an explicit `ExternalFlow`/`CapitalFlow` MIB signal. Retail sales and
  buybacks append `vault_retail` / `vault_buyback` Global Tape prints through
  the shared valuation path and emit MIB signals.
- **Promos & hero campaigns (Batch P):** promos have `id` (`promo_00000001`,
  8-digit serial), `kind` — `clearance` for clearance promos, `scheduled` for
  director-scheduled promos, or the owning hero campaign template kind for
  campaign promos (`sticker_boom`, `capsule_case_sale`, `knife_glove_deals`,
  `flash_sale`, `daily_deals`, `category_clearance`, `collection_spotlight`,
  `under_price`, `boomer`) — `sku`, `discount_bps` vs reference, `qty_limit`,
  `qty_sold`, `remaining_qty`, `start_at_ms`, `end_at_ms`, `active`,
  `promo_available_units`, plus `campaign_id` (`camp_00000001`, 8-digit serial)
  / `campaign_kind` when owned by a hero campaign. Expired or exhausted promos
  are inactive. Effective promo availability is centralized in the engine and
  evaluated at the read's evaluation time (stored world time for instant
  surfaces, effective projected idle time for `/api/vault/promos`,
  `/api/vault/campaigns` and `/api/vault/deals`): for an active eligible promo,
  `promo_available_units = min(purchasable retail stock, remaining_qty)` where
  stackable SKUs use enforceable house stock (unlocked, non-collateral concrete
  house stacks at the evaluated time plus virtual baseline remaining when
  virtual supply is enabled, capped by tracked stock) and unique SKUs count
  unlocked, unescrowed available offer instances at the evaluated time and
  never locked/escrowed/collateral non-purchasable slots. Lock expiry is
  therefore checked at the evaluated/projected time, not only persisted
  `world_time_ms`. `None` means no active eligible promo applies; `Some(0)`
  means sold out at the promo price. Raw `remaining_qty`/`qty_limit`/`qty_sold`
  (and campaign `stock_left`/`stock_total`, deals `promo_remaining`) are raw
  promo allocation counters kept for lifecycle, progress bars and cap display
  only; they are never the authoritative purchasable quantity.
  Fresh and hydrated legacy worlds auto-seed 4–6 active hero campaigns and 1
  upcoming campaign from `events.json` `promo_campaigns` templates (weighted,
  deterministic by seed/serial, duration 6–36 game hours, countdowns, real
  per-SKU promo records, featured stock topped up via normal House supply
  bounded below the soft intake cap). Campaigns never truncate below
  `featured_skus_range` minimum: if remaining promo capacity cannot fit the
  minimum, creation is skipped/retried with the next template, and config
  validation requires `max_concurrent >= hero_min_active × featured min`.
  Hydration seeds these structures without bumping or rolling back `revision`;
  already active/pending state, MIB signals and snapshot-tuned rules are
  preserved, only legacy-default promo config migrates to the shipped defaults,
  and bot quote/wallet side effects (cancellations/refunds) are deferred to the
  first tick (`seed_only` hydration). Campaign rotation marks sold-out/expired
  campaigns ended and creates replacements on the next vault tick, retrying the
  next template when a candidate cannot be generated; boom tie-in campaigns are
  forced live while a matching boom is active. Campaign activation (including
  natural upcoming → active transitions) sets `last_promo_at_ms` on featured
  SKUs and emits demand/attention MIB signals (collection campaigns emit
  collection-key demand signals and no SKU-level attention leak).
  `promos.max_concurrent` (32) is a global cap across live active and scheduled
  campaign/clearance promo records; clearance fills remaining capacity using
  the live count, bounded by `promos.max_clearance_concurrent` (8), with deeper
  discounts (`clearance_discount_bps` 5000) from overstock/flood candidates.
  Candidate filtering runs before deterministic regime-weight ranking: SKUs in
  promo cooldown, finite/scarce supplies, zero-purchasable-stock SKUs and
  containers whose current EV ceiling leaves no safe positive promo discount
  are skipped, so a blocked top-ranked overstock SKU cannot starve other
  eligible clearance candidates; `None` is returned only when no eligible
  candidate remains.
  **Promo-aware bot pricing:** one shared per-SKU helper
  (`promo_aware_max_buy_price_at`) caps every bot/venue buy price paid to a
  user: Market bids/takes/market-maker asks, Wanted ads, all Lot House bot
  channels (BundleBuyNow, auction buy-now/bids, liquidation bids/buy-now,
  component-wise for multi-item lots), OTC desk bids and negotiated sell band
  (`max_unit_price_cents` is capped at the promo-aware bid) when the user
  sells, Quiet counterparty Bid indications/general-deal valuations, and
  Exchange partner valuations of received items. Only promo-eligible
  (tradable) SKUs participate: keys, collectibles and souvenir-only stickers
  are never promo targets, clearance/campaign/event candidates skip them, and
  legacy non-promo-eligible records are ignored by all promo reads/pricing and
  removed on hydration. While a promo is active the
  cap is the promo sale quote; after expiry or early exhaustion a persisted
  per-SKU `promo_overhangs` entry (serde default, authoritative over promo
  history) ramps the cap linearly from the promo sale price back to the normal
  channel cap over `promos.promo_overhang_ms` (default 2 game days). Early
  exhaustion clamps the promo record's effective `end_at_ms` so cooling starts
  at exhaustion and never re-triggers at the original end timestamp.
  Market-maker ask is capped
  consistently with the bid so promo SKU spreads stay narrow, and over-cap bot
  quotes/wanted ads are cancelled on activation and refreshed on the next tick.
  Every promo still obeys the R14 buyback guard and `promo_purchase` marker.
- **Tick hook:** `World::on_vault_tick(tick_end_ms)` runs before
  `World::on_market_tick` in `sim::advance_ticks`. It is pure and idempotent
  per tick index (`VaultState::last_tick_index`), reads pending MIB signals
  without draining them (the Market tick collector drains after), updates
  meta, intake states/categories, promos, house recap and quota pruning.
  Task 11 keeps this order and passes already-advanced `world_time_ms`.

### `GET /api/vault/items`

Public storefront card list. No auth; optional session cookie selects viewer
difficulty prices. Non-tradable collectibles and souvenir-only stickers are
excluded from the list, filters, totals and pagination; keys remain listed at
normal price with no promo. Query parameters: `search`, `category`, `categories`
(comma-separated category ids, e.g. `knives,gloves`; trimmed, deduplicated and
validated against the catalog — empty, blank-token or unknown categories return
`400 invalid_request`; combines with `category` as an intersection), `rarity`,
`collection`, `wear`, `edition`, `min_price_cents`, `max_price_cents`,
`min_discount_bps`, `only_sale` / `only_promo` (`true/1`), `below_steam` /
`only_below_steam` (`true/1`; sale below simulated Steam reference),
`in_stock` (`true/1`), `intake_state` (`open|limited|full|reopening`), `sort`
(`name`, `price_asc`, `price_desc`, `discount`, `promo`, `below_steam`,
`price_to_steam_asc`, `demand`, `stock`, `buyback`), `page` (default 1),
`per_page` (default 24, max 100). `sort=discount` and `sort=below_steam`
return only rows with a positive discount vs Steam reference (excluding
over-Steam/zero-discount rows); no other sort filters rows.

**200 OK**

```json
{
  "items": [{
    "sku": "sticker-34_stack",
    "base_id": "sticker-34",
    "name": "Sticker | ...",
    "base_name": "Sticker | ...",
    "category": "stickers",
    "category_name": "Stickers",
    "rarity": "rarity_rare",
    "rarity_name": "High Grade",
    "rarity_color": "#4b69ff",
    "collection": null,
    "collection_name": null,
    "wear": null,
    "wear_name": null,
    "edition": null,
    "kind": "stackable",
    "stackable": true,
    "image": "sticker-34.webp",
    "liquidity_tier": "high",
    "tags": ["stickers"],
    "provenance_class": "none",
    "provenance_eligible": false,
    "reference_price_cents": 33,
    "fvm_cents": 33,
    "sale_cents": 37,
    "buyback_cents": 29,
    "buyback_available": true,
    "stock_units": 24,
    "soft_cap_units": 26,
    "hard_cap_units": 40,
    "target_units_micro": 20000000,
    "stock_health_bps": 12000,
    "days_of_supply": 9999,
    "intake_state": "limited",
    "category_state": "open",
    "demand_score_bps": 10000,
    "demand_label": "steady",
    "promo": null,
    "promo_available_units": null,
    "discount_vs_reference_bps": -1212,
    "preview_float_micro": null,
    "preview_float_percentile_bps": null,
    "preview_float_tier": null,
    "preview_float_badges": [],
    "preview_wear": null,
    "preview_edition": null,
    "preview_stickers": [],
    "delivery_lock_ms": 1800000,
    "promo_purchase": false,
    "tradable": true
  }],
  "total": 37984,
  "page": 1,
  "per_page": 24,
  "total_pages": 1583,
  "revision": 12,
  "world_time_ms": 1766210000000
}
```

The default `sort=name` path (without price/discount/promo filters) filters
and sorts static SKU fields first and only quotes the requested page; dynamic
sort/filter modes use compact per-SKU pricing keys and still build full
summaries only for the page. Summary cards include `floatless` (floatless unique
SKU) and `bulk_purchasable` (`stackable || floatless`). Exact executable offer
summary fields (T36): `offer_count` (distinct ask offers: available unique
offers or stackable ask-level tranches; `0` sold out), `ask_min_cents` /
`ask_max_cents` (lowest/highest executable ask price in cents including
promo/pressure/instance premiums, `null` sold out) and `offer_depth_units`
(total executable ask quantity; stackable promo depth is capped by remaining
promo allocation, unique depth counts unlocked/unescrowed house offer
instances). Card enrichment:
`preview_float_micro`, `preview_wear`, `preview_edition` and `preview_stickers[]`
come from a deterministic available house retail instance (lowest instance id
not locked/escrowed) with SKU wear/edition fallback;
`preview_float_percentile_bps`, `preview_float_tier` and
`preview_float_badges[]` project the shared engine float rarity metadata for
that preview float against the SKU variant range (`null`/`[]` without a preview
float or for floatless unique SKUs, whose `preview_float_micro` is also
`null`); `delivery_lock_ms` is the
checkout purchase lock; `promo_purchase` is `true` when the current price comes
from an active promo (so a purchase carries the R14 capped-buyback marker);
`tradable` is `false` for keys and `true` for ordinary tradable items (keys have
`promo: null`, `promo_available_units: null`, `promo_purchase: false`,
`buyback_available: false` and `buyback_cents: null`).
`promo_available_units` is the effective purchasable promo quantity at the
item's active promo price: `null` when there is no active eligible promo;
otherwise `min(purchasable retail stock, promo.remaining_qty)` where stackable
SKUs use enforceable house stock (unlocked, non-collateral concrete house
stacks at the evaluated time plus virtual remaining when enabled, capped by
tracked stock) and unique SKUs use unlocked/unescrowed available offer
instances at the evaluated time (never locked/escrowed/collateral slots). `0`
means sold out at the promo price. The nested `promo` view carries the same
`promo_available_units` alongside raw counters. Detail flattens the summary
fields and `quote` (`VaultSkuQuote`) repeats `promo_available_units`.

**Errors:** `400 invalid_sort`, `400 invalid_request`. Responses carry a strong
`ETag` keyed by normalized filters/search/sort/page/per_page, world
revision/time, catalog/content versions and optional viewer profile; matching
`If-None-Match` returns 304 with `Vary: Cookie` (and `private, no-cache` when
authenticated) before catalog filters/quoting work. Errors are never 304.

### `GET /api/vault/items/{sku}`

Public SKU detail with summary fields flattened at top level, `description`,
sibling `variants` (hidden collectibles and souvenir-only stickers excluded; keys have
`buyback_cents: null`; `sku`, `name`, `wear`, `edition`, `image`, `sale_cents`,
`buyback_cents`, `stock_units`, `intake_state`), available house Retail Book
`instances` (`id`, `float_micro`, `floatless`, `min_float_micro`,
`max_float_micro`, `float_percentile_bps`, `float_tier`, `float_badges`, `wear`,
`edition`, `pattern_seed`, `pattern_label`, `pattern_tier`, `stickers`,
`sticker_previews` (resolved legal sticker names/images), `sticker_slots` (5 on
eligible weapon skins, 0 on knives/gloves/agents), `sticker_slots_free`,
`provenance`, `sale_cents`, `buyback_cents`, `promo_id`, plus additive T36
offer metadata `offer_id` (deterministic u32, supports virtual slots above
255), `slot_id`, `level` (`u32` 1-based ask price-level index best-first —
distinct price rank, not saturated at 255 for >255 offer fixtures and matching
`ask_levels[].level` for displayed levels), `price_cents`, `available_qty`,
`owner_actor_id` (`vault_retail`), `owner_label` (`VAULT730 Store`), `source`
(`vault_house_retail`), `executable`, `generation`, `revision`, `issued_tick`,
`expires_tick`, `ttl_ticks`, `expires_at_ms`; floatless instances
carry `floatless: true` and `float_micro: null` with suppressed
percentile/tier/badges), bounded T36 offer book `offers[]` (concrete unique
offers or stack-level offers, max 512, `offers_truncated`), `ask_levels[]`
and `bid_levels[]` (best-first `level: u32`, `price_cents`, `qty`,
`cumulative_qty`, `offer_id`, `owner_actor_id`, `owner_label`, `source`,
`executable`, `generation`, `revision`, `issued_tick`, `expires_tick`,
`ttl_ticks`, `expires_at_ms`, `promo_id`; retail ask levels use
`vault_retail`/"VAULT730 Store"/`vault_house_retail`; buyback bid depth is
Treasury-backed with `vault_treasury`/"VAULT730 Treasury"/`vault_house_buyback`
and level offer ids in reserved ranges `0x80000000|level` /
`0xc0000000|level`),
`offer_generation`, `offer_revision`, `offer_issued_tick`,
`offer_expires_tick` (`5` tick deterministic TTL), `offer_expires_at_ms`,
`offer_ttl_ticks`, `offer_source`, `buyback_depth_units`, full `quote` (`VaultSkuQuote` fields: caps,
target, stock health, days of supply, demand, intake/category states, promo,
`promo_available_units`, `tier_multiplier_bps`, `reserve_multiplier_bps`, margins, `sale_cents`,
`buyback_cents`, `normal_buyback_cents`, `buyback_suspended`), `quota` (viewer
quota summary when authenticated, else `null`), `history` (bounded
`VaultPricePoint[]` with `at_ms`, `sale_cents`, `buyback_cents`, `fvm_cents`,
`promo_id`), recent public `recent_trades`, `revision`, `world_time_ms`.
Supports strong `ETag` / `If-None-Match` 304 keyed by SKU, world revision/time,
catalog/content versions and optional viewer (304 skips variants, instances,
quotes, history and trades work).

**Errors:** `404 sku_not_found` for unknown or hidden non-retail-sellable SKUs (never 304). Keys resolve normally with `tradable: false`, no promo, `buyback_available: false` and `buyback_cents: null`; ordinary items return `tradable: true`.

### `POST /api/vault/checkout/preview` and `POST /api/vault/cart/revalidate`

Requires active session cookie. Previews a cart without mutation. Request body:

```json
{
  "items": [
    { "instance_id": "inst_00001234", "qty": 1, "expected_unit_price_cents": 56400 },
    { "sku": "sticker-34_stack", "qty": 2, "expected_unit_price_cents": 37 }
  ],
  "expected_total_cents": 56474,
  "accept_changed": false
}
```

Each line has exactly one of `instance_id` (unique skin, qty 1) or `sku`
(stackable or floatless unique SKU, qty defaults to 1). `expected_unit_price_cents` and
`expected_total_cents` are optional client snapshots used selectively for
change detection. Response fields (top level plus `revision`, `world_time_ms`):
`lines` (`index`, `kind`, `instance_id`, `sku`, `qty`, `unit_price_cents`,
`promo_id`, `promo_discount_bps`, `promo_available_units`, `promo_qty_limit`,
`available`, `valid`, `line_total_cents`, `reason`, additive `display_name?`), `changed_lines` (`index`, `sku`, `display_name?`, `instance_id`,
`expected_unit_price_cents`, `current_unit_price_cents`, `available`, `reason`,
`message`; reason codes `price_changed`, `out_of_stock`, `promo_changed`,
`instance_unavailable`, `total_changed`), `total_cents`,
`expected_total_cents`, `total_changed`, `all_available`, `balance_cents`,
`sufficient`, `shortfall_cents`, `item_count`, `requires_confirmation`.
`available` is the per-line purchasable quantity at stored world time: for
stack lines it is `min(purchasable retail stock, promo.remaining_qty)` (never
stock from locked/escrowed/collateral concrete house stacks), for floatless
unique `sku + qty` lines (`kind: "bulk"`) it is the SKU quote unit price with no
float/pattern premiums and `available = min(purchasable offer instances,
promo.remaining_qty)`, and for authored-float unique instance lines it is
`0`/`1` for that exact house offer. Bulk execution deterministically selects
the first `qty` available offers (`vault_available_offer_instances_at` order),
applies per-unit locks/basis, consumes promo qty, records one tape print per
line with `qty`, and returns all new ids in `purchased_instances` (no
`purchased_stacks` entry); `item_count`/total include bulk quantities for valid
lines only. Preview `total_cents` and `item_count` count only `valid: true`
lines; invalid lines (out-of-stock/promo-capped/unavailable instances, including
invalid floatless cart instance lines) keep their quoted `line_total_cents` for
display but never inflate payable totals or item counts. `promo_available_units`
reports the SKU-level effective promo quantity (`null` when no active promo
applies; `0` means sold out at the promo price; otherwise `min(purchasable
retail stock, promo.remaining_qty)` for both stack and unique instance lines,
so an unavailable unique line keeps `available: 0` while reporting remaining
effective promo units for other offers), and `promo_qty_limit` carries the raw
`qty_limit` for `X of Y` display. Raw `promo.remaining_qty` counters remain
progress/lifecycle data, not the authoritative purchasable quantity.

Additive T36 selection fields on `items[]` (`offer_id` for an instance line,
`offer_ids` for a bulk unique/stack line, `expected_generation`,
`max_price_cents`) and on the request (`offer_generation`,
`max_slippage_bps`) select cheapest asks by default or exact chosen offers;
stack-level ids must belong to current `ask_levels` and quantity cannot exceed
selected level capacity. Preview lines add `selected_offer_ids`,
`offer_generation`, `offer_expires_tick`, `offer_expires_at_ms`,
`offer_ttl_ticks`, `weighted_average_price_cents`, `slippage_bps` and
`offer_source`; the top level adds `offer_generation`, `offer_revision`,
`offer_expires_tick`, `offer_expires_at_ms`, `offer_ttl_ticks`,
`offer_source` and `max_slippage_bps`. Purchase locks, promo/intake/stock
guards, idempotency and atomic settlement remain unchanged. Execute result
adds `purchased_offer_ids` (exact concrete ids once each, in execution order,
no duplicates on bulk unique lines), and the two-leg house attribution:
cash-settlement `counterparty_actor_id` (`vault_treasury`), `counterparty_label`
(`VAULT730 Treasury`) and `counterparty_source` (`vault_house_treasury`);
inventory-offer `offer_owner_actor_id` (`vault_retail`), `offer_owner_label`
(`VAULT730 Store`) and `offer_source` (`vault_house_retail`), alongside
signed balance deltas and tape labels (`VAULT730 Store`).

**Errors:** `401 unauthorized`, session/validation errors, `404 sku_not_found`
/variant shape errors (`invalid_qty`), `409 vault_offer_stale` (extras
`offer_id`, `reason`: `expired` when a client `expected_generation` is older
than the current 5-tick generation window, `generation_mismatch` when newer,
plus `unknown_offer`, `insufficient_level_qty`, `price_above_limit`,
`slippage_exceeded`). The same deterministic TTL/expiry validation is used by
checkout and buyback selection paths through the shared offer validator.

### `POST /api/vault/checkout`

Requires active session cookie. Same request body as preview. Executes
all-or-nothing: revalidates stock, current prices, active promos and Vault
Balance; if nothing changed (or `accept_changed` is true and stock is
available) it debits Vault Balance, transfers stock/ownership, allocates cost
basis equal to the price paid, applies the purchase lock (`purchase_unlock_at_ms`, `lock_kind: purchase`,
`lock_scope: market`), auto-files acquisitions with the profile's rules,
appends one `vault_retail` Global Tape print per line with promo id related
ids (promo-derived sale prices are recorded on tape/candles/volume but skip
`apply_tape_print` reference impact because the promo price itself derives
from reference), decrements promo `qty_sold`, updates stock/intake/house books,
writes one `VaultPurchase` ledger entry, records public provenance trade
entries for eligible instances, refreshes profile inventory FVM and notifies
the profile.

**200 OK** (flattened): `revision`, `world_time_ms`, `purchased_instances`
(`string[]`), `purchased_stacks` (`stack_id`, `sku`, `qty`,
`unit_price_cents`, `total_cents`), `total_cents`, `balance_after_cents`,
`ledger_entry_id`, `lock_until_ms`, `item_count`, `message`.

**Errors:** if lines/total differ and `accept_changed` is false, returns
`409 vault_checkout_conflict` with:

```json
{
  "error": {
    "code": "vault_checkout_conflict",
    "message": "checkout needs revalidation: prices or stock changed",
    "new_total_cents": 38,
    "changed_lines": [
      {
        "index": 0,
        "sku": "sticker-34_stack",
        "display_name": "Sticker | Banana",
        "instance_id": null,
        "expected_unit_price_cents": 36,
        "current_unit_price_cents": 37,
        "available": 24,
        "reason": "price_changed",
        "message": "Price for Sticker | Banana changed to $0.37"
      }
    ]
  }
}
```

No funds or stock move on conflict. Other errors: `409 vault_out_of_stock`
(extras `sku`, `requested`, `available`), `400 insufficient_funds` (extras
`required_cents`, `available_cents`), `401 unauthorized`, validation errors.

### Buyback promo-purchase guard (Task 12 ruling)

Items bought from VAULT730 during an active promo carry a `promo_purchase`
marker through lockers, splits, escrow, collateral and lot/quiet returns. Their
Vault buyback quote is capped at `floor(purchase_basis × (1 −
min_buyback_margin))` even after the promo expires or sells out; if the cap is
below the minimum buyback price the buyback is suspended
(`409 vault_buyback_suspended`). Selling such items on the Market, Exchange,
Wanted, Quiet Desk or Lot House clears the marker for the buyer (normal
venue pricing applies), so a promo purchase can only be monetised through a
real venue with price/fee risk, never as a riskless Vault buyback loop.

### `POST /api/vault/buyback/preview` and `POST /api/vault/buyback`

Requires active session cookie. Request body:

```json
{ "items": [
  { "instance_id": "inst_00001234", "qty": 1 },
  { "sku": "sticker-34_stack", "qty": 2 }
] }
```

Combine repeated SKUs into one stack line; unique lines require `qty` 1 (or
omitted). Items must be owned, unlocked and not escrowed. Preview returns
`revision`, `world_time_ms`, `lines` (`index`, `kind`, `instance_id`, `sku`,
`display_name?` (additive catalog name), `qty`, `unit_price_cents`,
`line_total_cents`, `retail_sale_cents`,
`intake_state`, `category_state`), `total_cents`, `item_count`, `quota`
(`used_units`, `used_value_cents`, `used_sku_units`, `limit_units`,
`limit_value_cents`, `per_sku_limit_units`, `mina_bonus_bps`, `window_ms`,
`reset_at_ms`), `reserve_cents`, `reserve_after_cents`, `balance_cents`,
`quota_reset_at_ms`. Execute atomically credits Vault Balance (one
`VaultBuyback` ledger entry), transfers instances/stack quantities into the
Retail Book, updates stock/quota/house reserve/prices and the SKU's decaying
`buyback_pressure_bps`, records public
`vault_buyback` tape prints and MIB `CapitalFlow`/`SupplyChange`, records
public provenance trades for eligible instances and returns `sold_instances`,
`sold_stacks` (`sku`, `qty`, `unit_price_cents`, `total_cents`), `total_cents`,
`balance_after_cents`, `reserve_after_cents`, `ledger_entry_id`, `quota`,
`message`.

Additive T36 buyback line selection fields: `offer_id` (exact bid level),
`expected_generation` and `min_price_cents` floor. Preview lines add
`selected_offer_id`, `offer_generation`, `offer_expires_tick`,
`offer_expires_at_ms`, `offer_ttl_ticks`, `offer_source`; preview adds
`offer_generation`, `offer_revision`, `offer_expires_tick`,
`offer_expires_at_ms`, `offer_ttl_ticks`, `offer_source`, `bid_depth_units`;
result adds `sold_offer_ids` (explicit selected bid level ids), two-leg
Treasury attribution (`counterparty_actor_id: "vault_treasury"`,
`counterparty_label: "VAULT730 Treasury"`, `counterparty_source:
"vault_house_buyback"`, `offer_owner_actor_id: "vault_treasury"`,
`offer_owner_label: "VAULT730 Treasury"`, `offer_source:
"vault_house_buyback"`). Stale/unknown/generation-mismatched or below-floor
selections return `409 vault_offer_stale` (`offer_id`, `reason` including
`expired` (older expected generation), `generation_mismatch`,
`unknown_offer`, `insufficient_level_qty`, `price_below_limit`).

**Errors:** `400 item_locked`, `400 insufficient_items`,
`404 instance_not_found`, `409 item_not_tradable` (keys, collectibles and
souvenir-only stickers), `409 vault_offer_stale`, `409 vault_intake_full` (extra `sku`),
`409 vault_quota_exceeded` (extras `scope` = `units|value|sku_units`,
`remaining`), `409 vault_reserve_low`, `409 vault_buyback_suspended` (extra
`sku`, e.g. keys have no buyback quote), `401 unauthorized`, validation errors.

### `GET /api/vault/intake`

Public intake summary; optional session cookie adds viewer quota. Only tradable
SKUs appear in `items`/`total` (keys, collectibles and souvenir-only stickers are excluded);
category status rows remain derived from the Vault catalog. SKU rows are
paginated (sorted by SKU id): query `page` (1-based, default 1), `per_page`
(default 100, clamps to `1..=500`), optional `category` (category id filter),
optional `skus` (comma-separated filter bounded to 100 unique SKUs with the
same validation as `/api/catalog/lookup`). **200 OK**: `categories` (one per
catalog category with display `name` plus `CategoryCapStatus`: `category`,
`units`, `max_units`, `fvm_cents`, `max_fvm_cents`, `capital_share_bps`,
`max_share_house_bps`, `at_cap`, `near_cap`, `state`), `items` (page of SKU
summaries: `sku`, `category`, `stock_units`, `target_units_micro`,
`soft_cap_units`, `hard_cap_units`, `intake_state`, `category_state`,
`demand_score_bps`, `demand_label`, `days_of_supply`), `total` (matching SKU
count before pagination), `page`, `per_page`, `total_pages`, `user_quota`,
`quota_reset_at_ms`, `window_ms`, `revision`, `world_time_ms`. The default
page cap keeps the response bounded (~100 rows instead of all tradable catalog
rows); clients
that need every row fetch pages of 500 (the Screener uses the compact
`GET /api/screener` query below). **Errors:** `400
invalid_request` for malformed pagination or an invalid `skus` list.

### `GET /api/vault/promos`

Public promo views evaluated at effective projected idle time;
`?include_history=true` returns bounded history (newest start first).
Non-tradable SKUs (keys, collectibles and souvenir-only stickers) never produce or appear in
promo views; legacy records are ignored by reads and removed on hydration.
**200 OK**: `items` (`PromoView` fields described above plus
`campaign_id`/`campaign_kind`; `promo_available_units` is `null` for inactive
history rows), `total`, `revision`, `world_time_ms` (the effective projected
time used for `active`). **Errors:** `400 invalid_request` for bad boolean.

### `GET /api/vault/campaigns`

Public hero campaign API (no session required; optional session cookie selects
viewer difficulty pricing for the item cards). Query: `include_ended` boolean
(default false). All state/countdowns/booms are evaluated at effective projected
idle time and the response returns that `world_time_ms`. **200 OK**: `active`
(active campaigns sorted by actual discount desc), `upcoming` (scheduled
campaigns by start time), `items` (active + upcoming, optionally ended history;
campaigns past `ends_at_ms` report `state: "ended"`, `countdown_ms: 0`), `total`
(count of `items`), `active_boom_kinds`, `active_booms` (`BoomView` rows at the
same effective time), `revision`, `world_time_ms`.
**Errors:** `400 invalid_request` for malformed boolean.

Each campaign (`PromoCampaignView`) carries `id`, `template_id`, `kind`,
`state` (`active|upcoming|ended`), `title`, `subtitle`, `eyebrow`, `badge`,
`cta` (`label`, `link` like `/vault?campaign=camp_00000001&promo_only=true`,
`filter`: `categories`, `category`, `collection`, `promo_only`,
`max_price_cents`, `sort`), `discount_bps` (`min_bps`, `max_bps`,
`actual_bps` = max discount across featured promos), `starts_at_ms`,
`ends_at_ms`, `countdown_ms`, `theme`, `accent`, `gradient`, `banner_art`,
`category`, `collection`, `categories`, `collections`, `stock_total`,
`stock_left`, `promo_available_units`, `featured_skus`, `items` and
`boom_kinds`. `stock_total`/`stock_left` are raw campaign promo allocation sums
used for lifecycle state; `promo_available_units` is the effective sum of
`min(enforceable house stock, remaining)` across campaign promos active at the
evaluated time (locks evaluated at that projected time; raw promo `remaining`
counters remain progress display only) and is the authoritative purchasable
quantity for UI. Each item
has `sku`, `base_id`, `name`, `base_name`, `image`, `category`, `rarity`,
`collection`, `stackable`, `reference_price_cents`, `fvm_cents`,
`price_cents` (normal Vault sale), `sale_price_cents` (real promo sale),
`discount_bps`, `promo_id`, `promo_discount_bps`, `stock_units`,
`promo_remaining` (raw remaining promo allocation for progress/caps),
`promo_available_units` (effective purchasable promo units; `0` when no active
promo or sold out at promo price; authoritative for display) and
`promo_qty_limit` (raw active promo `qty_limit`, `0` when none).

```json
{
  "active": [{
    "id": "camp_00000001", "template_id": "camp_sticker_boom", "kind": "sticker_boom",
    "state": "active", "title": "Sticker Boom",
    "subtitle": "Up to -50% on stickers across the Vault — limited stock, gone fast.",
    "eyebrow": "LIVE BOOM", "badge": "UP TO -50%",
    "cta": {"label": "Shop stickers", "link": "/vault?campaign=camp_00000001&promo_only=true",
      "filter": {"categories": ["stickers"], "category": "stickers", "collection": null,
        "promo_only": true, "max_price_cents": null, "sort": "discount"}},
    "discount_bps": {"min_bps": 3000, "max_bps": 5500, "actual_bps": 5120},
    "starts_at_ms": 604800000000, "ends_at_ms": 604886400000, "countdown_ms": 43200000,
    "theme": "sticker_boom", "accent": "#38bdf8",
    "gradient": "linear-gradient(135deg,#0ea5e9,#6366f1)",
    "banner_art": "campaigns/sticker-boom",
    "category": "stickers", "collection": null, "categories": ["stickers"], "collections": [],
    "stock_total": 132, "stock_left": 128, "promo_available_units": 128,
    "featured_skus": ["sticker-34_stack"],
    "items": [{"sku": "sticker-34_stack", "base_id": "sticker-34", "name": "Sticker | ...",
      "image": "sticker-34.webp", "reference_price_cents": 99, "price_cents": 115,
      "sale_price_cents": 48, "discount_bps": 5151, "promo_id": "promo_00000001",
      "promo_discount_bps": 5151, "stock_units": 12, "promo_remaining": 12,
      "promo_available_units": 12, "promo_qty_limit": 12}],
    "boom_kinds": ["sticker_boom"]
  }],
  "upcoming": [], "items": [], "total": 6,
  "active_boom_kinds": ["sticker_boom"], "active_booms": [], "revision": 1,
  "world_time_ms": 604800000000
}
```

### `GET /api/vault/deals`

Public CS.MONEY-style deals rows/carousels for the storefront, evaluated at
effective projected idle time. Non-tradable SKUs are excluded from every
section/scan and campaign views only include promo-eligible featured items.
Query: `limit` per section (default 8, clamp
1–20). **200 OK**: `sections` (one `DealSectionView` per active hero campaign
with id `campaign:<id>` plus generic rows `best_deals`, `knives_gloves`,
`stickers`, `cases_capsules`, `under_5`), top-level `total` (number of sections
returned), `revision`, `world_time_ms` (effective projected time). Every
section carries `id`, `title`, `subtitle`, `badge`, `kind`, `theme`, `accent`,
`gradient`, `campaign_id`, `cta`, `items` (`CampaignItemView` rows) and its own
`total` (number of matching items in that section before `limit` truncation).
Only real discounted stock is returned (`stock_units > 0`,
`sale_price_cents < reference_price_cents` and, for promo rows,
`promo_available_units > 0`; scanning each SKU with one quote). Campaign rows
delegate to the active campaign items. Generic rows resolve the active promo
per SKU: `best_deals` contains only rows with an active promo (`promo_id`
set), while `knives_gloves`/`stickers`/`cases_capsules`/`under_5` include any
real discount and carry active promo metadata (`promo_id`,
`promo_discount_bps`, `promo_remaining` raw allocation for progress,
`promo_available_units` effective purchasable units and `promo_qty_limit`) when
the SKU is on promo. CTA links
start from `/vault?promo_only=true&sort=<sort>` and append the row's
`category=<id>` (or `categories=<id,id>` for the knives/gloves row) so “See
all” preserves the same category scope as `cta.filter`. The `knives_gloves`
title is `Knives below $X` where `X` is the whole-dollar ceiling strictly above
the priciest returned knife/glove sale price (fallback `$150` when empty).
**Errors:** `400 invalid_request` for malformed `limit`.

### Sticker / category booms (Batch P)

Booms are deterministic world events scheduled every `booms.cadence_ms` (6
game hours by default, active cap 2, effective per-template cooldown
`max(template.cooldown_ms, booms.cooldown_ms)` = 2 days by default) and
bootstrapped immediately on fresh/hydrated worlds with a Sticker Boom if none
is active or past-due. Bootstrap on a fresh world exposes the boom in
`active_event_kinds` and emits pending MIB signals immediately; legacy
hydration preserves existing active kinds/state/MIB and seeds without bumping
or rolling back `revision`. Booms start a tier-`boom` `WorldEvent`, publish a
newsroom article (plus an end article), emit MIB attention/demand/supply
signals, bump popularity gradually, drive reference/FVM on targeted SKUs,
trigger bot FOMO/volume, force their tied promo campaign live and inject a
supply wave during the final 40% unwind. `boom_kinds` values: `sticker_boom`,
`capsule_boom`, `case_opening_frenzy`, `knife_glove_fever`,
`collection_rally`, plus deterministic correction/bust templates `sticker_bust`,
`container_correction` (chance `booms.bust_chance_bps` after a boom ends).
`target_mode: "collection"` (or non-empty `collections`) booms strictly scope
all channels — FOMO, meta popularity, demand, opening frenzy, bot activity
and the supply wave — to SKUs in the rolled collection; their meta bumps touch
only collection/family keys and never the whole category popularity, and
attention/demand signals do not leak category keys. Active boom state is
exposed in `/api/world/status`, `/api/bootstrap.campaign_summary`,
`/api/vault/campaigns` and `/api/calendar.active_events`/`active_event_kinds`.
Boom effects are bounded and unwind naturally: growth shocks run for 60% of the
window; during the final 40% no growth shocks are applied and non-bust booms
only apply bounded downward cooling toward the entry reference (never positive
shocks), while bust templates apply no unwind reference shocks at all so their
net correction persists with market mean reversion. Meta popularity and demand
stop growing and rely on the existing mean-reversion path. The unwind supply
wave is hard-capped strictly below each SKU hard cap (at least one unit of
room), at the current target stock, and within the category unit, FVM and
house-share caps, so it never creates a new `FULL` state; it is also emitted
as supply signals. Boom activity therefore fades back near baseline while
preserving liquidity and the R14 guard.

`GET /api/booms?limit=12` (public, limit 1..=20, evaluated at effective
projected world time, no state mutation) returns flattened `{ revision,
world_time_ms, active: BoomView[], upcoming[{ scheduled_at_ms, countdown_ms,
title, description }], next_boom_due_ms?, history[BoomRecord newest first:
id, template_id, kind, title, started_at_ms, ended_at_ms, categories[],
collections[], targets[], reference_applied_bps, demand_applied_bps,
supply_injected_qty, promo_campaign_id?, is_bust], gainers[], sticker_gainers[]
}`. Gainers are real `world.quote` 24h positive movers restricted to SKUs
scoped by active booms plus all sticker SKUs (fields `sku, name, category,
rarity, image, price_cents, last_price_cents, fvm_cents, reference_price_cents,
change_24h_bps, change_7d_bps, volume_24h_qty, sparkline, in_active_boom`).
The `/sticker-boom` page consumes this endpoint for active/upcoming wave cards
and countdowns, top gainers, past boom history and CTAs to
`/trade?category=stickers&only_below_steam=1` and `/trade?only_below_steam=1`;
it is linked from secondary navigation, the ticker boom chip and the Newsroom
header, and works automatically with the deterministic scheduler (no operator
action).

### `GET /api/inventory` and `GET /api/inventory/groups`

Requires active session cookie. Same response shape for both. Each entry
exposes `lock_scope` (`market`, `non_market`, `both`), per-platform flags
`locked_market`/`locked_non_market`, and the legacy `locked` bit (any active
lock) for compatibility. `lock_scope` is the stored scope record; `both` is
also the neutral default on unlocked/legacy records, so clients must use
`locked_market`/`locked_non_market` (or `unlock_at_ms`) to determine active
locks. **Final legacy status contract:** `locked` is true when any platform
lock is active; derived `status` (`available|locked|listed`, listed takes
precedence) and the `status=` filter/group-by keep any-active-lock semantics
and do not model per-platform availability. Clients must use
`locked_market`/`locked_non_market` for venue-specific actions (a Market-only
lock has `status: "locked"` yet remains available on Vault/Trade, and vice
versa); expired locks are inert. Query parameters: `group_by` (`none`, `stack` default, `base_skin`, `category`,
`rarity`, `collection`, `locker`, `status`, `source`), `sort` (`name`,
`rarity`, `unit_fvm`, `value`, `stack_value`, `qty`, `float`, `wear`, `pnl`,
`cost_basis`, `acquired`, `unlock_time`, `collection`, `container_opens`,
`ev`), `sort_dir` (`asc` default, `desc`), `category`, `rarity`, `collection`,
`locker_id` (locker id or `main`), `status` (`available|locked|listed`),
`source`, `kind` (`instance|stack`), `search`, `min_value_cents`,
`max_value_cents`, `has_stickers` (`true/1`), `wear`, `edition`,
`float_min_micro`, `float_max_micro` (inclusive instance float range; stackables
excluded when set).

**200 OK**:

```json
{
  "items": [{
    "kind": "stack",
    "id": "stk_00000042",
    "instance_id": null,
    "stack_id": "stk_00000042",
    "sku": "sticker-34_stack",
    "base_id": "sticker-34",
    "name": "Sticker | ...",
    "base_name": "Sticker | ...",
    "image": "sticker-34.webp",
    "category": "stickers",
    "category_name": "Stickers",
    "rarity": "rarity_rare",
    "rarity_name": "High Grade",
    "rarity_color": "#4b69ff",
    "collection": null,
    "collection_name": null,
    "qty": 3,
    "floatless": false,
    "float_micro": null,
    "min_float_micro": null,
    "max_float_micro": null,
    "float_percentile_bps": null,
    "float_tier": null,
    "float_badges": [],
    "wear": null,
    "wear_name": null,
    "edition": null,
    "pattern_label": null,
    "pattern_tier": null,
    "stickers": [],
    "sticker_previews": [],
    "sticker_slots": 0,
    "sticker_slots_free": 0,
    "locked": false,
    "lock_scope": "both",
    "locked_market": false,
    "locked_non_market": false,
    "lock_kind": null,
    "unlock_at_ms": null,
    "escrow_order_id": null,
    "status": "available",
    "cost_basis_cents": 60,
    "unit_cost_cents": 20,
    "value_cents": 99,
    "unit_value_cents": 33,
    "pnl_cents": 39,
    "acquired_at_ms": 1766210000000,
    "source": "container",
    "locker_id": null,
    "effective_locker_id": "locker_1",
    "tags": ["stickers"],
    "provenance_eligible": false,
    "certificate": null,
    "provenance_premium_bps": 0,
    "item_type": "sticker",
    "container_type": null,
    "is_container": false,
    "container_key_sku": null,
    "container_keys_owned": null,
    "container_opens_available": null,
    "container_ev_per_open_cents": null,
    "promo_purchase": false,
    "tradable": true
  }],
  "groups": [{ "key": "sku:sticker-34_stack", "label": "Sticker | ...", "items": [], "total_units": 3, "total_value_cents": 99, "total_pnl_cents": 39 }],
  "total": 1,
  "instance_count": 0,
  "stack_count": 1,
  "total_units": 3,
  "total_value_cents": 99,
  "total_cost_basis_cents": 60,
  "total_pnl_cents": 39,
  "lockers": [{ "id": "locker_1", "name": "Main Shelf", "icon": "shelf", "color": "#8b5a2b", "is_main": true, "instance_count": 0, "stack_count": 1, "total_units": 3, "total_value_cents": 99 }],
  "main_locker_id": "locker_1",
  "group_by": "stack",
  "sort": "name",
  "sort_dir": "asc",
  "auto_file_rules": [],
  "revision": 12,
  "world_time_ms": 1766210000000
}
```

Stack entries calculate average unit cost, total/unit FVM value and P&L;
unique instance entries include float/wear/pattern/stickers/provenance and
certificate fields, plus variant range bounds and deterministic
`float_percentile_bps`/`float_tier`/`float_badges` metadata computed by the
shared engine float helper (stack entries carry `null`/`[]`; floatless unique
instances carry `floatless: true`, `float_micro: null` and suppressed
percentile/tier/badges). `stickers` keeps the raw `AppliedSticker[]` contract
(`slot`, `sticker_sku`, `applied_at_ms`, `cost_basis_cents`; legal entries only)
and `sticker_previews` adds resolved display previews
`[{ "slot": 0, "sticker_sku": "sticker-34_stack", "name": "Sticker | Banana", "image": "sticker-34.webp" }]`
(empty for stacks) so Trade/Inventory cards render sticker thumbnails without
N+1 lookups. `sticker_slots` is 5 for eligible weapon skins (including default
equipment) and 0 for knives, gloves, agents, stacks and other ineligible items;
`sticker_slots_free` is the remaining legal slot count. Container stacks include key SKU, owned matching keys, available
opens and EV per open. Lockers are not restrictions: moving items never
changes ownership, locks/escrow or valuation. Every entry (instance or stack)
carries `tradable`: `false` for non-tradable legacy keys, collectibles and
souvenir-only stickers and `true` for ordinary tradable items (SKU-level Vault
buyback eligibility follows the same classification; entry lock/escrow state
is reported separately). Legacy owned non-tradables remain visible in
inventory.

**Errors:** `401 unauthorized`, `400 invalid_group_by`/`invalid_sort`/
`invalid_sort_dir`/`invalid_request`.

### Lockers, moves and auto-file rules

All require active session cookie and return `revision` + `world_time_ms`.

- `POST /api/inventory/lockers` — body `{ "name", "icon", "color" }` (name
  1–40 printable chars, icon 1–24 safe chars, color `#rrggbb`); limit
  `lockers.max_lockers` (12). Response `{ revision, world_time_ms, locker,
  lockers, auto_file_rules }`. Errors `409 locker_limit` (extra `max`),
  `400 invalid_locker`.
- `PATCH /api/inventory/lockers/{id}` — body `{ "name"?, "icon"?, "color"? }`;
  same response. Contents stay assigned to the locker id.
- `DELETE /api/inventory/lockers/{id}` — deletes a non-Main locker; moves its
  instances/stacks to Main Shelf (`locker_id: null`) and disables rules that
  targeted the removed locker. Response flattens DeleteLockerResult
  (`locker_id`, `moved_instances`, `moved_stacks`, `disabled_rules`) plus
  `lockers`, `auto_file_rules`. Trying to delete the Main Shelf returns
  `400 invalid_locker`; unknown returns `404 locker_not_found`.
- `POST /api/inventory/move` — body:

  ```json
  {
    "instance_ids": ["inst_00001234"],
    "stacks": [{ "stack_id": "stk_00000042", "qty": 3 }],
    "locker_id": "locker_2"
  }
  ```

  Omit `qty` to move a whole stack; partial stack moves split the stack
  proportionally preserving total cost basis, original acquired time, lock and
  source. `locker_id` omitted/`null` moves to Main Shelf. Validation is atomic.
  Response flattens MoveInventoryResult (`moved_instances`, `moved_stacks`,
  `locker_id`, `moved_stack_units`) plus `revision`, `world_time_ms`. Errors
  `404 locker_not_found`, `404 instance_not_found`, `400 invalid_qty`/
  `insufficient_items`.
- `GET /api/inventory/rules` — returns `{ revision, world_time_ms, rules,
  total, rule? }`.
- `POST /api/inventory/rules` — body `AutoFileRuleInput`:

  ```json
  {
    "name": "Stickers to Flipping",
    "enabled": true,
    "locker_id": "locker_2",
    "conditions": {
      "category": "stickers",
      "container_type": null,
      "rarity": null,
      "collection": null,
      "min_value_cents": null,
      "tag": null,
      "source": null,
      "armory": null
    }
  }
  ```

  All supplied conditions must match (AND); at least one condition is
  required. `armory: true/false` matches Armory-sourced acquisitions or
  non-Armory acquisitions. First enabled matching rule wins for new
  acquisitions (from checkout, container openings, trade-ups and auto-file
  hooks; no match leaves the item on Main Shelf). Limit
  `lockers.max_auto_file_rules` (20). Response includes `rule` and full
  `rules`; errors `400 invalid_auto_file_rule`, `404 locker_not_found`.
- `PUT /api/inventory/rules/{id}` — body partial update `{ name?, enabled?,
  locker_id?, conditions? }`. Errors `404 rule_not_found`,
  `400 invalid_auto_file_rule`.
- `DELETE /api/inventory/rules/{id}` — removes the rule; same errors.
- `POST /api/inventory/rules/reorder` — body `{ "rule_ids": ["rule_2",
  "rule_1"] }` must be a permutation of every existing rule id. Errors
  `400 invalid_auto_file_rule`.
- `POST /api/inventory/rules/apply` — body `{ "dry_run": true|false }`
  (default false). Dry-run returns planned moves without mutation; execute
  applies first-match rules to existing inventory and bumps revision. Response
  `{ revision, world_time_ms, dry_run, moves, moved_instances, moved_stacks }`,
  where each move is `{ kind, item_id, sku, from_locker_id, to_locker_id,
  rule_id }`.

### Watchlist (Task 6 R8) and price targets (Faza 4)

State is stored on the profile (`watchlist` sorted SKU list plus
`price_alerts` target rules). All endpoints require active session cookie.

- `GET /api/watchlist` — `{ revision, world_time_ms, items, total, toggle? }`.
- `POST /api/watchlist` and `POST /api/inventory/watchlist` — body
  `{ "sku": "sticker-34_stack", "watched": true }`; omit `watched` to toggle.
  Response includes `toggle: { sku, watched, items }` and the updated list.
  Errors `404 sku_not_found`.
- `DELETE /api/watchlist/{sku}` — removes the SKU. Errors `404 sku_not_found`.
- `GET /api/watchlist/alerts` — `{ revision, world_time_ms, items, total }`
  where each item is `{ sku, above_cents, below_cents, above_triggered,
  below_triggered }`.
- `POST /api/watchlist/alerts` — body `{ "sku": "sticker-34_stack",
  "above_cents": 5000, "below_cents": 2500 }` (at least one threshold;
  above must exceed below when both supplied; both positive bounded cents).
  At most **60** price alert rules per profile (matching the tick scan cap;
  replacing an existing SKU is allowed at the cap). Also adds the SKU to the
  watchlist. Response flattens `items`, `total`, `alert` plus revision/time.
  Errors `404 sku_not_found`, `400 invalid_price` (including over-cap).
- `DELETE /api/watchlist/alerts/{sku}` — removes the target rule; response
  includes `items`, `total`, `removed: true`.
  `on_sim_watchlist_tick` checks every rule (bounded to 60/profile) on live
  ticks/offline catch-up and creates one bounded `watchlist_target_alert`
  profile notification per crossing (re-arms when price moves back inside the
  band; idempotent per tick). Ticks emit only a generic public SSE
  `notification` invalidation hint; private details stay behind `/api/me`.

### `POST /api/containers/preview` and `POST /api/containers/open`

Requires active session cookie. Request body: `{ "sku": "crate-4669_stack",
"qty": 1, "all_possible": false }`; `sku` may be the container SKU or container
id, `qty` defaults to 1, and `all_possible: true` opens as many as possible
bounded by containers, matching keys and `crafting.containers.max_bulk_open`
(50). Preview response (flattened with `revision`, `world_time_ms`):
`container_id`, `sku`, `name`, `kind`, `requires_key`, `key_sku`, `key_name`,
`container_qty`, `key_qty`, `max_opens`, `possible_opens`, `requested_qty`,
`can_open`, `reason`, `max_bulk_open`, `ev_per_open_cents`, `ev_total_cents`,
`odds` (`target_sku`, `base_id`, `rarity`, `group`, `probability_bps`,
`is_rare_special`, `stat_trak_chance_bps`, `stat_trak_sku`,
`estimated_value_cents`, `estimated_stat_trak_value_cents`), `lock_ms`,
`lock_scope` (`market`), `big_pull_threshold_cents`. EV uses current FVM and
configured StatTrak chances; key-required containers consume keys. Open is
atomic: consumes containers and keys (input trade locks are intentionally not
enforced, so locked containers/keys remain openable; outputs receive
`lock_kind: container` and `lock_scope: market`, blocking Market for the lock
duration while remaining available on Vault/Trade immediately), rolls
deterministic RNG (seed + open serial), mints outputs with derived float/wear,
pattern seed/label, `lock_kind: container` for `reward_lock_ms × trade-lock
multiplier`, inherits proportional container + key basis, auto-files outputs,
emits `SupplyChange`/`AttentionSignal` (`big_pull`), records `unboxed`
provenance (BIG PULL flag) for eligible instances and returns `revision`,
`world_time_ms`, `sku`, `opened_qty`, `consumed_containers`, `consumed_keys`,
`key_sku`, `results` (`sku`, `base_id`, `rarity`, `group`,
`is_rare_special`, `instance_id`, `stack_id`, `float_micro` (`null` for
floatless unique outcomes), `min_float_micro`, `max_float_micro`,
`float_percentile_bps`, `float_tier`,
`float_badges`, `wear`, `edition`, `pattern_seed`, `pattern_label`,
`stat_trak`, `estimated_value_cents`, `cost_basis_cents`, `big_pull`),
`total_estimated_value_cents`, `best_value_cents`, `big_pulls`,
`lock_until_ms`, `lock_scope` (`market`), `message`.

**Errors:** `404 container_not_openable`, `400 missing_keys` (extras
`container_sku`, `key_sku`, `required`, `available`), `400 insufficient_items`
/ `invalid_qty` (bulk limit), `401 unauthorized`.

### `POST /api/tradeups/preview` and `POST /api/tradeups/execute`

Requires active session cookie. Body `{ "instance_ids": ["inst_...", ...] }`.
Standard contracts use 10 same-rarity inputs (Consumer..Classified → next
rarity); Covert uses 5 inputs → knife/glove pool. All inputs must be owned
unique skins of one rarity, either all StatTrak or all non-StatTrak (Souvenir
items are accepted alongside normal items since the 2026-05-22 update; their
Souvenir attributes are stripped and the result is a normal item), no
Contraband, unlocked and unescrowed; each input collection must have an
eligible output. Curated catalog ruling: because the curated catalog gives
knives/gloves `collection: null`, when all blade/glove bases have no
collection metadata the Covert pool is shared across all input collections;
StatTrak Covert contracts only allow knives. Output bases must have both
authored float bounds, so floatless/absent-bound bases (e.g. vanilla knives)
are excluded from the eligible output pool. Preview response: `instance_ids`,
`input_skus`, `rarity`, `contract_kind` (`standard|covert`), `output_rarity`,
`edition`, `stat_trak`, `required_inputs`, `input_cost_basis_cents`,
`normalized_float_avg_micro`, `lock_ms`, `collections` (`collection`,
`inputs`, `probability_bps` summing to 10 000, `eligible_outputs`),
`possible_outputs` (`base_id`, `name`, `sku`, `rarity`, `wear`, `edition`,
`float_micro`, `probability_bps`, `estimated_value_cents`), `ev_cents`.
Execute rolls collection share then uniformly among eligible outputs,
normalized float `(float − min)/(max − min)` average mapped to output
`min + avg × (max − min)`, derives wear, mints an instance with
`lock_kind: trade_up` and `lock_scope: market` (`reward_lock_ms × multiplier`,
available on Vault/Trade immediately), basis = sum of input
bases, source `trade_up`, pattern seed/label, auto-files it, emits MIB
`SupplyChange`/`DemandSignal`, records `forged` provenance for eligible
instances and returns `consumed_instance_ids`, `collection`,
`output_instance_id`, `output_sku`, `output_base_id`, `output_rarity`,
`float_micro`, `wear`, `edition`, `pattern_seed`, `pattern_label`,
`cost_basis_cents`, `estimated_value_cents`, `lock_until_ms`,
`normalized_float_avg_micro`, `message` (plus revision/time envelope).

**Errors:** `400 invalid_trade_up` (all constraint violations),
`400 item_locked`, `404 instance_not_found`.

### `POST /api/items/{instanceId}/stickers/preview`, `/stickers/apply` and `/stickers/scrape`

Requires active session cookie. Body:

```json
{ "stickers": [{ "sku": "sticker-34_stack", "qty": 2 }] }
```

Applies 1–5 total unapplied stickers from owned stacks into empty slots
(5 slots max) of an unlocked, unescrowed unique eligible weapon skin instance
(weapon skins accept up to 5; knives, gloves and agents have 0 slots and reject
craft/apply); stickers are consumed from stacks and applying never removes
existing stickers (use `/stickers/scrape` for removal). Preview returns `instance_id`,
`sku`, `slots_total`, `slots_used`, `slots_free`, `requested_qty`, `planned`
(`slot`, `sticker_sku`, `cost_basis_cents`), `sticker_cost_basis_cents`,
`current_basis_cents`, `new_basis_cents`, `current_value_cents`,
`new_value_cents`, `sticker_uplift_cents`, `sticker_premium_bps`. Outcome cards
include server-resolved `display_name`/`image` fields, and preview odds include
`target_name`/`target_image`. Apply returns
`instance_id`, `sku`, `applied` (`slot`, `sticker_sku`, `applied_at_ms`,
`cost_basis_cents`), `applied_qty`, `sticker_cost_basis_cents`,
`cost_basis_cents`, `slots_used`, `value_cents`, `sticker_uplift_cents`,
`message` (plus revision/time). Uplift formula: legal stickers only on eligible
targets; slots 0–4 use weights 100/85/70/55/40% multiplied by an authored tier
rate (elite Holo/Foil/Gold 75–90%, ordinary stickers 25–50%), plus a 10%
full-set bonus for five identical stickers filling all five slots, capped
strictly at 90% of the legal stickers' current reference sum. Display FVM includes this capped
collector uplift; Vault buyback, credit collateral, liquidation and venue/bot
valuations use a separate cash-out uplift capped at 90% of the recorded
sticker cost basis, preventing buy-apply-cash-out loops.

Scraping destroys one applied sticker from a slot (`{ "slot": 0 }`) on an
owned, unlocked, unescrowed, non-collateral unique instance; non-retired
profile only. The sticker is removed from `stickers` permanently with no
stack return and no cash refund. Instance cost basis is kept unchanged (the
original sticker spend was already paid and is never recovered), while the
removed entry no longer contributes to display or cash-out uplift; scraped
slots can be filled again by a later craft. Response fields:
`instance_id`, `sku`, `removed` (`slot`, `sticker_sku`, `applied_at_ms`,
`cost_basis_cents`), `slots_used`, `cost_basis_cents`, `value_cents`,
`sticker_uplift_cents`, `message` (plus revision/time). Eligible instances
append a public `scraped` pedigree entry.

**Errors:** `400 invalid_sticker_craft`, `400 invalid_sticker_scrape` (out-of-range
or empty slot), `400 item_locked`, `400 insufficient_items` (sticker stack),
`404 instance_not_found`, `404 sku_not_found`, `409 collateral_locked`,
`409 profile_retired`.

### `GET /api/items/{instanceId}/pedigree`

Public pedigree view. **200 OK** (plus `revision`, `world_time_ms`):
`instance_id`, `sku`, `eligible`, `activated_at_ms`, `certificate` (`id`,
`tier`, `score`, `certified_at_ms`, `premium_bps`) or `null`, `featured`,
`premium_bps`, `entries` (`seq`, `at_ms`, `kind`, `venue`, `price_cents`,
`owner_id`, `buyer_id`, `seller_id`, `container_sku`, `big_pull`, `note`).
Only rare & expensive instances (eligible rarity + provenance class + FVM ≥
`provenance.min_fvm_cents`) gain pedigree; common items always return
`eligible: false` and empty entries. Public entries are append-only for
mint/unbox (BIG PULL flag), forged trade-up, crafted, scraped, public venue trades
(`market`, `vault_retail`, `vault_buyback`, `exchange`, `wanted`, `otc`,
`bundle`, `auction`, `liquidation`), certifications and featured hooks.
**Quiet Desk transfers are never recorded**: `record_public_trade_pedigree`
ignores `Venue::Quiet`, and Task 7 must not call another path for quiet
settlements. First eligibility activation writes a single `activated` backfill
marker and sets `activated_at_ms`/`backfilled` once. Existing instances that
become eligible later are activated automatically with bounded per-tick work:

- Newly minted provenance-candidate instances (post-seed, including
  player/container/trade-up rewards) are appended to the bounded FIFO
  `VaultState.provenance_pending` (cap `MAX_PROVENANCE_PENDING_QUEUE = 2048`,
  oldest dropped on overflow). Each VAULT730 tick drains at most
  `PROVENANCE_SCAN_BATCH = 256` queued ids and may spend up to half of
  `MAX_PROVENANCE_ACTIVATIONS_PER_TICK = 64` activations on them, so fresh
  acquisitions are activated on the next tick while the cursor scan is not
  starved.
- The remaining activation budget fills a deterministic round-robin cursor
  over the sorted inventory map (`VaultState.provenance_scan_after`): at most
  `PROVENANCE_SCAN_BATCH = 256` instances are examined per tick and at most
  `MAX_PROVENANCE_ACTIVATIONS_PER_TICK = 64` activated per tick. The cursor
  advances only to the last id actually examined, so a slice cut short by the
  activation limit resumes at the next unexamined id on the following tick.
  Each tick is therefore O(bound), with no full-inventory or catalog scan;
  every existing instance is examined by the cursor within
  `ceil(N / 256)` ticks when the activation limit is not contended, and within
  `ceil(N / 32) + ceil(pending_cap / 32)` ticks in the worst case where the
  activation budget is saturated.
- `GET /api/items/{instanceId}/pedigree` and certification execution lazily
  activate the requested instance immediately, independent of the tick
  cursors. All paths share the same idempotent activation helper; a lazy read
  that performs activation bumps `revision` and is persisted by the endpoint.

**Errors:** `404 instance_not_found`.

### `POST /api/certify/preview` and `POST /api/certify/execute`

Requires active session cookie. Body `{ "instance_id": "inst_00001234" }`.
Preview response: `instance_id`, `sku`, `fvm_cents`, `eligible`,
`already_certified`, `contact_unlocked`, `trust_level`, `required_trust` (3 =
Iris L3 Collector Circle), `tier` (`verified|choice|masterwork`), `tier_label`
(`Curator Verified`/`Curator Choice`/`Masterwork`), `score`, `premium_bps`,
certification fee fields (`fee_flat_cents`, `fee_percent_cents`,
`fee_min_cents`, `fee_cents`), `daily_used`, `daily_limit` (3),
`can_certify`, `reason` (`provenance_ineligible`, `already_certified`,
`contact_locked`, `trust_too_low`, `certification_limit`,
`insufficient_funds`) and `vault_balance_cents`. Fee is
`max(flat, max(round(fvm × 1.5%), min), round(max(fvm, market_reference) ×
premium_bps))` ($5 flat, min $2; `fee_percent_cents` reports the FVM-based 1.5%
term and the tier premium component is at least the full premium granted on the
reference/FVM basis, so certification cannot create net positive value uplift
beyond fee even when buyback reference is far above FVM). Execute deducts the
fee from Vault Balance as a `Fee` ledger sink (credited to house fee/P&L
metrics, not the reserve), writes a `certified` pedigree entry, activates
provenance if needed, updates the bounded provenance premium hook on the SKU
(token `attribute_premium_bps`, capped by provenance `total_cap` and valuation
`attribute_premium_cap_bps`), emits `AttentionSignal`/`DemandSignal` and
returns `instance_id`, `sku`, `certificate`, `fee_cents`,
`vault_balance_cents`, `pedigree_entries`, `sku_attribute_premium_bps`,
`message` (plus revision/time). A second certificate on the same item is
rejected; the daily cap resets per game day.

**Errors:** `400 provenance_ineligible`, `403 contact_locked`,
`403 trust_too_low`, `409 already_certified`, `409 certification_limit`,
`400 insufficient_funds`, `404 instance_not_found`.

### Task 6 error code additions

`vault_intake_full` (409, extra `sku`), `vault_quota_exceeded` (409, extras
`scope`, `remaining`), `vault_reserve_low` (409), `vault_buyback_suspended`
(409, extra `sku`), `vault_out_of_stock` (409, extras `sku`, `requested`,
`available`), `vault_checkout_conflict` (409, extras `changed_lines`,
`new_total_cents`), `vault_offer_stale` (409, extras `offer_id`, `reason`
including `expired`/`generation_mismatch`/`unknown_offer`/
`insufficient_level_qty`/`price_above_limit`/`slippage_exceeded`/
`price_below_limit`), `missing_keys` (400, extras `container_sku`, `key_sku`,
`required`, `available`), `container_not_openable` (404), `invalid_trade_up`
(400), `invalid_sticker_craft` (400), `provenance_ineligible` (400, extra
`sku`), `contact_locked` (403, extra `contact`), `trust_too_low` (403, extras
`contact`, `required`, `current`), `already_certified` (409, extra
`instance_id`), `certification_limit` (409, extra `max`), `locker_not_found`
(404), `locker_limit` (409, extra `max`), `invalid_locker` (400),
`invalid_auto_file_rule` (400), `rule_not_found` (404), `instance_not_found`
(404, extra `instance_id`).

### Task 6 implementation notes / rulings

- **Category cap calibration:** Task 3's initial category `max_units` anchors
  were much smaller than the deterministic initial stock produced by the
  1–6-per-variant / 10–60-per-stackable seeding rule across the curated 4 108
  SKUs across 16 categories, which made categories FULL on world creation.
  Config generation was updated to calibrated unit/FVM/share caps for every
  category in `data/content/config.json` (see `docs/CONTENT.md`; FVM/share caps
  and `max_lockers`/rule semantics unchanged) so initial intake is open while
  flood/category caps still trigger.
- **Curated Covert trade-up collection fallback:** knife/glove base items in
  the curated catalog carry no collection id; Covert contracts use the shared
  knife/glove pool when all blade/glove bases lack collection metadata, while
  StatTrak Covert contracts restrict outputs to StatTrak knives (gloves are
  excluded). Standard rarity outputs still require an exact input-collection
  match.
- **Pedigree backfill:** public Global Tape entries do not carry instance ids,
  so when an existing instance first becomes eligible the engine records one
  `activated` entry and sets `activated_at_ms`/`backfilled` rather than
  fabricating per-instance history; all subsequent eligible events append
  normally.

## VAULT730 Games Arcade

Games endpoints expose the committed optional `data/games.json` artifact
(100 cases, 4 seasons) with fail-closed pricing. Generated artifact, odds,
progression and disclosure rules live in [`docs/GAMES.md`](GAMES.md); runtime
state, value contracts, snapshot compatibility and cleanup semantics live in
[`docs/ARCHITECTURE.md`](ARCHITECTURE.md#vault730-games-arcade).

- **Availability and fail-closed behavior:** the server validates
  `DATA_DIR/games.json` once at bootstrap and attaches immutable runtime
  catalogs to the world; missing artifacts leave games unavailable. Public
  overview reports `available: false` with empty cases, and persisted
  history/stats/feed/preferences reads remain available. Case detail,
  progression, opening, Upgrader, battles and result mutations fail closed with
  `503 games_unavailable` when the artifact, a required definition or usable
  pricing is unavailable. Malformed, invalid, catalog-reference,
  event-tag or PriceBook-mismatched present artifacts fail bootstrap closed.
- **Values and wallets:** all game chance, EV, basis and reporting math uses
  intrinsic value (`base usable reference * (10_000 + float_premium_bps + pattern_premium_bps) / 10_000`,
  half-up `i128`); stickers and provenance are excluded. Only positive
  `live_listing` PriceBook median prices are usable (`version = phase` only for
  `Phase 1..4`, `Ruby`, `Sapphire`, `Black Pearl`, `Emerald`; else `None`).
  Games debit/credit only `Wallet::Vault`; game outcomes award items only —
  never wallet credit, free cases or cash. Reference EV/RTP is labelled
  alongside live EV/RTP and both are **FVM-estimated intrinsic value**, not
  cash; actual Vault buyback proceeds can be below FVM EV after step-downs,
  margins and intake rules, and Market listings incur existing fees/margins
  and price risk. Game outcomes are mathematically random draws over explicit
  tables; deterministic seeds/serials are an **audit trail for simulation
  reproducibility, not a provably-fair real-money fairness claim**.
- **Envelopes, caching and auth:** every read returns
  `RevisionEnvelope<T>` (`revision`, `world_time_ms`, `data`) unless noted.
  Public cached reads (`GET /api/games/overview`, its alias
  `GET /api/games/cases`, `GET /api/games/cases/{case_id}`,
  `GET /api/games/feed`, `GET /api/games/leaderboards`) send strong
  deterministic `ETag` + `Cache-Control: public, no-cache, must-revalidate`,
  support `If-None-Match`/`304` and `HEAD`, and never embed per-profile
  favorite/preference flags. Session reads require the active `vault_session`
  cookie; `GET /api/games/upgrader/targets` is public with optional session
  (stale/invalid cookies treated as anonymous). Retired profiles are rejected
  with `409 profile_retired`; retirement/purge removes profile game
  state/history/stats/preferences/progression and profile-authored feed
  entries, and inactive/retired/bankrupt bots are pruned from bot stats and
  leaderboards.
- **Required idempotency keys:** every game mutation requires
  `X-Idempotency-Key` (missing/invalid → `400 invalid_request`) and uses
  `commit_idempotent_mutation` with scopes `games.cases.open`,
  `games.preferences.patch`, `games.progression.claim`,
  `games.upgrader.execute`, `games.battles.execute` and
  `games.result_actions.sell_to_vault`. Canonical request hashes cover the
  profile/route, case/item ids, qty, mode, plan steps, refs, season and
  threshold; the preference patch canonical JSON distinguishes an absent field
  from explicit `null`. Validation failures are never cached. Replays with the
  same key/body (including after a shared-store restart) return the identical
  response/revision without recharging, rerolling, double-consuming stake,
  duplicating items, double-claiming or double-crediting; key reuse with a
  different canonical body returns `409 idempotency_key_reused`. All request
  DTOs/engine request structs use `#[serde(deny_unknown_fields)]`: unknown
  fields return `422 invalid_request` (never `invalid_upgrade_plan`).
- **Legacy snapshots:** `WORLD_SCHEMA_VERSION` is `2` (T46 compact snapshot
  schema; v1 snapshots migrate via `SNAPSHOT_MIGRATIONS`). Persisted games
  state is omitted while empty, so snapshots without games usage stay
  byte-identical at the JSON layer and decode with empty games state;
  denormalized history/feed remains readable without the artifact.

### Public reads and cache contract

- `GET /api/games/overview` (alias `GET /api/games/cases`) — public. Returns
  `RevisionEnvelope<GameCasesOverview>` (`available`, `games_version`,
  `case_count`, `current_season`, `case_of_day`, `cases`, `upgrader_rules`,
  `battle_rules`). Each case card includes `id`, `name`, `description`,
  `family`, `rarity`, `pool_type`, `season_id`, `event_tag`, `price_cents`,
  `top_chance_bps`, `theme`, `tags`, `available`, `unavailable_reason`
  (`"season"` or `"event"` when locked), `reference_ev_cents`,
  `reference_rtp_bps`, `live_ev_cents`, `live_rtp_bps`, `drop_count` and
  `pricing_source` (`"pricebook_live_listing_median_price_cents"`). Query keys
  are strictly whitelisted — unknown keys, duplicate keys, malformed values or
  invalid combinations return `400 invalid_request`:
  - `family=standard|seasonal|chance_1|chance_5|chance_10|coinflip_50_50|ultra_0_1`
  - `season=<season id>` (safe token `<= 64` ASCII alphanumerics/`_`/`-`;
    must be a known artifact season when the artifact is loaded)
  - `available=true|false`
  - `rarity=common|uncommon|rare|epic|legendary|mythic`
  - `pool_type=knife_only|glove_only|sticker_only|agent_only|charm_only|weapon_only|mixed`
  - `event_tag=world_event:<kind>|boom:<kind>` (kind safe token `<= 64`
    ASCII alphanumerics/`_`/`-`)
  - `sort=rarity|price|family|name|top_chance|season` (default `rarity`, stable
    `id` tie-break)
  - `order=asc|desc` (default `asc`)

  `current_season` reports `season_index`, `season_number`, `id`, `name`,
  `theme`, `started_at_ms`, `ends_at_ms`, `remaining_ms`, `next_season_id` and
  `day_index` from `world_time_ms`. `case_of_day` is the deterministic
  presentation-only spotlight `(day_index % candidate_len)` over sorted
  non-event-gated season-available case ids; event start/end cannot relock it
  mid-day. `upgrader_rules` reports the fixed rules (`house_edge_bps: 500`,
  `max_chance_bps: 8000`, `min_raw_chance_bps: 100`, `max_stake_units: 20`,
  `max_plan_steps: 5`, presets `×1.5`/`×2`/`×5`/`×10`/`50/50`);
  `battle_rules` reports modes `highest`/`underdog`, cases `1..=5` and
  opponents `1..=3`. An absent artifact returns `available: false` and empty
  case lists; unusable drop pricing fails closed with `503 games_unavailable`.
- `GET /api/games/cases/{case_id}` — public. Returns
  `RevisionEnvelope<GameCaseDetail>` (`card`, `drop_table`) with explicit
  drop entries (`sku`, `name`, `image`, `category`, `rarity`, `stackable`,
  `probability_bps`, `is_top_tier`, `expected_intrinsic_value_cents`,
  `live_intrinsic_value_cents`; probabilities sum to 10,000 bps). Unknown ids
  return `404 game_case_not_found`; absent artifact or unusable pricing returns
  `503 games_unavailable`.
- `GET /api/games/feed?limit=1..50` — public. Returns
  `RevisionEnvelope<GameFeedPage>` (`items`, `total`) newest-first, strict
  query whitelist (`limit` default `50`, integer `1..=50`; unknown/duplicate/
  invalid keys → `400 invalid_request`). Entries expose only public-safe
  fields (`id`, `at_ms`, `world_time_ms`, `kind` = `case_open`/`upgrader_win`/
  `battle_win`, `actor_id`, `actor_kind`, `actor_name`, optional `case_id`,
  `case_rarity`, `pool_type`, `sku`, `mode`, `value_cents`, `big_pull`). The
  feed is bounded to `50` global real entries with no fabricated entries and
  no private balances. Case drops enter only at or above the explicit v1
  visibility floor `GAME_FEED_MIN_VALUE_CENTS = 500` cents (not per-world
  configurable); Upgrader wins and battle winners (including bot wins from
  player-initiated battles, with mode) are always included. Entries are
  removed on profile retire/purge.

### Session reads, preferences and case opening

- `GET /api/games/history?cursor=o:<offset>&limit=1..50` — session cookie.
  Returns `RevisionEnvelope<GameHistoryPage>` (`items`, `next_cursor`,
  `total`), newest first, default limit `20`; cursor must be
  `o:<nonnegative decimal integer>` matching `o:<offset>` with at most 20
  digits; unknown/duplicate keys or invalid limits/cursors return
  `400 invalid_request`. History is bounded to `50` records per profile with
  compact `kind`-tagged records (`case_open`, `upgrade`, `battle`); each
  record is at most `12,288` bytes and keeps compact per-outcome tuples with
  item refs, SKU, intrinsic values, rolls and unique float/pattern keys — no
  display names/images. Reads work without the games artifact via denormalized
  fields; retired profiles return `409 profile_retired`.
- `GET /api/games/stats` — session cookie. Returns
  `RevisionEnvelope<GameStatsView>` (`lifetime`, derived current `season`,
  `history_limit`). `lifetime` includes `cases_opened`,
  `case_open_requests`, `case_spend_cents`, `case_prize_value_cents`,
  `upgrade_attempts`, `upgrade_wins`, `upgrade_plan_wins`,
  `upgrade_staked_value_cents`, `upgrade_target_expected_value_cents`,
  `upgrade_delivered_value_cents`, `battles_played_highest`,
  `battles_played_underdog`, `battles_won_highest`, `battles_won_underdog`,
  `battle_entry_spend_cents`, `battle_prize_value_cents`,
  `largest_single_pull_value_cents`, `largest_single_pull_at_ms`,
  `largest_upgrade_value_cents`, `largest_upgrade_value_at_ms`,
  `best_upgrade_multiplier_bps`, `best_upgrade_multiplier_at_ms`,
  `last_battle_win_at_ms`, `last_underdog_win_at_ms`,
  `knife_only_cases_opened`, `family_counts`, `pool_type_counts`; `season`
  exposes current-season counters, claim counts and world-time/derived
  rollover values. Read-only and available without the artifact.
- `GET /api/games/preferences` — session cookie. Returns
  `RevisionEnvelope<GamesPreferences>` (`favorite_case_ids`,
  `favorite_target_skus`, `instant_resolve`, `default_battle_mode`,
  `auto_sell_threshold_cents`). `auto_sell_threshold_cents` is an explicit
  opt-in preference, default `null` (off): only when set does result creation
  auto-sell eligible outcome groups strictly below that threshold (same
  protected-item guards; grouped `auto_sell` summary; immediate Vault credit).
  Available without the artifact; never mutates world state.
- `PATCH /api/games/preferences` — session cookie + required
  `X-Idempotency-Key` (scope `games.preferences.patch`; canonical request hash
  from the decoded patch). Accepts bounded `GamePreferencesPatch`:
  `favorite_case_ids` and `favorite_target_skus` (each at most `50` unique
  non-empty strings `<= 64` characters), `instant_resolve` (bool),
  `default_battle_mode` (`highest`|`underdog`) and `auto_sell_threshold_cents`
  (`1..=MAX_PRICE_CENTS` or `null`, opt-in default off; setting it enables
  server-authoritative grouped auto-sell after result creation, clearing it
  turns auto-sell off). Each field is optional: an absent field
  leaves the stored value unchanged, while explicit `null` for
  `auto_sell_threshold_cents` clears the threshold (hash/patch canonical JSON
  preserves the distinction). Unknown fields return `422 invalid_request`;
  invalid favorites/thresholds return `400 invalid_game_preferences`; malformed
  JSON returns `400 invalid_request`. Success returns
  `RevisionEnvelope<GamesPreferences>` and broadcasts
  `games_preferences_patch`; replays return the original body/revision and key
  reuse with a different patch returns `409 idempotency_key_reused`.
- `POST /api/games/cases/{case_id}/open` — session cookie + required
  `X-Idempotency-Key` (scope `games.cases.open`; canonical hash covers path
  `case_id` and optional `qty`). Request body is
  `{"qty": <1..=100>}` (`qty` omitted or `null` defaults to `1`; unknown
  fields return `422 invalid_request`; out-of-range qty returns
  `400 invalid_game_request`). Execution is atomic: validate profile, case,
  availability and usable pricing, validate `qty * price_cents` funds
  (`i128` checked) upfront, debit `Wallet::Vault` once, book to house, roll
  independently with replacement from the case drop table using
  `StreamRng::derive(seed, "games_case_open", serial)`, increment the serial
  once per request (not per open), mint exact-SKU unlocked outcomes (stackable
  qty 1; unique bounds∩wear float/pattern; `promo_purchase: false`, no
  stickers, source `game_case`, creation provenance, auto-file, MIB
  supply/big-pull signals) and append one compact history record. Response is
  `RevisionEnvelope<OpenGameCasesResult>` (`record_id`, `serial`, `case_id`,
  `qty`, `price_per_open_cents`, `total_cost_cents`, `outcomes`,
  `total_estimated_value_cents`, `best_value_cents`, `big_pull_count`,
  `message`, optional `auto_sell?`) where each outcome is `{kind, item_id,
  sku, display_name?, estimated_value_cents, roll_bps, float_micro?,
  pattern_tier?, pattern_seed?}` (`display_name?` is the additive catalog
  display name). When the saved opt-in `auto_sell_threshold_cents` preference
  is set, eligible outcome groups strictly below it are sold atomically after
  creation and `auto_sell` reports `{threshold_cents, sold_groups:
  [{sku, display_name?, qty, proceeds_cents}], skipped_groups:
  [{sku, display_name?, qty, reason}], total_proceeds_cents,
  wallet_vault_after_cents}`; protected/promo/locked/non-tradable groups are
  skipped with reasons and proceeds credit Vault immediately; the field is
  absent when the preference is off. The compact `qty=100` body is at most `32,768` bytes
  (`GAME_WIRE_MAX_BYTES`). Errors: `400 insufficient_funds` (extras
  `required_cents`/`available_cents`), `400 invalid_game_request`,
  `404 game_case_not_found`, `409 game_case_unavailable_season`, `409
  game_case_unavailable_event`, `503 games_unavailable`, `422 invalid_request`
  for unknown fields, `400 invalid_request` for missing/invalid key.
  Validation failures are not cached; replays return the original
  body/revision without recharging or minting again; broadcasts
  `games_case_open` on fresh success.

### Progression, claims and leaderboards

- `GET /api/games/progression` — session cookie. Returns
  `RevisionEnvelope<GameProgressionView>` (`season`, `xp`, `current_tier`,
  `tiers` 10 entries, `missions` 5 current-season entries, `achievements`
  12 lifetime entries, `titles` earned cosmetic titles,
  `forfeiting_unclaimed_tiers`, `forfeiting_unclaimed_missions`,
  `forfeit_warning`). Strictly read-only: it derives the effective
  current-season view when stored state is old, never mutates/resets, never
  bumps the revision, consumes no serial/RNG and exposes no favorite or private
  preference flags. An absent games artifact returns `503 games_unavailable`;
  retired profiles return `409 profile_retired`.
- `POST /api/games/progression/claim` — session cookie + required
  `X-Idempotency-Key` (scope `games.progression.claim`; canonical hash from the
  decoded request). The exact body is `ClaimGameProgressionRequest` with
  `#[serde(deny_unknown_fields)]`:
  `{"season_index":<u32>,"target":{"kind":"pass_tier","tier":<u8>}}` or
  `{"season_index":<u32>,"target":{"kind":"mission","mission_id":"..."}}`.
  Unknown/missing/extra fields return `422 invalid_request`; missing/invalid
  key returns `400 invalid_request`. A mismatched `season_index` returns
  `409 stale_season_claim` even with a fresh key; an already-claimed,
  incomplete or unknown target returns `400 invalid_game_request` with no
  mutation and is not cached. Success returns
  `RevisionEnvelope<ClaimGameProgressionResult>` (`claimed`, `target`,
  `season_index`, `title_id`, `xp_awarded`, `xp_total`), grants only
  game-owned cosmetic titles and mission XP (no cash/items/EV, no serial/RNG
  use), bumps the revision and broadcasts `games_progression_claim`. Replays
  with the same key/canonical body (including after a shared-store restart)
  return the identical body/revision without duplicate XP/title; same key with
  a different body returns `409 idempotency_key_reused`; absent artifact
  returns `503 games_unavailable`.
- `GET /api/games/leaderboards?scope=lifetime|season&board=largest_pull|upgrader_value|upgrader_multiplier|battle_wins|underdog_wins|season_xp&limit=1..20`
  — public, read-only, cached public ETag. Both `scope` and `board` are
  required query parameters; missing/invalid/unknown/duplicate keys or
  `limit` outside `1..=20` return `400 invalid_request` (default `limit` 20).
  Returns `RevisionEnvelope<GameLeaderboardPage>` (`scope`, `board`, `limit`,
  `season`, `entries` at most `limit`) with entries `{rank, actor_id,
  actor_kind, display_name, avatar_initials, avatar_color, value, value_unit,
  achieved_at_world_time_ms, season_index}`. Value units are `cents`
  (`largest_pull`, `upgrader_value`), `bps` (`upgrader_multiplier`), `wins`
  (`battle_wins`, `underdog_wins`) and `xp` (`season_xp`). Boards are derived
  on read from bounded stats (no stored top-20); ranked value desc, earliest
  achievement `world_time_ms` asc, then `actor_id` asc. `largest_pull`,
  `upgrader_value`, `upgrader_multiplier` and `season_xp` include players
  only; `battle_wins` and `underdog_wins` include active players and bots
  from player-initiated battles. Retired profiles and
  inactive/former/bankrupt/analyst bots are excluded and cleaned, with no
  private balances or favorite flags. An absent games artifact returns
  `503 games_unavailable`.

### Upgrader: target search, preview and execution

- `POST /api/games/upgrader/targets` — public with optional active session
  (`optional_viewer`; stale/invalid cookies treated as anonymous). Request is
  `UpgraderTargetRequest` with `#[serde(deny_unknown_fields)]`: `q` (optional
  case-insensitive search, at most `64` characters over SKU/display/base name),
  `category` (one of the 15 eligible catalog categories), `min_value_cents` /
  `max_value_cents` (non-negative, min `<=` max), `preset`
  (`x1_5|x2|x5|x10|fifty_fifty`, requires positive `stake_value_cents`),
  `stake_value_cents` (positive advisory stake), `favorites_only` (bool;
  `true` without an active session returns `401 unauthorized`), `cursor`
  (`o:<offset>`), `limit` (`1..=50`, default `20`). Invalid bounds, category,
  cursor, limit or preset returns `400 invalid_game_request`; unknown fields /
  invalid enum shape returns `422 invalid_request`; absent artifact returns
  `503 games_unavailable`. Response is `RevisionEnvelope<UpgraderTargetPage>`
  (`items`, `total`, `next_cursor`); each row has `sku`, `name`, `category`,
  `rarity`, `image`, `stackable`, `expected_value_cents`,
  `advisory_chance_bps` and `favorite`. Non-tradable SKUs (keys, collectibles
  and souvenir-only stickers) are excluded from search and favorites rows;
  non-tradable collectibles remain valid passive game prize rewards (e.g.
  `collectible-5110_stack`) but cannot be staked or targeted in Upgrader.
  Anonymous rows report `favorite: false`; an active session merges only that
  profile's favorite target SKUs. Presets are advisory suggestions only — the
  exact formula remains authoritative. POST responses are non-cached (no
  ETag/cache headers), do not use the idempotency cache and never mutate world
  state.
- `POST /api/games/upgrader/preview` — session cookie (no idempotency key).
  Request is `UpgradeRequest` (`#[serde(deny_unknown_fields)]`:
  `instance_ids` unique ids, `stacks` of `{sku, qty}` unique stackable SKUs
  with positive qty, total stake `1..=20` units, and exactly one of
  `target_sku` or 1..=5 ordered `steps` of `{target_sku}`; `stop_on_win` or any
  unknown field returns `422 invalid_request`, never `invalid_upgrade_plan`;
  malformed JSON returns `400 invalid_request`). Stake items must be owned,
  unlocked, non-escrowed/non-collateral/non-reserved, non-promo, tradable and
  usable priced; target SKUs must use the 15-category allowlist (only
  `cases_capsules`/`keys` excluded), be non-vanilla, tradable and have usable
  pricing (non-tradable stakes/targets report `item_not_tradable`);
  require target expected value strictly greater than stake
  (`upgrade_target_too_cheap`) and raw chance `>= 100` bps
  (`upgrade_chance_too_low`, never clamped up), then cap at `8,000` bps.
  Business validation failures (locked/promo/unavailable items,
  `item_not_tradable` stakes/targets, `upgrade_too_many_items`,
  `upgrade_target_too_cheap`, `upgrade_chance_too_low`, vanilla/excluded/unpriced
  `upgrade_target_invalid`, or plan-shape `invalid_upgrade_plan`) return
  **HTTP 200** `RevisionEnvelope<UpgradePreviewResult>` with `valid: false` and
  `errors: [{code, message, field?}]` and no `preview`. A valid request
  returns `valid: true` with `preview` (`input_summaries`, `stake_value_cents`,
  `expected_basis_cents`, `eligible_units`, `requested_units`, per-step
  `step`/`target_sku`/`target_name`/`target_category`/`target_rarity`/
  `target_image`/`target_expected_value_cents`/`stake_value_cents`/
  `raw_chance_bps`/`chance_bps`/`capped`/`expected_prize_value_cents`,
  `cumulative_success_bps`, `cumulative_expected_prize_value_cents`). Preview
  is read-only: no mutation, persistence, cache, serial/RNG use or broadcast;
  an absent artifact returns `503 games_unavailable`.
- `POST /api/games/upgrader/execute` — session cookie + required
  `X-Idempotency-Key` (scope `games.upgrader.execute`; canonical request hash
  from the decoded `UpgradeRequest` in fixed struct field order, independent
  of wire JSON field order). Executes the atomic single or all-or-nothing
  `1..=5`-step ladder: consume stake inputs once (instance removal / exact
  `ItemStack` lot allocation sorted by `(acquired_at_ms, id)` with half-up
  basis split preserving remaining lot basis and negative MIB supply
  signals), increment the serial once, roll sequentially from the single
  `games_upgrade` stream `(seed, "games_upgrade", serial)`, win iff
  `roll_bps < chance_bps`; only the terminal winning step mints that step's
  target with the initial consumed basis (intermediate targets never minted;
  any loss ends the plan and forfeits stake). Success returns
  `RevisionEnvelope<UpgradeResult>` (`record_id`, `serial`, `won`,
  `input_summaries`, `stake_value_cents`, `expected_basis_cents`,
  `consumed_basis_cents`, `steps`, `terminal_step`, `delivered`,
  `delivered_expected_value_cents`,
  `delivered_actual_intrinsic_value_cents`, `message`, optional `auto_sell?`)
  and broadcasts `games_upgrader_execute`. The optional `auto_sell` grouped
  summary follows the same saved opt-in `auto_sell_threshold_cents` rules as
  case opening and is present only when the preference is set and a prize was
  delivered. Validation errors return `400` structured codes
  (`upgrade_target_invalid`, `upgrade_target_too_cheap`,
  `upgrade_chance_too_low`, `upgrade_too_many_items`,
  `upgrade_item_unavailable`, `invalid_upgrade_plan`,
  `invalid_game_request`)
  with no mutation and are not cached; non-tradable stakes or targets return
  `409 item_not_tradable` with the `sku` extra; unknown fields/`stop_on_win`
  return `422 invalid_request`; missing/invalid `X-Idempotency-Key` returns
  `400 invalid_request`; absent artifact or unusable stake/target pricing
  returns `503 games_unavailable`. Replays with the same key/canonical body
  (including after a shared-store restart) return the identical body/revision
  without double-consuming stake, rerolling or minting again; same key with a
  different canonical body returns `409 idempotency_key_reused`.

### Case Battles: quote and execution

- `POST /api/games/battles/quote` — session cookie, strictly read-only (no
  idempotency key, no ETag/cache headers, no mutation, no serial/RNG
  consumption, no revision broadcast, no bot week/budget mutation). Request is
  `BattleRequest` (`#[serde(deny_unknown_fields)]`: `case_ids` ordered
  `1..=5` with repetition allowed, `opponents` `1..=3` (seats `1..=4`: seat 0
  player + bots), optional `mode: "highest"|"underdog"` default `"highest"`).
  HTTP 200 `RevisionEnvelope<BattleQuote>` returns `valid`, `errors`, `mode`,
  `case_ids`, `case_cards`, `entry_fee_cents`, `opponents`, `eligible_bots`,
  `selected_bots` and `can_execute`; case cards and bot views never embed
  per-profile favorite/preference flags. Eligible bots are active,
  non-analyst `BotFirm`s with an actor venue account, sufficient
  `venue_balance(actor_id, Wallet::Vault)` and effective current-week budget
  covering the summed entry fee using game time `week_index(world_time_ms)`
  (never real `now_ms`); selection is deterministic by hash of
  `(world.seed, planned_serial = world.games.next_serial, actor_id)` with
  `actor_id` tie-break. The roster is non-binding and may change at execute.
  Business validation failures (`invalid_game_request` bounds,
  `game_case_not_found`, `game_case_unavailable_season`,
  `game_case_unavailable_event`, `insufficient_battle_bots`) return HTTP 200
  `valid: false`, `can_execute: false` and structured
  `errors: [{code, message, field?}]`. Missing/invalid session returns
  `401 unauthorized`, malformed JSON returns `400 invalid_request`, invalid
  enum/unknown fields return `422 invalid_request`, and an absent games
  artifact or unusable pricing returns `503 games_unavailable`.
- `POST /api/games/battles` — session cookie + required
  `X-Idempotency-Key` (scope `games.battles.execute`; canonical request hash
  from the decoded `BattleRequest`, independent of wire JSON field order).
  Execution re-validates and re-selects bots atomically on a trial clone: player funds,
  case existence/availability/pricing and unique SKU refs; rolls selected bot
  weeks using game time `world.world_time_ms` via `bot_roll_week`, re-checks
  active/non-analyst/actor/Vault balance/weekly budget and charges each
  selected bot's weekly budget via `bot_charge_budget(fee)` before any wallet
  debit; fewer eligible bots than `opponents` fails
  `409 insufficient_battle_bots` (extras `requested`/`available`) before
  mutation with no partial table/subsidy/replenishment. All seats pay the
  identical summed case entry fee (debited from `Wallet::Vault`, booked to
  house revenue); the serial increments once; every seat opens every case in
  sequence order from `StreamRng::derive(seed, "games_battle", serial)` (seat
  `0..N` ascending, case order; one `below(10_000)` per opening plus
  unique-attribute draws where needed — roll order is independent of mode).
  Winner rules use identical rolls in both modes: `highest` selects highest
  total `estimated_value_cents`, tie-break sorted-descending outcome value
  vector lexicographically higher, then uniform `tie_rng.below(tied_count)`
  from the same stream in ascending tied-seat order; `underdog` selects lowest
  total, tie-break sorted-descending vector lexicographically lower, then the
  same uniform draw; no further rolls follow and there is no split pot. All
  outcomes from all seats are minted directly to the winner's inventory (no
  duplicate mint/transfer) as unlocked items source `game_battle` (auto-file
  only for the player; bot-safe mint path has no profile-only calls),
  creation provenance, MIB supply/big-pull signals; cost basis equals the
  winner's own entry fee allocated across minted outcomes proportional to
  estimated intrinsic value (half-up/largest-remainder deterministic rule,
  sum exactly winner entry fee), loser entry is realized loss and
  `player_net_cents = player_won_outcome_value_cents - player_entry_fee`
  (0 outcome value on loss). Success returns `RevisionEnvelope<BattleResult>`
  (`record_id`, `serial`, `mode`, `case_ids`, `case_cards`, `entry_fee_cents`,
  `seats` with compact outcomes, `winner_seat`, `tie_break`,
  `player_net_cents`, `player_outcome_value_cents`,
  `total_outcome_value_cents`, `message`, optional `auto_sell?`) and broadcasts
  `games_battle_execute`. On a player win with the saved opt-in
  `auto_sell_threshold_cents` set, the player's won outcome groups strictly
  below the threshold are auto-sold with the same grouped summary/protected
  guards as case opening. Structured errors include `400 invalid_game_request`,
  `404 game_case_not_found`, `409 game_case_unavailable_season`,
  `409 game_case_unavailable_event`, `409 insufficient_battle_bots` (extras
  `requested`, `available`), `400 insufficient_funds` (extras
  `required_cents`, `available_cents`), `503 games_unavailable`,
  `422 invalid_request` for invalid mode/unknown fields, and `400
  invalid_request` for a missing/invalid idempotency key. Validation failures
  are never cached; replays with the same key/canonical body (including after
  a shared-store restart) return the identical body/revision without double
  debit, bot budget charge, reroll or duplicate minting; same key with a
  different canonical body returns `409 idempotency_key_reused`.

### Result actions: Sell below threshold to VAULT

- `POST /api/games/result-actions/sell-to-vault/preview` — session cookie,
  read-only (no idempotency key, no ETag/cache headers, no broadcast or
  mutation). Body is `GameResultSellRequest` (`#[serde(deny_unknown_fields)]`:
  `items` 1..=100 of `{kind: "instance"|"stack", item_id: 1..=64 non-empty
  chars, qty?}` — `qty` defaults to `1`; unique instance refs accept only
  `1` (zero, `> 1` or duplicate instance refs are rejected with
  `400 invalid_game_request`); stack refs accept any positive `u32` and
  repeated refs to the same canonical stack id are aggregated into one line by
  summing their quantities (checked `u32` overflow rejects the request; the
  aggregated quantity must not exceed the stack lot's owned qty, otherwise the
  line reports `insufficient_items`); optional `threshold_cents`
  1..=`MAX_PRICE_CENTS`; unknown fields return `422 invalid_request`;
  empty/oversized/invalid shape returns `400 invalid_game_request`). Selection
  compares the per-unit intrinsic value with the strictly `< threshold_cents`
  strict comparator (`current_intrinsic_value_cents < threshold_cents`)
  when a threshold is provided (an absent threshold selects all valid items).
  HTTP 200 `RevisionEnvelope<GameResultSellPreview>` returns per-item `lines`
  (`kind`, `item_id`, `sku`, `display_name?`, `qty` = requested stack units / `1` for
  instances, per-unit `current_intrinsic_value_cents`, `selected`,
  `skip_reason` e.g. `threshold_not_met`, `buyback_unit_cents`,
  `buyback_total_cents` = unit quote × `qty`, `error` with `code`, `message`,
  optional `sku`/`display_name`), `selected_count`
  (selected lines), `total_proceeds_cents`, `wallet_vault_cents` and
  `can_execute`. Business-invalid/unpriced lines are reported inside the 200
  preview (`selected: false`, `error.code`, `can_execute: false`), including
  `games_unavailable` for missing usable prices (never 0),
  `insufficient_items` for stack qty overrun and `item_not_tradable` for
  non-tradable items; an absent games artifact returns top-level `503
  games_unavailable`.
- `POST /api/games/result-actions/sell-to-vault` — session cookie + required
  `X-Idempotency-Key` (scope `games.result_actions.sell_to_vault`; canonical
  hash covers ordered refs `kind`/`item_id`/qty presence/value plus optional
  threshold). Execution is all-or-nothing atomic on a trial clone: validate
  every referenced game-origin item (source in `game_case`/`upgrader`/
  `game_battle`, ownership, unlocked, non-promo, non-collateral/non-escrow,
  tradable, usable PriceBook reference, buyback available/state, strict
  per-unit threshold selection, and exact stack `qty` within the owned lot),
  then delegate selected items to the existing VAULT buyback with exact
  internal `stack_id` lot identity + requested qty and existing half-up basis
  handling — no bypass of buyback step-downs, margins or suspension, and no
  silent server auto-sell outside this user-triggered confirmed batch or the
  explicit saved opt-in `auto_sell_threshold_cents` preference triggered after
  result creation.
  Success returns `RevisionEnvelope<GameResultSellResult>` (`sold` lines with
  `qty` = sold stack units / `1` for instances, per-unit
  `current_intrinsic_value_cents`, `proceeds_cents`/`ledger_entry_id`,
  `skipped` lines, `total_proceeds_cents`, `wallet_vault_after_cents`, plus
  grouped summaries `sold_groups` [{sku, display_name?, qty, proceeds_cents}]
  and `skipped_groups` [{sku, display_name?, qty, reason}]) where `sold`
  proceeds sum exactly to actual Vault wallet credits; follow-up sales
  do not pollute game history. Any per-item validation or buyback failure
  (including `item_not_tradable` for non-tradable items and
  `insufficient_items` for stack qty overrun) returns `400
  game_result_action_failed` with the exact extras `item_id` and `item_code`
  (plus `message`):

  ```json
  {
    "error": {
      "code": "game_result_action_failed",
      "message": "VAULT730 buyback for `sku` is temporarily suspended",
      "item_id": "inst_000123",
      "item_code": "vault_buyback_suspended"
    }
  }
  ```

  and leaves the world byte-identical (no partial sale); any missing usable
  pricing reference returns `503 games_unavailable` (never 0). No selected
  items, empty/oversized/invalid shape, invalid `qty`/item ids (including
  instance `qty != 1` or stack `qty == 0`) and duplicate instance refs return
  `400 invalid_game_request`; repeated stack refs to the same canonical stack
  id aggregate instead of failing: `(kind, item_id)` refs are deduplicated by
  summing stack quantities (checked `u32` overflow rejects the request; an
  aggregated quantity above the owned lot qty fails that line with
  `insufficient_items` and leaves the world unchanged). Unknown fields return
  `422 invalid_request`. Unknown/foreign refs are surfaced as `400
  game_result_action_failed` with `item_id` and `item_code` carrying the
  underlying code (`instance_not_found` for unknown/foreign instances,
  `insufficient_items` for unknown/foreign stacks, `invalid_game_request` for
  non-game-origin/promo/escrowed refs); missing/invalid authentication uses
  the existing session auth contract (`401 unauthorized`/session errors).
  Replays (including after restart) return the identical body and revision
  without re-selling or double-crediting; same key with a different canonical
  body returns `409 idempotency_key_reused`.

## Server-Sent Events

### `GET /api/events`

No auth. Returns `Content-Type: text/event-stream` and `Cache-Control:
no-cache` (Caddy/Traefik must stream it without buffering; see
`docs/DEPLOY.md`). Without `Last-Event-ID`, the server immediately sends an
initial `revision` snapshot event, then broadcasts live JSON payloads as
default SSE `data:` frames (no custom event name; parse `JSON.parse(event.data)`
and switch on `type`). A comment keepalive (`: keepalive`) is sent every 15 s;
comments do not carry or advance event ids. Clients should refetch via TanStack
Query when the revision changes and fall back to `GET /api/world/status` after
reconnect/gaps.

**Event ids and replay.** Every data frame has an SSE `id:` line of the form
`<boot-epoch>-<seq>`: `<boot-epoch>` is a per-process identifier generated at
API startup and `<seq>` is a process-local monotonic decimal sequence within
that epoch (initial snapshot uses the current `<boot-epoch>-<latest_seq>` id,
which is `<boot-epoch>-0` before any event; published events start at
`<boot-epoch>-1`). The epoch isolates sequence spaces across process
restarts, so a stale `Last-Event-ID` from a previous process always triggers
`resync_required` even when its numeric sequence would fall inside the new
process's range. The API keeps a bounded in-memory replay ring of the last
`SSE_REPLAY_EVENTS` published events (default 256, max clamp 4096; `0`
disables replay and forces resync when behind). All event kinds (`revision`,
`tick`, `session`, `notification`, `catchup_progress`, `offline_report`, and
any future generic payload) go through the same ring. A reconnect with
`Last-Event-ID: <boot-epoch>-<seq>` in the current epoch atomically subscribes
first and then replays every retained event with sequence `> seq` in order
exactly once before continuing live; a reconnect at the current latest id
replays nothing and waits for new events. Repeated duplicate `Last-Event-ID`
headers resolve the same id; conflicting duplicates are malformed. The live
broadcast queue is bounded too (derived from the ring capacity, min 256/max
8192). For live subscribers, revision/tick events published with the additive
`"coalesce": true` marker (market/venue mutation revisions, tick boundaries)
are coalesced when several are already buffered in that subscriber's
receiver: intermediate frames are skipped, the final revision event in the
burst is always delivered with its latest monotonic id, and non-revision
events are never dropped or reordered. Every published event remains in the
replay ring (so reconnect replay from an earlier id still sees the full
sequence), and a subscriber resuming from the delivered final id receives the
next event exactly once. `GET /api/metrics` reports additive
`sse.coalesced_events_total`.

If `Last-Event-ID` is malformed/non-UTF-8/negative (including legacy numeric
ids without an epoch), refers to a different boot epoch, refers to a future
sequence, or refers to an event already evicted from the ring, the server
sends an explicit named SSE event `event: resync_required` whose JSON payload
has the same shape as an initial snapshot plus `type: "resync_required"`,
`reason` (`malformed_last_event_id`, `last_event_id_epoch_mismatch`,
`last_event_id_future`, `last_event_id_evicted`, or `client_lagged`),
`current_event_id` (the full `<boot-epoch>-<seq>` resync boundary id as a
string). The stream then continues with events after the
resync boundary. A slow client that lags the broadcast channel also receives
`resync_required` (with current world revision/time/session status and latest
id) instead of silently dropping events; clients must invalidate all cached
queries and refetch `/api/world/status` on it. Event ids/replay are in-memory
per process; after a restart the new boot epoch is different, so any reconnect
with an id from the previous process receives `resync_required` regardless of
sequence overlap. Repeated ids on reconnect are not replayed, and replay +
live delivery never duplicate an event id. The API logs emitted resyncs at
`debug` level (`RUST_LOG=debug`).
Initial event:

```json
{
  "type": "revision",
  "revision": 4,
  "world_time_ms": 1766210000000,
  "speed": 1,
  "active_session": null
}
```

Live event shapes (all include `type` and `revision`):

- `tick` — a tick boundary was crossed while a session is active:
  `{ "type":"tick", "revision", "world_time_ms", "ticks", "speed",
  "session_id", "profile_id" }`.
- `session` — session lifecycle: `{ "type":"session", "revision", "reason",
  "active": SessionInfo|null, "speed", "world_time_ms", "ended_session_id"?,
  "ended_profile_id"?, "catching_up"?, "offline_ticks"?,
  "offline_report_ready"? }`. Reasons: `session_started`, `session_left`,
  `speed_changed`, `idle_timeout`, `profile_retired`, `world_reset`,
  `catchup_completed` (carries `active`, `catching_up: false`,
  `offline_report_ready`). Max ~4 session/tick updates/second overall.
- `notification` — code redeemed (profile-private notification): `{ "type":
  "notification", "revision", "profile_id", "notification": { "id", "kind",
  "title", "message" }, "world_time_ms" }`. Never contains balances, voucher
  code strings (including the redeemed code), codes of other profiles, Quiet
  Ledger data or Offline Report payloads.
- `revision` — any other successful mutation (profile created, code
  created/revoked, market order/ladder/basket, Vault checkout/buyback,
  inventory/items, venues, progression, Armory, predictions, credit, office,
  league, rival challenge, offline report ack, test helper mutations):
  `{ "type":"revision", "revision", "world_time_ms"?, "reason",
  "profile_id"? }`. Voucher codes are never included in public SSE events.
  `reason` is a descriptive snake_case mutation key; examples emitted by the
  current handlers include `profile_created`, `profile_retired`,
  `code_created`, `code_revoked`, `market_order`, `market_cancel`,
  `market_ladder`, `market_ladder_cancel`, `market_basket`, `vault_checkout`,
  `vault_buyback`, `containers_open`, `tradeup_execute`, `stickers_apply`, `stickers_scrape`,
  `provenance_activation`, `certify_execute`, `exchange_offer`,
  `exchange_accept`, `exchange_decline`, `exchange_counter`,
  `exchange_cancel`, `otc_execute`, `wanted_create`, `wanted_cancel`,
  `wanted_fulfill`, `lot_create`, `lot_bid`, `lot_buy_now`, `lot_cancel`,
  `quest_accepted`, `quest_claimed`, `quest_choice`, `quest_declined`,
  `quest_tracked`, `path_declared`, `article_read`, `contact_message_read`,
  `inventory_locker`, `inventory_locker_delete`, `inventory_move`,
  `inventory_rule`, `inventory_rule_apply`, `inventory_rule_delete`,
  `inventory_rule_reorder`, `watchlist`, `armory_pass_bought`,
  `armory_redeemed`, `prediction_trade`, `credit_borrow`, `credit_repay`,
  `credit_collateral_add`, `credit_collateral_remove`, `league_joined`,
  `league_left`, `office_layout_updated`, `office_visited`,
  `office_guestbook_refreshed`, `offline_report_acked`, `operator_lot_cancel`
  and test-helper reasons `test_funds`/`test_items`/`test_contact`/
  `test_events`/`test_armory` (only when `TEST_HELPERS=1`). Clients must treat
  `reason` as informational and refresh via TanStack Query.
- `catchup_progress` — deferred offline catch-up heartbeat (throttled ≤4 Hz):
  `{ "type":"catchup_progress", "revision", "processed_ticks", "total_ticks",
  "progress_bps", "world_time_ms", "target_world_time_ms" }`.
- `offline_report` — deferred catch-up finished: `{ "type":"offline_report",
  "revision", "world_time_ms", "ready": bool, "profile_id": string|null }`.
  The report payload itself is never broadcast; fetch it via
  `GET /api/offline-report` with the session cookie.
- `resync_required` — named SSE event (also JSON `type: "resync_required"`):
  `{ "type":"resync_required", "revision", "world_time_ms", "speed",
  "active_session": SessionInfo|null, "reason", "current_event_id" }`, where
  `current_event_id` is the full `<boot-epoch>-<seq>` string. Sent on
  malformed/evicted/future/other-epoch `Last-Event-ID` or slow-client lag;
  clients must invalidate all queries and refetch world status.
- `tick` events are also emitted by the `/api/test/*` tick helper (only when
  `TEST_HELPERS=1`) with `reason: "test_ticks"`.

SSE privacy invariant: Quiet settlements never broadcast a price/tape/Quiet
payload; Quiet leak newsroom data is only exposed through deterministic public
news/rumor records after the engine consumes the leak hook (R9). SSE never
contains Quiet Ledger details, private top-ups, protocol seeds, voucher code
strings, balances or Offline Report payloads.

## Static media

### `GET /images/{file}` (and `HEAD /images/{file}`)

Serves a catalog image from `DATA_DIR/images` (read-only). No auth. Only
filenames referenced by the loaded catalog plus `placeholder-item.svg` are
served; any other name, path separator, `..`, leading dot or unsupported
extension returns `404` with the structured envelope (`code:
"image_not_found"`). Traversal attempts are rejected. Missing allowlisted
files also return `image_not_found`; other read failures return `500
image_unavailable`.

**200 OK** headers: `Content-Type` from extension (`image/png`, `image/jpeg`,
`image/webp`, `image/svg+xml`, `image/gif`), `Content-Length`, quoted `ETag`
derived from file length and modification time (stable across restarts for an
unchanged file; changes on normal replacement via length or mtime),
`Cache-Control: public, max-age=86400, stale-while-revalidate=604800`,
`X-Content-Type-Options: nosniff`. Body is the raw image bytes streamed from disk with each read
bounded to at most 32 KiB and capped at the declared `Content-Length` (current
catalog images are all ≤30,406 B, so they finish in one chunk; larger files
stream in multiple chunks). `HEAD` returns the same headers with an empty
body.

**Conditional requests:** `If-None-Match` uses weak entity-tag comparison and
accepts an exact quoted tag, a `W/`-prefixed form, a comma-separated list, or
`*`. A match returns `304 Not Modified` with an empty body and includes
`ETag`, `Cache-Control` and `X-Content-Type-Options: nosniff`; the file body
is not read. `Last-Modified` is not emitted, so `If-Modified-Since` is
ignored. Catalog filenames (`<base_id>.<ext>`) are stable rather than
content-hashed, so responses are not marked `immutable`; clients revalidate
via `ETag` after `max-age`. The validator is metadata-based, not a content
hash: a same-length replacement that preserves mtime (or a pre-epoch/unknown
mtime falling back to `0`) can produce the same ETag, so normal replacement
via length/mtime change is what invalidates it. Caddy's `reverse_proxy`
forwards API headers, but Caddy's global `encode zstd gzip` can compress
compressible responses (such as SVG) and may alter representation headers or
validators; verifying/handling `encode` behavior and any edge cache policy is
documented as an operational follow-up in `docs/DEPLOY.md`.

**Filesystem note:** allowlisted names are opened inside `DATA_DIR/images`;
symlink containment is not canonicalized. Production `data/` is baked
read-only with no upload/write route, so this is an accepted residual; if
`DATA_DIR` becomes writable or untrusted, canonicalize and reject escaping
symlinks before opening.

## Test helpers (non-production, `TEST_HELPERS=1`)

When the server binary is built with `--features test-helpers` and starts with
env `TEST_HELPERS=1` (never in production, compose/Coolify leave it unset), a
small `/api/test/*` route set is registered so the E2E/frontend test suites
(Task 17) can seed deterministic worlds without waiting for normal gameplay.
The default build compiles no helper handlers; when the feature is enabled but
`TEST_HELPERS` is unset or not exactly `1`, every `/api/test/*` path returns
the standard `404 not_found` envelope and the router does not contain those
handlers (feature-off requests also fall through to the standard `404
not_found`). Helpers bypass normal UI flows but
still mutate through the engine/server state and persist snapshots; they never
expose secrets, cookies or raw world snapshots. Errors use the standard
envelope (`400 invalid_*`, `404 profile_not_found`/`sku_not_found`, `409
profile_retired`/`session_active`).

### `GET /api/test/status`

No auth. Returns `{ enabled: true, revision, world_time_ms, ticks_processed,
profile_count, active_profile_id, active_event_kinds }`. Useful as an
availability probe for E2E setup; `revision`/`world_time_ms` let tests wait for
ticks/persistence.

### `POST /api/test/funds`

No auth. Credits a non-retired profile wallet through a single-use generated
test voucher (`code: "TEST-<n>"`, real ledger entry, external-inflow
accounting updated, notification emitted). Body: `{ profile_id, wallet:
"market"|"vault", amount_cents }` (`amount_cents` must be a positive valid
code amount ≤ 10 000 000). Returns `{ revision, profile_id, code, wallet,
amount_cents, market_cents, vault_cents }`.

### `POST /api/test/items`

No auth. Mints items for a non-retired profile using the engine mint helpers.
Body: `{ profile_id, sku, quantity?, cost_basis_cents?, float_micro?, wear?,
edition?, locked? }`. `quantity` defaults to `1` (max 1000): stackable SKUs
mint one stack of that quantity (default basis = seed price × quantity);
unique SKUs mint `quantity` instances (default float = midpoint of the SKU
float range, default wear/edition from catalog, default per-instance basis =
seed price). `locked: true` applies a legacy 6-hour `both` reward lock (test-only; production acquisitions write concrete scopes). Returns `{ revision,
profile_id, sku, quantity, stack_ids: [], instance_ids: [] }`.

### `POST /api/test/ticks`

No auth. Advances the world clock by `ticks` full game ticks through the real
deterministic simulation pipeline (bots, venues, events, predictions, etc.),
persists the snapshot, and broadcasts a `tick` SSE event. Body: `{ ticks }`
(1..=5000). Returns `{ revision, world_time_ms, ticks, ticks_processed }`.
Useful for crossing locks, day/week boundaries, prediction resolution and
bot activity in E2E tests; expensive ticks should stay bounded.

### `POST /api/test/contacts`

No auth. Force-unlocks a contact and sets exact trust `level` 1–5 (XP set to
the difficulty-scaled threshold for that level; unlock journal/inbox hooks
run when newly unlocked). Body: `{ profile_id, contact, level }` where
`contact` is the canonical id (`mara_voss`, `cipher_nowak`, `iris_chen`,
`elias_ward`, `hana_sato`, …). Returns `{ revision, profile_id, contact,
level, xp, unlocked: true }`.

### `POST /api/test/events`

No auth. Replaces the task-8 active world-event-kinds hook used by quest
`event_kinds` filters. Body: `{ kinds: [string] }` (at most 64 kinds, each
non-empty printable ≤64 chars; `[]` clears). Returns `{ revision, kinds }`
sorted/deduplicated.

### `POST /api/test/armory`

No auth. Grants Armory credits to a profile (through the normal credit reward
path). Body: `{ profile_id, credits }` (1..=10 000). Returns `{ revision,
profile_id, credits }`.

### `POST /api/test/campaign`

No auth. Marks every shared (non-path) campaign quest in chapters
`1..=chapter` as claimed for a non-retired profile, advancing campaign
progress without replaying the full chapter chain (used by E2E tests for Path
declaration/switching and later-chapter quest choices). Body: `{ profile_id,
chapter }` (`chapter` 1–16). Returns `{ revision, world_time_ms, profile_id,
current_chapter, current_act, completed_chapters, paths_unlocked,
legacy_unlocked }`.

### `POST /api/test/quests`

No auth. Sets a single quest record's lifecycle status for a non-retired
profile without mutating balances or rewards (used by E2E tests for claim and
choice flows). Body: `{ profile_id, quest_id, status }` where `status` is
`available`, `active`, `completed` or `choice_required`. Returns `{ revision,
world_time_ms, profile_id, quest_id, status, current_chapter, paths_unlocked
}`. Unknown quest → `404 quest_not_found`.

### `POST /api/test/fast-forward`

No auth; requires no active session (otherwise `409 session_active`). Backdates
the real clock anchor so the next `POST /api/session/select` performs offline
x1 catch-up for the requested elapsed time. Body: `{ offset_ms }` or `{ ticks }`
(exactly one; 1..=2 592 000 000 ms = 30 days max). Returns `{ revision,
world_time_ms, offset_ms, last_clock_real_ms }`. The subsequent select response
reports `offline.ticks`/`offline.elapsed_real_ms`, sets
`offline_report_pending` when catch-up is deferred, and the Offline Report is
read via `GET /api/offline-report`.

## Background tasks & persistence

- **Clock ticker** runs every 250 ms and, while a session is active and not
  catching up, advances virtual time by real elapsed × speed through the
  engine clock hook; when tick boundaries cross it persists the snapshot and
  broadcasts a `tick` event. At x1000 the engine may cross several ticks per
  real second (deterministic engine tick pipeline; see the simulation
  section).
- **Idle watchdog** runs every second and ends an active session after
  `session.inactive_end_seconds` (30 s by default) without a heartbeat,
  returning speed to x1, persisting and broadcasting an `idle_timeout` session
  event.
- **Persistence:** PostgreSQL `world_state` table (single row `id = 1` with
  `revision BIGINT`, `saved_at TIMESTAMPTZ`, `state BYTEA` holding the
  deterministic compressed `V730SNAP` snapshot envelope from
  `persistence::codec`: magic, envelope format version, zstd codec, snapshot
  schema version, revision, uncompressed/compressed lengths, FNV-1a
  fingerprint and CRC-32 checksum), migrations embedded and run at startup.
  `StoredWorld.state` is encoded envelope bytes; malformed/truncated/bad
  checksum/bad magic/unknown version or schema/decompression-bomb payloads
  fail with structured `StoreError::SnapshotCodec` errors. Normal saves are
  serialized and use an
  optimistic revision check (`WHERE world_state.revision < EXCLUDED.revision`);
  catch-up progress checkpoints persist revision-neutrally (same row revision
  while updating progress/time snapshot bookkeeping, never bumping
  `world.revision`), so final revision/tape metadata stays identical to
  unbounded recovery. A fixed database-scoped PostgreSQL session advisory lock
  (`writer_lock` guard) is held on a dedicated pooled connection for the
  server lifetime; bootstrap probes it before loading, before both direct
  bootstrap saves (recovery and fresh-world initialization) and before
  serving. `/api/ready` reports `writer_lock: "ok" | "lost" | "not_applicable"`
  and per-probe reasons. Saves are serialized, use the optimistic revision
  check (`WHERE world_state.revision < EXCLUDED.revision`), and actively probe
  the writer guard before every store write; lost lock fails closed with HTTP
  `503 writer_lock_lost` and latches until restart. Mutations persist the
  trial snapshot before swapping in-memory state (see **Idempotency, atomicity
  and optimistic concurrency**); background tick/idle/catch-up saves use the
  same lock and fingerprint bump path (catch-up progress uses revision-neutral
  checkpoints). Startup validates the loaded catalog/content pack, applies
  ordered snapshot schema migrations (rejecting a newer, missing or malformed
  `schema_version`), hydrates legacy fields per subsystem (including the
  deterministic revision-neutral non-tradable cleanup described in
  **Non-tradable items** above; clean snapshots remain byte-identical), accepts
  legacy snapshots without metadata (attached in memory and persisted on the
  next snapshot write) and logs catalog/content/config fingerprint drift as a
  warning. Any persisted active session is recovered by clearing it and
  catching up elapsed real time offline at x1 within the bounded startup budget
  (`STARTUP_CATCHUP_MAX_TICKS`, default 32 ticks; deferring the remainder to
  the background catch-up worker with persisted `catchup_progress`
  revision-neutral checkpoints), and an initialized world is saved when no row
  exists. A configured but unreachable database or held writer lock aborts
  startup (no silent memory fallback); the in-memory store is used only
  without `DATABASE_URL` and with explicit `ALLOW_MEMORY_STORE=1` (local
  dev/E2E), where `/api/health` reports `database: "unavailable"` and
  `/api/ready` reports `store: "memory"`, `database: "not_configured"`,
  `writer_lock: "not_applicable"`. Graceful shutdown cancels and joins
  background workers (ticker/idle/keepalive/catch-up) cooperatively, drains
  the coalesced tick persistence worker, persists the single final coherent
  snapshot (revision-neutral checkpoint while catch-up progress is pending),
  then releases the writer lock/connection even if the final save fails;
  interrupted catch-up remains resumable from that snapshot. CLI `reset` takes
  the same lock and atomically replaces the snapshot, releasing the lock on
  success or failure. Schema versioning, golden fixtures and the version-bump
  procedure are described in `docs/ARCHITECTURE.md`.
## Secondary venues: Exchange, Wanted Board, OTC, Quiet Desk and Lot House (Task 7)

All secondary-venue money uses integer USD cents and Vault Balance unless an
OTC desk explicitly settles in Market Balance. Every mutation requires the
active `vault_session` cookie, persists the snapshot and returns `revision`
plus `world_time_ms`. Public reads are open; an optional cookie adds viewer
state (`watching`, `for_you`, match counts, unlocked partner flags). Errors
use the standard `{ "error": { "code", "message", ...extra } }` envelope.

**Shared gates and data-driven thresholds:** contact gates read profile trust
state and service perk levels from `data/content/contacts.json` (Iris
`Collector Circle` L3 or Mira `Showcase Brokerage` L4 for auction consignment;
Mara `Liquidity Desk` L3 and Viktor `Whale Desk` L3 for OTC; Cipher
`Quiet Desk` L1 for Quiet Desk; Elias `Lot Previews` L2 and `Liquidation
Auctions` L3 for liquidation lots). Locked contacts return `403
contact_locked` with `contact`; insufficient trust returns `403 trust_too_low`
with `contact`, `required`, `current`. Fees come from `config.fees`
(Exchange `exchange_commission_bps` 300, Wanted `wanted_commission_bps` 0,
OTC range 100–500), `config.quiet_desk` (cut tiers 400/350/300/250/200 bps,
premium/discount ranges, depth/ticket limits, exposure/leak anchors) and
`config.lot_house` (bundle 300 bps, listing fee 200¢, auction seller 500 bps,
anti-snipe 5 min max 6, max 20 active lots, durations, min increment
`max(50¢, 2%)`). Offer expiry uses `config.locks.offer_expiry_ms` (12 game
hours). Non-profile partner/desk/quiet actors have finite Vault/Market
accounts; they are never silently minted money on debit/credit. Received
items in every Platform 2 public venue get a 30 game-minute Market lock
(`lock_scope: market`; blocked on Market, available on Vault/Trade
immediately).

### Exchange (`exchange/`)

Partners: `trade_desk` (VAULT730 Trade Desk; finite stock/sub-wallet in
`vault.house.trade_desk`, internal recap from House Treasury when below
`target/25` and treasury is above `min_operating_cents`), `contact_<id>` for
unlocked contacts, `bot_collector|bot_flipper|bot_whale|bot_sniper`, and
`profile_<profileId>` for another local profile (manual acceptance).

Partner valuation models are directional and displayable: `trade_desk` (FVM
with spread; give-side **9,000 bps** and receive-side **8,300 bps** — a ~7.0%
spread of FVM / ~7.8% over give-side so the player pays below the simulated
Steam reference even after desk margin (100 bps) and commission (300 bps):
all-in ≈ 9,360 bps FVM ≈ 6.4% below reference when FVM≈reference), `collector`
(rarity/pattern/sticker/certificate/craft bonuses capped on the receive side
by the global cap below),
`flipper`, `sniper`, `whale`, `fair_value` (Mara), `generic`, `profile` (FVM
reference, manual). Auto-decision uses per-model margin bps and counteroffer
tolerance (shortfall outside tolerance declines with a reason; within tolerance
creates a `countered` offer requesting an adjusted profile top-up). Partner
valuation counts **both** sides' full outflow: partner receives item value +
`profile_topup_cents`, partner gives item value + `partner_topup_cents`
(margin and counter math use that total). Offers with no items (top-up-only)
or zero value on either side are declined with a reason; local-profile offers
must also carry positive value on both sides. **Global cross-partner receive
cap:** every non-profile partner (`trade_desk`, `collector`, `whale`,
`fair_value`, `generic`, `flipper`, `sniper`) pays at most
`PARTNER_RECEIVE_CAP_BPS = 8,500 bps` of FVM when receiving an item from the
profile, applied after model multiplier/attribute bonus and before the
promo-aware buy-price cap. Because 8,500 < Trade Desk give-side 9,000, buying
from the desk and selling to Collector/Whale/FairValue/Generic cannot yield a
guaranteed arbitrage profit; give-side premium pricing is unchanged. All
partner/desk inventory and finite accounts — including `bot_sniper` — are
seeded at world initialization and listed by the partners endpoint. The Trade
Desk inventory is a rich deterministic 288-position assortment (232 tradable
stackables + 56 unique variants = 284 available + 4 locked; non-tradable keys,
collectibles and souvenir-only stickers are excluded; see
`/api/exchange/trade/items`).

- `GET /api/exchange/partners` — public bounded page `{ items: PartnerInfo[],
  total, limit, next_cursor, revision, world_time_ms }`. Query parameters:
  `query` (case-insensitive id/name/archetype search, max 100 chars; longer →
  `400 invalid_request`), `limit` (default 100, clamped to 200; `0`/malformed
  → `400 invalid_request`) and `cursor` (exclusive id, max 160 chars; longer →
  `400 invalid_request`). Active generated/founder agents are
  first-class partners on their canonical actor accounts; archived/retired or
  bankrupt agents are excluded. Deterministic priority order: house Trade Desk, contacts, legacy venue bots,
  local profiles, then active generated/founder agents (id tie-break); cursor
  resumes after the returned partner id.
  `PartnerInfo` includes `id`, `actor_id`, `kind`, `model`, `contact?`,
  `profile_id?`, `unlocked`, `name`, `margin_bps`,
  `counter_max_shortfall_bps`, `vault_balance_cents`, `inventory_positions`.
- `GET /api/exchange/partners/{partnerId}` — public `{ partner, inventory,
  revision, world_time_ms }`; inventory uses the transient owner index and is
  capped to 500 deterministic rows. Inventory rows: `kind` (`instance`/`stack`),
  `instance_id?`, `sku`, `qty`, `float_micro?`, `wear?`, `edition?`,
  `pattern_tier?`, `sticker_count`, `sticker_slots`, `sticker_slots_free`,
  `fvm_cents`, `partner_value_cents`
  (existing fields; stack totals unchanged), plus enrichment fields `name`,
  `base_name`, `image`, `category`, `category_name`, `rarity`, `rarity_name`,
  `rarity_color`, `collection?`, `collection_name?`, `wear_name?`,
  `stickers[{slot,sticker_sku,name,image}]`, `reference_price_cents`,
  `discount_vs_reference_bps` (unit basis), `unlock_at_ms?`, `lock_scope`,
  `locked_market`, `locked_non_market` and `lock_kind?`. Partner books,
  trade inventory, suggestions, budget selection and partner counts exclude
  non-tradables (keys, collectibles and souvenir-only stickers); corrupted/blank rows are
  skipped. Unknown partner: `404 partner_not_found`.
- `GET /api/exchange/trade/items` — public (optional session cookie for viewer
  partner unlock / viewer-aware reference quote). Query params: `partner`
  (default `trade_desk`), `search`, `category` or `categories` (comma),
  `wear` / `edition` (single or comma), `rarity`, `collection`, `pattern_tier`,
  `min_price_cents`, `max_price_cents`, `min_discount_bps`,
  `only_below_steam` (alias `below_steam`), `float_min_micro`,
  `float_max_micro`, `has_stickers`, `min_stickers`, `lock`
  (`any|instant|locked|ending_soon`), `ending_within_ms` (1..=2,592,000,000;
  `lock=ending_soon` defaults to 86,400,000 = 24h), `favorites_only` (alias
  `favorites`; requires a session cookie, anonymous returns empty), `sort`
  (`default|below_steam|price_to_steam_asc|price_asc|price_desc|
  float_asc|float_desc|stickers_desc|ending_soon`), `page` (default 1),
  `per_page` (default 24, clamped 1–60). Response `{ partner: PartnerInfo, items:
  TradeInventoryItem[], total, page, per_page, total_pages, facets: {
  categories[], wears[], editions[], rarities[], collections[],
  pattern_tiers[], below_steam_count }, revision, world_time_ms }`.
  `TradeInventoryItem` exposes `kind`, `instance_id?`, `base_id`, `sku`, `qty`,
  `name`, `base_name`, `image`, `category`, `category_name`, `rarity`,
  `rarity_name`, `rarity_color`, `collection?`, `collection_name?`, `wear?`,
  `wear_name?`, `edition?`, `pattern_tier?`, `pattern_label?`, `pattern_seed?`,
  `float_micro?` (with additive `floatless: bool`; floatless uniques expose
  `float_micro: null` and null pattern metadata),
  `stickers[{slot, sticker_sku, name, image, value_cents}]`,
  `sticker_count`, `sticker_slots`, `sticker_slots_free`, `fvm_cents`, `reference_price_cents`,
  `partner_value_cents` (unit `PartnerGives` price), `discount_vs_reference_bps`,
  `below_steam`, `unlock_at_ms?`, `locked`, `lock_scope` (`market`,
  `non_market`, `both`; `both` is also the neutral default for unlocked
  records), `locked_market`, `locked_non_market` and `lock_kind?`
  (`purchase|reward|container|trade_up|armory`). Legacy `locked` is the
  Platform 2 (NonMarket) trade-lock flag used by the card/`lock=` filters;
  Market-only locked partner positions stay visible and selectable on
  Platform 2, while Vault/Trade-locked positions are hidden unless included
  by `lock=locked`/`ending_soon`. `lock=instant` excludes locked
  positions; `lock=locked` returns only locked positions; `lock=ending_soon`
  returns locked positions unlocking within `ending_within_ms`; `lock=any`
  includes disabled locked cards (preview/create still reject locked
  selections). `ending_within_ms` is only applied with `lock=ending_soon` and
  ignored for other lock modes (invalid values still return `400 invalid_request`). `sort=ending_soon` orders locked rows by unlock time ascending
  first, then unlocked rows by value descending. Invalid sort/param returns `400 invalid_request`
  (`invalid_request` code); unknown partner `404 partner_not_found`. The
  deterministic Trade Desk seed/backfill stocks **288 positions** across all
  tradable current catalog categories after excluding non-tradable keys,
  collectibles and souvenir-only stickers: stackables (stickers, cases/capsules,
  charms, agents, music kits, pins, patches, graffiti) +
  56 unique variants (52 unlocked + 4 locked showcase instances; some with 1–5 applied
  stickers and cost-basis-accounted seed stickers), i.e. **284 available + 4
  locked** (counts grow with new tradable stackable catalog SKUs). Legacy worlds are backfilled idempotently without
  resetting state, duplicating items, or minting to profiles; hydration
  propagates seed errors instead of ignoring them. When the server catalog has
  new SKUs, legacy hydration rebuilds the persisted `CatalogIndex`, adds
  missing `market.seeds` and re-runs only the content-keyed Trade Desk backfill
  (existing market state, prices, partner books and profile inventory are
  preserved; already-seeded partner bot books are not duplicated).
- `POST /api/exchange/trade/suggest` — public (optional session cookie for
  give-item ownership and viewer Vault Balance). Body: `{ partner? ("trade_desk"
  default), give_instances[], give_stacks[{sku,qty}], budget_cents?,
  include_topup? (default true), limit? (1..=20, default 6) }`. Validates the
  give basket (`400 invalid_offer` for empty selection/duplicates,
  `400 item_locked` with `item_id`/`unlock_at_ms`/`lock_scope` for locked items,
  `404 instance_not_found`/`sku_not_found`, `400 invalid_amount` for negative
  budget, `404 partner_not_found`). `vault_balance_cents` reports the effective
  budget balance (viewer Vault Balance for profiles, top-up budget for
  anonymous callers). Returns flattened `{ revision,
  world_time_ms, partner, give_value_cents, commission_bps,
  vault_balance_cents, topup_budget_cents, total_budget_cents, include_topup,
  suggestions[], upgrade_targets[] }`. Each `TradeSuggestion` has `kind`
  (`single|bundle|upgrade`), `receive_instances[]`, `receive_stacks[]`,
  `receive_lines[]`, `receive_items[]`, `partner_value_cents`, `give_value_cents`,
  `commission_cents`, `profile_topup_cents` (minimal auto-cover top-up),
  `profile_required_vault_cents`, `vault_balance_after_cents`, `decision`
  (`accept|manual`), `fit_bps` and `score`; deterministic and using the same
  partner valuation/commission/margin math as `/api/exchange/preview` (tested
  for exact parity), capped by `budget_cents`/viewer Vault Balance and
  `include_topup=false` filters out positive top-ups.
- `POST /api/exchange/trade/select-budget` — public (optional session cookie
  required for `side=give` and default budget). Body: `{ partner?,
  side? ("receive"|"site" default, "give"|"inventory"), budget_cents?
  (defaults to viewer Vault Balance), max_per_category? (default 2, clamped
  1..=50), categories?[], qty? (max units per stack line, default 1) }`.
  Deterministically walks available unlocked positions cheapest-first and
  returns flattened `{ revision, world_time_ms, partner, side,
  selected_instances[], selected_stacks[], selected_items[], total_value_cents,
  selected_units, budget_cents, max_per_category, per_category }`; never
  selects locked/escrowed positions and preview/create still validate all
  selected lines.
- `GET /api/exchange/trade/favorites` / `POST /api/exchange/trade/favorites` —
  require session cookie. State is stored per profile (`profile.trade_favorites`
  sorted SKUs, never shared across profiles). `GET` returns `{ revision,
  world_time_ms, items[], total }` and hides legacy non-tradable favorites.
  `POST` body `{ sku, favorite? }` (omitted toggles) returns the updated list
  plus `sku` and `favorite`; unknown SKU returns `404 sku_not_found`, favoriting
  a non-tradable returns `409 item_not_tradable`, invalid body/auth return
  standard errors. Open Exchange offers containing non-tradables are hidden
  from list/detail (`404 offer_not_found`) and rejected at settlement.
- **Trade lock expiry notifications:** `on_venues_tick` calls
  `sweep_trade_lock_notifications(now_ms)`, which scans locked instances **and
  stacks** whose lock expired and records each scope-aware
  `instance_id:unlock_at_ms:scope` / `stack:stack_id:unlock_at_ms:scope` key
  once in `world.trade_lock_notified` (deterministic and idempotent per tick).
  Legacy pre-scope `instance_id:unlock_at_ms` / `stack:stack_id:unlock_at_ms`
  keys remain recognized on read so upgraded snapshots do not duplicate
  notifications. Owned profile items/stacks notify their owner; Trade Desk
  locked showcase unlocks notify every non-retired profile; other Trade
  partner items/stacks notify profiles that track the SKU via watchlist or
  Trade favorites. Only profiles and listed Trade partner actors (Trade Desk,
  contacts, four legacy bot firms) are swept, avoiding snapshot growth from
  unrelated simulation actors. Legacy hydration marks already-expired locks
  as handled so old locks never trigger a retroactive notification burst on
  the first tick. Notifications keep kind `trade_lock_expired` and include an
  optional `lock_scope` extra plus platform-aware title/copy: `market` scope
  says the item is now available on Market (`Market lock expired`, deep-link
  `/market`), `non_market` says available on Vault/Trade (`Vault/Trade lock
  expired`, deep-link `/trade`), and legacy `both` says available on Market
  and Vault/Trade (`Trade lock expired`, deep-link `/trade`); `lock_scope`
  is omitted from unrelated notification kinds.
- **Partner bot/contact books:** `ensure_partner_bot_assortment` adds rich
  deterministic stock to `bot_collector|bot_flipper|bot_whale|bot_sniper`
  (18 stacks + 24 varied unique skins, 1–3 applied stickers on every other
  skin, 4 trade-locked showcase positions) and contacts (desk contacts 12+10
  with 3 locked; others 8+6 with 2 locked), fresh and legacy worlds, idempotent
  and never minting to profiles. Resulting selectable positions: bots 44–45
  available + 4 locked each; Mara/Viktor 42 + 3 locked each; other contacts
  17 + 2 locked each. All pricing still flows through the model multipliers and
  the global 8,500-bps cross-partner receive cap.
- `POST /api/exchange/preview` — auth. Body `ExchangeOfferRequest`:
  `partner_id`, optional `give_instances[]`, `give_stacks[{sku,qty}]`,
  `receive_instances[]`, `receive_stacks[{sku,qty}]`, `profile_topup_cents`,
  `partner_topup_cents`, `message`. Returns `ExchangePreview` with quoted
  give/receive lines (each line carries additive `display_name?` resolved from
  the catalog), `profile_gives_value_cents`,
  `partner_gives_value_cents`, `commission_bps/cents`, required/available
  Vault balances, affordability flags, `decision`
  (`accept|counter|decline|manual`), `counter_profile_topup_cents?`, `reason?`,
  `expires_at_ms`.
- `POST /api/exchange/offers` — auth; creates an offer and returns
  `ExchangeOffer` (`id`, `status`: `pending|accepted|countered|declined|
  cancelled|expired`, terms, `settlement?`, additive `instance_details[]` for
  partner unique instances with `instance_id`, `sku`, `display_name?`, float/
  edition/pattern metadata). Non-profile partners evaluate
  immediately: acceptable offers settle atomically (`accepted`); close offers
  become `countered`; poor offers become `declined`; local-profile offers stay
  `pending` in the other profile's inbox and push one idempotent
  `exchange_offer_received` notification/journal entry to the recipient.
  Autonomous partner offers follow the same recipient notification path: a
  deterministic midday venues-tick hook creates at most one valid incoming
  partner offer per non-retired profile/day (max 8/tick, skipped when a recent
  open incoming offer exists, bounded by profile Vault balance), so offer
  alerts fire without operator action.
- `GET /api/exchange/offers?filter=all|incoming|outgoing|open` (alias `box=`)
  — auth; `{ items: ExchangeOffer[], total, revision, world_time_ms }` only
  for offers involving the active profile.
- `GET /api/exchange/offers/{id}` — auth; `{ offer, revision, world_time_ms }`;
  foreign offers return `404 offer_not_found`.
- `POST /api/exchange/offers/{id}/accept` — auth; accepts an incoming local
  profile offer or a partner `countered` offer and settles atomically.
  Insufficient/foreign/self accept returns structured `offer_not_found`,
  `offer_not_pending`, `invalid_offer` or funds/items errors.
- `POST /api/exchange/offers/{id}/decline` — auth body
  `{ "reason"?: string }` (send `{}` when no reason); declines incoming or
  countered offers.
- `POST /api/exchange/offers/{id}/counter` — auth body `ExchangeOfferRequest`;
  declines the old offer and creates a new profile offer on the given terms.
- `POST /api/exchange/offers/{id}/cancel` — auth; withdraws the profile's own
  pending/countered outgoing offer (`cancelled`).

**Settlement formula (§5.6):** `Vg = partner valuation of profile-given items`.
Realized P&L = `Vg − cost basis of given items`. Received items cost pool =
`Vg + profile_topup + commission − partner_topup` (clamped at 0; excess is
`cash_income_cents`), allocated across received lines proportionally to
partner valuation. Commission = `exchange_commission_bps × (received-side
item gross + partner_topup_cents)` (all partner-given value, so item→cash
cash-outs pay the same 300 bps as item purchases; trade suggestions have no
partner cash leg and use the same helper with zero top-up), debited from
profile Vault Balance to house fees. Settlement
credits the partner's incoming top-up to the profile first, then debits the
profile top-up and commission (all validated upfront); top-ups settle in
Vault Balance both directions with ledger entries (`ExchangeSettlement`,
`Fee`). Settlement runs transactionally on a world clone and commits only
when every cash, item and tape step succeeds (late failures leave state
unchanged). Received unique instances/stacks get a 30m Market-scoped purchase lock
(blocks Market only; available on Vault/Trade immediately); public
Exchange pedigree is recorded for unique instances. **Tape prints:** exactly
one `venue: "exchange"` print per item leg (given and received lines) at
partner valuation, gross = partner line value, qty = line units, related id =
offer id; each drives FVM/reference via `record_venue_print` and emits
`TapePrint` + `SupplyChange`/`DemandSignal` MIB signals. Expiry: open offers
past `offer_expiry_ms` become `expired` in the venues tick.

### Vault Shop trade mode (`exchange/shop_trade/`)

Immediate atomic **preview → execute** trade of player inventory items against
tradable VAULT730 Shop (Vault retail) SKUs, with active Vault promos and
Vault-Balance-only top-up. Give-side items are valued at **TradeDesk receive
valuation (83% FVM)** plus the permanent A-1 `promo_purchase` cost-basis guard;
receive-side items use Vault retail sale pricing with active promo discounts,
effective availability `min(purchasable retail stock, promo.remaining_qty)`
at stored world time (stackable stock is enforceable unlocked/non-collateral
house stock plus virtual remaining; unique offers exclude
locked/escrowed/collateral slots) and existing Vault stock/promo/unique-slot
helpers. Neither keys, collectibles nor souvenir-only stickers (non-tradable)
are tradable: they are excluded from the shop catalog
and rejected on both give and receive sides with `409 item_not_tradable`
(`sku` extra); keys remain purchasable only through normal Vault checkout.
All shop mutations require the active session cookie; previews are strictly
read-only (no mutation, serial/RNG, persistence, idempotency entry, broadcast
or ETag/cache write).

- `GET /api/exchange/shop/items` — public (optional session cookie selects
  viewer pricing/quota; optional-cookie responses send `Vary: Cookie` and
  private cache policy when a viewer is attached). Strong ETag/`If-None-Match`
  304 cache keyed by catalog/content versions, world revision/time, viewer,
  normalized query and pagination. Query params: `search` (alias `q`),
  `category` or `categories` (comma; unknown/empty returns `400
  invalid_request`), `rarity`, `collection`, `wear` (`fn|mw|ft|ww|bs`),
  `edition` (`normal|stattrak|souvenir`), `only_promo` (alias `only_sale`),
  `in_stock`, `min_price_cents`/`max_price_cents` (non-negative, min ≤ max),
  `min_discount_bps`, `sort` (`name_asc` default / alias `name`, `name_desc`,
  `price_asc`, `price_desc`, `discount_desc`; unknown returns `400
  invalid_sort`), `page` (1-based, default 1), `per_page` (default 24, clamped
  1–60). Response flattened with `revision`, `world_time_ms`: `items[]`,
  `total`, `page`, `per_page`, `total_pages`, `facets { categories[],
  rarities[], collections[], wears[], editions[] }` (each facet `{ id, name,
  count }`, counted over all tradable Vault retail SKUs). Each
  `ShopCatalogItem`: `sku`, `base_id`, `name`, `base_name`, `image`,
  `category`, `category_name`, `rarity`, `rarity_name`, `rarity_color`,
  `collection?`, `collection_name?`, `wear?`, `wear_name?`, `edition?`,
  `edition_name?`, `stackable`, `floatless`, `bulk_purchasable`, `kind`,
  `reference_price_cents`, `fvm_cents`,
  `normal_sale_cents`, `sale_cents`, `discount_vs_reference_bps`,
  `promo_savings_cents` (per unit), `promo?` (`PromoView`), `promo_id?`,
  `promo_discount_bps?`, `promo_end_at_ms?`, `promo_ends_in_ms?`,
  `promo_remaining_qty?`, `promo_qty_limit?`, `promo_available_units?`,
  `stock_units`, `purchasable_stock_units`, `effective_available_units`,
  `in_stock`, `delivery_lock_ms`, `tradable` (always `true`). No internal
  cost/basis/bot fields are exposed. Keys, collectibles and souvenir-only stickers
  (and all non-tradables) are absent from `items`, `total`, search and facets.

- `POST /api/exchange/shop/preview` — session cookie; read-only preview. Body
  is `ShopTradeRequest` (`deny_unknown_fields`; unknown fields yield `422
  invalid_request`):
  `{ give_instances: [instanceId...], give_stacks: [{ sku, qty }],
  receive_items: [{ instance_id? | sku?, qty?, expected_unit_price_cents? }],
  expected_give_value_cents?, expected_receive_value_cents?,
  expected_topup_cents? }`.
  Give stacks combine all lines for a SKU (duplicate SKU lines rejected);
  unique instance lines use `give_instances` (qty must be 1). Receive lines
  need exactly one of `instance_id` (authored-float unique house offer; qty
  1/default) or `sku` (stackable or floatless unique SKU; qty default 1,
  positive). Floatless unique SKU receive lines preview with `kind: "bulk"` and
  `instance_id: null`, use the SKU quote (promo included, no premiums), and
  execute deterministically selecting offers with promo consumption, one tape
  print with `qty`, `kind: "bulk"`/`instance_id: null`/`stack_id: null` in
  `receive_lines`, and all new instance ids in `ShopTradeResult.purchased_instances`
  (no `purchased_stacks` entry). Give items must be owned,
  unlocked, non-collateral, non-escrowed and tradable; receive items must be
  currently available house retail offers/stock and tradable. Stack preview
  availability reflects enforceable house stock: concrete house stacks that
  are locked, collateral-pledged or otherwise unavailable at preview time
  reduce the reported `available` count (invalid lines report `out_of_stock`
  and execute returns `shop_trade_conflict` without mutation instead of
  surfacing a late lock/stock error). Preview returns
  **200 OK** flattened with `revision`, `world_time_ms`: `valid`,
  `can_execute`, `all_available`, `sufficient_balance`, `give_lines[]`,
  `receive_lines[]`, `changed_lines[]`, `issues[]`, `give_value_cents`,
  `receive_value_cents`, `promo_savings_cents`, `required_topup_cents`,
  `excess_give_value_cents`, `give_exceeds_receive`, `wallet_vault_cents`,
  `vault_balance_after_cents`, `shortfall_cents`, `give_item_count`,
  `receive_item_count`, and echoed `expected_*` fields.
  - `valid` is true when every receive line is currently available and give
    value does not exceed receive value; `can_execute` additionally requires no
    `changed_lines`, sufficient Vault Balance and positive receive value.
  - `give_lines[]`: `index`, `kind` (`instance|stack`), `instance_id?`, `sku`,
    `display_name?` (additive catalog name), `qty`, `unit_fvm_cents`,
    `unit_value_cents`, `line_value_cents`,
    `promo_purchase`, `promo_guard_cap_cents?` (per-unit A-1 cap for unique
    instances, guarded line total for stacks; present when `promo_purchase`).
  - `receive_lines[]`: `index`, `kind`, `instance_id?`, `sku`, `display_name?`
    (additive catalog name), `qty`, `valid`,
    `reason?` (`out_of_stock|promo_changed|instance_unavailable`), `available`,
    `stock_units`, `normal_unit_price_cents`, `unit_price_cents`,
    `promo_savings_cents`, `line_total_cents`, `promo?` (`PromoView`),
    `promo_id?`, `promo_discount_bps?`, `promo_end_at_ms?`,
    `promo_remaining_qty?`, `promo_qty_limit?`, `promo_available_units?`
    (effective units at the promo price, `min(purchasable stock, remaining)`
    for stacks; `0`/`1` line availability for unique instances). Stale
    unavailable virtual unique offer lines are priced with the deterministic
    virtual offer's instance quote (attribute premium included) in both the
    line and `changed_lines.current_unit_price_cents`, matching Vault detail.
  - `changed_lines[]` reuses `CheckoutChange`: receive line index entries for
    `price_changed` (wrong `expected_unit_price_cents`), `out_of_stock`,
    `promo_changed`, `instance_unavailable`; synthetic entries with `index =
    receive_lines.len()`, `+1`, `+2` and `sku` `"total"`, `"give_value"`,
    `"topup"` for expected total/give-value/top-up changes (`reason`
    `total_changed|give_value_changed|topup_changed`).
  - `issues[]`: `{ code, message, sku?, display_name?, instance_id? }` with codes `out_of_stock`,
    `promo_changed`, `instance_unavailable`, `shop_trade_conflict`,
    `insufficient_shop_value` (give > receive, no payout), `insufficient_funds`.
  - `required_topup_cents = max(0, receive_value_cents - give_value_cents)`;
    if give > receive, preview sets `give_exceeds_receive: true`,
    `excess_give_value_cents > 0`, `can_execute: false` and never credits
    cash/balance. Market Balance is never consulted or spent.
  - Typed errors: `400 invalid_qty` (empty side, duplicate refs/SKU,
    zero/overflow qty, missing/both refs, wrong stack/unique shape, escrowed
    instance), `400 invalid_amount`, `400 item_locked` (`item_id`,
    `unlock_at_ms`, `lock_scope`), `400/404 sku_not_found`, `404 instance_not_found`,
    `409 collateral_locked` (`item_id`), `409 item_not_tradable` (`sku`),
    `409 catching_up`/session errors, `401 unauthorized`.

- `POST /api/exchange/shop/execute` — session cookie **and required
  `X-Idempotency-Key`** header (1–128 visible non-space ASCII; missing/invalid
  returns `400 invalid_request`). Same `ShopTradeRequest` body as preview.
  Scope is `exchange.shop_trade.execute`: same key/profile + identical body
  replays the original status/body/revision without mutation or broadcast;
  same key + different body returns `409 idempotency_key_reused`; failed
  responses are never cached. Execution is atomic on a trial clone: revalidates
  everything against current stock/prices/promos/locks/funds; any failure
  leaves world state unchanged. Errors: `409 shop_trade_conflict` (extras
  `changed_lines`, `new_total_cents` (current receive total),
  `give_value_cents`, `required_topup_cents`) when expected prices/totals
  changed or a receive line/stock/promo/instance is unavailable;
  `409 insufficient_shop_value` (extras `give_value_cents`,
  `receive_value_cents`) when give > receive (no payout); `400
  insufficient_funds` (extras `required_cents`, `available_cents`) when Vault
  Balance cannot cover the top-up (Market Balance never used); `400
  invalid_qty`/`invalid_amount`/`item_locked`; `404 instance_not_found`/
  `sku_not_found`; `409 collateral_locked`/`item_not_tradable`; standard
  session/idempotency/persistence errors. On success returns **200 OK**
  flattened with `revision`, `world_time_ms`: `give_lines[]` (same shape as
  preview), `receive_lines[]` (`index`, `kind`, `instance_id?`, `stack_id?`,
  `sku`, `qty`, `normal_unit_price_cents`, `unit_price_cents`,
  `promo_savings_cents`, `line_total_cents`, `promo_id?`,
  `promo_discount_bps?`, `promo_remaining_qty?`, `promo_qty_limit?`),
  `give_value_cents`, `receive_value_cents`, `promo_savings_cents`,
  `required_topup_cents`, `balance_before_cents`, `balance_after_cents`,
  `ledger_entry_id` (`0` when no top-up), `lock_until_ms`, `tape_entry_ids[]`,
  `purchased_instances[]`, `purchased_stacks[]` (`stack_id`, `sku`, `qty`,
  `unit_price_cents`, `total_cents`), `removed_instances[]`, `removed_stacks[]`
  (`sku`, `qty`, `line_value_cents`, `house_stack_id`), `give_item_count`,
  `receive_item_count`, `message`.
  - **Effects:** debits only `required_topup_cents` from Vault Balance
    (`VaultPurchase` ledger entry, reference `vault_shop_trade`, note
    `VAULT730 shop trade top-up`); given instances/stack quantities leave
    player inventory exactly once and enter the house Retail Book
    (`HOUSE_RETAIL_ACTOR`) inventory and VAULT730 Vault retail stock
    (`source: "vault_buyback"`, `promo_purchase: false`, unlocked, no concrete
    duplicate mint; stack lots split proportionally); received items enter
    player inventory through Vault checkout helpers with source `"vault"`,
    cost basis = actual sale price paid (promo sale price for promo lines),
    `promo_purchase: true` for promo-priced lines, normal Vault Market-scoped purchase lock
    (`lock_kind: purchase`, `lock_until_ms`), auto-file rules, virtual unique
    slot minting/sold-slot tracking and virtual stack sale accounting; promo
    units are consumed atomically with stock; house books record the receive
    sale revenue/cost and in-kind give acquisition so net cash/reserve increases
    only by the top-up; public Global Tape prints (`vault_retail` buy and
    `vault_buyback` sell), provenance entries for unique instances, MIB
    `SupplyChange`/`TapePrint`/`CapitalFlow` (top-up outflow) and bounded
    profile notification/journal/progress/XP/contact-trust hooks are recorded;
    world `revision` bumps and a revision invalidation event broadcasts (not on
    replay).

### OTC desks (`exchange/otc.rs`)

Two trust-gated block desks: `liquidity` (Mara Voss, settles in **Market
Balance**) and `whale` (Viktor Orlov, settles in **Vault Balance**). Desk
quotes are mid ± half-spread (liquidity 50 bps base, whale 75 bps, +10 bps per
unit capped 200 bps), where mid is book mid or FVM. Execution accepts a
negotiated `unit_price_cents` within ±500 bps of the desk quote; on sells the
upper band edge (`max_unit_price_cents`) is additionally capped at the
promo-aware bot max buy price so promo stock cannot bypass the floor via
negotiation. The normal +5% band edge is computed from the uncapped desk quote
and passed through the promo-aware cap once, so active promos cap it at the
promo sale price and post-promo cooling keeps a proportional slice of the
negotiated headroom within the cooling cap. Fee bps is
read from the contact perk chain (`commission_bps`, clamped to configured OTC
range; Mara L3 250 / L4 175 / L5 100, Viktor L4 200 / L5 100, fallback
midpoint 300 at L3). Min ticket = perk `min_volume_cents` (Mara $200, Viktor
$500); max ticket = `min_ticket × 100`; quantity also capped by
`risk_caps.max_order_units`. Desk inventory/cash are finite and
non-tradable SKUs are excluded from desk inventory, quotes and execution
(`409 item_not_tradable`).

- `GET /api/otc/desks` — public/optional viewer list `{ items: OtcDeskInfo[],
  total, revision, world_time_ms }` (`desk`, `name`, `contact`, `actor_id`,
  `wallet`, `perk`, `unlocked`, `trust_level`, `required_trust`,
  `commission_bps`, `min_ticket_cents`, `max_ticket_cents`,
  `desk_balance_cents`).
- `POST /api/otc/quote` — auth body `{ desk, side: "buy"|"sell", sku, qty,
  unit_price_cents? }`; returns `OtcQuote` (`mid_price_cents`,
  `quote_price_cents`, `min/max_unit_price_cents`, `unit_price_cents`,
  `gross_cents`, `fee_bps/cents`, `wallet_balance_cents`, `buy_debit_cents`,
  `sell_credit_cents`, `desk_available_qty`, `profile_available_qty`,
  `executable`, `reason?`, `desk`).
- `POST /api/otc/execute` — auth same body; atomic settlement. Errors:
  `403 contact_locked`/`trust_too_low`, `404 otc_desk_not_found`, `400
  otc_price_out_of_range`, `400 otc_min_ticket`, `409 otc_limit`,
  `409 item_not_tradable` (`sku` extra for keys/collectibles/souvenir-only stickers on
  quotes and execution), `insufficient_funds`/`insufficient_items`. Returns `OtcExecution` (`trade`
  record, `realized_pnl_cents` for sells = `gross − fee − cost basis`,
  balances after, received unique ids).
- `GET /api/otc/history` — auth; own `{ items: OtcTradeRecord[], total,
  revision, world_time_ms }`.

Settlement: profile buy debits `gross + fee` in the desk wallet, credits desk
`gross`, pays fee to house, transfers desk items with 30m lock and basis
`gross + fee` allocated across items. Profile sell transfers items to desk,
credits profile `gross`, debits fee, realized P&L = `gross − fee − basis`.
Each block is exactly one public `venue: "otc"` tape print for `qty` at the
negotiated price (gross = price × qty) and MIB tape/supply/demand signals;
unique instances get OTC pedigree. Desk cash/inventory never go negative.

### Wanted Board (`wanted/`)

- `GET /api/wanted?status=&sku=&base_id=&poster=&for_you=&mine=` — public
  board; `mine=true`/`for_you=true` require a session cookie (`401
  unauthorized` otherwise). **Open** legacy ads whose criteria target
  non-tradable SKUs/bases are excluded from the board, detail, matches and
  my-list (direct reads return `404 wanted_ad_not_found`); terminal
  filled/cancelled/expired ads remain visible as history. Each
  `WantedAdView` flattens `WantedAd`, adds `match_units`, `for_you` and
  additive resolved display names `sku_display_name?`, `base_display_name?`,
  `required_sticker_display_name?` (catalog names for criteria targets)
  (units in the viewer's inventory matching the criteria, respecting
  unlocked/unescrowed/locks). `poster` accepts `profile`, `contact`, `bot` or
  an exact poster id.
- `GET /api/wanted/my` — auth alias with `mine=true`.
- `GET /api/wanted/{id}` — public `{ ad: WantedAdView, revision,
  world_time_ms }`; unknown `404 wanted_ad_not_found`.
- `GET /api/wanted/{id}/matches` — auth; `{ ad_id, matches: [{kind:
  "instance"|"stack", instance_id?, sku, qty}], total_matches, total_units,
  revision, world_time_ms }`.
- `POST /api/wanted` — auth body `WantedAdRequest`: `criteria` (at least
  `sku` or `base_id`; optional `wear`, `edition`, `float_min_micro`,
  `float_max_micro`, `pattern_tier`, `min_stickers`, `required_sticker_sku`,
  `certified_only`, `featured_only`, `crafted_only`), `quantity`,
  `price_per_unit_cents`, `partial_fill`, `duration_ms?` (default 1 game day,
  min 1 tick, max 30 days), `title?` (≤120 chars). Escrows `qty × price` from
  Vault Balance (no fee) and emits `DemandSignal(source="wanted_ad")`. Returns
  `WantedAd` with `id`, `status` (`open|filled|cancelled|expired`),
  `remaining`, `filled_units`, `escrow_remaining_cents`, `fills[]`.
- `POST /api/wanted/{id}/fulfill` — auth body `WantedFulfillRequest`:
  `instance_ids[]`, `stacks[{sku,qty}]`. Atomic validation of criteria,
  ownership, unlocked/unescrowed and partial-fill flag (full remaining required
  unless `partial_fill`). Seller paid from escrow in Vault Balance (no fee);
  buyer receives items with 30m lock and basis = price per unit; unique
  instances get Wanted pedigree. One `venue: "wanted"` tape print per line
  (gross = price × qty). Errors: `wanted_ad_not_found`, `wanted_ad_closed`,
  `wanted_criteria_mismatch`, `invalid_wanted_ad` (e.g. self-fill or
  full-fill-only partial attempt), `item_locked`, `insufficient_items`,
  `item_not_tradable` (non-tradable criteria/items).
- `POST /api/wanted/{id}/cancel` — auth poster only; returns remaining escrow
  to Vault Balance (`cancelled`). Tick expiry does the same (`expired`).

**Engine hook (Task 11):** `World::create_actor_wanted_ad(poster_actor, req,
now)` posts escrowed contact/bot ads from finite venue accounts and
`World::bot_fulfill_wanted_ad(ad_id, actor_id, now)` greedily fulfills from an
actor's matching inventory.

### Quiet Desk (`quiet/`)

Cipher-gated (`ContactId::CipherNowak` + `Quiet Desk` perk, `403
contact_locked`/`trust_too_low`). Every Quiet route requires the session
cookie; any `?profile_id=` other than the active profile returns `403
forbidden`. Foreign deal ids return `404 quiet_deal_not_found`. Quiet
handlers **never broadcast public SSE events** and settlements emit **no
`TapePrint`, no pedigree entry, no public market/FVM/index signal and no
`MIB` settlement signals**; only leaks emit MIB signals after settlement.

Counterparties: five deterministic private books (`qc_1`…`qc_5`, anonymous
labels `Q-A1`…`Q-E5`, archetypes `impatient_fund`, `discreet_collector`,
`stealth_accumulator`, `liquidity_seeker`, `rebalancing_desk`) with finite
Vault accounts and private inventory (non-tradable positions are excluded from
`/api/quiet/counterparties` and all Quiet planning/settlement). Indications are deterministic per
round and expire with `offer_expiry_ms`; asks are profile-buy quotes in
`buy_premium_range_bps`, bids are profile-sell quotes in
`sell_discount_range_bps`. Deal value = `FVM × pct_bps / 10 000`; cut =
`cut_tiers_bps[trust-1] × (give_fvm + receive_fvm)` paid by the profile
initiator from Vault Balance (profile for profile-initiated/countered deals;
the counterparty's finite Vault account for counterparty-initiated offers);
cost basis follows §5.6: given items are sold
at give value (realized P&L = give value − given basis), received cost pool =
`give value + profile_topup + cut − counterparty_topup` allocated by FVM
(negative pool becomes `cash_income_cents`); received items get a 30m lock;
stacks/instances move between profile and private counterparty inventory;
`Vault Balance` is the only cash top-up rail. Daily depth limit per
SKU/counterparty/game day = `max_units_per_sku_per_day[trust-1]`; ticket cap
per SKU = `max(1, estimated_float_units × max_ticket_float_share_bps[trust-1] /
10 000)` (estimated float 500 units stackable / 25 unique). Exceeding returns
`409 quiet_limit`.

- `GET /api/quiet/indications` — auth; active indications `{ items:
  QuietIndication[], total, revision, world_time_ms }` (`id`,
  `counterparty_id`, anonymous `label`, `side: "bid"|"ask"`, `sku`,
  `display_name?` (additive catalog name), `stackable`, `qty_total`,
  `qty_remaining`, `pct_bps`, timestamps). Only
  active indications on tradable SKUs are returned; legacy non-tradable
  indications are ignored and removed on hydration.
- `GET /api/quiet/counterparties` — auth; Cipher-gated private book list for the
  Quiet deal builder `{ items: QuietCounterpartyInventoryView[], total, revision,
  world_time_ms }`. Each row exposes opaque `id`, anonymous `label`, `archetype`,
  finite `capital_cents` and available `items` (`kind`, `instance_id?`, `sku`,
  `display_name?` (additive catalog name), `qty`, `float_micro?`, additive
  `floatless: bool` with `float_micro: null` for
  floatless uniques, `wear?`, `edition?`, `pattern_tier?`, `sticker_count`,
  `fvm_cents`). Own-profile only; `?profile_id=` for another profile returns
  `403 forbidden`.
- `GET /api/quiet/exposure` — auth; `QuietExposureView` (`profile_id`,
  `exposure` 0–100, `cooling_off`, `cooling_off_threshold` 85,
  `resume_threshold` 70, `penalty_bps`, `leak_count`, `last_leak_tier?`).
- `GET /api/quiet/history` — auth; own private ledger newest first
  (`items: QuietLedgerEntry[]`) with deal, counterparty label/archetype,
  items, additive `give_instance_summaries?`/`receive_instance_summaries?`
  rows (`instance_id`, `sku`, `display_name?`, `qty`), FVM/values, cut,
  top-ups, realized P&L, allocated basis, exposure
  before/after, `leaked`, `leak_tier?`, `leaked_at_ms?`. Never returns other
  profiles.
- `GET /api/quiet/deals?status=` — auth; own deals `{ items: QuietDeal[],
  total, revision, world_time_ms }`; open legacy deals containing non-tradable
  items/indications are hidden.
- `GET /api/quiet/deals/{id}` — auth; own deal only (`QuietDeal` includes
  terms, status, additive `give_instance_summaries?`/
  `receive_instance_summaries?` rows (`instance_id`, `sku`, `display_name?`,
  `qty`), `escrow?`, `settlement?`); hidden legacy open non-tradable
  deals return `404 quiet_deal_not_found`.
- `POST /api/quiet/quote` and `POST /api/quiet/preview` — auth. Body is
  either an indication request `{ indication_id, qty, give_instances?,
  give_stacks? }` or a builder `QuietDealRequest`:
  `counterparty_id`, optional `give_instances[]`, `give_stacks[]`,
  `receive_instances[]` (counterparty private instance ids), `receive_stacks[]`,
  `profile_topup_cents`, `counterparty_topup_cents`, `message?`. Builder FVM
  percentages are server-derived from the counterparty archetype (and
  indications from their configured bounded range); client-supplied
  `give_pct_bps`/`receive_pct_bps` fields are not part of the request contract
  and are ignored. `QuietQuotePreview`/`QuietDeal` expose the effective
  read-only `give_pct_bps`/`receive_pct_bps`. Returns `QuietQuotePreview` with
  FVM/value legs, `cut_bps/cents`, top-ups, required Vault, balances,
  `cost_basis_pool_cents`, `decision` (`accept|counter|decline`),
  `counter_profile_topup_cents?`, `exposure_before/after`,
  `leak_chance_bps`, `cooling_off`, `penalty_bps`, depth/ticket limits,
  `expires_at_ms`, `reason?`. Cooling-off returns `409 quiet_cooling_off`
  with `exposure` and `resume_below`. Quiet books and the first deterministic
  indication round are seeded at world initialization (and hydrated for legacy
  snapshots), so previews work on a fresh world without calling any GET first.
  All Quiet GET endpoints (and quote/preview POSTs) are read-only: they never
  mutate world state or bump `revision`; expired indication rounds are
  regenerated deterministically inside the mutating tick hook.
- `POST /api/quiet/execute` — auth; same polymorphic body: indication body
  executes a firm private indication immediately; builder body creates an
  offer (escrows profile items/cash, auto-accepts and settles, counters, or
  declines). Returns `QuietDeal`; persisted without public SSE.
- `POST /api/quiet/offers` — auth body `QuietDealRequest`; explicit builder
  create endpoint (equivalent to builder `/execute`).
- `POST /api/quiet/deals/{id}/accept` — auth; accepts a countered or
  counterparty-initiated offer (escrows at acceptance if needed) and settles.
  Countered acceptance revalidates cooling-off, expiry, escrow and daily
  depth/ticket limits via `check_limits` before settling.
- `POST /api/quiet/deals/{id}/decline` — auth body `{ "reason"?: string }`;
  releases escrow and marks `declined`.
- `POST /api/quiet/deals/{id}/cancel` — auth; withdraws profile-initiated
  open/countered offer, releasing escrow (`cancelled`).
- `POST /api/quiet/deals/{id}/counter` — auth body `QuietDealRequest`;
  validates and creates the replacement transactionally before committing:
  an invalid replacement leaves the old deal and its escrow untouched.
- Operator aggregate audit: `GET /api/operator/quiet/summary` (Bearer
  `OPERATOR_KEY`) returns totals only (`total_trades`, `total_cut_cents`,
  `total_fvm_cents`, `leak_count`, exposure/cooling counters) — no per-profile
  trade details.

**Exposure/leak contract:** exposure increment = `(base_increment +
counterparty_risk_increment + archetype risk + size_points capped 20) ×
(1 − trust_reduction)`, where `size_points = total_fvm / 10 000` capped 20;
clamped to 0–100. `>= cooling_off_threshold` sets `cooling_off` and blocks new
deals until decay brings exposure below `resume_threshold` (tick applies
`decay_per_game_day` plus trust bonus +1 at L2–L3 / +2 at L4–L5 per game day).
Leak chance bps = `(base_chance_bps + max(0, exposure − 50) ×
chance_per_exposure_point_bps) × (1 − trust_chance_reduction_bps[trust-1])`,
drawn deterministically from `StreamRng::derive(seed, "quiet_leak",
deal_serial)`. Tiers: `rumor` (<35 exposure), `whale_watch` (35–69),
`expose` (≥70). A leak appends a `QuietLeak` record (headline/body built from
actual trade data; profile named only for `expose`; lower tiers keep
`profile_id: null`) and emits MIB `LeakSignal`, `RumorSignal`,
`AttentionSignal` and `ExternalFlow{sku, delta_bps = (pct − 10000)/4 clamped
±500}` (consumed by the next market tick as partial reference drift), adds a
`penalty_bps` margin penalty to the profile (terms worsen, decays 100 bps/day)
and never creates a tape print. **Task 9 newsroom rendering is pending (R9):**
the `QuietLeak` records + `LeakSignal`/`RumorSignal` hooks are stored/emitted
now, but no public newsroom article endpoint/object is produced yet; Task 9
will render them. Tick leaks select only the latest **un-leaked** private
ledger entry and mark that entry `leaked=true`, `leak_tier`, `leaked_at_ms`,
so the same entry can never leak twice.

### Lot House (`lots/`)

One unified `Lot` (`id`, `kind: bundle_buy_now|collector_auction|liquidation`,
`status: live|settled|unsold|cancelled`, `owner_id`, `owner_profile_id?`,
title/description, escrowed `items`, prices, `current_price_cents`,
`min_increment_cents`, highest bid fields, `end_at_ms`, `extensions`, `bids[]`
with status `active|outbid|won|refunded`, watchers, listing fee, `source`,
`reason?`, `settlement?`, `closed_at_ms?`). Every item is escrowed in exactly
one lot; cancel/unsold returns instances/stack lots with preserved basis. All
settlement uses Vault Balance. Bundle commission 3%, auction/liquidation
seller commission 5%, auction listing fee $2 non-refundable. Non-tradable
contents (keys, collectibles and souvenir-only stickers) are rejected on creation/bids/buy-now
with `409 item_not_tradable`; live legacy lots containing them are hidden from
reads (`404 lot_not_found` on detail) and cancelled/refunded on hydration.

- `GET /api/lots?kind=&status=&owner=&watching=&search=` — public; optional
  viewer cookie adds `watching`. Live lots containing non-tradable items are
  excluded from lists/detail/my/bids/watched (direct detail returns `404
  lot_not_found`); terminal lot history remains visible. `LotView` includes `preview_locked`,
  `can_preview`, `preview_requires_trust?`, `bid_requires_trust?`, item views
  (empty when locked), `min_next_bid_cents?`, watcher count, bids (detail
  only). For locked liquidation lots `search` only matches public
  title/description (never hidden item SKUs), and `settlement` (including
  `allocations`) is omitted/null in every view until the viewer has Elias
  preview access.
- `GET /api/lots/{id}` — public; `RevisionEnvelope<LotView>` including bid
  history. Liquidation content preview requires Elias `Lot Previews` L2;
  bundles/auctions are always public.
- `POST /api/lots/preview` — auth body `CreateBundleRequest`; returns
  `BundlePreview` (`fvm_total_cents`, `suggested_price_cents` at config
  discount midpoint, `item_count`, `unit_count`, `duration_ms`,
  `price_warning?`).
- `POST /api/lots/bundles` — auth body `{ instances[], stacks[{sku,qty}],
  price_cents, duration_days (1–14), title?, description? }`; escrows mixed
  items, no listing fee, live duration = days. Max 20 live lots per profile
  (`409 lot_limit`). Returns `LotView`.
- `POST /api/lots/auctions` — auth, Iris L3 or Mira L4 consignment gate;
  body `{ title, description, instances[], stacks[], start_price_cents,
  reserve_price_cents?, buy_now_cents?, duration_ms }` with one of 6h/24h/3d/7d
  game time, ≤10 positions, plain text (no HTML, title ≤80/description ≤400).
  Debits $2 listing fee from Vault Balance (non-refundable) and escrows items
  transactionally (fee + escrow commit together or roll back together).
- `POST /api/lots/{id}/bids` — auth body `{ amount_cents }`; auction or
  liquidation only. Bid must be ≥ start price (first) or ≥ current +
  `max(50¢, 2%)`. Full amount escrowed from Vault Balance; outbid bidder is
  auto-refunded; owner/seller self-bid returns `400 lot_self_bid`; low bid
  returns `400 lot_bid_too_low` with `minimum_cents`; bids in the final 5
  game minutes extend `end_at_ms` by 5 minutes up to 6 times. Liquidation lots
  also require Elias trust (small lots ≤3 positions: `Lot Previews` L2; larger:
  `Liquidation Auctions` L3). Returns updated `LotView`.
- `POST /api/lots/{id}/buy-now` — auth; buys a bundle at its price or an
  auction/liquidation with `buy_now_cents`; refunds any standing leader and
  settles immediately (`settled`) in one transaction (a settlement failure
  rolls back the leader refund and all payments/transfers); self-buy returns
  `lot_self_bid`.
- `POST /api/lots/{id}/cancel` — auth seller; bundles anytime, auctions only
  with no bids (`409 lot_has_bids`); returns escrowed items, keeps listing
  fee, no prints.
- `POST /api/lots/{id}/watch` — auth body `{ "watching": bool }` (default
  true); returns `LotView` with updated `watching`/`watcher_count`.
- `GET /api/lots/my` — auth; `{ lots, bids, watching, total_lots, total_bids,
  total_watching, revision, world_time_ms }` (my lots, my bid history rows,
  lots I watch).
- `POST /api/operator/lots/{id}/cancel` — operator Bearer auth body
  `{ "reason"?: string }`; service-mode cancel refunds standing bids, returns
  items, keeps listing fee and records audit reason.

**Settlement:** buyer payment (direct debit for bundle/buy-now; winner
escrow consumes the bid escrow at auction expiry). Seller receives hammer −
commission (`bundle_commission_bps` 300 or `auction_seller_commission_bps`
500). The lot price is allocated across positions proportionally to FVM
(`allocate_proportional`, largest-remainder so allocations sum exactly to the
hammer). Each unique instance enters buyer inventory with basis = allocated
price, a 30m Market-scoped purchase lock and public `Lot` pedigree at the venue
(`bundle|auction|liquidation`); stack lines mint with allocated total basis
and 30m lock. **Liquidation acquisitions** are the deliberate exception: they
write `LockScope::Both` purchase locks so a below-market liquidation hammer
cannot be instantly resold to Vault buyback/Exchange/Market until the lock
expires. **Prints:** exactly one tape print per lot position with the
venue `bundle|auction|liquidation`, qty = position units, gross = allocated
price, `related_ids=[lot_id]`; prints sum to the hammer/bundle price. Unsold,
expired or cancelled lots emit no prints. Reserve not met / no bids on expiry
refunds the leader and returns items (`unsold`); bundle expiry returns items
(`unsold`).

**Engine hooks (Task 11):** `World::create_liquidation_lot(owner_actor,
CreateLiquidationRequest, now)` creates a `LIQUIDATION` lot from failed-firm
inventory (no listing fee; same duration/reserve/buy-now rules; prints use
`liquidation`); `World::operator_cancel_lot(lot_id, reason, now)`.

### Tick hook contract (Task 7 → Task 11)

`World::on_venues_tick(tick_end_ms)` is pure, deterministic and idempotent per
tick index (guards stored in `exchange/wanted/quiet/lots` state).
`engine::sim::advance_ticks` calls it once per crossed tick boundary before
`on_vault_tick`, `on_market_tick` and `on_progression_tick`
(`world.world_time_ms` is already at the end of the batch; expiry checks use
`max(world_time_ms, tick_end_ms)`). Task 11 must keep that fixed order or call
the same hook sequence:

1. **Exchange:** expire open offers past `expires_at_ms`; recap Trade Desk
   cash from House Treasury reserve (internal transfer only when above
   `min_operating_cents`, never below floor); at the midday tick
   (`tick_index % 288 == 144`) run the bounded autonomous incoming partner
   offer hook (one per profile/day, max 8/tick, notifies recipients).
2. **Wanted:** expire open ads past `expires_at_ms`, refund remaining escrow
   (profile escrow or finite actor account).
3. **Quiet:** expire open deals and release escrow; deterministically
   regenerate the indication round when none is active; daily exposure decay +
   cooling-off recovery; on game-day boundaries high-exposure profiles get a
   deterministic tick leak check using their latest **un-leaked** private trade
   data, marking that ledger entry leaked (`leaked=true`, `leak_tier`,
   `leaked_at_ms`) so it can never leak again (`LeakSignal`/attention/
   `ExternalFlow` drift signals are buffered for the following market tick).
4. **Lots:** expire bundle lots (return items, `unsold`); settle auctions and
   liquidation lots at/after `end_at_ms` (winner if reserve met: consume bid
   escrow, pay seller −5%, transfer items, print per position; otherwise
   refund leader, return items, `unsold`). Anti-snipe end-time extensions
   happen synchronously on bid placement (max 6).

Task 11 bot/event hooks: `World::create_incoming_exchange_offer(profile,
ExchangeOfferRequest, now)` (also invoked autonomously from the venues tick),
`World::create_incoming_quiet_offer(profile,
QuietDealRequest, now)`, `World::create_actor_wanted_ad(...)`,
`World::bot_fulfill_wanted_ad(ad_id, actor_id, now)`,
`World::create_liquidation_lot(...)`; Quiet deterministic quote generation and
counterparty evaluation are engine-owned (`quiet_indications`,
`quiet_counterparty_holdings`, preview/create/accept APIs).

### Task 7 error codes

`partner_not_found`, `offer_not_found`, `offer_not_pending`, `invalid_offer`,
`wanted_ad_not_found`, `wanted_ad_closed`, `wanted_no_match`,
`wanted_criteria_mismatch`, `invalid_wanted_ad`, `otc_desk_not_found`,
`otc_price_out_of_range`, `otc_min_ticket`, `otc_limit`,
`quiet_deal_not_found`, `quiet_deal_not_pending`, `quiet_cooling_off`
(extra `exposure`, `resume_below`), `quiet_limit`, `invalid_quiet_deal`,
`lot_not_found`, `lot_not_open`, `lot_bid_too_low` (extra `minimum_cents`),
`lot_self_bid`, `lot_has_bids`, `lot_limit` (extra `max`), `invalid_lot`, plus
the existing `contact_locked`/`trust_too_low`, `insufficient_funds`,
`insufficient_items`, `item_locked`, `invalid_qty`, `invalid_price`,
`sku_not_found`, `instance_not_found`, `unauthorized` and `forbidden`.

## Progression: contacts, quests, paths, journal and Armory (Task 8)

All progression mutations require the active session cookie (`vault_session`)
and return a `RevisionEnvelope` (at least `revision` and `world_time_ms` plus
the result fields). Reads are pure: GET endpoints never mutate world state or
bump `revision`. Contacts/paths/armory reads accept an optional session cookie;
`GET /api/quests` and `GET /api/journal` return `401 unauthorized` without a
valid active-session cookie (they are profile-specific). The armory catalog,
rotation calendar and contacts directory remain readable anonymously with
profile progress fields empty/default.

### Contacts (`routes/contacts.rs`)

- `GET /api/contacts?unlocked=true&path=architect&service=exchange_partner` —
  returns `{ items, total, revision, world_time_ms }`. Each item is a
  `ContactView`:

  ```json
  {
    "id": "mara_voss", "name": "Mara Voss", "nickname": "The Ledger",
    "role": "…", "firm": "…", "bio": "…",
    "avatar": { "initials": "MV", "color": "#2e5d8f", "accent": "#7fb2e5" },
    "services": ["liquidity_desk", "exchange_partner"],
    "voice": { "tone": "measured", "greeting": "…" },
    "patron_of": ["architect"], "ally_of": [],
    "protected": true, "unlocked": true, "level": 1, "xp": 0,
    "next_level_xp": 1000,
    "trust_thresholds": [ { "level": 1, "xp_required": 0 }, … ],
    "perks": [
      { "level": 1, "id": "fair_value_gauge", "name": "Fair Value Gauge",
        "description": "…", "feature_tags": ["valuation"],
        "params": { "band_bps": 200 }, "unlocked": true }
    ],
    "active_features": ["valuation"],
    "messages_count": 1, "unread_count": 1
  }
  ```

  Trust thresholds are difficulty-scaled by
  `trust_threshold_multiplier_micro`; without a cookie all contacts report
  `unlocked=false`, `level=0`. Every contact is `protected: true` and never
  liquidated. Unlock conditions come from `contacts.json` (`any_of` over
  `profile_start`, `campaign_chapter`, net worth, realized profit, vault
  purchases, trade-ups, wanted fulfils, witnessed events/articles, exchange
  volume, float share, completed passes, 4× craft, capsule opens, bankruptcy
  waves).
- `GET /api/contacts/{id}` — `ContactDetailView`: all fields of `ContactView`
  plus `messages` (inbox messages `{ id, at_ms, world_time_ms, subject, body,
  read }`) and `effective_perks` (the unlocked perks of that contact with
  flattened `{ contact, contact_name, perk_id, name, description, level,
  feature_tags, params }`). Unknown id → `404 contact_not_found`.
- `POST /api/contacts/{id}/messages/{message_id}/read` — auth; marks one inbox
  message read (idempotent). Returns `{ revision, world_time_ms, contact_id,
  message_id, marked, contact }`.

Engine helpers: `engine::progression::contacts` (unlock evaluation, trust XP,
level deltas, `push_contact_message`, `contact_is_protected`,
`protected_contact_ids`) and `engine::progression::perks` (`effective_perks`,
`has_contact_feature`, `contact_feature_param`, `best_feature_param`,
`buyback_boost_bps`, `intake_priority_bonus_bps`, `quiet_cut_bps`,
`rotation_preview_lead_days`, `promo_preview_minutes`). Existing hooks wired to
the resolver: Mina's Intake Priority quota bonus (+25% L2 / +50% L4) and
Buyback Boost (L3–L5, always capped by the hard `buyback ≤ sale × (1 − 300
bps)` guard), Cipher's Quiet Desk cut tiers via the `quiet_desk` perk
`cut_bps`, Iris certification (`Collector Circle` L3), Iris/Mira consignment
lot gates, Elias liquidation lot gates, and OTC desk commission/minimum
parameters. Informational perks (Snipe Deal Feed, Nadia trend/hype, Theo
rumor/calendar, Hana armory EV/preview, Mira craft studio, etc.) are exposed
through the resolver for Task 9/11/15 consumers and never alter container or
trade-up probabilities.

### Quests, paths and journal (`routes/quests.rs`)

Lifecycle states: `available`, `active`, `choice_required`, `completed`,
`claimed`, `expired`, `declined`. Auto-active families (campaign current
chapter, contact questlines, weekly missions) activate automatically; board
families (daily contracts, path jobs, Armory challenges, Legacy contracts)
must be accepted. Daily contracts have a limit of 3 active slots and path jobs
3 active slots; the tracker pins at most 5 quests. Reset groups expire
unclaimed completed missions at cycle boundaries: daily at game-day start,
weekly/jobs at week start, Armory challenges at each 4-week rotation (re-armed
for the new rotation). Legacy contracts unlock after any path chapter-16
capstone is claimed; event-accumulated Legacy contracts stay repeatable, while
live-state Legacy contracts (net worth, float share, owned items, league join)
are one-time (`repeatable: false`) so they cannot be re-claimed without new
progress. Path declaration/switching is free, unlocks
once campaign chapter 8 is reached, filters path chapters/jobs and never
resets trust/quests/flags/contacts.

`QuestView` fields: `id, category, path, title, description, giver, chapter,
act, status, visibility, reset_group, period_key, accepted_at_ms,
completed_at_ms, claimed_at_ms, expires_at_ms, chosen_choice, objectives[],
optional_objectives[], choices[], rewards[] (loot rewards include additive
`loot.loot_name?` resolved from the catalog), prerequisites, time_limit_ms,
repeatable, precomplete_on_activate, requires_active_path, contact_questline,
milestone, journal, tags[], tracked, optional_done, in_current_pool`.
Each objective row is `{ kind, target_count, current_count,
target_value_cents, current_value_cents, completed, description?, filters? }`.
All 29 objective kinds are evaluated: `trade_count`, `trade_volume`,
`realized_profit`, `vault_buyback`, `vault_purchase`, `open_containers`,
`trade_up`, `apply_sticker`, `quiet_trade`, `lot_buy`, `auction_win`,
`wanted_fulfill`, `wanted_post`, `exchange_trade`, `armory_pass`,
`armory_redeem`, `armory_credits`, `prediction_trade`, `credit_repay`,
`place_locker`, `net_worth`, `hold_float_percent`, `contact_trust`,
`league_join`, `place_orders`, `read_article`, `witness_event`,
`complete_quests`, `acquire_item`. Event-driven objectives advance from the
state-changing engine operations below; live objectives evaluate current net
worth, estimated float share, owned items/float/sticker filters, contact trust
and league membership. Difficulty scaling multiplies `count` and
`min_value_cents` via `difficulty_scale_micro`; cash rewards multiply by
`quest_cash_reward_multiplier_micro` (half-up) and are recorded as external
inflows (`LedgerKind::QuestCashReward`). Claims mint loot deterministically
with a Market-scoped reward lock (6h × multiplier) and cost basis = FVM at receipt; generic loot pools are filtered to unit value 10..=500¢ (including maximum unique float/pattern premium for non-stackable candidates) with validated expected total ≤ 500¢ and worst-case `quantity × max unit` ≤ 1,000¢, re-checked at mint time (explicit `sku` loot stays fixed); XP grants
also progress active Armory passes. Quest claim and choice mutations are
atomic transactional clones (failed reward/effect application leaves world
state unchanged, and retries cannot duplicate rewards).

Objective filter semantics:
- `event_kinds[]` on `witness_event` objectives matches the witnessed
  `event_kind`; on other objectives it matches the active world event kinds
  snapshot captured on each `ProgressEvent` at action time (empty when no
  world event is active). Task 9 drives the snapshot through
  `World::set_active_event_kinds`, `activate_event_kind`,
  `deactivate_event_kind`, `clear_active_event_kinds` and
  `active_event_kinds`.
- `source` matches the event `source` or any item origin in `ProgressEvent::
  sources`; `realized_profit` evaluates the preserved provenance origin of the
  sold items (not just the last venue/transfer label). Item provenance is
  stored as `ItemInstance::origin_source` / `ItemStack::origin_source` and
  preserved across Market/Vault/Quiet/Exchange/Lots/OTC/Wanted transfers;
  Armory redemptions mint origin `armory`, liquidation lot settlements mark
  origin `liquidation`, and legacy snapshots fall back to `source`.
- `apply_sticker` matching `min_sticker_count` increments by the applied
  sticker quantity (never by the item's cumulative sticker count).

- `GET /api/quests?group=campaign|contact|weekly|daily|job|armory|legacy&status=active,completed&giver=&path=&chapter=&tracked=true`
  — auth; returns `{ items, total, groups: { category: [QuestView] },
  tracked[], profile_xp (lifetime quest/contract XP earned), active_limits: {
  daily_active, daily_max, jobs_active, jobs_max }, campaign, active_path,
  revision, world_time_ms }`.
- `GET /api/quests/{id}` — auth; `RevisionEnvelope<QuestView>`; unknown id
  `404 quest_not_found`.
- `POST /api/quests/{id}/accept` — auth; accepts a board quest; aliases
  `POST /api/contracts/{id}/accept` and `POST /api/jobs/{id}/accept`. Errors:
  `409 quest_not_available`, `403 prerequisites_not_met`,
  `409 daily_contract_limit` (`max`), `409 job_limit` (`max`).
- `POST /api/quests/{id}/claim` — auth; manual claim of a `completed` quest;
  returns `{ revision, world_time_ms, quest: QuestView, rewards: {
  cash[{wallet,base_cents,amount_cents}], xp, trust[{contact,amount,old_level,
  new_level}], armory_credits, titles[], unlocked_contacts[],
  loot[{sku,qty,instance_id?,stack_id?,cost_basis_cents,unlock_at_ms}] } }`.
  Errors: `409 choice_required`, `409 quest_not_completed`,
  `409 quest_not_available`.
- `POST /api/quests/{id}/choose` (alias `/choice`) — auth body `{ "choice":
  "<choice_id>" }` (alias `choice_id`); applies trust level deltas (clamped
  1–5, never locks contacts/mechanics), sets flags, grants any reward variant
  and appends the choice journal text to `The Vault Files`; transitions
  `choice_required` → `completed`. Errors: `400 invalid_choice`,
  `409 quest_not_available`.
- `POST /api/quests/{id}/decline` — auth; declines a board offer for the
  current cycle (shown as `declined` until reset).
- `POST /api/quests/{id}/track` — auth body `{ "tracked": bool }` (default
  true); returns `{ revision, world_time_ms, quest_id, tracked[] }`; max 5
  (`409 tracker_full` with `max`).
- `GET /api/paths` — optional cookie; `{ items: PathView[], total,
  active_path?, campaign: CampaignProgress, revision, world_time_ms }`.
  `PathView` includes `id, name, description, fantasy, title_reward,
  patrons[], allies[], capstone_quest, active, capstone_completed, unlockable`.
- `POST /api/paths/declare` — auth body `{ "path": "architect" }` (alias
  `path_id`); declares/switches the active path, returns `PathView`. Before
  chapter 8 → `403 path_locked` (`chapter: 8`); unknown path → `400
  invalid_path`.
- `GET /api/journal` — auth; `RevisionEnvelope<JournalView>` with `campaign`
  (`current_chapter`, `current_act`, `completed_chapters[]`,
  `paths_unlocked`, `legacy_unlocked`), `active_path`, `paths[]`, `flags[{id,
  description, set}]`, `story[]` (newest first: `{ id, at_ms, world_time_ms,
  kind, quest_id?, choice_id?, flag?, title_id?, text }`), `titles[]`,
  `legacy_unlocked`.

Progress event sources wired in Task 8: Market fills (trade count/volume,
realized P&L for seller, Market armory XP), VAULT730 checkout/buyback (purchase,
buyback, trade count/volume, realized P&L, Mina service trust),
container opening (open count, container kind/capsule, armory XP), trade-up
(including knife/glove milestone), sticker craft (sticker count, 4× craft),
Quiet Desk settlements (private—stays out of public tape/MIB; count, volume,
leak flag, realized P&L, trade XP + Cipher service trust), Exchange
settlements (contact/desk filter, volume, realized P&L), OTC block trades
(count, volume with venue `otc`, realized P&L for sells, trade XP and contact
service trust), Wanted post/fulfill (poster contact, volume, realized P&L),
Lot House purchases/auction wins (bundle/auction/liquidation source), resting
Market orders (`place_orders`), locker moves (`place_locker`), Armory
pass/credit/redemption events, and quest completion chains
(`complete_quests`). Public hooks for later tasks: `World::record_article_read
(profile, channel, is_rumor)`, `World::record_event_witness(profile, event_
kind)`, `World::set_active_event_kinds/activate_event_kind/
deactivate_event_kind/clear_active_event_kinds` (world event window snapshot),
`World::record_prediction_trade(profile, qty)`,
`World::record_credit_repay(profile, qty)`, `World::record_league_join(
profile)`, `World::award_title(profile, title_id, now)`. Titles/achievements
are evaluated from milestones (`title_first_flip`, `title_ten_into_one`,
`title_knife_night`, `title_cornered`, `title_sticker_artisan`,
`title_quiet_hand`, `title_ghost_protocol` at ≥$1,000 quiet volume with zero
leaks, `title_liquidator`, `title_armory_regular`, `title_vault_files_solved`,
`title_vault_legend` at $10,000 net worth, `title_corner_king`) and grant a
notification, journal/story entry and reputation/attention MIB signals for the
Task 9 Gazette hook.

### Armory (`routes/armory.rs`)

Rules: pass price $9.99 from Vault Balance (ledger `armory_pass`, house
treasury reserve/fee sink), max 5 concurrent active passes, 40 credits/pass at
1 credit per 100 XP (`xp_credit_progress` 0–4000 XP), XP only after activation,
all active passes advance in parallel on every XP grant, 40th credit
auto-retires the pass and frees a slot, credits/passes never expire, credits
spent are non-refundable. XP grants are capped per game day per event type by
`config.armory.xp_event_caps_per_day` (`trade` 1000, `quest` 5000, `contract`
3000, `opening` 1000, `trade_up` 1000, `craft` 1000); quest XP maps
`daily`/`job`/`legacy` categories (or `reset_group: daily`) to `contract` and
all other categories to `quest`. Profiles and non-profile bot/venue actors
follow the same pass, XP, credit and redemption rules: actor state lives in
`ProgressionState::actor_armory`, the actor's Vault Balance funds passes via
its venue account, and bot redemptions additionally respect
`config.armory.bot_redemption_limit_per_offer` (10) and
`config.armory.bot_redemption_limit_per_rotation` (40 units). Engine hooks
for Task 11 bots: `World::armory_state_for`, `armory_credits_for`,
`armory_state_snapshot`, `ensure_armory_state_mut`, `armory::buy_armory_pass`,
`armory::earn_profile_xp` / `earn_armory_xp`,
`armory::grant_armory_credits`, `armory::redeem_armory_offer` and the
`armory_*_view(actor_id)` queries all accept profiles or bot actor ids; a
profile whose progression entry is missing auto-initializes on first Armory
action. Rotations last
`config.armory.rotation_weeks` (4 weeks/28 game days); offers are generated
deterministically from the catalog for each rotation (12 themed offers, ids
`armory_<rotation>_<idx>`). Offer pricing is live/reference-FVM based:
eligible retail-sellable SKUs must have live FVM in
`offer_min_fvm_cents..=offer_max_fvm_cents` ($1–$8); cost credits =
`clamp(ceil(FVM / offer_target_value_per_credit_cents), credit min, credit max)`
(target $0.20/credit, configured cost range 5–40); per-profile limits 5–20
are clamped so `FVM × profile_limit ≤
offer_max_profile_redeemable_fvm_cents` ($100); total gross offer EV per pass
stays below `offer_max_ev_bps_per_pass` (9000 bps = 90% of pass price) and
current-rotation membership/costs are cached and refreshed at init, PriceBook
apply, rotation rollover and hydration.
Redemptions mint reward-locked items (6h × trade-lock multiplier, FVM-at-
receipt cost basis), emit public supply/demand/attention MIB signals for the
actual minted quantity and update `armory_redeem` progress; old-rotation
offers return `410 armory_offer_expired`. The Armory redemption supply signal
is consumed by the live meta/valuation hooks on subsequent ticks: positive
`SupplyChange` lowers the minted SKU's category/collection/family/weapon
popularity (2x standard armory-weighted per-unit/cap bounds), feeding the
smoothed demand score and Vault target, while the market tick applies bounded
downward reference/FVM pressure via `valuation::apply_shock` (2x standard
armory-weighted bound on the minted SKU and standard supply pressure across
the offer's category/collection theme peers). Routine positive supply signals
(such as `container_open` and `vault_buyback`) are aggregated per meta key and
capped at 20 bps of downward popularity per tick so high-agent populations
cannot pin theme popularity at the floor; armory and `boom_supply_wave` event
supply keep their weighted per-signal bounds. Both profile and bot
redemptions follow the same path; effects are deterministic and clamped by
the meta popularity bounds, `reference.shock_max_bps`, and per-tick FVM move
limits.

- `GET /api/armory` — optional cookie; `RevisionEnvelope<ArmoryStatusView>`:
  `rotation`, `passes`, `credits`, `xp_event_caps_per_day`, `preview_lead_days`
  (Hana perk), `offers[]`, `offer_count`.
- `GET /api/armory/rotation` — public `ArmoryRotationView` (`rotation_index,
  theme, started_at_ms, ends_at_ms, rotation_weeks, remaining_ms`).
- `GET /api/armory/offers` — optional cookie; `{ items: ArmoryOfferView[],
  total, rotation, revision, world_time_ms }`; each offer includes
  `estimated_fvm_cents`, `redeemed`, `remaining_limit`, `affordable`,
  `can_redeem`, `value_limit_reached`. Redemption caps (per-offer `$8`,
  per-credit `$0.20`, 90% per-pass EV multiple, `$100` per-profile redeemable)
  are enforced against current live/reference FVM at redemption; normal upward
  FVM drift can make a tight-cap offer non-redeemable (`can_redeem: false`,
  `value_limit_reached: true`) until FVM returns or the rotation refreshes,
  intentionally without weakening the EV cap.
- `GET /api/armory/passes` — optional cookie; `{ passes: { max_active_passes,
  active_count, free_slots, pass_price_cents, credits_per_pass,
  xp_per_credit, xp_target, passes[] }, credits, revision, world_time_ms }`.
- `GET /api/armory/challenges` — optional cookie; current rotation’s Armory
  challenge `QuestView`s (`items`, `total`, `rotation`, `revision,
  world_time_ms`) — 6 deterministic challenges per rotation.
- `GET /api/armory/history` — optional cookie; `RevisionEnvelope<ArmoryHistoryView>`
  with `credits`, lifetime earned/spent/redemptions, `redemptions[]` newest
  first and rotation history.
- `POST /api/armory/passes` — auth, no body required (`{}`); buys and activates
  one pass. Returns `{ revision, world_time_ms, pass, passes:
  ArmoryPassesView, credits }`. Errors: `409 armory_pass_limit` (`max`),
  `400 insufficient_funds`.
- `POST /api/armory/offers/{id}/redeem` — auth; validates current rotation,
  per-profile limit and credits, then mints the reward. Returns
  `{ revision, world_time_ms, offer, redemption, credits_after,
  cost_basis_cents }`. Errors: `404 armory_offer_not_found`,
  `410 armory_offer_expired`, `409 armory_insufficient_credits` (`required`,
  `available`), `409 armory_redeem_limit` (`offer`, `max`; bot rotation
  quota reports `offer: "rotation:<idx>"`), `409 armory_offer_value_limit`
  (`offer`, `fvm_cents`, `max_fvm_cents`).

### Progression tick hook contract (Task 8 → Task 11)

`World::on_progression_tick(tick_end_ms)` is pure and idempotent per tick
index (`ProgressionState::last_tick_index`). `engine::sim::advance_ticks` now
runs the fixed order: `on_venues_tick` → `on_vault_tick` → `on_market_tick` →
`on_world_events_tick` → `on_progression_tick` (progression always last; Task 9
inserted its hook between the Market MIB collector and progression). On cycle boundaries it expires unclaimed/active quests
for the changed reset group (recording `expired` history + notifications),
re-arms the next cycle’s deterministic selections, rolls the Armory rotation
(history, attention signals, witness events) and refreshes auto-active quests,
live objectives, contact unlocks and milestone achievements for all
non-retired profiles. Task 11 must keep this hook in the fixed order (after
the Market MIB collector) and may call the same boundary hooks directly during
catch-up. Task 9 should call `record_event_witness` when world/flash/macro
events are active and `record_article_read` when newsroom/Gazette articles are
opened; Task 10 calls `record_prediction_trade` and `record_credit_repay`;
Task 9 calls `record_league_join` and `award_title` for league/award titles.
Task 11 contact recapitalization must treat all 12 contacts as protected
(`contact_is_protected` always true) and never liquidate them.

### Task 8 error codes

`contact_not_found`, `quest_not_found`, `quest_not_available`,
`prerequisites_not_met`, `choice_required`, `invalid_choice`,
`quest_not_completed`, `daily_contract_limit` (extra `max`), `job_limit`
(extra `max`), `tracker_full` (extra `max`), `path_locked` (extra `chapter`),
`invalid_path`, `armory_offer_not_found`, `armory_offer_expired`,
`armory_insufficient_credits` (extra `required`, `available`),
`armory_offer_value_limit` (extra `offer`, `fvm_cents`, `max_fvm_cents`),
`armory_redeem_limit` (extra `offer`, `max`), `armory_pass_limit` (extra
`max`), plus existing `contact_locked`, `trust_too_low`,
`insufficient_funds`, `unauthorized`.


## World systems: events, macro, newsroom, Gazette, rivals, analyst and leagues (Task 9)

Task 9 wires the living world layer into `crates/engine/src/world_events/` and
adds thin transport routes in `crates/server/src/routes/{calendar,news,rivals,analyst,league}.rs`.
All state is pure deterministic engine state stored in `World::world_events`
(content, calendar, event instances, macro modifiers, rumors, articles, wires,
Gazette archive, cursors, obituaries, firm reports, bot triggers) and
`World::leagues` (content, rivals/challenges/inbox, analyst consensus/sentiment,
league memberships/weeks/seasons/trophies/bot hooks). All mutations return
`revision` and `world_time_ms`; public reads never require a cookie and never
mutate state.

### Tick hook ordering contract (Task 9 → Task 11)

`engine::sim::advance_ticks` runs the fixed order:
`on_venues_tick` → `on_vault_tick` → `on_market_tick` →
`on_world_events_tick` → `on_progression_tick` (**progression always LAST**).
Task 11 must preserve that order: the world-events hook runs after the Market
MIB collector so newsroom/wires see collected signals from all venue/vault/
market systems, and before progression so active event kinds (R10) are fresh
for progression events recorded during the same tick.

Pure/idempotent hooks exposed for Task 11:
- `World::on_world_events_tick(tick_end_ms)` (aliases `on_tick`,
  `world_events::on_tick`): idempotent per tick index; finalizes ended events,
  processes calendar/schedule boundaries and one deterministic director slot
  per crossed 12h slot, updates active event kinds, runs newsroom/wire/QuietLeak
  sync, rivals tick, analyst day check and league tick, and recomputes macro
  state. On a shared week/day boundary it calls `on_week_boundary` BEFORE
  `on_day_boundary` so league settlement consumes the ended week's snapshot
  before the day-boundary watermark refresh.
- `World::on_day_boundary(now_ms)` (`world_events::on_day_boundary`): idempotent
  per game day; refreshes analyst consensus + sentiment poll, newsroom market
  pulse/movers/calendar/promo/rumor mill, rival offers/messages and league
  peak/low watermarks. League day-boundary/tick hooks only initialize missing
  snapshots and never overwrite an ended week's snapshot; weekly settlement
  owns rollover, so calling day boundary before week boundary directly is safe.
- `World::on_week_boundary(now_ms)` (`world_events::on_week_boundary`):
  idempotent per game week; settles each completed league week exactly once
  (to then-current net worth vs the preserved week-start snapshot), generates
  and persists The Vault Gazette issue for each reported week, applies
  Featured provenance hooks, runs weekly rival updates and archives league
  seasons/trophies. Multiple missed week boundaries are looped idempotently;
  already-settled weeks return `None` and are never awarded twice.
- Hook helpers Task 11 bots/credit/predictions call: `drain_bot_triggers()`
  (bankruptcy_wave / whale_liquidation triggers), `ensure_rivals_for_profile`,
  `record_rival_outbid`, `record_rival_activity`,
  `update_rival_capital_observation`, `record_firm_bankruptcy`,
  `clear_rival_bankrupt`, `record_league_bot_week_result`,
  `update_league_bot_snapshot`, `note_league_activity`,
  `league_settle_week_with_values` (credit-aware net worth/external inflow
  override), `submit_firm_report`, `league_profile_net_worth_cents`,
  `league_profile_external_inflows_cents`, `league_liquidation_value_proxy_cents`.
- Progression hooks consumed by Task 9: `record_article_read` (via
  `POST /api/news/{id}/read`), `record_league_join`, `award_title` (Vault
  Awards/league champion/challenge titles), plus `set_active_event_kinds`
  (R10). `sync_active_event_kinds` is called on every event trigger and tick;
  `GET /api/calendar` / `GET /api/world/status` expose the current list and
  `World::active_event_kinds()` returns the progression snapshot.

### World events and macro policies

Content is read from existing `events.json` (`world_events`, `flash_events`,
`macro_events`, `news`, `rumors`, `rival_challenges`) and `firms.json`
(`firms`, `rival_pools`, `analysts`, `league_divisions`, `newsroom_authors`,
`voices`); no content schema/generated file changes were required. Config
`leagues` and `bots` sections are now typed in `domain::content::config` for
Task 9. Event instances (`WorldEvent`) carry id, template id, kind, tier
(`world`/`flash`/`macro`), source (`schedule`/`director`/`manual`), start/end
game ms, target SKUs/categories, summary, headline, concrete `EventEffects` and
linked news article id. Flash/macro durations roll deterministically inside
`duration_range_ms` (clamped to at least one tick); cooldowns are tracked per
template (`cooldowns`) and the director fires weighted flash events and macro
policies using `seed + slot index + regime + favored_regimes + cooldown`,
scaled by difficulty `event_frequency_multiplier_micro` (4.5% base chance per
12h slot). The director is deterministic and cooldown-safe; tests can drive
slots directly with `run_director_slot`.

Real channels (all integer cents/bps/micros):
- Supply: `capsule_flood` mints new house container/capsule stock into
  VAULT730 retail inventory, adjusts `stock_units` and immediately refreshes
  SKU/category intake states; emits `SupplyChange` MIB signals.
- Demand/attention/popularity: `streamer_hype`, `weapon_balance_patch`,
  `trade_up_craze`, `market_panic`, `relief_rally`, `seasonal_demand_surge`,
  `armory_reveal`, `vault_awards`, `vault_anniversary`, `liquidity_squeeze`,
  etc. bump Vault meta popularity (`bump_vault_popularity`) and emit
  `AttentionSignal`/`DemandSignal`; reference shocks apply through
  `apply_reference_shock` (clamped by valuation config).
- Fees: `fee_holiday` adds non-negative market seller-fee and Exchange
  commission cuts (bps), stacked across active policies and capped at
  `MAX_FEE_CUT_BPS = 400`; `World::seller_fee_bps` (Market fills/previews) and
  `World::exchange_commission_bps` (Exchange quotes/settlements) subtract the
  effective cut with a zero floor. Fees are never negative.
- Trade locks: `trade_hold_reform_fast` (5000 bps = 0.5x) and
  `trade_hold_reform_protection` (40000 bps = 4x) set
  `active_trade_lock_multiplier_bps` / `MacroState::trade_lock_multiplier_bps`;
  `purchase_lock_ms()` and every existing lock path consume
  `trade_lock_multiplier_bps()`.
- Quiet Desk: `quiet_desk_expose` raises leak chances through
  `World::quiet_leak_chance_multiplier_bps()` (e.g. 12000 = 1.2x), consumed by
  Quiet Desk planning/previews/leak RNG; leak modifiers stack and are capped.
- Vault: `vault_clearance_sale` creates bounded clearance promos from
  overstock/flood candidates; `vault_anniversary` creates a promotional offer;
  `liquidity_squeeze` scales Vault 24h intake quotas via
  `vault_intake_quota_multiplier_bps()` (2500..=10000 bp).
- Bots/bankruptcy: `bankruptcy_wave` and `whale_liquidation` queue structured
  `BotTrigger` records (`drain_bot_triggers`) for Task 11; `record_firm_bankruptcy`
  archives obituaries and Liquidation Wire items.
- Case supply stop: `case_discontinued` selects one active non-scarce stackable
  case/capsule, records it in `discontinued_containers`, withdraws remaining
  Vault retail stock and blocks restock/event/campaign/promo supply and Vault
  buyback while keeping held copies tradable/openable; it applies a positive
  reference repricing shock; announcement window semantics follow
  `docs/CONTENT.md`.
- Balance patch: `weapon_balance_patch` applies signed buff(+) / nerf(-)
  category and target demand/popularity and reference shocks, recording signed
  `buff_demand_shift_bps`, `nerf_demand_shift_bps`, `buff_reference_shock_bps`,
  `nerf_reference_shock_bps`, `buff_category`, `nerf_category`,
  `buff_target_count` and `nerf_target_count` in `effects.extra_ints`.
- Active event kinds (R10): `current_active_event_kinds(now)` unions active
  scheduled world events (`weekly_reset`, `armory_rotation`, `content_update`,
  `major`, `day_cycle`) with active flash/macro/boom instance kinds, sorted and
  deduplicated; `set_active_event_kinds` is invoked whenever events trigger,
  finalize or tick so quest `event_kinds` filters work (Batch P booms add
  `sticker_boom`, `capsule_boom`, `case_opening_frenzy`, `knife_glove_fever`,
  `collection_rally`, `sticker_bust`, `container_correction`).
- Macro state (`MacroState`) is readable by engine/server and Task 11:
  `external_demand_multiplier_bps`, `supply_multiplier_bps`,
  `trade_lock_multiplier_bps`, `market_fee_cut_bps`, `exchange_fee_cut_bps`,
  `intake_quota_multiplier_bps`, `bot_quote_multiplier_bps`,
  `sentiment_shift_bps`, `liquidity_condition`, `season`, `active_macro_ids`.
  `World::macro_modifiers()` returns a flat numeric map; `GET /api/calendar` and
  `GET /api/world/status` expose both. Macro policies expire deterministically
  at their end timestamps on tick/catch-up.

`GET /api/calendar` — public, read-only:
```json
{
  "revision": 12, "world_time_ms": 6048000000,
  "current_week_index": 1000, "current_week_number": 1,
  "current_day_index": 7000, "day_of_week": 1,
  "armory_rotation_index": 250,
  "next_day_ms": 0, "next_week_ms": 0,
  "next_armory_rotation_ms": 0, "next_operation_ms": 0, "next_major_ms": 0,
  "known_events": [{"template_id":"evt_weekly_reset","kind":"weekly_reset","name":"Weekly Reset","description":"...","starts_at_ms":0,"ends_at_ms":0,"active":false,"period_days":7,"offset_days":0,"related_skus":[]}],
  "active_events": [{"id":"wevt_000001","template_id":"evt_capsule_flood","kind":"capsule_flood","name":"Capsule Flood","tier":"flash","source":"director","start_at_ms":0,"end_at_ms":0,"targets":[],"categories":[],"summary":"...","effects":{...}}],
  "active_event_kinds": ["capsule_flood"],
  "seasonality": {"enabled":true,"now_ms":0,"day_index":7000,"weekday_index":0,"is_weekend":false,"bucket_index":0,"buckets_per_day":24,"is_peak":false,"season_index":125,"season_day":0,"season_days":56,"season_phase_bps":-10000,"season_multiplier_bps":8000,"day_multiplier_bps":9500,"bucket_multiplier_bps":8000,"base_activity_multiplier_bps":6080,"activity_multiplier_bps":6080,"campaign_active":false,"active_campaigns":[],"active_event_kinds":[],"bursts_today":1,"max_bursts_per_day":6,"active_burst":null,"burst_actions_cap":0,"archetype_multipliers_bps":{...},"venue_multipliers_bps":{...},"schedule_fingerprint":"0123456789abcdef"},
  "season": {"season_index":125,"rotation_index":1,"rotation":"Summer Surge","title":"Summer Surge Season 126","theme":"...","campaign":"...","season_days":56,"start_day_index":7000,"end_day_index":7056,"start_ms":0,"end_ms":0},
  "macro_state": {"external_demand_multiplier_bps":10000,"supply_multiplier_bps":10000,"trade_lock_multiplier_bps":10000,"market_fee_cut_bps":0,"exchange_fee_cut_bps":0,"intake_quota_multiplier_bps":10000,"bot_quote_multiplier_bps":10000,"sentiment_shift_bps":0,"liquidity_condition":"normal","season":"standard","active_macro_ids":[]},
  "macro_modifiers": {"trade_lock_multiplier_bps":10000,"market_fee_cut_bps":0,"exchange_fee_cut_bps":0,"external_demand_multiplier_bps":10000,"supply_multiplier_bps":10000,"intake_quota_multiplier_bps":10000,"bot_quote_multiplier_bps":10000,"sentiment_shift_bps":0},
  "rumors": [{"id":"rumor_000000","topic":"new_collection","credibility_tier":"low","credibility_bps":3500,"headline":"...","status":"open","created_at_ms":0,"resolved_at_ms":null}],
  "daily_recaps": [{"day_index":7000,"world_time_ms":0,"regime":"calm","index_value_micros":1000000,"change_24h_bps":0,"volume_gross_cents":0,"active_events":[],"active_boom_kinds":["sticker_boom"],"top_mover_sku":null,"top_mover_name":null,"top_mover_change_bps":0,"headline":"Day 7000: Daily Vault recap: calm tape with the basket leading. V730 1000.00 (0.0%), $0.00 volume."}],
  "prediction_schedules": {"next_day_ms":0,"next_week_ms":0,"next_armory_rotation_ms":0,"next_operation_ms":0,"next_major_ms":0,"events":[...]}
}
```
`daily_recaps` holds up to 14 bounded recap cards written at each game-day
boundary (also included in the Offline Report as `daily_recaps` when catch-up
spans a day boundary) and rendered by the Newsroom front page.

`seasonality` (T55) is a pure read model derived from game time/config/seed:
`weekday_index` is fixed-epoch Monday=0..Sunday=6, `bucket_index` splits the
day into `buckets_per_day` deterministic buckets with peak membership by bucket
midpoint in 18:00–22:59,
`archetype_multipliers_bps`/`venue_multipliers_bps` expose bounded
per-archetype/venue activity multipliers, `active_burst`/`bursts_today`
expose deterministic daily event/campaign burst windows capped by
`max_bursts_per_day`/`max_burst_actions_per_tick`, and
`schedule_fingerprint` is independent of host timezone, speed and catch-up
batch size. `season` is the deterministic rotation/title/theme/campaign
metadata for the current season. Both are read-only and add no persisted
state.

**Autonomous event cadence (Faza 4):** the deterministic director keeps its
12-hour weighted slots (base fire chance 1 800 bps × difficulty
`event_frequency_multiplier_micro`, active caps ≤3 flash / ≤2 macro, per-kind
active guards and template cooldowns) and adds a guaranteed daily market beat:
on each new game day, if no flash or macro event has started that day, one
deterministic weighted flash event is started (or a macro policy with 25%
probability when macro capacity is free). Booms keep their own cadence/caps.
`event_started`, `boom_started` / `boom_bust_started` and `promo_started`
profile notifications are pushed at most once per event/boom/campaign id
(deduped by start id, so distinct same-day starts each alert;
suppressed during legacy hydration and `manual`/`test` triggers). Scheduled
`major` and `content_update` starts notify through the schedule path as well
as direct triggers. `GET /api/events` emits only generic `notification`
invalidation frames `{ type, revision, world_time_ms }`; private title/message
content is never broadcast. Incoming Exchange offers notify the recipient on
both manual PvP offers and a deterministic autonomous midday partner-offer
hook (one bounded incoming offer per profile/day, at most 8 offers/tick,
idempotent per tick index and offer id, with a day-rotated profile scan so all
profiles are served fairly). Bounded idempotency sets (`lots.ending_notified`,
`event_start_notified`, `boom_start_notified`, `campaign_start_notified`) are
pruned to live/retained records, and lot ending alerts are capped at 24 global
and 3 per profile per sweep (the global cap applies inside recipient loops).
`GET /api/world/status` adds `week_index`, `day_index`, `active_event_kinds`,
`active_events`, `active_boom_kinds`, `active_booms`, `campaign_summary`,
`macro_state` and `macro_modifiers` alongside existing fields.

### Newsroom, The Vault Gazette and wires

Generator is fully deterministic and template-driven from real world state and
`events.json` templates (`headline_templates`, `wire_templates`, rumor
templates/credibility tiers, Gazette sections) with plain safe English text
(angle brackets/control characters stripped; `body` never contains HTML).
Numbers are formatted as plain USD (`$1,234.56`) from integer cents. Each
`NewsArticle` carries id, category (`market`, `updates`, `rumours`,
`whale_watch`, `vault`, `quiet_desk`, `armory`), channel, section, headline,
lead, body, author/initials/color from `firms.json` newsroom authors,
`world_time_ms`, `related_skus`, `event_id`, `rumor_id`, credibility
tier/bps, `featured_items`, `wire_id`, `gazette_issue` and `is_rumor`.
Rumors are created once per day (weighted template + credibility tier/bps) and
are confirmed or denied by `rumor_confirmed`/`rumor_denied` events, which mark
`resolved_at_ms` and publish a verdict article; open rumors are included in
the Calendar rumor mill. Newsroom articles also feed the bounded T53 public
signal board (`signal_board` read model): published event/news/analyst/wire/
rumor signals carry a reveal tick, fan out deterministically to active agents
with per-agent attention weight, delay and private noise, and never expose
future/secret outcome data before reveal. Active NPC-vs-NPC rivalry pairs from
real public quote/fill overlap publish bounded generated-firm stories with
catalog display item names (section `rivalry_watch`, at most one story per
pair per game day; no duplicate spam).

QuietLeak consumption (R9): the news tick consumes only `QuietLeak` records
(new serial cursor; never quiet ledger entries) and maps tiers to article
categories `rumours` (also creates a rumor-mill record), `whale_watch`, and
`quiet_desk` (Exposé uses only the leak's `profile_id`/body fields). No Quiet
Ledger fields, deal internals or private profile data are exposed.

Wire feeds (`unboxing_wire`, `armory_wire`, `liquidation_wire`, `market_wire`)
are bounded lists (`WireEntry`: id, channel, headline, body, author, world
time, related SKUs, event id, trigger, featured items) synthesized from
captured engine events: container openings (including direct `record_unboxing_wire_event`
hook from `open_containers`), Armory pass/redemption/rotation counters, new
Liquidation venue tape prints, BIG PRINT tape entries and market/rival
comments. The four wire feeds are exposed via `GET /api/wires`.

The Vault Gazette: at every week boundary `on_week_boundary` builds and
persists the issue for the completed week via `generate_gazette_for_week`
(exactly once per issue number, archive bounded to 104 issues). The pure
`build_gazette_issue` / `gazette_issue_for_read` path computes the current
unarchived week's preview on demand **without mutating state** (safe for GET).
Each issue number is 1-based relative to world creation (`world_week_number`);
`reported_week_index` is the absolute game week. `GazetteIssue` fields:
`issue_number`, `reported_week_index`, `week_start_ms`, `week_end_ms`,
`published_at_ms`, `title` (`The Vault Gazette`), `cover_headline`,
`cover_lead`, `cover_body`, `cover_sku`, `top_headlines` (latest week articles),
`index_summary` (`index_value_micros` base 1000.00, 24h/7d change, breadth,
volume, regime), `top_prints` (largest week tape prints with item/buyer/seller/
venue), `top_flips` (public tape buy/sell flips by handle), `league_tables`,
`obituaries`, `armory_review`, `rumor_verdicts`, `analyst_desk`, `rival_watch`,
`npc_rivalries` (bounded NPC-vs-NPC competition rows derived from public
quote/fill overlap with `firm_a`/`firm_b`, display names, `shared_skus`,
`top_sku_name`, `competition_score`, `intensity_bps`, `price_war_bps`),
`firm_reports` (Task 11 `submit_firm_report` hook or deterministic default),
`quiet_leaks` (only actual leak records), `upcoming` (next known calendar
events), `articles`, `featured_items`, `sections`. On persistence, eligible
items for record sales/auction wins are marked Featured through Task 6
`mark_instance_featured` and listed in `featured_items`.

Endpoints:
- `GET /api/news` — public, read-only; query filters `category`, `channel`,
  `section`, `sku`, `event_id`, `rumor=true`, `q`, `page` (1-based),
  `per_page`/`limit` (1..=100). Returns `{items, total, page, per_page,
  total_pages, revision, world_time_ms}`, newest first.
- `GET /api/news/{id}` — public, read-only; returns flattened `NewsArticle`
  plus `revision`/`world_time_ms`; `404 news_not_found` when unknown.
- `POST /api/news/{id}/read` — session cookie; records `record_article_read`
  for the active profile (channel + rumor flag for progression objectives),
  persists and broadcasts; returns `{revision, world_time_ms, id, profile_id,
  channel, rumor, read:true}`. `401 unauthorized` without cookie, `404
  news_not_found`.
- `GET /api/gazette` — public, read-only; returns archived issue summaries
  `{items: [{issue_number, reported_week_index, title, cover_headline,
  cover_lead, week_start_ms, week_end_ms, published_at_ms, featured_items}],
  total, current: {issue_number, reported_week_index, title, cover_headline,
  cover_lead, week_start_ms, week_end_ms, published:false}, revision,
  world_time_ms}`. `current` is the pure current-week preview.
- `GET /api/gazette/{issue}` — public, read-only; flattened `GazetteIssue`
  plus `revision`/`world_time_ms`. Returns persisted issue or pure preview for
  the current week; `400 invalid_issue` for non-positive/non-integer,
  `404 gazette_not_found` for unknown/older missing issues.
Event starts publish their event-kind wire only when a matching `market_wire`
template is configured for that event kind (currently `armory_drop` and
`vault_flash_sale`); boom articles use the `head_boom` headline template,
rumor verdict articles use `head_rumor_verdict`, and daily recap headlines
render `head_vault_today` without repeating the top-mover name.
- `GET /api/wires` — public, read-only; query `channel` (one of
  `unboxing_wire`/`armory_wire`/`liquidation_wire`/`market_wire`), `limit`/
  `per_page` (1..=200, default 50), `before_id`. Returns `{items, total,
  next_cursor, channels: [{id,name,cadence,tone}], revision, world_time_ms}`,
  newest id first. Unknown channel: `400 invalid_channel`.

### Rivals, Rivalry Ledger and challenges

Rivals are deterministic 1–3 distinct non-contact bot firms chosen from
`firms.json` `rival_pools` by the profile's path (declared path or inferred
from activity stats) and net-worth tier; assignment is stored in
`LeaguesState::rival_assignments` and computed purely when read before first
tick. Each rival inbox message is also mirrored as a profile notification.
The Rivalry Ledger (`compute_rivalry_ledger`) is computed exclusively from
public information: Global Tape prints (shared SKUs, public volume, public
buy/sell P&L proxy, first move), public Lot House settlements (auction wins),
public Wanted ads and completed challenges; it never reads watchlists, private
orders, pending offers, future state or the Quiet Ledger. The capital
condition indicator (`deep` / `stretching` / `thin`) derives only from the
rival firm's public capital observation hook (`update_rival_capital_observation`)
or finite venue accounts/tier fallback.

Rival challenges use `events.json` `rival_challenges` templates (7-day
windows, no entry fee, sponsor rewards). Limits: 3 open/active challenges per
profile, 1 open challenge per rival, 7-day template cooldown after creation;
offers expire 3 game days after creation. Accept starts the 7-day window and
captures a baseline of the relevant progression stats + deterministic rival
target; progress views include `status`, `objective_kind`, `target_count`,
`current_value`, `required_value`, `rival_progress_value`, `progress_bps`,
`can_accept`, `can_claim` and sponsor `rewards`. Claim validates completion
(once), grants cash rewards to `market`/`vault` (recorded as
`ExternalFlow`/external inflow) and titles via `award_title`, marks `claimed`
and sends a rival inbox message; duplicate claims fail
`409 challenge_not_available`. Declining marks `declined` and is optional.
Task 11 hooks `record_rival_outbid`, `record_rival_activity`,
`update_rival_capital_observation`, `record_firm_bankruptcy` (frees slot,
writes obituary + Liquidation Wire, next ensure replaces rival) and
`clear_rival_bankrupt` update rivalry state; all use public observations.

T53 NPC-vs-NPC competition (maintained by `refresh_npc_rivalries`/rivalry tick
from the bounded `score_window_ticks` window): pairs of active firms are ranked
only from real public Global Tape fills and open/derived executable quotes
(shared quote/fill SKUs, volume/fill counts, liquidity share bps, price-war
dispersion + quote overlap, intensity/competition score). SKU selection uses one
explicitly ranked deduplicated list capped at 64 (top-ranked quote sample 24,
max 8 firms per SKU, quote-only pairs supported and top SKU attributed by
overlap/volume weight, not lexicographic order). Records are capped at 256
pairs, 12 shared SKUs and 8 history snapshots per pair, with per-agent rival
caps from `simulation.rivalry.max_tracked_rivals_per_agent`; retired or
bankrupt firms keep archived/tombstone stats resolvable by profile/tape while
no longer creating active pairs. Active pairs drive bounded reputation changes
(once per pair/day, clamped ±1000, score >=120), bid-side liquidity-desk
spread tightening (0..=120 bps, competition/price-war pressure while preserving
ask-side display) and exchange partner priority (0..=500 bps bonus for intense
pairs at competition_score >=2000; rivals reorder peers even when <=6 peers);
no private/future data is read and repeated seeds are identical. Compact daily
guards survive bounded record eviction so effects/stories fire at most once per
pair per game day; `rivalry_watch` stories are feed-only (no extra agent
signal spool).

Endpoints:
- `GET /api/rivals` — optional cookie; public without cookie returns
  `templates` (and null `profile_id`); with active session cookie returns
  `RivalsResponse`: `{profile_id, path, tier, rivals: [{firm_id, name,
  spokesperson, archetype, archetype_label, initials, avatar_color, tagline,
  bio, home_categories, risk_profile, capital_tier, capital_condition,
  public_volume_cents, public_prints, assigned_at_ms, path, ledger:
  {rival_id, shared_skus, profile_volume_cents, rival_volume_cents,
  profile_public_pnl_cents, rival_public_pnl_cents, profile_auction_wins,
  rival_auction_wins, profile_wanted_posts, rival_wanted_posts,
  first_shared_move, rivalry_score, rivalry_label, challenges_played,
  challenges_won}, challenges: [ChallengeProgressView], messages:
  [RivalMessageView]}], challenges, templates, inbox, npc_rivalries:
  [NpcRivalryView], npc_rivalry_stats: {total_pairs, active_pairs,
  archived_pairs, max_intensity_bps, tracked_shared_skus}, revision,
  world_time_ms}`. `NpcRivalryView` is additive (bounded top 12) and includes
  pair ids/display names, shared SKUs + catalog names, fills, volumes,
  liquidity shares, price-war bps, score/intensity, status, timestamps,
  `top_sku`/`top_sku_name` and history_points.
- `GET /api/rivals/{firm_id}` — public; `{firm: RivalView,
  recent_public_prints: TapeEntry[], ledger_with_profiles:
  [RivalryLedgerEntry[]], npc_rivalries: [NpcRivalryView], revision,
  world_time_ms}`; `404 rival_not_found`. `firm.ledger` is a firm-level public
  ledger summary (no viewer profile): `shared_skus` holds up to 12 traded
  public SKUs, `rival_volume_cents` mirrors `firm.public_volume_cents`,
  `rival_public_pnl_cents` is the public sell-minus-buy flow proxy (zero for
  firms with no public prints), `rival_auction_wins`/`rival_wanted_posts` are
  real public counts, and `challenges_played`/`challenges_won` aggregate
  recorded profile-vs-firm challenges from the firm's perspective
  (`challenges_won = played - profile-claimed`). Profile-relative fields
  (`profile_*`, `first_shared_move`) remain neutral/zero and per-profile rows
  are returned in `ledger_with_profiles`.
- `GET /api/challenges` — optional cookie; `{items: [ChallengeProgressView],
  templates: [RivalChallengeTemplateView], inbox: [RivalMessageView],
  revision, world_time_ms}`.
- `POST /api/challenges/offer` — session cookie; body `{rival_id,
  template_id}`; also alias `POST /api/rivals/{firm_id}/challenges` body
  `{template_id}`. Creates an `offered` challenge; returns `{revision,
  world_time_ms, challenge: ChallengeProgressView}`. Errors: `401
  unauthorized`, `404 rival_not_found`/`challenge_not_found`, `409
  challenge_limit` (extra `max`), `404 profile_not_found`.
- `POST /api/challenges/{id}/accept` — session cookie; body `{}`; returns
  `{revision, world_time_ms, challenge}`. Errors `404 challenge_not_found`,
  `409 challenge_not_available` (expired/wrong state).
- `POST /api/challenges/{id}/decline` — session cookie; body `{}`; returns
  `{revision, world_time_ms, challenge}`; errors as above.
- `POST /api/challenges/{id}/claim` — session cookie; body `{}`; returns
  `{revision, world_time_ms, challenge, titles}`; errors `409
  challenge_not_available` when incomplete/expired/already claimed.

### Analyst Desk and sentiment

Consensus is computed deterministically for every catalog SKU from the six
`firms.json` analyst personas (`bullish`/`bearish`/`value`/`momentum`/`neutral`
styles + home-category bias), current/past public market data only (reference
price, seed, daily candle closes, Vault meta availability; noise and lag are
deterministic from `splitmix64(seed, analyst, sku, day)`), bounded to
±`ANALYST_TARGET_BOUND_BPS` (2000 bps) per analyst with noise bounded by
`ANALYST_NOISE_BPS` (550 bps). No future events, quiet data or private profile
data can influence estimates. `ConsensusSnapshot` fields: `sku`, `day`,
`current_price_cents`, `median_target_cents` (median 7-day target),
`low_target_cents`, `high_target_cents`, `expected_change_bps`,
`bullish_bps`/`bearish_bps`/`neutral_bps` (sum 10000), `confidence_bps`
(1000..=9500 from liquidity confidence less dispersion), `analyst_count`,
`estimates[]` (`analyst_id`, `analyst_name`, `style`, `target_cents`),
`updated_at_ms`. Day boundaries store all SKU snapshots, apply a bounded
public event-shock adjustment (only active/started events, never future
outcomes), emit bounded `AttentionSignal` consensus-change signals (top 5
movers) plus T53 analyst stream signals, and update the daily `SentimentPoll`
(`day`, `bullish_bps`, `bearish_bps`, `neutral_bps`, `sample_size`,
`updated_at_ms`) from the named bot firms. On-demand reads compute current-day
snapshots purely without mutating state. `signal_board` in analyst responses
exposes `{retained_signals, revealed_signals_count, pending_deliveries,
delivered_count, dropped_count, last_tick, last_tick_route_visits,
last_tick_deliveries_created, last_tick_deliveries_delivered, recent_signals:
[{id, stream, source_id, sku, category, delta_bps, attention_bps,
credibility_bps, published_tick, reveal_tick, expires_tick}]}` with only
revealed records. Signal delivery uses deterministic 64-shard subscriber
buckets (bounded visits per signal, never a full active-agent scan/sort per
pending signal); `max_signals_per_tick` caps publishing while
`max_deliveries_per_tick` separately caps fan-out delivery records created and
deliveries processed per tick. Pending-delivery overflow retains the
earliest-due, highest-attention deliveries and drops the newest/lowest tail.

Endpoints:
- `GET /api/analyst/consensus` — public, read-only; query `sku` (optional;
  `404 sku_not_found` when unknown or non-tradable), `category`, `page`,
  `per_page`/`limit` (1..=500, default 100). Returns non-tradable-excluded
  `{items: [ConsensusSnapshot], total, page, per_page, total_pages, day,
  analysts, signal_board, revision, world_time_ms}` sorted by SKU. `analysts`
  is resolved from active registered analyst agents (generated/founder) with
  content persona fallback only before population initialization. `GET
  /api/market/items/{sku}` embeds `consensus: ConsensusSnapshot | null` for
  tradable SKUs.
- `GET /api/analyst/sentiment` — public, read-only; flattened `{day,
  bullish_bps, bearish_bps, neutral_bps, sample_size, updated_at_ms,
  analysts, signal_board, revision, world_time_ms}`; sentiment samples active
  registered firms (content fallback before initialization).
- `GET /api/analyst/track-records` — public, read-only T56 view:
  `{enabled, records: [AnalystTrackRecordView], metrics: ForecastMetrics,
  rumor_cycles: [RumorCycleRecord], revision, world_time_ms}`. Records are
  derived from T44 `forecasts.stats` (issued/updates/evaluated/correct,
  accuracy_bps=correct*10000/evaluated, score_bps, bias_bps) and `metrics` is
  the exact T44 aggregate; no duplicate model is maintained. Sorted by score,
  accuracy, evaluated, firm id and capped at 128. With
  `simulation.realism.enabled=false` returns `enabled:false` and empty
  records/cycles without mutating state.
- T56 mutation APIs (`create_sponsor_contract`, `counter_wanted_ad`,
  `respond_wanted_counter`) are engine-only manual APIs in this release (no
  HTTP mutation routes or automatic tick/bot callers); auction-strategy APIs
  are engine-only and also run automatically on the realism tick when enabled.
  The HTTP surfaces below are read-only views.
- `GET /api/realism/overview` — public, read-only T56 overview:
  `{enabled, sponsor_contracts, sponsor_stories, total_sponsor_paid_cents,
  total_external_sponsor_cents, track_records, rumor_cycles, negotiations,
  negotiation_rounds, auction_events, prediction_depth, revision,
  world_time_ms}`. Sponsor/league stories and negotiation rows expose public
  labels and USD-ready integer cents only. Disabled config returns an empty
  `enabled:false` view and never mutates state or revision. `GET
  /api/agents/{id}` additively includes `sponsorships` and
  `analyst_track_record` when T56 is enabled.
- `GET /api/event-markets` — public, read-only T57 view:
  `{enabled, scheduled: [MarketEventView], history: [MarketEventView],
  total_scheduled, total_resolved, total_yes, total_no, effects_applied_count,
  revision, world_time_ms}`. Each row carries template/family/name,
  target SKUs and display names, scheduled start/resolve times, bounded
  demand/supply/attention bps, `status` (`scheduled`/`active`/`resolved`),
  `effects_applied`, and `outcome_yes` (`null` until the scheduled resolution
  time, then boolean). `GET /api/legacy-hall` additively exposes bounded
  `season_champions` and `narrative_event_history` (empty while T57 is
  disabled). With `simulation.market_events.enabled=false` the event-markets
  route returns an empty `enabled:false` view without mutation and the
  legacy-hall history array is empty. T57 state is sparse and snapshot-omitted
  while empty.

### Trader leagues, seasons and leaderboard

Division ids/order come from `config.json` `leagues.divisions` (6 divisions:
`bronze`, `silver`, `gold`, `platinum`, `diamond`, `vault_elite`; display
metadata and cohort sizes from `firms.json`), season length 8 weeks,
promotion top 25% (`promote_ratio_bps` 2500), demotion bottom 20%
(`demote_ratio_bps` 2000, lowest division never demotes, top division never
promotes), inactivity threshold 1 action. League Score is
`ΔNetWorth − ExternalInflows` in integer cents: default settlement reads
`profile.net_worth_cents()` (already subtracts `debt_cents`; Task 10 keeps
credit liabilities there) and `profile.external_inflow_cents` (loan
disbursements are internal per R4 and must not increment external inflows);
Task 11/Task 10 can pass credit-aware values via
`league_settle_week_with_values(week, now, Some(net_worth_map),
Some(external_inflow_map))` or helpers `league_profile_net_worth_cents` /
`league_profile_external_inflows_cents`. External inflows include starting
balances, codes, quest/sponsor cash and other external credits, and are
subtracted from score. Liquidation-value tie-break proxy = wallets + escrow +
cached inventory FVM − debt (floored at 0); drawdown from week peak/low
watermarks; final tie-break is earlier membership achievement timestamp then
participant id. Profiles with zero actions in the week (no new progression
actions/explicit `note_league_activity` units) are `inactive`: ranked after
active rows, never promoted/demoted/rewarded, keep their division and return
next week. Deterministic bot cohorts fill each division to a size within its
`cohort_min..=cohort_max` (20–30), prioritizing assigned rivals and firms with
matching capital tier; zero-sum/public bot week results can be supplied by
Task 11 via `record_league_bot_week_result` (or `update_league_bot_snapshot`
for ranking). Weekly settlement is idempotent per absolute week index in
`LeagueState::weeks` (duplicate call returns `None`, no duplicate rewards);
it builds `DivisionWeekResult` rows/promotions/demotions/top_reward_ids and
initializes next week's snapshots in the new division. At the 8th week of a
season the season record is marked completed once, records champions and
standings, grants trophies, and awards `title_vault_champion` once to the
Vault Elite season champion (via `award_title`); `league_on_week_boundary_after_settle`
is idempotent via `weeks_counted`.

Endpoints:
- `GET /api/league` — public, optional cookie; returns flattened `LeagueView`:
  `{season_weeks, season_index, season_week, weeks_remaining_in_season,
  current_week_index, week_start_ms, week_ends_at_ms, season_ends_at_ms,
  divisions: [DivisionMetaView], membership: {profile_id, division_id,
  division_name, division_color, season_index, season_week, joined_week,
  joined_at_ms, current_snapshot, current_row} | null, current_tables:
  [GazetteLeagueTable], last_settled_week: LeagueWeekRecord | null, seasons:
  [LeagueSeasonRecord], trophies: [LeagueTrophy], current_season:
  SeasonNarrativeView, season_narratives: [SeasonNarrativeView], joined: bool,
  revision, world_time_ms}`. Pure read; current tables are provisional until
  settled. `SeasonNarrativeView` carries deterministic `season_index`,
  `rotation_index`, `rotation`, `title`, `theme`, `campaign`, `season_days`,
  start/end day/ms bounds, `completed`, `completed_at_ms` and
  `champion_headline`; `season_narratives` mirrors the bounded 16-season
  archive and each completed `LeagueSeasonRecord`/`LeagueTrophy` carries the
  season title/theme/campaign metadata (T55).
- `POST /api/league/join` — session cookie; body `{}`; joins at the division
  matched to net worth tier, calls `record_league_join`, persists/broadcasts;
  returns `{revision, world_time_ms, joined:true, membership:
  LeagueMembershipView}`. Errors: `401 unauthorized`, `409 already_in_league`,
  `404 profile_not_found`, `409 profile_retired`.
- `POST /api/league/leave` — session cookie; body `{}`; mid-week leave is
  unranked with no penalty; returns `{revision, world_time_ms, left:true,
  membership: LeagueMembership}`; `409 not_in_league` if absent.
- `GET /api/leaderboard` — public, read-only; query `type` (`all`/`profiles`/
  `bots`, invalid → `400 invalid_request`), optional `division`, `query`
  (case-insensitive participant id/name search, max 100 chars), `archetype`
  (optional canonical `AGENT_ARCHETYPES` id; filters bot firms and excludes
  profiles; unknown → `400 invalid_request`), `status` (optional `active` |
  `former` | `bankrupt` | `retired` | `all`; filters the row `status` field;
  live rankings contain active participants only, so `former`/`retired`/
  `bankrupt` return an empty ranked page and archived firms remain browsable
  via `/api/agents`; invalid → `400 invalid_request`), `limit` (default 100,
  clamped to 200; `0`/malformed → `400 invalid_request`) and `cursor` (opaque
  `net_worth_cents:participant_type:participant_id` value cursor ordered by
  `(net_worth desc, type asc, id asc)`; max 200 chars; malformed non-empty
  cursor → `400 invalid_request`; no page-1 replay when the cursor participant
  moved or retired). Returns flattened `{items: [{rank, participant_id,
  participant_type, name, initials, avatar_color, archetype, difficulty,
  division_id, titles, net_worth_cents, change_7d_cents, week_score_cents,
  external_inflow_cents, realized_pnl_cents, unrealized_pnl_cents, fees_cents,
  status}], total, limit, next_cursor, profiles_count, bots_count, revision,
  world_time_ms}` sorted by net worth; generated/founder agents participate
  via live agent accounts and archived former agents remain resolvable in
  historical rows/obituaries.

### Task 9 error code additions

`event_not_found`, `rival_not_found`, `challenge_not_found`,
`challenge_not_available`, `challenge_limit` (extra `max`),
`already_in_league`, `not_in_league`, plus route-local `news_not_found`,
`gazette_not_found`, `invalid_issue`, `invalid_channel` and existing
`unauthorized`, `sku_not_found`, `invalid_request`.


## Vault Predictions (Task 10)

Market creation snapshots every resolver target at creation: observation
window end, exact Armory rotation index, league week index for league/profile
markets, sku/threshold pairs, event kind, expected regime with
`regime_source = "sim_regime"` (resolved against live simulation
`RegimeState`), and weekly kinds resolve at the next weekly reset. House-backed
solvency is real accounting: market creation escrows `house_bankroll_cents`
out of the liquid Treasury reserve (bounded by reserve above the operating
floor and remaining market slots, so active commitments are physically
reserved and reported in `prediction_pools_cents`/escrow metrics); buys
enforce worst-case side/void payout against `pool_cash + house_bankroll` plus
config payout caps; settlement uses the full escrowed `house_bankroll_cents`
(never haircut by concurrent expenses/resolutions), pays pro-rata within
available funds and records any shortfall in `total_unpaid_cents` instead of
minting/negative balances, books residual pool cash to House Treasury and
releases unused escrowed bankroll back to the reserve. Close checks use the
explicit effective operation time consistently for preview and execute.
**Legacy prediction snapshot note:** worlds persisted before bankroll escrow
may contain already-active prediction markets whose `house_bankroll_cents`
was not physically debited from the liquid Treasury reserve. Such state is kept
as-is (no schema marker or retroactive migration); a fresh reset/reseed is
recommended for exact escrow/bankroll accounting.

Engine modules: `crates/engine/src/predictions/{mod,state,cpmm,resolve,trade,tick}.rs`;
routes: `crates/server/src/routes/predictions.rs`. All values are integer cents /
micro-shares (1 share = 1 000 000 micro-shares, pays 100¢ if it wins). Markets
are created lazily by the tick hook from `events.json` `predictions` templates
(3–6 active, 1–7 game days, deterministic parameters chosen from the world
seed). CPMM uses constant-product reserves with integer `isqrt` quadratic
solves; displayed YES/NO prices are bounded 1–99¢, fee = `predictions.fee_bps`
(1%) to House Treasury, costs/trade go to Vault Balance and positions carry
average cost basis. Profit/loss on sells and settlement is recorded as
`RealizedProfit` (source `prediction`) and counted in Net Worth via
`Profile.prediction_value_cents`; payouts are **not** external inflows, so
League Score includes them. Predictions never append to Global Tape or change
Steam Price/FVM directly (they emit an `AttentionSignal` only).

- Resolution is deterministic at `resolve_at_ms` from real world state:
  `category_intake_state` (FULL observed during window), `reference_price_above`,
  `market_mid_above`, `event_resolved`, `league_rank_top`,
  `armory_rotation_contains`, `intake_reopen_before`, `profile_upper_half`,
  `regime_equals`. Unknown/undeterminable resolvers resolve `void` paying 50¢
  per share. Settlement runs exactly once and pays winning shares 100¢ (losers
  0). Per-profile cost cap = `predictions.max_profile_position_cents`;
  self-referential `profile_upper_half` markets use
  `profile_self_market_cap_bps`; market payout is capped by
  `max_market_payout_cents` and House bankroll.

### Routes

- `GET /api/predictions` — public; query `status=open|closed|resolved|void|active|all`
  (invalid → `400 invalid_request`). Returns `{revision, world_time_ms, items,
  total, prediction_tape, config}` where each item contains flattened market
  fields (`market_id`, `question`, `status`, `category`, `price_yes_cents`,
  `price_no_cents`, `close_at_ms`, `resolve_at_ms`, `total_volume_cents`,
  `yes_reserve_micro`, `no_reserve_micro`, `price_history`, `resolved_outcome`,
  …), `my_position` when a valid session cookie is presented, and
  `my_position_value_cents`.
- `GET /api/predictions/{id}` — public detail (same shape + `revision`,
  `world_time_ms`); missing → `404 prediction_market_not_found`.
- `GET /api/predictions/{id}/history` — public `{revision, world_time_ms,
  market_id, price_history, tape}` (bounded price points and Prediction Tape
  entries for that market).
- `GET /api/predictions/positions` — requires session; returns
  `{revision, world_time_ms, items: [PredictionPositionView], total,
  total_value_cents}`. Each view has `market_id, question, category, status,
  side, shares_micro, cost_basis_cents, value_cents, unrealized_pnl_cents,
  price_cents, close_at_ms, resolve_at_ms, resolved_outcome`.
- `POST /api/predictions/trade/preview` — requires session; body
  `{market_id, side: "yes"|"no", action: "buy"|"sell", amount_cents?,
  shares_micro?, sell_all?}`. Buy spends `amount_cents` into the pool plus fee;
  sell uses `shares_micro` or `sell_all: true`. Returns `{revision,
  world_time_ms, preview}` with `shares_micro, avg_price_cents, fee_cents,
  total_debit_cents/net_credit_cents, new_price_yes_cents, max_payout_cents,
  balance_after_cents, position_cost_after_cents, cap_cents`.
- `POST /api/predictions/trade` — requires session; executes atomically and
  returns `{revision, world_time_ms, result: {preview, tape, realized_pnl_cents,
  position, balance_cents, market}}`.

**Errors:** `404 prediction_market_not_found`, `409 market_closed` (past
`close_at_ms` or resolved/void), `400 insufficient_shares` (+ extra
`requested`, `available`), `409 prediction_cap_exceeded`, `400
invalid_prediction`, `400 insufficient_funds`, `401 unauthorized`.

## Credit / Inventory Lombard (Task 10)

`repay_credit`/`preview_credit_repay_with_now` accrue to the effective
operation time (`max(world_time_ms, explicit now_ms)`) and mutating operations
persist `Profile.debt_cents` for net worth/league checks; failed borrow,
collateral-add and collateral-remove commands validate/accrue on a trial clone
and leave the whole world (loan accrual, `Profile.debt_cents`, revision)
unchanged on error. `GET /api/credit*` views are pure read-only: they include
pending interest computed at the current world clock via `credit_summary_at`
without mutating stored loans/profile debt or bumping revision/snapshot; real
accrual happens on ticks and successful mutations. Partial repayments clear
margin-call grace only when post-payment LTV falls below the margin-call
threshold, so repeated tiny repayments cannot extend the original grace
deadline. Immediate-liquidation ticks record both `margin_call` and
`liquidation` history rows and refresh marks for affected profiles.
Collateral blocking returns structured `collateral_locked` across Market,
VAULT730 buyback/checkout, Exchange, Quiet, Wanted, Lot House, containers,
trade-ups, stickers, lockers and moves; credit preview/execute validate empty
selections, post-add/post-remove LTV/summary fields and grace the same way.

Engine modules: `crates/engine/src/credit/{mod,state,views,operations,liquidation,tick}.rs`;
routes: `crates/server/src/routes/credit.rs`. One active loan per profile or
bot actor. Collateral instances/stacks are marked `collateral_id = "credit"`
(escrowed centrally: blocked in Market, VAULT730 buyback/checkout, Exchange,
Quiet Desk, Wanted, Lot House, trade-up, sticker craft, containers, lockers
moves and all inventory transfers) while still owned and counted at FVM in Net
Worth. Collateral value = `Σ FVM × (1 − category haircut_bps)`. Borrowing
credits Vault Balance and charges `credit.origination_fee_bps` (1%) to House
Treasury; `Profile.debt_cents` tracks `principal + accrued_interest` (Net Worth
subtracts it). Loan disbursement/repayment use non-external ledger kinds, so
they are **not** external inflows for League Score (R4). Interest accrues in
integer micro-cents with residual carry over elapsed game ticks/days
(`daily_interest_bps` by difficulty, partial days prorated exactly; catch-up
equals live x1). Dynamic hooks tighten effective max LTV (−500 bps) and raise
daily rate (+25%) when house utilization ≥ `utilization_tighten_threshold_bps`.
Margin call starts at `margin_call_ltv_bps` (65%) with a `grace_period_ms` (6h)
deadline; curing below the threshold clears it; `liquidation_ltv_bps` (80%) or
grace expiry triggers the House Liquidation Desk, which sells collateral at
`min(current Vault buyback, FVM × (1 − liquidation_discount_bps))` even when
VAULT730 intake is FULL, emits public `LIQUIDATION` tape prints/MIB, repays
interest then principal, refunds excess proceeds, releases remaining
collateral and records uncovered shortfall as `credit.total_bad_debt_cents`
(never a negative wallet). Margin/liquidation events create notifications,
history rows and Offline Report entries.

### Routes (all require active session except `/api/credit/rates`)

- `GET /api/credit` — `{revision, world_time_ms, summary}` (`CreditSummaryView`:
  loan view with live LTV/grace, collateral item views with market value,
  haircut, collateral value, `ltv_bps`, `credit_limit_cents`,
  `available_credit_cents`, `balance_vault_cents`, `rates`).
- `GET /api/credit/limit` — limit/available/collateral/LTV/house budget fields.
- `GET /api/credit/loan` — `{revision, world_time_ms, loan: CreditLoanView|null,
  ltv_bps, debt_cents}`.
- `GET /api/credit/rates` — public (viewer difficulty when cookie present);
  `CreditRatesView` with base/effective daily rate, utilization, max/effective
  LTV, thresholds, grace, fee, liquidation discount, house budget/outstanding/
  available.
- `GET /api/credit/collateral` — `{revision, world_time_ms, collateral,
  collateral_value_cents, collateral_market_value_cents, ltv_bps}`.
- `GET /api/credit/history` — `{revision, world_time_ms, items, total}` (bounded
  `CreditHistoryEntry` rows: `borrow`, `repay`, `collateral_add`,
  `collateral_remove`, `margin_call`, `margin_cure`, `liquidation`).
- `POST /api/credit/preview` — body `{action: "borrow"|"repay"|"collateral_add"|
  "collateral_remove", principal_cents?, amount_cents?, instance_ids?,
  stacks?: [{sku, qty}]}`; returns `{revision, world_time_ms, action, preview}`.
- `POST /api/credit/borrow` — body `{principal_cents, instance_ids?,
  stacks?}` (optional inline collateral); returns `borrowed` result with loan,
  fee, net disbursement, balance and summary.
- `POST /api/credit/repay` — body `{amount_cents?}` (`null`/omitted = full
  payoff); pays interest first then principal; early repay has no penalty;
  full repay releases collateral and closes the loan; returns `repaid`.
- `POST /api/credit/collateral/add` / `POST /api/credit/collateral/remove` —
  body `{instance_ids, stacks}`; validated atomically; removal enforces
  remaining LTV ≤ effective max LTV and blocks during active margin grace.
- Every mutation persists and returns `revision` + `world_time_ms`.

**Errors:** `409 credit_loan_exists`, `409 credit_no_loan`, `409 ltv_exceeded`
(+ `ltv_bps`, `max_ltv_bps`), `409 house_credit_budget_exceeded` (+
`requested_cents`, `available_cents`), `409 collateral_locked` (+ `item_id`),
`400 invalid_collateral`, `409 margin_grace_active` (+ `deadline_ms`), `400
invalid_credit_amount`, `400 insufficient_funds`, `400 item_locked`, `401
unauthorized`.

### Interbank agent credit market (Task T13, config-gated)

Config section `credit.interbank` (all fields defaulted; `enabled: false`
by default, tiny fixtures stay disabled): `agent_hooks_enabled`,
`require_collateral`, `min_daily_rate_bps`, `max_daily_rate_bps`,
`max_risk_premium_bps`, `max_ltv_bps`, `liquidation_ltv_bps`,
`max_tenor_days`, `min_principal_cents`, `max_principal_cents`,
`house_fee_bps`, `max_offers_per_lender`, `max_open_loans_per_lender`,
`max_open_loans_per_borrower`. Validity bounds/rate-order/tenor/principal/caps
are validated at config load.

Engine modules: `crates/engine/src/credit/interbank/{mod,types,pricing,offers,loans,collateral,tick}.rs`. `credit::interbank` exposes
`open_interbank_offer`, `cancel_interbank_offer`, `draw_interbank_loan`,
`repay_interbank_loan`, `on_interbank_tick` (called from `on_credit_tick`;
gates internally on `credit.interbank.enabled`), `interbank_quote_risk_rate`,
and scheduler-independent agent strategy hooks
`interbank_agent_offer`/`interbank_agent_borrow`/`interbank_agent_repay`.
Principal moves lender → borrower Vault via `post_transfer`
(`interbank_lending`), never the house credit faucet; interest accrues
deterministically at the loan's risk-priced daily rate, transfers borrower →
lender (`interbank_interest`) and can route an explicit `house_fee_bps` share
to the House Treasury (`Fee`). Risk pricing adds bounded
LTV/equity/reputation premiums clamped to the configured rate bounds.
Interbank collateral uses its own isolated registry (`collateral_id =
"interbank"`) and is never stored in the house-credit account collateral
lists: house collateral removal/borrow/liquidation/retirement cannot see,
unpledge or reuse it, and interbank draw cannot reuse house-pledged collateral
or open while a house credit loan is active (house borrow is symmetrically
rejected while an active interbank loan exists). Full repayment releases the
loan's exact collateral. Unsecured credit lines (`require_collateral = false`)
have no LTV liquidation trigger and run to maturity. On due or secured
liquidation-LTV ticks the borrower's available Vault cash is applied to debt
first, then remaining loan collateral is seized in kind to the lender with
matching supply-ledger ownership transfers (no negative wallets, no money
creation, item supply conserved) and uncovered shortfall is booked as bounded
bad debt. Profile retirement/bot lifecycle settlement cancels offers and
settles active loans. State lives in `CreditState.interbank` (serde
default/skip-empty) with deterministic offer and loan ids, bounded offer/loan
retention and an idempotent per-tick index.

Routes (session cookie; `401 unauthorized` without session):

- `GET /api/credit/interbank` — `{revision, world_time_ms, interbank}` config
  caps/totals, active public-label offers, and loans where the session actor is
  lender or borrower (`InterbankOfferView`/`InterbankLoanView`; no raw actor
  ids).
- `POST /api/credit/interbank/offer` — `{amount_cents, daily_rate_bps,
  tenor_days, max_ltv_bps?}`; opens a deterministic lending/deposit offer.
- `POST /api/credit/interbank/offer/cancel` — `{offer_id}`; lender cancels.
- `POST /api/credit/interbank/draw` — `{offer_id, principal_cents,
  instance_ids?, stacks?}`; atomic draw with optional/new collateral.
- `POST /api/credit/interbank/repay` — `{loan_id, amount_cents?}`; full or
  partial repayment (interest first, then principal; full closes/releases).

**Errors:** `409 interbank_disabled` (disabled config, no state/API delta),
`400 invalid_interbank_request` (rate/tenor/LTV/principal/caps/self-borrow),
`404 interbank_offer_not_found`, `404 interbank_loan_not_found`,
`409 ltv_exceeded`, `400 invalid_collateral`, `400 insufficient_funds`, `403
profile_retired`.

### Credit insurance, guarantees and default auctions (Task T15, config-gated)

Config section `credit.insurance` (all fields defaulted; `enabled: false` by
default, omitted from serialized default rules and tiny fixtures): coverage
bounds `min_coverage_cents`/`max_coverage_cents` (1,000–5,000,000¢),
`premium_rate_bps` (500 bps per 30-day term), `min_premium_cents` (100¢),
`default_term_days`/`max_term_days` (30/90), active/global policy caps,
retained default-auction cap, `default_auction_duration_ms` (6 h) and
`default_auction_discount_bps` (1500 bps). Validation rejects inverted or
out-of-range bounds.

Engine modules: `crates/engine/src/credit/insurance/{mod,types,policy,claims,auction_bridge}.rs`. `credit::insurance` exposes
`insurance_quote_premium`, `fund_insurance_pool_external`,
`open_insurance_policy`, `renew_insurance_policy`, `cancel_insurance_policy`,
`claim_insurance_policy`, `insurance_pool_balance_cents` and
`on_insurance_tick` (called from `on_credit_tick`; gates internally on
`credit.insurance.enabled`, idempotent per tick). The explicit pool account
`credit_insurance_pool` is opened at zero balance only on enabled operations
and is funded solely by real policyholder premium transfers
(`insurance_premium`) or tracked external funding (`ExternalFlow` macro
issuance, no faucet). Premiums are deterministic integer cents; policies are
bounded by coverage <= active loan debt, one policy per loan, term/active/global
caps, and policyholder must be the loan borrower or lender. Lifecycle states are
`active`, `expired`, `cancelled` and `claimed`: cancel is policyholder-only,
active-only and non-refundable; renewal charges the premium again and extends
from the current expiry; expired policies can be renewed but not claimed.
Claims are beneficiary-only, require an active unexpired policy and a verified
default loss (`interbank` defaulted `written_off_cents`, or `house` recorded
liquidation/retirement shortfall), pay `min(coverage, loss, pool balance)` via
`post_transfer` (`insurance_claim`) and record any uncovered remainder without
ever making the pool negative; an empty pool returns `409 insurance_insolvent`.
Second claims never double-pay. Disabled config rejects explicit methods with
`409 insurance_disabled` and leaves tick/state/pool account/snapshot unchanged
(`CreditState.insurance` is serde default/skip-empty).

Default auctions: when insurance is enabled and a secured interbank loan
defaults, eligible tradable collateral is moved borrower -> lender with matching
supply-ledger ownership transfers, cleared of its interbank collateral marker
and escrowed into a `liquidation` lot owned by the lender (deterministic
`defauction_*` record linked to the loan/lot, capturing guarded collateral value
at creation; existing Lot House bids, buy-now, settlement, commissions, tape
prints and locks are reused). On settlement, lot commission routes to House
Treasury (`Fee`), seller proceeds repay the lender up to the defaulted debt,
excess proceeds above debt are refunded lender -> borrower
(`default_auction_proceeds`), and booked interbank bad debt / `written_off_cents`
are reduced by the recovered amount. Settlement preflight requires the lender
and (when surplus is due) borrower Vault accounts to be valid before any lot
mutation; if the borrower account is missing, the purchase fails atomically and
the lot remains live/cancellable (retired borrower profiles remain valid refund
recipients; an unexpected post-commit transfer failure routes surplus to the
House Treasury fallback rather than recording an unpaid refund). If an active
guarantee policy matches the loan/lender, the remaining shortfall is paid from
the pool bounded by coverage and pool balance (`insurance_claim`) exactly once.
Expiry with no sale or operator cancel returns escrowed collateral to the
lender, marks the auction closed (`unsold`/`cancelled`), and credits the
captured collateral value against `written_off_cents` / interbank bad debt
(bounded by the debt), so guarantee claims only cover the remaining unsecured
shortfall and never double-recover retained collateral; direct-seizure fallback
while insurance is enabled also credits seized collateral value before claims.
Player cancellation of default auction lots is rejected. Policy renewal
revalidates that the referenced interbank/house loan is still active (expired
or active policies on defaulted/repaid/closed loans cannot be renewed then
claimed). No new HTTP routes are added for T15; all operations are
engine/config primitives.

**Errors:** `409 insurance_disabled`, `400 invalid_insurance_request`,
`404 insurance_policy_not_found`, `409 insurance_insolvent`.

## Economy ledger and agent business flows (Task T14)

Account ledger endpoint (session cookie): `GET /api/me/economy/ledger` returns
only the active profile's own entries sorted newest id first, with the shared
`{items, total, limit, next_cursor, has_more}` envelope (`limit` default 50,
capped 200, `limit=0` invalid; flexible filters `wallet=market|vault`,
`kind=<snake_case kind>`, cursor `p:<offset>`). Items expose `{id, at_ms,
world_time_ms, wallet, amount_cents, balance_after_cents, kind, note,
counterparty}` where `counterparty` is the public label of the other party,
`note` is human-readable public copy (transfer notes include public names/USD;
some system notes such as investor contributions are label-only while the USD
amount is always in `amount_cents`), and raw references, other profiles'
entries and private identifiers are never returned. Errors: `401
unauthorized`, `400 invalid_request`, `409 no_active_session`/`session_mismatch`,
`403 profile_retired`, `500 internal_error`. The `/ledger` web page and the
operator Control Room `Ledger explorer` tab render
`components/economy/LedgerExplorer.tsx` with formatted USD, kind/wallet
filters, pagination, loading/empty/error states and accessible table semantics;
the operator tab uses `mode="operator"` against the full ledger endpoint.

Agent business flows (config-gated by `simulation.agent_business`, default
`enabled: false`) live in `crates/engine/src/economy/business.rs`:
deterministic scheduled operating costs, payroll, dividends and external
investor contributions/buybacks. Costs/payroll/dividends are conserved
transfers between existing accounts (or tracked external remittances for
external holders); external contributions use tracked
`ExternalFundingKind::InvestorContribution`/`LedgerKind::InvestorContribution`;
buybacks use `LedgerKind::InvestorBuyback` bounded by remaining contributed
capital and caps. A minimal per-agent share register
(`BusinessState.ownership`, separate from T32 firm career/ownership metadata)
drives dividend allocation; unallocated remainder (including self-held shares)
stays with the agent and never creates fake self-transfer ledger entries.
Scheduled dividends distribute `dividend_payout_bps` of the current positive
realized `PnL` each interval (a fraction of remaining cumulative PnL because
prior dividends reduce net worth/PnL); actor-keyed business maps are pruned
deterministically to bounded sizes. `AgentFinancials` exposes live
`operating_costs_cents`, `payroll_cents`,
`dividends_cents`, `investor_contributions_cents` and
`investor_buybacks_cents`; every cost/payroll/dividend/contribution/buyback
flow immediately refreshes live wallets, PnL, stored risk budgets, leaderboard
and rival snapshots, and ledger entries. Disabled config returns `409 business_disabled` for
explicit operations and leaves tick/state/snapshot unchanged. New ledger kinds
`operating_cost`, `payroll`, `dividend`, `investor_contribution`,
`investor_buyback`, `interbank_lending`, `interbank_repayment`,
`interbank_interest`, `insurance_premium`, `insurance_claim` and
`default_auction_proceeds` are filterable in both ledger endpoints.

## Deep fundamentals and derivative instruments (Tasks T44/T45, engine-only)

Tasks T44/T45 are implemented as engine-only, config-gated APIs in this
release; no HTTP routes, DTOs or web panels are added. Disabled defaults leave
snapshots byte-identical (fields omitted while empty) and return no state/API
delta; the server only maps the new engine error codes (`400
invalid_instrument`, `404 instrument_not_found`, `409 instrument_disabled`,
`409 instrument_cap_exceeded`) and exposes the additive money-supply field
above.

- **T44 deep fundamentals** (`crates/engine/src/valuation/fundamental/`,
  `crates/engine/src/sim/{forecast,hedge}.rs`): `simulation.fundamentals`
  gains optional booleans `demand_cycles_enabled` and
  `forecast_tracking_enabled` (both default false and omitted from serialized
  defaults). When enabled, deterministic cycle/demand shocks and supply shocks
  move fundamental anchors/agent fair values within existing collars;
  `record_fundamental_demand_shock`, `record_fundamental_supply_shock`,
  `fundamental_series` (bounded <= 120 points) and `fundamental_metrics`
  expose observable state. `record_analyst_forecast`,
  `update_analyst_forecasts`, `latest_analyst_forecast`,
  `analyst_forecast_stats` and `analyst_forecast_metrics` track bounded
  pending forecasts and per-firm accuracy/bias/score for T56 public display
  (`ForecastState` omitted while empty, hard caps 128 pending / 256 stats,
  idempotent per-tick hook). `plan_portfolio_hedge` / `execute_portfolio_hedge`
  are manual-only engine APIs (not auto-scheduled by the simulation tick) that
  trim over-cap SKU exposure through normal Market IOC sells with real
  accounts/fees/ledger and rebalance cadence (omitted defaults/disabled
  configs return `None` and mutate nothing).
- **T45 derivative instruments** (`crates/engine/src/instruments/`): optional
  `simulation.instruments` config section (default disabled and omitted from
  serialized defaults) with `max_instruments`, `max_basket_legs`,
  `max_position_cents`, `max_pool_cents`, `max_payout_cents`, `fee_bps` and
  price bounds validated in domain/importer. `create_index_instrument`
  (weighted basket legs summing 10 000 bps), `create_event_instrument`
  (event-linked/oracle hook), `preview_instrument_trade` /
  `execute_instrument_trade` (integer CPMM YES/NO shares, Vault Balance debit,
  House fees), `settle_instrument`, `void_instrument`,
  `set_instrument_oracle_outcome`, `observe_instruments` and
  `on_instruments_tick` implement real collateral escrow, deterministic
  settlement/refund and bounded state (<= 64 price points, <= 256 events,
  <= 128 positions per instrument). Ledger kinds `instrument_escrow`,
  `instrument_trade` and `instrument_settlement` are filterable in ledger
  endpoints; instrument pool+collateral escrow is counted in
  `instrument_pools_cents` for money-supply conservation. Hydration preserves
  and clamps non-empty escrow-backed state even if rules disable instruments
  (blocking new creation/trading while allowing existing contracts to
  settle/void; oversized non-empty position sets fail closed). T57 can create
  event contracts and feed oracle/observed outcomes through the exposed hooks.

## Office / HQ (Task 10, cosmetic)

Engine modules: `crates/engine/src/office/{mod,state,ops,views}.rs`; routes:
`crates/server/src/routes/office.rs`. Cosmetic-only state parsed from
`office.json` (7 themes, 14 furniture, 14 decor/trophies, slot schema,
guestbook templates). Layouts persist in the world snapshot; unlock rules
(`default`, `path`, `achievement`/`title`, `contact_trust`, `campaign_chapter`,
`division`) are evaluated server-side. Up to 12 display slots reference owned
inventory instances/stacks; displaying never locks items or affects valuation,
ownership or locks, and slots are hidden from views immediately and cleared by
the tick hook when an item leaves inventory. Office actions emit **zero**
ledger/tape/MIB/league/valuation side effects (only world revision changes).

- `GET /api/office` — requires session; `{revision, world_time_ms, office:
  OfficeView}` (layout, resolved `display_items`, guestbook, visits, catalog
  with `unlocked` flags).
- `PUT /api/office/layout` — requires session; body `{theme, furniture:
  {slot: itemId}, wall: [string|null] x4, floor: [string|null] x4,
  trophies: [string|null] x12, display: [{kind: "instance"|"stack", id,
  sku?}|null] x12}`. Returns `{revision, world_time_ms, layout, office}`.
- `GET /api/office/public/{profileId}` — public; `OfficePublicView` (name,
  avatar, theme, furniture/decor/trophies, displayed item names/skus, guestbook
  notes, visits). Never exposes balances, inventory beyond displayed items,
  quiet data or ledger/private fields. Missing → `404 profile_not_found`.
- `POST /api/office/refresh-guestbook` — requires session; generates bounded
  deterministic notes from unlocked contacts/rival firms based on public office
  contents; returns `new_notes` and `office`.
- `POST /api/office/visit` — requires session; body `{profile_id}`; increments
  the cosmetic visits counter and returns the public office view.

**Errors:** `409 office_item_locked` (+ `item_id`), `400
invalid_office_layout`, `400 office_item_not_owned` (+ `item_id`), `404
profile_not_found`, `401 unauthorized`.

## Trade Journal annotations (Task 16)

Task 16 R5 allows minimal profile-scoped persistence for trade journal
annotations (strategy tags, notes and thesis). These endpoints are purely
cosmetic per-profile metadata used by the `/journal` page; they never mutate
balances, holdings, economic rules, tape, MIB, leagues or valuations. The
journal entry list itself is reconstructed read-only on the client from
existing public tape / private Quiet history / own profile APIs, and the
annotations below are joined onto those entries by the client-provided
`entry_id` (`tape-123`, `quiet-qled_000001`, …).

All routes require the active session cookie. Errors: `401 unauthorized`,
`409 no_active_session`/`session_mismatch`/`profile_retired`,
`400 invalid_trade_journal` (id/tag/text validation or per-profile cap),
`500 internal_error`.

- `GET /api/trade-journal` — returns `{revision, world_time_ms, profile_id,
  items: [TradeJournalAnnotation], total}` sorted by `entry_id`. Annotation
  shape: `{entry_id, tags: string[], note, thesis, updated_at_ms}`.
- `PUT /api/trade-journal/{entry_id}` — body `{tags?: string[],
  note?: string, thesis?: string}`; omitted fields keep their stored value.
  `entry_id` is trimmed, 1–120 chars of `[A-Za-z0-9_.:-]`. Up to 8 unique
  case-insensitive tags (≤24 chars each), note/thesis ≤2000 chars (newlines
  and tabs allowed, other control characters rejected), up to 500 annotated
  entries per profile. Returns `{revision, world_time_ms, note}` and persists
  the world snapshot. A no-op update (validated values identical to the stored
  annotation) returns the stored annotation unchanged with its original
  `updated_at_ms`, does not bump `revision` and does not persist or broadcast.
- `DELETE /api/trade-journal/{entry_id}` — removes the annotation; returns
  `{revision, world_time_ms, entry_id, removed}` (idempotent; no revision bump
  when absent).

## Simulation, bots, regimes, catch-up and Offline Report (Task 11)

Engine modules: `crates/engine/src/sim.rs` + `sim/{catchup,watchlist}.rs`,
`sim/offline/`, `sim/regime/`, `sim/bots/{mod,venues/,init/,actions/,archetypes/}`;
server hooks: `crates/server/src/clock.rs`, `routes/session.rs`,
`routes/world.rs`, `routes/sim.rs`.

### Tick pipeline and ordering contract

`sim::advance_ticks_with_context(world, ticks, &SimContext) -> SimDelta`
(and `sim::advance_ticks`) is pure, deterministic and free of I/O/SSE. For each
crossed tick boundary (with `world.world_time_ms` temporarily set to the tick
boundary `tick_end_ms`, restored to the batch end after the loop):
1. schedule boundaries via `on_week_boundary` before `on_day_boundary`
   (idempotent watermarks), 2. `on_venues_tick` (expiries, Quiet Desk, lots),
  3. `on_sim_bots_actions` (observations/actions for market makers, flippers,
   snipers, collectors, whales, casual cohorts, unboxers/alchemists, analysts
   and rival capital-war responses, all through real engine operations),
  4. `on_vault_tick` (Task 6 semantics preserved: meta/intake states,
   promos/house/provenance/quota every tick), 5. `on_credit_tick` (interest
   accrual, margin calls/cures, liquidation), 6. `on_market_tick` (MIB collector,
   reference/FVM), 7. `on_world_events_tick` (director/news/rivals/analyst/
   league, active event kinds R10), 8. `on_predictions_tick` (ensure/observe/
   close/resolve), 9. `on_sim_regime_tick` (index, smoothed regime
   probabilities, whale footprint detection from public fills, float
   estimates), 10. `on_sim_watchlist_tick` (price/promo alerts), 11.
   `on_sim_bots_maintenance` (periodic bankruptcy/entrant handling, league bot
   snapshots/firm reports), 12. `on_office_tick` (display cleanup), 13.
   `on_progression_tick` **LAST**. All hooks (including bots actions,
   maintenance, watchlist alerts and catch-up steps) are idempotent per tick
   index; repeated calls for the same tick do not double-trade, double-charge
   budgets, double-alert or double-liquidate. Watchlist seen-promo state keeps
   active promo ids plus a bounded (64) ended-promo history and prunes stale
   ids every tick. League inactivity uses exact real profile action counts
   (`Profile.action_week`/`action_week_count`/`action_total` plus active
   session `action_count`), honoring configured thresholds greater than one.

Bots start lazily on the first tick when a non-retired profile exists, seeded
from `firms.json` + config counts/capital tiers for that difficulty (analyst
personas added; 20–40 bots): finite Market/Vault balances in
`venue_accounts` (single source of truth synced with `market.actor_cash`, so
passive market fills credit proceeds exactly once into the venue account and
bot net worth; the retired backed Market Maker actor `market_maker_core` is
never seeded or funded), seeded inventory with basis, strict weekly budgets
(`weekly_spent_cents <= weekly_budget_cents` invariant; buy orders pre-check
and reserve budget on placement with unfilled-portion refunds on cancel; every
taker/venue action rejects over-budget and refreshes remaining budget per
trade), focus SKUs, deterministic memory/bias, P&L, status
(`active`/`former`), Armory passes/redemptions via Task 8 actor hooks, bot
credit borrow/repay through the same Lombard rules/limits and real
bot-initiated participation in Exchange offers/partner trades (including Trade
Desk), OTC quotes/execution, Quiet Desk indications/deals, Bundle Lot
creation/purchase, Collector Auction consignment/bids/buy-now, Liquidation lot
bids and Collector Circle certification. The seeded Task 7 Exchange partner
actors (`bot_collector`/`bot_flipper`/`bot_whale`/`bot_sniper`) are unified
with corresponding simulation firms so hooks and bot wallets/inventory share
state. Initial market-maker quotes and collector wanted ads are seeded
deterministically. Ordinary bot bankruptcy cancels orders, liquidates through
VAULT730/liquidation lots, triggers the Task 9 obituary/wire and marks the
firm former; a funded replacement entrant appears after 7 game days.

Regime states are `calm`, `bull`, `euphoria`, `fear`, `crash`, `recovery` with
smoothed integer probabilities summing to 10 000 bps, bounded index history,
public whale alerts (from public fills/24h net accumulation only), and bounded
public Supply/Float estimates. The live `RegimeState` feeds world-event
director macro/flash selection weights, Vault clearance promo candidate
weights/discounts and newsroom editorial `tone`/daily pulse copy.

### Routes and status extensions

- `GET /api/world/status` additionally returns `catchup_progress`, `regime`,
  `regime_probabilities_bps`, `index_summary` (see Bootstrap section).
- `POST /api/session/select` uses deferred chunked catch-up when offline real
  time maps to more than 2 game ticks (1–2 ticks stay synchronous): response
  returns immediately with
  `session.catching_up = true`, `offline_report_pending = true` and planned
  `offline.{elapsed_real_ms, game_ms, ticks, world_time_ms}`; a background task
  advances chunks (~10 ticks), yields between chunks so APIs stay responsive,
  broadcasts throttled `catchup_progress` (≤4 Hz), persists periodic
  revision-neutral checkpoints, then `session` (`reason: "catchup_completed"`)
  and `offline_report` (`ready: true`, no private payload) and stores the
  Offline Report. While `catching_up`, writable-session requests and concurrent
  session select/leave return `409 catching_up`, public and session-scoped
  read-only GETs remain available (the session exists), and the clock ticker
  skips online advancement; the idle watchdog does not end a catching-up
  session. Catch-up progress carries the owning session token (or a restart
  recovery origin); restart recovery clears the active session and processes up
  to the bounded startup budget (default 32 ticks, `STARTUP_CATCHUP_MAX_TICKS`)
  synchronously, deferring the remainder to the same background worker with
  persisted checkpoint progress and resuming exactly once on another restart.
  While startup recovery runs, `/api/world/status` reports `catching_up: true`
  with `active_session: null` and `catchup_progress`; public read-only GETs stay
  available, session-scoped GETs return `409 no_active_session`, and profile
  creation, session select/leave and writable routes return `409 catching_up`.
  Zero-tick/sub-tick/1–2 tick catch-up completes synchronously and embeds
  `offline_report` summary in the select response. Exact x1 catch-up uses the
  same `advance_ticks` pipeline and is snapshot-equivalent to live x1 (same
  seed/commands) apart from session/catch-up metadata; bounded restart
  recovery with checkpoints/worker drain produces the same final tick state,
  revision and tape metadata as unbounded recovery (checkpoints persist without
  bumping the simulation revision), and graceful shutdown cancels/awaits the
  catch-up worker before the single final snapshot so progress is resumable
  with no stale overwrite.
- `GET /api/offline-report` — requires session; returns `{revision,
  world_time_ms, report: OfflineReport|null}`. The bounded latest report per
  profile includes elapsed real/game time, ticks, balances/escrow/net worth/
  inventory/prediction/debt before/after, external inflow delta, realized/
  unrealized P&L delta, fees paid, fills (tape prints involving the profile
  with venue/price/qty/role), ledger summary by kind, expired exchange offers,
  expired wanted ads, ended lots, watchlist alerts + watched promos, regime/
  index history and regime changes, headlines (bounded 20), new Gazette issue
  numbers, armory pass/redemption/rotation events, margin call/cure and
  liquidation events, public quiet leak headlines, locker/auto-file journal
  events, bounded notifications, and `acknowledged`.
- `POST /api/offline-report/ack` — requires session; marks the latest report
  acknowledged; returns updated report.
- `GET /api/regime` — public; `{revision, world_time_ms, regime, index_history,
  whale_alerts, bots: {initialized, difficulty, active_count, total_actions,
  total_bankruptcies}}`.
- `GET /api/float/{sku}` — public; `{revision, world_time_ms, float:
  FloatEstimate}`. `estimated_float_units` and `float_units` are ledger-derived
  live non-house circulating units (`live_units - house_units`); additive
  ledger/supply fields are `minted_units`, `burned_units`, `live_units`,
  `player_units`, `agent_units`, `house_units`, `venue_units`, `unique_units`,
  `escrowed_units`, `locked_units`, `collateral_units` and
  `lazy_baseline_units`, alongside `vault_stock_units`, `recent_buy_units`,
  `recent_sell_units`, `volume_24h_cents`, `updated_at_ms`; unknown SKU →
  `404 sku_not_found`.
- SSE `/api/events` carries at most ~4 updates/second (`tick`, `session`,
  `revision`, `catchup_progress`, `offline_report` ready flag) with
  epoch-qualified monotonic `<boot-epoch>-<seq>` `id:` frames, bounded
  `SSE_REPLAY_EVENTS` `Last-Event-ID` replay within one epoch and explicit
  `resync_required` on malformed/evicted/future/epoch-mismatch/lagged streams;
  it never contains Quiet Ledger details, private top-ups, balances or Offline
  Report payloads. Quiet settlements still produce no public tape prints/newsroom
  data until a deterministic leak record is consumed (R9).

### Task 11 error additions

`404 prediction_market_not_found` is shared with Task 10; server catch-up gate
adds `409 catching_up` for writable-session mutations while `catching_up` is
true (and for concurrent select/leave). No new content/config data files are
required; `domain::content::config` now parses the existing `credit` and
`predictions` sections with serde defaults.

### Performance budgets (R11, measured release build)

Release benchmark budgets (documented and covered by timed tests where
practical; debug tests use looser guards). Historical R11 budget figures
(12 s / 2.5 s / 60 s) were measured on the curated 4,108-SKU engine world and
are superseded as active guards by the hardware-calibrated `sim_flow` release
limits (15 s / 90 s / 420 s per `docs/TESTING.md`). The production `data/`
catalog now has 38,330 SKUs (9.3× larger) and the server perf test enforces
separate full-catalog budgets:
- Curated-world engine test: x1000 one game day (288 ticks) active release
  guard ≤ 15 s (historical R11 ≤ 2.5 s; measured 1.05 s on the reference
  container), debug guard ≤ 120 s.
- Full-catalog server perf test (`crates/server/tests/perf.rs`, seed 730,
  1,000 active agents): x1000 one game day release ≤ 120 s (measured
  37.2–56.9 s); 7-day offline catch-up (2 016 ticks, x1) release ≤ 600 s
  (measured 222.6–314.6 s); canonical JSON snapshot `< 96 MiB` (measured
  59,126,450 B / ~56.4 MiB) and compressed stored snapshot `< 32 MiB`
  (measured 4,184,687 B).
- Curated-world engine test 7-day offline catch-up (2 016 ticks, x1): active
  release guard ≤ 90 s (historical R11 ≤ 12 s; measured 8.07 s); debug
  one-day guard ≤ 90 s (same `sim_flow` limit for debug and release).
- 30-day offline catch-up (8 640 ticks, x1, curated engine test): active
  release guard ≤ 420 s (debug ≤ 600 s; historical R11 ≤ 60 s; measured
  46.09 s); run via
  `cargo test --release -p engine --test sim_flow release_30_day --ignored
  --nocapture`.
- Market state retains open orders plus at most 1 000 terminal orders (oldest
  unreferenced history pruned past a hysteresis threshold) so book scans stay
  bounded across long catch-ups without dropping open orders or active
  ladder/iceberg children.
Vault tick orchestration preserves Task 6 per-tick semantics; hot loops avoid
per-SKU string cloning, precompute composite metadata and bound watchlist,
promo and terminal-order histories rather than throttling semantics.
