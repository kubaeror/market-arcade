# VAULT730 API

Conventions shared by every endpoint; Task 4 established the bootstrap,
session, world, code, operator, SSE and media contracts. Later tasks extend
this file with their own route sections.

## Conventions

- Base path: everything lives under `/api` (served same-origin through Caddy
  and the Vite dev proxy). Static catalog images live under `/images/{file}`.
- Requests and responses are JSON (`Content-Type: application/json`). Bodies
  are capped at **64 KiB**; larger bodies return `413 payload_too_large`
  (`code: "payload_too_large"`). Malformed JSON returns `400
  invalid_request`; a missing/incorrect content type returns `415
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
- Mutations return at least `revision` plus their result.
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

### Authentication

- **Session cookie:** `vault_session` is an HMAC-SHA256 signed, HttpOnly,
  `SameSite=Lax`, `Path=/` cookie carrying `{ profile_id, session_id,
  issued_at_ms }` (opaque base64url value). It is set by `POST
  /api/session/select` and cleared by `POST /api/session/leave`. `Secure` is
  added when the request arrives through HTTPS (`X-Forwarded-Proto: https`).
  It only grants access while it matches the single active session; a missing
  or tampered cookie returns `401 unauthorized`, a stale-but-valid cookie
  returns `409 session_mismatch` or `409 no_active_session`.
- **Operator bearer:** `/api/operator/*` requires `Authorization: Bearer
  <OPERATOR_KEY>`, compared in constant time (SHA-256 digests). Missing or
  malformed Authorization returns `401 unauthorized`; a wrong token returns
  `403 forbidden`. Operator mutations are logged with `tracing::info!` (never
  logging the key). `OPERATOR_KEY` and `SESSION_SECRET` are required env vars
  at process startup.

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
  "catching_up": false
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

## Health

### `GET /api/health`

Liveness plus database reachability. No auth.

**200 OK**

```json
{ "status": "ok", "version": "0.1.0", "database": "ok" }
```

`database` is `"ok"` when the last bounded `SELECT 1` probe succeeded and
`"unavailable"` when no database is configured or the probe failed. `status`
is `"ok"` while the process serves requests.

## Bootstrap & world

### `GET /api/bootstrap`

Public config subset for the app shell and profile picker. No auth.

**200 OK**

```json
{
  "catalog_version": "1.0.0",
  "content_version": "1.0.0",
  "catalog_counts": {
    "categories": 10,
    "rarities": 10,
    "collections": 18,
    "base_items": 153,
    "skus": 1233,
    "containers": 14
  },
  "content_counts": {
    "contacts": 12,
    "quests": 271,
    "titles": 26,
    "world_events": 10,
    "flash_events": 16,
    "macro_events": 5,
    "predictions": 6,
    "rival_challenges": 8,
    "firms": 28,
    "office_items": 30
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
  "server_time_ms": 1766210000000
}
```

`active_session` is either `null` or a `SessionInfo`. Exact catalog/content
counts reflect the loaded data files.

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

`speed` is the active session speed or `1` while idle. `last_catchup` is
`null` until an offline catch-up has run. `catching_up` is a Task 4
placeholder (always `false`; Task 11 fills real catch-up).

## Profiles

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
`active_profile`); `413 payload_too_large`; `500 persistence_failed`.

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
SameSite=Lax; Max-Age=86400[; Secure]`)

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
  "world_time_ms": 1766210120000
}
```

**Errors:** `404 profile_not_found`; `409 session_active` (+
`active_profile`), `409 profile_retired`; `500 persistence_failed`.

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
session_mismatch`, `409 profile_retired`; `500 persistence_failed`.

### `POST /api/session/heartbeat`

Records a heartbeat for the active session; the idle watchdog ends the
session after `session.inactive_end_seconds` (30 s) without one and returns
speed to x1. Cookie auth required. Does not change `revision` or persist by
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
`409 session_mismatch`, `409 profile_retired`; `500 persistence_failed`.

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
  "recent_notifications": [
    {
      "id": 1,
      "at_ms": 1766210000000,
      "world_time_ms": 1766210000000,
      "kind": "code_redeemed",
      "title": "Code redeemed",
      "message": "Code VAULT-ABCD-2345 credited to your market balance.",
      "read": false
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

`net_worth_cents` is the Task 4 basic net worth: available wallets + escrow +
placeholder inventory FVM (`inventory_fvm_cents`, 0 until Task 6) − debt.
`recent_notifications` and `recent_journal` keep up to 20 newest entries
(engine bounds full histories to 100/200 per profile). `contacts` is keyed by
the twelve fixed contact ids. `lock_rules` are the active game-time lock
durations (purchase 30 game minutes, reward 6 game hours, offer expiry 12
game hours) plus the default trade-lock multiplier in bps.

**Errors:** `401 unauthorized`; `409 no_active_session`, `409
session_mismatch`, `409 profile_retired`.

## Voucher codes (player)

### `POST /api/codes/redeem`

Redeems an operator voucher code for the profile in the active session.
Requires the valid active-session cookie. The code is trimmed and uppercased;
checks run in order: format/existence, revoked, real-UTC expiry
(`expires_at_ms`), profile non-retired, per-profile once, global redemption
limit. On success the nominal amount is credited in full (no fee) to the
code's wallet, a `CodeRedeem` ledger entry is appended, a notification and
journal entry are recorded, `external_inflow_cents` grows, the snapshot is
persisted and a `notification` SSE event is broadcast.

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
| 500 | `persistence_failed` | Snapshot could not be saved |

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
invalid_code_definition`; `409 code_exists`; `500 persistence_failed`.

### `POST /api/operator/codes/{code}/revoke`

Revokes a code (case-insensitive, normalized). Idempotent; returns the code
with `revoked: true` and `status: "revoked"`. Broadcasts a `revision` event.

**200 OK:** `{ "revision": 11, "code": CodeView }`

**Errors:** `400 invalid` (malformed code string), `404 code_not_found`;
`500 persistence_failed`.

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

Soft-deletes a profile atomically: ends its session if active (speed → x1,
`session_ended_at_ms` set), marks `retired` with `retired_at_ms`, removes it
from the public picker/ranking, keeps ledger/journal/history under the stable
id, and frees the display name for reuse. Later tasks hook cancellation of
open orders/offers/escrow into this same engine operation; Task 4 has no such
subsystems yet. Broadcasts a `session` event when the active session ended,
otherwise a `revision` event.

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
persistence_failed`.

### `POST /api/operator/world/reset`

Dangerous **dev/test only** reset: verifies `confirm == "RESET"`, builds a
brand-new world (fresh seed unless `seed` is supplied; empty profiles/codes/
ledger, revision `1`), clears the stored snapshot and saves the new one, and
broadcasts a `session` event with `reason: "world_reset"`. Any active session
is discarded.

**Request:** `{ "confirm": "RESET", "seed": 999 }` (`seed` optional u64)

**200 OK:** `{ "revision": 1, "seed": 999, "world_time_ms": 1766210000000,
"server_time_ms": 1766210000000 }`

**Errors:** `400 confirmation_required`; `500 persistence_failed` /
`invalid_config` / `internal_error`.

### `GET /api/operator/world`

Operator summary of the single world.

**200 OK**

```json
{
  "revision": 5,
  "schema_version": 1,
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
(not revoked, expired or exhausted).

## Server-Sent Events

### `GET /api/events`

No auth. Returns `Content-Type: text/event-stream`. Immediately sends an
initial `revision` snapshot event, then broadcasts live JSON payloads as
default SSE `data:` frames (no custom event name; parse `JSON.parse(event.data)`
and switch on `type`). A comment keepalive (`: keepalive`) is sent every 15 s.
Clients should refetch via TanStack Query when the revision changes and fall
back to `GET /api/world/status` after reconnect/gaps.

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
- `session` — session started/left/speed changed/idle timeout/profile retired/
  world reset: `{ "type":"session", "revision", "reason", "active": SessionInfo|null,
  "speed", "world_time_ms", "ended_session_id"?, "ended_profile_id"? }`.
  Reasons: `session_started`, `session_left`, `speed_changed`, `idle_timeout`,
  `profile_retired`, `world_reset`.
- `notification` — code redeemed: `{ "type":"notification", "revision",
  "profile_id", "notification": { "id", "kind", "title", "message" },
  "world_time_ms" }`.
- `revision` — profile created, code created/revoked, or non-active profile
  retired: `{ "type":"revision", "revision", "world_time_ms"?, "reason",
  "profile_id"?, "code"? }`.

## Static media

### `GET /images/{file}`

Serves a catalog image from `DATA_DIR/images` (read-only). No auth. Only
filenames referenced by the loaded catalog plus `placeholder-item.svg` are
served; any other name, path separator, `..`, leading dot or unsupported
extension returns `404` with the structured envelope (`code:
"image_not_found"`). Traversal attempts are rejected.

**200 OK** headers: `Content-Type` from extension (`image/png`, `image/jpeg`,
`image/webp`, `image/svg+xml`, `image/gif`), `Cache-Control: public,
max-age=86400`, `X-Content-Type-Options: nosniff`. Body is the raw image
bytes.

## Background tasks & persistence (Task 4 notes)

- **Clock ticker** runs every 250 ms and, while a session is active, advances
  virtual time by real elapsed × speed through the engine clock hook; when
  tick boundaries cross it persists the snapshot and broadcasts a `tick`
  event. At x1000 the engine may cross several ticks per real second; the
  Task 4 simulation hook (`engine::sim::advance_ticks`) only counts processed
  ticks and is replaced in Task 11.
- **Idle watchdog** runs every second and ends an active session after
  `session.inactive_end_seconds` (30 s by default) without a heartbeat,
  returning speed to x1, persisting and broadcasting an `idle_timeout` session
  event.
- **Persistence:** PostgreSQL `world_state` table (single row `id = 1` with
  `revision BIGINT`, `saved_at TIMESTAMPTZ`, `state JSONB`), migrations
  embedded and run at startup. Saves are serialized and use an optimistic
  revision check (`WHERE world_state.revision < EXCLUDED.revision`). Startup
  loads the snapshot, rejects a newer `schema_version`, recovers any persisted
  active session by clearing it and catching up elapsed real time offline at
  x1, and saves an initialized world when no row exists. Without a reachable
  database the API boots with an in-memory store and `/api/health` reports
  `database: "unavailable"`. Graceful shutdown persists the final snapshot
  when dirty.
