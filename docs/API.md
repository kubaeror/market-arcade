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
(no floats). After the catalog loads, all 1,233 SKUs already report seed,
reference and FVM prices even with an empty book.

### Market error codes

In addition to the shared auth/session/persistence codes:

| Status | `error.code` | When |
| --- | --- | --- |
| 404 | `sku_not_found` | Unknown SKU on any Market route/preview/order |
| 404 | `order_not_found` | Unknown order or order owned by another profile |
| 404 | `ladder_not_found` | Unknown ladder or ladder owned by another profile |
| 409 | `order_not_open` | Cancelling an already filled/cancelled order (or skipped preview) |
| 409 | `order_limit` | Owner reached `risk_caps.max_pending_orders` (ladder checks all children) |
| 400 | `invalid_price` | Missing/non-positive/overflowing price or missing market confirm price |
| 400 | `invalid_qty` | Zero/negative/excess quantity, malformed instance selection |
| 400 | `invalid_side`, `invalid_order_kind`, `invalid_distribution` | Unknown vocabulary keyword |
| 400 | `invalid_iceberg`, `invalid_ladder`, `invalid_basket` | Malformed advanced order request |
| 400 | `insufficient_funds` | Buyer lacks cash; adds `required_cents`, `available_cents` |
| 400 | `insufficient_items` | Seller lacks unlocked/un-escrowed units; adds `sku`, `requested`, `available` |
| 400 | `item_locked` | Selected item is under a trade lock; adds `item_id`, `unlock_at_ms` |
| 400 | `self_match` | Market IOC order would only match the same owner's resting orders |
| 400 | `no_liquidity` | Market IOC confirm cap matches no resting liquidity |
| 400 | `invalid_sort` | Unknown `sort` on `/api/market/items` |
| 400 | `invalid_interval` | Candles `interval` is not `5m`, `1h` or `1d` |
| 400 | `invalid_venue` | Unknown `venue` filter on tape/trades |
| 413/415 | `payload_too_large`/`unsupported_media_type` | Shared body/content-type rules |

### `GET /api/market/items`

Public paginated SKU catalog + live market summary. Query parameters:

- `search` (case-insensitive substring of SKU/base/display name),
- `category`, `rarity`, `collection` (base collection id), `wear`, `edition`,
- `price_min_cents`, `price_max_cents` (effective price = best ask if present,
  otherwise current reference price),
- `float_min_micro`, `float_max_micro` (range overlap; stackables excluded when set),
- `only_discounted` (best ask below reference, discount > 0),
- `only_with_orders` (best bid or ask exists),
- `sort`: `best_price` (default, alias `price_asc`), `price_desc`,
  `biggest_discount`, `biggest_spread`, `newly_listed`, `top_volume`
  (tie-break SKU ascending),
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
      "image": "sticker-34.png",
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
      "best_ask_cents": null,
      "mid_cents": null,
      "spread_bps": null,
      "change_24h_bps": null,
      "change_7d_bps": null,
      "volume_24h_qty": 0,
      "volume_24h_gross_cents": 0,
      "sparkline": [],
      "discount_vs_reference_bps": null,
      "demand": null
    }
  ],
  "total": 1233,
  "page": 1,
  "per_page": 24,
  "total_pages": 52,
  "revision": 12,
  "world_time_ms": 1766210000000
}
```

`min_float_micro`/`max_float_micro` come from the SKU variant range. `demand` is
a documented placeholder (`null` until Task 6 meta data exists).
`discount_vs_reference_bps = round((reference − best_ask) × 10 000 / reference)`
when an ask exists. `sparkline` is up to 48 recent 5-minute candle closes
(oldest to newest).

**Errors:** `400 invalid_sort`, `400 invalid_request`.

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
      "image": "skin-24736fc09703.png",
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
  "revision": 12,
  "world_time_ms": 1766210000000
}
```

**Errors:** `404 sku_not_found`.

### `GET /api/market/items/{sku}/book`

Public aggregated order book, top `depth` levels per side (default 20, max
100), **iceberg tips only** (hidden reserves never appear). Optional session
cookie marks own quantity per level and adds `own_orders`.

**200 OK**

```json
{
  "sku": "sticker-34_stack",
  "bids": [
    { "price_cents": 50, "qty": 2, "order_count": 1, "cumulative_qty": 2, "own_qty": 0 }
  ],
  "asks": [
    { "price_cents": 100, "qty": 2, "order_count": 1, "cumulative_qty": 2, "own_qty": 2 }
  ],
  "best_bid_cents": 50,
  "best_ask_cents": 100,
  "mid_cents": 75,
  "spread_bps": 6666,
  "last_price_cents": null,
  "reference_price_cents": 33,
  "fvm_cents": 33,
  "own_orders": [/* OrderView[] when authenticated, else [] */],
  "revision": 12,
  "world_time_ms": 1766210000000
}
```

**Errors:** `400 invalid_request`; `404 sku_not_found`.

### `GET /api/market/items/{sku}/trades`

Public recent public prints for a SKU. Accepts the same filters as
`GET /api/tape` (`venue`, `big_only`, `from_ms`, `to_ms`, `limit`, `before_id`);
`sku` is forced to the path value. Response is a `TapeResponse` envelope
(`items`, `total`, `next_cursor`, `revision`, `world_time_ms`).

**Errors:** `400 invalid_request`, `400 invalid_venue`; `404 sku_not_found`.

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

**Errors:** auth/session errors; `404 sku_not_found`; `400 invalid_price`,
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
purchase lock (`unlock_at_ms`); locked items cannot be listed or sold.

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

**Errors:** auth/session errors; `404 sku_not_found`; `400 invalid_price`,
`invalid_qty`, `invalid_order_kind`, `invalid_side`, `invalid_iceberg`,
`insufficient_funds`, `insufficient_items`, `item_locked`, `self_match`,
`no_liquidity`; `409 order_limit`; `500 persistence_failed`.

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
`500 persistence_failed`.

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

`LadderView` includes `id`, `owner_id`, `sku`, `side`, `total_qty`,
`start_price_cents`, `end_price_cents`, `steps`, `distribution`,
`created_at_ms`, `cancelled`, `cancelled_at_ms`, derived `status`
(`open`|`partial`|`filled`|`cancelled`), `filled_qty`,
`remaining_escrow_cents`, `remaining_escrow_units`, and `children[]`
(`order_id`, `price_cents`, `qty`, `filled_qty`, `remaining_qty`, `status`).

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

**Errors:** auth/session errors; `404 sku_not_found`; `400 invalid_ladder`,
`invalid_distribution`, `invalid_price`, `invalid_qty`, `invalid_side`,
`insufficient_funds`, `insufficient_items`, `item_locked`; `409 order_limit`.

### `DELETE /api/market/ladders/{id}`

Authenticated; cancels every open child and returns its escrow/items; marks
the ladder `cancelled`. Idempotent: cancelling an already-cancelled ladder
returns `cancelled_orders: 0` (no state change).

**200 OK** (flattened): `revision`, `world_time_ms`, `ladder`, `cancelled_orders`,
`released_cents`, `released_units`.

**Errors:** auth/session errors; `404 ladder_not_found`; `500 persistence_failed`.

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
  `max_print_impact_bps`. Each tick pulls the reference toward a drifting anchor
  by `tick_mean_reversion_bps`; once per game day the anchor mean-reverts toward
  the catalog seed and receives a deterministic bounded drift from the world
  seed/SKU/day. `World::apply_reference_shock(sku, delta_bps)` and
  `ExternalFlow { sku, delta_bps }` MIB signals apply event shocks clamped to
  `shock_max_bps`.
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
  candles per active SKU; daily history retains 32 days.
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
