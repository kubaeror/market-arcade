# VAULT730 Architecture

This document describes the v1 backend architecture: crate boundaries, module
map, data flow, the deterministic tick pipeline, snapshot persistence and the
decisions recorded in the implementation plan (§0.1–0.3) and SDD ledger
(R1–R14). API contracts live in [`docs/API.md`](API.md); catalog/content
schemas in [`docs/CATALOG.md`](CATALOG.md) and [`docs/CONTENT.md`](CONTENT.md);
harness and performance evidence in [`docs/BALANCE.md`](BALANCE.md);
production topology, Coolify deployment, backups and operations in
[`docs/DEPLOY.md`](DEPLOY.md).

## Crates and dependency direction

```
domain  (pure types, config/catalog/content schemas, money/bps/micro, RNG, errors)
  ▲
engine  (pure deterministic World + systems; no HTTP, no DB, no file I/O)
  ▲                    ▲
  │             snapshot-codec (pure canonical JSON, FNV/CRC/zstd, V730SNAP/V730DLTA, raw delta; no domain/engine/sqlx/tokio)
  │                    ▲                    ▲
  ├── importer (data tooling...)            │
  ├── harness (balance/invariant harness; lib + vault730-harness CLI)
  │                    ▲                    │
  └── runtime (transport-neutral state, persistence facade, snapshot prep; no Axum/HTTP) ──▶ persistence (SQLx/PostgreSQL opaque snapshot/journal store, migrations, writer lock)
         ▲
       server  (Axum REST/SSE, sessions, CLI/admin, thin transport)
```

`runtime` depends only on `domain`, `engine`, `persistence` and
`snapshot-codec`; `axum`, `tower-http`, `sqlx`, `server` and `importer` are
forbidden dependencies. `persistence` depends on `snapshot-codec` plus
`sqlx`/`tokio` internals and has **no** `engine` or `domain` dependency in any
Cargo section; it exposes opaque snapshot/delta envelopes, raw journal replay
through `snapshot-codec`, and a controlled opaque `Database` handle (no
`pub use sqlx`). `snapshot-codec` owns the pure envelope/canonical/raw-delta
framing; `engine::snapshot` owns the `World` field table/filters and
engine-bounded envelope wrappers; `runtime::snapshot` owns the `World` bridge
and engine-bounded schema-range validation. The server depends on the `runtime`
facade in normal dependencies (no `persistence` or `sqlx` normal deps;
test-only `persistence`/`sqlx` stay in `[dev-dependencies]`) and re-exports
snapshot APIs through the compatibility `server/src/snapshot.rs` shim over
`runtime::snapshot`. `test-helpers` on the server forwards to
`runtime/test-helpers`. `harness` depends on `domain`, `engine` and
`snapshot-codec` (plus `anyhow`/`clap`/`serde`/`serde_json`); `persistence`,
`importer`, `server`, `axum` and `sqlx` are forbidden dependencies.
`importer` depends on `domain` and `engine` only (no `persistence` or
`harness`).

| Crate | Responsibility | Key modules |
| --- | --- | --- |
| `crates/domain` | Zero-I/O vocabulary and parsing: `Money` (i64 cents), `Bps`/`Micro` checked integer math, seeded `RngState`/`StreamRng`, enums (`Difficulty`, `Wallet`, `Venue`, `ContactId`, lock/objective/venue kinds), catalog/content/pricebook/games JSON schemas and validators, structured `DomainError`. `content::config` is the canonical config schema: authoring `Config` payload plus runtime `GameConfig` view over shared section types (nested `deny_unknown_fields` with documented legacy serde defaults; authoring payload always serializes `credit.insurance`, runtime omits default insurance). No filesystem or network access. | `money.rs`, `rng.rs`, `catalog.rs`, `pricebook/`, `games/`, `config.rs`, `content/` (canonical config model, contacts, quests, events, office, firms schema), `enums/`, `error.rs` |
| `crates/engine` | Pure deterministic game systems over one serializable `World`. All economic rules, matching, valuation, progression, bots and world events live here; every mutation is a public engine operation returning typed results/errors. | `world/` (`init.rs` world rules + initialization, `profiles.rs`, `session.rs`, `codes.rs`, `mod.rs`), `market/` (book/orders/ladder/iceberg/basket/matching/settlement/valuation hooks, candles, tape), `vault/` (pricing, intake, meta, promos, house, checkout, buyback, seed), `inventory/` (instances/stacks/escrow/locks/lockers/moves/rules/watchlist), `items/` (containers, trade-up, stickers, provenance/certification), `exchange/` (offers/OTC/partners/trade inventory query/shop trade, rich seed/backfill), `wanted/`, `quiet/` (books/indications/deals/leak/tick), `lots/` (bundle/auction/liquidation settlement), `contacts.rs`, `progression/` (contacts/trust/perks, campaign/paths, quests evaluators/rewards, achievements, Armory, events), `world_events/` (director/calendar/macro, news/Gazette/wires/rumors, rivals/challenges, analyst, leagues), `predictions/` (CPMM/tick/resolve/trade), `credit/` (Lombard/accrual/margin/liquidation), `office/`, `games/` (catalog, state, cases, upgrader, battles, results, progression, leaderboards, alerts, prizes, read_models, validation, value), `sim.rs` + `sim/` (bots, regimes/whale/float, catch-up, offline report, watchlist), `mib.rs`, `tape.rs`, `valuation*.rs`, `venues*.rs`, `catalog_index/`, `subsystems.rs`, `profile.rs`, `ledger.rs`, `codes.rs`, `error.rs` |
| `crates/persistence` | Versioned compact snapshot/journal store and SQLx migrations: `WorldStore` trait (`load`, optimistic `save`, atomic unconditional `replace` for operator reset, `clear`, `seed`, `acquire_writer_guard`, plus the durable delta journal extension `supports_journal`/`append_delta`/`load_journal`/`journal_len`) with an internal PostgreSQL backend behind the opaque `Database` handle and explicit `MemoryWorldStore`; single row `world_state(id=1, revision, saved_at, state BYTEA)` storing the deterministic compressed snapshot envelope and `world_journal(revision, base_revision, saved_at, state BYTEA)` storing `V730DLTA` delta envelopes; `codec.rs`/`delta.rs` keep opaque envelope rows/metadata and structural validation (format/codec/checksum/lengths/revision/positive schema, no engine schema range), and journal replay uses raw `Value` deltas + `snapshot-codec` apply; generic `V730SNAP`/`V730DLTA` framing, canonical JSON and raw patches live in `snapshot-codec`; `PgWriterLock` / `WriterGuard` enforce one PostgreSQL writer via a fixed database-scoped session advisory lock on a dedicated pooled connection held for the process lifetime (health probe/keepalive, release/close-on-drop). `Database` is the opaque connection/migration/store/writer-lock facade (no `pub use sqlx`, no public sqlx signatures). No `engine`/`domain` dependency in any Cargo section. Store implementations do not decide boot fallback; fail-closed startup lives in `crates/server/src/bootstrap.rs`. | `codec.rs`, `delta.rs`, `database.rs`, `db.rs`, `postgres.rs`, `store.rs`, `writer_lock.rs`, `migrations/`, `error.rs` |
| `crates/runtime` | Transport-neutral runtime core extracted from the server: world/runtime state, opaque persistence facade and snapshot persistence bookkeeping, mutations/idempotency, events, hardening limiters, observability counters, clock/ticker/idle/catch-up/keepalive workers, SSE replay hub and off-lock snapshot preparation/fingerprinting/delta/statistics. `runtime::snapshot` owns the `World`/`WorldDelta` bridge over engine snapshot codecs plus engine-bounded schema-range validation (`inspect_*`/`encode_*`/`decode_snapshot_value`/`stored_world_from_value`). No Axum/HTTP errors/DTOs/sessions/views/server modules and no `sqlx`/`tower-http` dependencies; `test-helpers` feature unlocks test-only database seams. Snapshot APIs are re-exported by the compatibility server shim. | `lib.rs`, `state.rs`, `types.rs`, `persist.rs`, `mutations.rs`, `events.rs`, `error.rs`, `read_models.rs`, `clock/` (ticker/idle/catchup/keepalive), `hardening/`, `observability/`, `perf.rs`, `sse.rs`, `trace_util.rs`, `snapshot/` (`bridge.rs`, `delta.rs`, `fingerprint.rs`, `prepare.rs`, `stats.rs`, tests) |
| `crates/server` | Thin Axum transport: fail-closed bootstrap (a configured `DATABASE_URL` must connect, acquire the exclusive writer guard and migrate or startup aborts; `MemoryWorldStore` only without `DATABASE_URL` plus explicit `ALLOW_MEMORY_STORE=1` dev/E2E opt-in and has no cross-process guard), env validation/config (`config.rs`), runtime hardening facades (`hardening.rs`), structured logs/request IDs/access logs and public `/api/metrics` + `/api/client-errors` (`observability.rs`, `trace.rs`), wiring, signed `vault_session` cookie sessions, clock/SSE facades over `runtime`, static `/images/*`, optional offline PriceBook loader (`pricebook.rs`; fail-closed validation, no network, no hot reload), operator Bearer auth, structured `ApiError` envelopes, DTO/views, operator CLI helpers (`serve`/`migrate`/`reset`; `reset` takes the same writer lock), optional `test-helpers` feature (forwards to `runtime/test-helpers`) + `TEST_HELPERS=1` routes. `snapshot.rs` is a compatibility re-export shim over `runtime::snapshot`. Normal dependencies exclude `persistence` and `sqlx`; no game rules. | `main.rs`, `admin.rs`, `bootstrap.rs`, `pricebook.rs`, `config.rs`, `hardening.rs`, `observability.rs`, `trace.rs`, `app.rs`, `state.rs`, `snapshot.rs` (shim), `clock.rs`, `session.rs`, `sse.rs`, `operator_auth.rs`, `media.rs`, `error.rs`, `extract.rs`, `views.rs`, `dto/`, `routes/` (one module per domain: market, market_data, vault, inventory, items, exchange, wanted, quiet, lots, contacts, quests, armory, calendar, news, rivals, analyst, league, predictions, credit, office, sim, games, operator, world, profiles, portfolio, session, codes, health, metrics, client_errors, test_helpers) |
| `crates/importer` | Developer/runtime-free tooling: CS2 catalog builder and image cache, content pack generator, PriceBook offline importer/validator (`import-pricebook`, `validate-pricebook`; see `docs/PRICEBOOK.md`), games artifact generator/validator/docs (`gen-games`, `validate-games`; see `docs/GAMES.md`), validators (`validate`, `validate-content`), docs generators, and the offline scenario CLI (`scenario`). Network access exists only in `import-catalog` and `import-pricebook`. Depends on `domain` and `engine` only (`persistence`/`harness` are not dependencies). | `import.rs`, `source.rs`, `selection.rs`, `builder/`, `pricing.rs`, `drop_tables/`, `images.rs`, `fetch.rs`, `pricebook/`, `games/` (blueprint/generate/validate/docs/progression), `docs.rs`, `validate/`, `content/` (generate/validate), `scenario.rs` |
| `crates/harness` | Headless balance/invariant harness library (`harness`) plus thin `vault730-harness` CLI (`--data-dir`, `--long`, `--days`, `--json`, `--population`): loads catalog/content via domain parsers, runs scripted profiles + bots across difficulties, corner/flood stress scenarios, Sticker Boom/promo-loop scenarios, shared registry and deep invariant checks, and emits human tables or machine-readable JSON. Depends on `domain`, `engine`, `snapshot-codec`, `anyhow`, `clap`, `serde`, `serde_json`; no `persistence`/`importer`/`server`/`axum`/`sqlx`. | `lib.rs` (`HarnessOptions`/`HarnessPopulation`/reports/`run_harness`/`load_data`), `main.rs` (`HarnessArgs` CLI), `invariants.rs`, `stress.rs`, `agent/`, `boom/`, `tests/full_harness.rs` |
| `web/` | Frontend (Tasks 13–17) React 19 + TypeScript + Vite + Tailwind v4 + TanStack Query + React Router; renders API data only, formats USD on the client, SSE live updates, route-level code splitting. Pages for Market, VAULT730, Inventory/Container Bay/Lockers/Trade-Up/Stickers/Provenance, Exchange/Wanted/Quiet/Lot House, Network/Quests/Paths/Jobs/Armory, Predictions/Credit/Office, Newsroom/Gazette/Wires, Portfolio/League/Rivals/Analyst, Screener/Journal/Replay, Games Arcade (hub/cases/upgrader/battles/history/progression/leaderboards), Operator Control Room and Offline Report. Vitest component tests in `web/src/`, Playwright specs in `web/e2e/`. | `web/src/` |

## Data loading and startup

1. The server binary parses optional CLI subcommand (`serve` default, `migrate`,
   `reset`). Data is loaded from `DATA_DIR` (`data/` locally, `/data` in
   compose): `catalog.json` through `domain::catalog::parse_catalog` and the
   seven `content/*.json` files through `domain::content::parse_content`.
   `GameConfig` is embedded in the content bundle. Optional
   `DATA_DIR/pricebook.json` is loaded (`server::pricebook`) and fully
   validated via `domain::pricebook::validate_pricebook`: absent is valid,
   present malformed/invalid fails bootstrap closed; the server never fetches
   price data or hot-reloads the file. `import-pricebook`/`validate-pricebook`
   use the same domain validator and CLI importer.
2. `Database::connect` acquires a pooled PostgreSQL handle when `DATABASE_URL` is set
   (bounded startup retry: up to 5 attempts with 0.5s→4s exponential backoff
   and warning logs, then startup fails non-zero with
   `DatabaseUnavailable` — never a silent memory fallback). Before running
   migrations or loading/initializing the world, bootstrap acquires the
   exclusive store writer guard (`WorldStore::acquire_writer_guard`); for
   PostgreSQL this is a fixed session-level advisory lock on a dedicated
   pooled connection held until shutdown. If another API server or reset
   already holds it, startup fails fast with `StoreError::WriterLockHeld` and
   an actionable message (stop the other writer; never run overlapping API
   replicas). Migrations then run automatically on `serve` and explicitly via
   `vault730-server migrate`, aborting startup on error. A reachable database
   uses the PostgreSQL store opened via `Database::open_store`; without
   `DATABASE_URL`, bootstrap refuses to start unless `ALLOW_MEMORY_STORE=1` is
   set explicitly (local dev/E2E), in which
   case it uses `MemoryWorldStore` (single-process memory mode has no writer
   advisory lock: `/api/ready` reports `store: "memory"`,
   `database: "not_configured"`, `writer_lock: "not_applicable"`).
   `/api/health` is liveness (always 200 while serving); `/api/ready` is
   readiness (503 when the DB probe fails, the last snapshot save failed or
   `writer_lock: "lost"`). Docker/compose healthchecks use `/api/ready`.
3. Empty store: `engine::world::initialize_new_world(catalog, content, config,
   seed, now_ms)` validates config, snapshots `WorldRules` from config, builds
   the catalog index and contact catalogue, seeds Vault stock, secondary venue
   partners/books, Quiet Desk counterparties/indications and progression/world
   content, then persists revision 1. Seed comes from `WORLD_SEED` or a random
   time/pid-derived `splitmix64` value. If an offline PriceBook was loaded,
   `World::apply_pricebook` maps live listing medians into
   `MarketState::seeds`/`pricebook_references` at this boundary (suggested
   prices are never live references; missing/illiquid rows keep heuristics and
   are counted as fallbacks) and derives compact per-SKU virtual supply tiers
   from mapped listing quantities (`MarketState::supply_tiers`, used only by
   virtual/large-catalog stock; curated eager stock is unchanged) before the
   first snapshot is saved.
4. Existing snapshot: `World::from_snapshot_value` runs ordered schema
   migrations (rejecting newer/missing/invalid `schema_version`), decodes JSON
   and validates intrinsic snapshot invariants; bootstrap then hydrates legacy
   market/progression/world content per subsystem
   (`World::hydrate_loaded_snapshot`), checks snapshot metadata drift (legacy
   snapshots without metadata are accepted and have metadata attached in
   memory, persisted on the next snapshot write), validates the hydrated
   catalog index against loaded data and verifies the row revision matches the
   snapshot revision. Any persisted active session is recovered with
   `recover_after_restart_with_budget(now, budget)`: it clears the session
   (recording `session_ended_at_ms`, speed x1 and the profile's
   `last_played_at_ms`), applies up to the bounded synchronous budget
   (`STARTUP_CATCHUP_MAX_TICKS` / `ServerConfig.startup_catchup_max_ticks`,
   default 32 ticks = 160 game minutes) through the exact offline x1 tick
   pipeline and persists the checkpoint. Finishing a persisted deferred
   session catch-up builds its profile Offline Report; any remaining deferred
   ticks and additional offline time are stored as `catchup_progress`
   (`origin: restart_deferred` then `restart_offline`) and processed by the
   existing chunked catch-up worker with periodic revision-neutral checkpoints
   after serving starts. Restart resume from a mid-recovery snapshot continues
   the same progress exactly once (extending the offline target to the new
   boot time) and produces the same tick state as the unbounded synchronous
   path, only differing in intermediate progress snapshots. Public reads and
   `/api/world/status` (`catching_up: true`, `catchup_progress`, `active_session:
   null`) remain available while recovery runs; session-scoped GETs return
   `409 no_active_session` because the active session was cleared; writable
   routes, profile creation and session select/leave/heartbeat return
   `409 catching_up`. An idle snapshot with no active session does not run
   startup catch-up; elapsed idle time is projected read-only and applied
   lazily on the next select. If the chunked catch-up worker exits unexpectedly
   while catch-up is still pending, readiness fails with
   `catchup_worker_failed` until restart recovery. Revision-neutral checkpoint
   saves use `WorldStore::save_checkpoint` (same-revision overwrite, strictly
   older rows still rejected) while normal saves keep the strict
   `stored.revision < snapshot.revision` optimistic check. If an offline
   PriceBook was loaded and its version/hash differs from
   `World::applied_pricebook`, bootstrap applies it via the boot-only
   `World::apply_pricebook_at_boot` **before** any restart-recovery ticks
   (immediately after hydration/validation), then runs recovery and persists
   the snapshot (revision bumped; same version/hash with current supply-tier
   metadata is a no-op and does not write, while a legacy snapshot missing
   tier metadata upgrades once with the same artifact). Every recovered tick
   therefore uses the changed artifact regardless of
   `STARTUP_CATCHUP_MAX_TICKS`/deferred chunking. Restart with the file
   removed keeps previously persisted applied metadata untouched while status
   reports `available: false`. Fatal catalog/content/snapshot/pricebook
   validation errors fail startup with a clear message.
5. `AppState` holds `Arc<WorldStore>`, optional `Arc<dyn WriterGuard>` (held
   for PostgreSQL, `None` in memory mode), parsed catalog/content/config with
   the shared `catalog_index::CatalogIndex`, `Arc<Mutex<World>>`, the SSE hub
   (`SseHub`: monotonic epoch-qualified ids, bounded replay ring configured by
   `SSE_REPLAY_EVENTS`, bounded broadcast fan-out and legacy raw test
   channel), optional `PgPool`, allowlisted image names, operator/session
   secrets, commit/save lock, last-saved revision/fingerprint, last-persistence-
   failed flag (readiness), lock-free persistence stats, the coalesced tick
   persistence control (`TICK_PERSIST_INTERVAL_MS`, default 15000 ms), the
   shared cooperative `CancelToken` shutdown signal, the chunked catch-up task
   slot (empty session token for startup/restart recovery), the runtime
   hardening limits state and a conditional-GET read-model build counter.
6. `vault730-server reset --confirm RESET [--seed N] [--data-dir PATH]
   [--demo-profile NAME --difficulty casual|standard|hardcore]` connects to
   PostgreSQL, acquires the same exclusive writer guard first (refusing safely
   while a live API holds it), runs migrations, initializes a fresh world for
   the seed (plus optional demo profile), clears and saves the stored
   snapshot, then releases the guard. `vault730-server migrate` only applies
   SQLx migrations (using SQLx's own migration lock/transaction) and does not
   require the API writer lock. The operator HTTP
   `POST /api/operator/world/reset` remains the in-process path (requires
   `{"confirm":"RESET"}` and optional `seed`).

### Single-writer lock and maintenance guard

- **Invariant:** at most one API writer process per PostgreSQL database. The
  advisory lock is session-level and scoped to the current database (not to a
  schema/search_path), using fixed key `VAULT730` (`0x5641554C54373330`, i64
  `6215342747066774320`). It is taken from a checked-out pool connection that
  stays owned by the guard, so the pool cannot return/reap the session while
  the process serves; the pool keeps its other connections for snapshots.
- **Bootstrap probes:** startup probes the guard before `WorldStore::load`,
  before both direct bootstrap snapshot saves (recovery and new-world
  initialization) and again before returning `AppState`, so lock loss during
  migrations/load/recovery aborts bootstrap without writing or serving.
- **Health and loss of lock:** a background keepalive (5 s) and `/api/ready`
  run a `SELECT ... FROM pg_locks` probe on the held connection to confirm
  connectivity and ownership. The probe itself and the readiness handler bound
  mutex wait/query time; `/api/ready` runs the DB and writer-lock probes
  concurrently (worst case ~one 2 s probe budget, well under the 5 s Compose
  healthcheck timeout). Loss is sticky/fail-closed: any probe failure latches
  the guard unhealthy until restart (it never flips back healthy): `/api/ready`
  returns 503 `reason: "writer_lock_lost"` with `writer_lock: "lost"`,
  mutating commit helpers (`commit_mutation*`, `persist_world`,
  `replace_world`) active-probe and reject with HTTP 503 `writer_lock_lost`
  before any store write, and background tick/idle/catch-up workers stop
  advancing. Reads may still be served (potentially stale) while
  `/api/health` liveness stays 200. The server does not auto-reacquire
  (which could race a replacement writer); restart it after confirming no
  other API writer is running. If the catch-up worker exits unexpectedly while
  its session is still `catching_up` or restart recovery progress is still
  pending, readiness fails with `catchup_worker_failed` instead of leaving a
  wedged recovery; restart recovers the catch-up from persisted progress.
- **Shutdown and errors:** graceful SIGINT/SIGTERM drains HTTP, cancels the
  shared `CancelToken` and joins ticker/idle/keepalive workers plus any
  registered catch-up worker cooperatively (leaving resumable progress),
  drains the coalesced tick persistence worker (`shutdown_persistence`),
  persists the final coherent snapshot (revision-neutral checkpoint while
  catch-up progress is pending, otherwise `persist_world`), then releases the
  advisory lock and closes the dedicated connection even if the final save
  fails; bootstrap errors and panics drop the guard, whose `Drop` closes the
  connection (PostgreSQL releases session locks when the session ends). The
  lock connection is never returned to the pool holding a session lock.
- **Maintenance reset / migrations:** CLI `reset` takes the same lock before
  migrations and atomically replaces the stored snapshot (`WorldStore::replace`,
  no clear-then-save window), releasing the lock on success and on failure;
  it fails clearly while an API is live and leaves the stored snapshot
  untouched. `migrate` remains available using SQLx's migration lock. Routing
  reset remains safe through the running in-process API.
- **Split deployment:** separate `vault730-db` → `vault730-api` (exactly one
  writer replica) → `vault730-web` resources use deploy order database healthy
  → migrations → API (wait for `/api/ready` `writer_lock: "ok"`) → web, with no
  horizontal API replicas or overlapping old/new writers.

## Game state, snapshots and bounded history

`World` is the single source of truth: schema/revision/seed/RNG, clock and
`WorldRules`, profiles, active session and speed, ledger, operator codes,
contact definitions, bots, market, Vault, tape, inventory, MIB, venues,
progression, world events, leagues, predictions, credit, office, offline
reports, catch-up progress and bounded idempotency-response cache. The compact
`CatalogIndex` and per-SKU market `seeds` are derived from the loaded catalog;
they are kept in memory only and never serialized. Snapshots use serde
defaults so newer fields hydrate older snapshots; server bootstrap hydrates
derived catalog/seeds and legacy market anchors/content definitions.

### Conserved supply ledger (T41a/T41b)

`World.supply_ledger` (`inventory/supply_ledger/`, sparse
`BTreeMap<String, SkuSupply>` + global unique-instance registry) records
`minted - burned = live` and
`player + agent + house + venue = live` per SKU. Escrow/lock/collateral states
are subsets within an owner bucket, never additive buckets, and unique concrete
instances are globally registered by id (live + burned tombstones) while
remaining a `unique_units` subset of live units; stack burns/transfers reject
attempts that would abandon live unique records. Central inventory mint helpers
(`mint_stack_with_metadata`/`mint_instance_scoped`) record true issuance
atomically; internal moves/splits/collateral/escrow construction use the
non-minting `construct_stack_with_metadata` path, and owner-changing stack or
instance sales/buybacks record explicit ledger transfers. Burn paths (container
open/key consume, trade-up inputs, sticker craft, upgrader stake consume,
profile purge) validate/commit the ledger burn atomically with storage removal;
stack sale/buyback plan helpers validate the complete ledger transfer on a clone
before removing source stacks and roll back stacks on plan failure. Deterministic
`ensure_lazy_house_supply_baseline` reuses virtual stock tier/config helpers per
effective baseline inputs (seed, version, SKU, stackable/category, supply tier,
vault rules) and refreshes the plan whenever the derived baseline changes (for
example `PriceBook` tier growth); the plan-only phase never increments
minted/live buckets. T41b `ensure_vault_house_supply` materializes the touched
SKU's current deterministic house allocation into concrete house stacks/unique
offers (u32 slot ids `vinst_<u32>_<sku>`, no 255-slot cap) via ledger mints,
keeping all other SKUs sparse. Vault checkout/buyback, Shop trade,
campaigns/booms and profiles move existing concrete units via ledger transfers
(no phantom sale or re-mint); `PriceBook` tier reconciliation retracts/extends
only lazy baseline mints (concrete buyback/event stock preserved; previously
sold slots never reissued), propagates house-supply errors, and rolls back a
failed `PriceBook` application atomically. Hydration captures ledger absence
before venue seeding/backfill: absent/empty ledgers rebuild via reconciliation
after seeding, while persisted non-empty ledgers are validated against all
storage (inventory/stacks, Market order/iceberg escrow, live lot items, Quiet
escrow, unique registry) with `validate_supply_ledger` and fail closed with a
structured `Snapshot` error on mismatch; `reconcile_supply_ledger_from_world`
remains available for deterministic repair. Real ledger-derived supply/float
views are exposed by `World::supply_float_view`/`supply_float_views_for_skus`
and `supply_ledger_summary` (with escrow/locked/collateral storage subsets) and
served additively through the public float estimate endpoint; contact/rival
float-share thresholds and Quiet ticket limits use ledger supply, and Vault
purchasable stack previews count unlocked materialized house inventory plus
synthetic baseline only for genuinely unmaterialized SKUs.

### VAULT730 Games Arcade

- **Modules:** `crates/domain/src/games/` owns the artifact schema, constants
  (`PRICE_BASIS_LIVE_MEDIAN = "pricebook_live_listing_median_price_cents"`,
  `GAME_FEED_MIN_VALUE_CENTS = 500`, Upgrader/case/battle/limit constants),
  family/rarity/pool enums, PriceBook eligibility/version helpers and pure
  structural/catalog/event validators. `crates/engine/src/games/` splits the
  runtime into `catalog.rs` (immutable resolved catalog + bounded expected
  premium cache), `state.rs` (persisted bounded state/records/preferences),
  `cases.rs`, `upgrader.rs`, `battles.rs`, `results.rs`, `progression.rs`,
  `leaderboards.rs`, `alerts.rs`, `prizes.rs` (shared exact-SKU minting),
  `read_models.rs`, `validation.rs` and `value.rs`. The importer owns
  `crates/importer/src/games/` (blueprint, deterministic generator, validator,
  docs generator, fixed progression definitions); the server owns
  `crates/server/src/games.rs` (one-time artifact loader), `routes/games.rs`
  and `dto/games.rs`. Generated rules/disclosure live in `docs/GAMES.md`.
- **Intrinsic value contract:** all game chance/EV/basis/reporting math uses
  `engine::games::value`: `base_usable_reference_cents * (10_000 +
  float_premium_bps + pattern_premium_bps) / 10_000` with half-up `i128`
  intermediates, exact expected premiums over the real engine
  `FloatTailWeights::DEFAULT` distribution and `pattern_for` rules capped by
  `crafting.unique_pricing`. Stickers and provenance never contribute; usable
  PriceBook reference is only positive `live_listing` median with the
  `(market_hash_name, version)` composite key (`version = phase` only for
  `Phase 1..4`, `Ruby`, `Sapphire`, `Black Pearl`, `Emerald`); suggested-only,
  unavailable, zero/fallback prices and vanilla/no-float uniques are excluded.
  Missing usable pricing fails closed with `games_unavailable` (never 0).
  `instance_value_cents` remains display-only in inventory/Market.
- **Bounded premium cache:** `GamesCatalog` is immutable validated runtime
  data attached to `World.games_catalog` (`#[serde(skip)]`, never persisted or
  fingerprinted). `cached_expected_premiums_bps_exact` memoizes exact reduced
  rational expected float/pattern premiums keyed by `(sku, float_cap,
  pattern_cap, total_cap)` in a transient `RwLock<BTreeMap>` bounded by the
  bound `CatalogIndex` SKU count; `bind_catalog` clears it when a different
  catalog index is attached, and `expected_premium_cache_computes` (with
  `expected_premium_cache_len`) exposes diagnostics for bounded-cache tests.
- **State and snapshot compatibility:** `World.games: GamesState` is
  `#[serde(default, skip_serializing_if = "GamesState::is_empty")]` and holds
  `next_serial` (starts at 1), bounded `profiles` (history `<= 50` records per
  profile, each record `<= 12,288` bytes with `<= 100` compact outcome tuples,
  stats, preferences favorites `<= 50` strings `<= 64` chars, progression
  season masks/claims), global `feed <= 50` and `bot_stats <= 512` entries.
  `GamesState::validate_invariants` checks bounds, monotonic record serials,
  unique ids, non-negative values, preference/claim shapes and record byte
  budgets on snapshot load (`validate_against_catalog` calls
  `validate_stored_game_refs`). `WORLD_SCHEMA_VERSION` is `2` (T46 compact
  snapshot format; games fields remain additive under serde defaults/hydration)
  migration; legacy snapshots without a `games` field decode to empty state and
  serialize byte-identically (empty games usage never changes the golden
  snapshot), while hydrated/restarted worlds reattach the transient catalog.
- **Stored-ref validation and artifact drift:** `validate_stored_game_refs`
  runs only when an artifact is attached: it validates favorite case ids,
  favorite target SKUs (loaded catalog eligibility/non-vanilla) and earned
  title/achievement ids against the attached artifact. Denormalized history
  and feed SKU/case references are intentionally exempt so artifact drift never
  invalidates readable past history; a missing artifact skips catalog-ref
  checks entirely and still permits persisted history/stats/feed/preferences
  reads. Operations that need absent case/season/mission/title definitions or
  missing pricing reject `games_unavailable` (or the relevant missing-target
  error) without mutation. `GameCaseDetail`, progression/claims, case open,
  Upgrader, battles and result actions all fail closed when the artifact is
  absent.
- **Load, reset and packaging:** bootstrap calls `load_games_data` once:
  missing `DATA_DIR/games.json` is valid (games unavailable); a present file is
  parsed and validated for schema/structure, catalog references, long-lived
  event tags and PriceBook usable pricing (a present games artifact requires a
  loaded `pricebook.json` and usable positive live-listing references for every
  drop and hero SKU), and any failure aborts startup fail-closed. The validated
  `Arc<GamesCatalog>` is attached transiently after snapshot hydration or new
  world initialization and reattached after operator HTTP world reset and CLI
  `reset` via `attach_games_catalog_arc`; `/api/bootstrap` reports games
  availability/version/counts. Docker and both compose manifests package
  `data/games.json` with `/data`; curated tests never require it.
- **Atomicity, RNG and idempotency:** mutations execute on a trial clone and
  commit only on full success, so failures leave the world byte-identical with
  no serial/RNG consumption. `GamesState.next_serial` increments once per
  successful mutation (bulk case open once per request, ladder plan once,
  battle once); streams are `StreamRng::derive(seed, "games_case_open", serial)`,
  `"games_upgrade"` and `"games_battle"` with documented roll order (case
  opens sequentially; ladder steps sequentially, stopping on loss; battles
  seat `0..N` then case order, with the tie draw after all outcome rolls).
  Preview/quote/GET never consume RNG, serial or mutate world. Every mutation
  requires `X-Idempotency-Key` and goes through
  `commit_idempotent_mutation` with scopes `games.cases.open`,
  `games.preferences.patch`, `games.progression.claim`,
  `games.upgrader.execute`, `games.battles.execute`,
  `games.result_actions.sell_to_vault`; canonical hashes cover profile/route,
  ids, qty, mode, plan steps, refs, season and threshold, with the preference
  patch canonical JSON preserving absent vs explicit `null`. Successful
  responses persist in the bounded idempotency cache for restart-identical
  replay; validation failures are never cached; key reuse with a different
  body returns `409 idempotency_key_reused`. Result-action batches delegate
  selected items to existing VAULT buyback with exact internal `stack_id` lot
  identity and half-up basis handling, fail closed on missing usable pricing,
  and surface per-item failures as `game_result_action_failed` extras
  `item_id`/`item_code`.
- **Bot budget charging and cleanup:** battle quote uses the read-only
  effective-week helper (`week_index(world.world_time_ms)`, full budget after a
  week rollover, otherwise `weekly_budget_cents - weekly_spent_cents`) and
  never calls mutating `bot_roll_week`. Execute prevalidates on a trial clone,
  rolls selected bot weeks using `trial.world_time_ms`, re-checks active
  non-analyst bots plus actor venue balance and budget, charges each selected
  bot via `bot_charge_budget(fee)` before any wallet debit, and rejects
  `insufficient_battle_bots` atomically without partial table/subsidy. Bot
  prizes use the bot-safe mint path (no profile-only notifications/lockers/
  quests/preferences/auto-file). `World::retire_profile`,
  `purge_retired_profile_internal` and `purge_profile_state` call
  `games.cleanup_profile` (removes profile games state/history/stats/
  preferences/progression/titles and profile-authored feed entries) and
  `games.prune_inactive_bot_stats` (retains only active non-analyst bots);
  leaderboards derive on read and exclude retired profiles and inactive/
  retired/bankrupt bots.

### Snapshot schema versioning and migrations

- **Ownership and version:** `engine::world::snapshot` owns
  `WORLD_SCHEMA_VERSION` (currently `2`), `OLDEST_SUPPORTED_SCHEMA_VERSION`
  (`1`), `SNAPSHOT_MIGRATIONS` (ordered `SnapshotMigrationStep { from, to,
  name, migrate }` entries; currently the single contiguous `v1_to_v2` step),
  `migrate_snapshot` and the optional `World::snapshot_meta`
  (`SnapshotMetadata`). The persisted `schema_version` field is checked
  before deserialization. `snapshot-codec` owns the generic `V730SNAP`/`V730DLTA`
  framing (envelope format version `1`, zstd codec id `1`, magic `V730SNAP`,
  canonical JSON, FNV-1a/CRC-32, raw delta patch); the envelope carries the
  snapshot schema version, revision, uncompressed/compressed lengths, FNV-1a
  fingerprint and CRC-32 checksum. `engine::snapshot` owns the World field
  table/filters and engine-bounded envelope wrappers; `runtime::snapshot` owns
  the World bridge and engine-bounded schema-range validation. Persistence
  stores opaque `StoredWorld.state` envelope bytes in `BYTEA` and validates
  only envelope structure (format/codec/checksum/lengths/revision/positive
  schema) without enforcing an engine schema range.
- **Envelope codec and SQL column migration:** `snapshot-codec` encodes
  deterministic canonical JSON into a `V730SNAP` header (`52` bytes: magic,
  envelope format version `1`, zstd codec id `1`, flags `0`, snapshot schema
  version, revision, uncompressed length, compressed length, FNV-1a
  fingerprint, CRC-32 checksum) plus a fixed-level zstd payload. The primary
  `World` snapshot path (`engine::snapshot::encode_world_snapshot`/
  `canonical_world_snapshot`, wrapped by `runtime::snapshot::stored_world_from_world`)
  uses the custom canonical serializer in `engine::snapshot` over the generic
  `snapshot-codec` writer: sorted-key compact JSON written directly from the
  `World` field descriptor table with FNV-1a fingerprinting and zstd
  compression, without building an intermediate `serde_json::Value` tree.
  `serde_json::to_vec` remains the legacy/fallback encoding for raw `Value`
  snapshot paths (`runtime::snapshot::encode_snapshot_value`/
  `stored_world_from_value`, with raw persistence storage via opaque
  envelopes) and produces the same canonical bytes as the direct encoder for
  world snapshots. Re-encoding the same snapshot is byte-identical and no
  timestamps/random headers are included. Decoding at the `runtime::snapshot`/
  `engine::snapshot` boundary validates header/length bounds (`512 MiB`
  uncompressed / `128 MiB` compressed), checksum, zstd stream, uncompressed
  length, fingerprint, JSON shape, header/payload schema, engine schema range
  and revision consistency, and returns structured
  `StoreError::SnapshotCodec` errors without panicking; persistence
  `decoded_value` is a structural raw decode only. SQLx migration
  `crates/persistence/migrations/0002_world_state_bytes.sql` implements the
  approved full-wipe policy for the column change: it deletes any existing
  legacy JSONB row, drops the JSONB `state` column, and adds `state BYTEA NOT
  NULL CHECK (octet_length(state) > 0)`; fresh installs run `0001` then
  `0002` with an empty table. Snapshot schema v1 JSON remains decodable via
  the engine migration (`v1_to_v2`) for fixture/codec tests, while legacy raw
  JSONB rows are not converted by the SQL migration.
- **Migration behavior:** `migrate_snapshot` is deterministic and pure.
  Current-version snapshots pass through unchanged; older versions apply
  contiguous `N -> N+1` steps in order (updating `schema_version` after each
  step). The `v1_to_v2` step (T46 compact snapshot schema bump) drops legacy
  derived `catalog` and `market.seeds` maps that are already ignored by serde
  and rebuilt by hydration, producing the canonical v2 shape. Future versions
  fail with `DomainError::UnsupportedSchema` mapped to `WorldError::Domain`;
  snapshots with missing, invalid or zero `schema_version` fail with a clear
  `WorldError::Snapshot` error (the stored format has always included
  `schema_version` since v1). Malformed payloads fail at decode with a
  structured snapshot error. The envelope codec rejects truncated headers,
  bad magic, unknown envelope format/codec/flags, unknown snapshot schema
  versions outside `OLDEST_SUPPORTED_SCHEMA_VERSION..=WORLD_SCHEMA_VERSION`
  (at the `runtime::snapshot`/`engine::snapshot` decode boundary; persistence
  enforces only positive schema structurally), header/payload schema or
  revision mismatches, payload length mismatches and trailing bytes,
  declared/actual lengths above the `512 MiB` uncompressed / `128 MiB`
  compressed decompression-bomb bounds, CRC-32 checksum corruption, zstd
  corruption, FNV-1a fingerprint mismatch and invalid JSON with structured
  `StoreError::SnapshotCodec(CodecError)` values; decoding never panics.
  `World::from_snapshot_value`
  also validates lightweight intrinsic invariants (positive tick/locks,
  ascending speed presets including 1, offline speed 1, heartbeat bounds,
  required difficulties, unique profile ids, active-session profile/speed
  consistency, and lock-scope consistency: concrete `market`/`non_market`
  scopes require a complete lock record; legacy missing `lock_scope` decodes
  as `both` and is omitted on serialize to preserve previous snapshot bytes).
### Transactional COW commits and durable delta journal (T47)

- **Copy-on-write world partitions:** `engine::cow::CowSlot<T>` wraps every
  persisted top-level `World` collection/subsystem state in `Arc<T>` with a
  mutation generation counter and a globally unique, never-reused slot
  lineage id (process atomic counter); `World::clone` is a shallow
  reference-count copy and `DerefMut` copies only the touched partition
  (`Arc::make_mut`-style) and bumps its generation. Wholesale replacements
  (`.into()`/`From<T>`) allocate a new lineage, so replacement after load or
  at generation 0 is always detected even if address memory is reused.
  `World::persistence_marker` captures each slot identity (lineage +
  generation + backing address) plus a clone of the scalar header fields;
  `World::delta_since` compares a trial against the marker without serializing
  the full world. `WorldDelta` is a deterministic top-level JSON object patch
  (`sets`/`removes`, `base_revision`/`revision`) and `World::apply_delta_value`
  validates all header/revision invariants before mutating the value.
  Only changed scalar raw header fields are included (revision always); a
  small trade-journal delta is ~235 bytes instead of ~987 bytes. Transient
  `#[serde(skip)]` fields are excluded from journal deltas.
- **Hot commit path:** `commit_mutation_if` / `commit_idempotent_mutation`
  clone the trial shallowly under `save_lock`, release the world mutex, apply
  the command, build/encode the delta on Tokio's blocking pool
  (`crates/runtime/src/snapshot/delta.rs`), then call `WorldStore::append_delta`.
  The journal fast path requires both `world.revision == last_saved_revision`
  and `saved_marker == live_marker`; any unsaved direct live state or
  cancellation/revision mismatch forces the full-snapshot fallback so a delta
  never omits live-only changes. The durable journal append is the commit
  point: it is atomic and optimistic-revision checked (`base_revision` must
  equal the latest checkpoint/journal revision, `revision` must be strictly
  newer); on failure the trial is discarded so live balances/orders/profiles/
  revision and the idempotency cache remain byte-identical to the pre-request
  state and readiness fails. Only after a successful append are bookkeeping,
  readiness and the world swap updated. Readers keep observing the prior live
  world until swap; a cancelled post-append task heals on the next commit
  because live/stored revision mismatch falls back to a full snapshot save.
  Stores that do not implement `supports_journal` (test wrappers, custom
  backends) transparently keep the legacy path.
- **Delta envelope and journal table:** `snapshot-codec` owns the deterministic
  compressed `V730DLTA` envelope (60-byte header: magic, envelope format `1`,
  zstd codec `1`, flags `0`, snapshot schema version, revision, base revision,
  uncompressed/compressed lengths, FNV-1a fingerprint, CRC-32; zstd payload);
  persistence keeps opaque `StoredDelta` rows and replays raw deltas. SQLx
  migration
  `0003_world_journal.sql` adds `world_journal` keyed by `revision` with
  `base_revision`, `saved_at` and `state BYTEA`. PostgreSQL store transactions
  take a dedicated transaction-scoped advisory lock (`STORE_TX_LOCK_KEY`)
  before touching `world_state`/`world_journal`, so empty-table initial
  saves/checkpoints, appends, clear, replace and load are serialized even
  without the API writer guard; upserts restore `WHERE revision < / <=
  EXCLUDED.revision` guards, `clear` deletes checkpoint then journal in one
  locked transaction (no orphan journal race), and `load` reads checkpoint +
  journal inside one locked transaction. `MemoryWorldStore` implements the
  identical chain semantics for tests/dev.
- **Materialization, crash recovery, schema and compaction:**
  `WorldStore::load` materializes the latest `world_state` checkpoint plus
  journal rows newer than its revision in ascending order, validating
  envelope checksum, row-vs-envelope revisions, contiguous
  `base_revision == previous revision` and that every journal row + delta
  payload shares the checkpoint's exact snapshot schema version; mixed-schema
  chains are rejected with structured `StoreError::SnapshotCodec(
  CodecError::SchemaMismatch)` before applying any raw patches (schema
  upgrades must checkpoint/migrate before appending new-schema deltas).
  Corrupt/truncated rows or chain gaps return structured
  `StoreError::SnapshotCodec` / `StoreError::Journal` and fail bootstrap
  closed without modifying durable rows. On bootstrap with pending journal
  rows the in-memory fingerprint is left unknown so the next checkpoint
  compacts. `persist_checkpoint` writes a revision-neutral compressed full
  snapshot through `save_checkpoint` and atomically prunes journal rows
  `<= revision` (also in `save`/`save_checkpoint`/`replace` transactions);
  operator reset (`replace_world`/`WorldStore::replace`) replaces the
  checkpoint and clears all journal rows atomically. `persist_world` remains
  strict: an unchanged world (matching `last_saved_marker`) is a no-op that
  does not rewrite the row, while coalesced tick persistence compacts a
  pending journal on its bounded cadence (20 folded requests -> one full
  snapshot serialize). Legacy stores still use off-executor full snapshots.
  There is no hard journal row/byte cap; retention is bounded by the tick
  checkpoint cadence (a future max-row/byte-triggered checkpoint is noted as
  follow-up).
- **Durability policy:** journal commits are synchronously durable before the
  HTTP response returns or the live world swaps (no returned-mutation
  durability window); full checkpoints are periodic/off-executor and
  revision-neutral when compacting. Idempotency cache entries are part of the
  same trial delta, so cache insert and mutation commit atomically and
  survive restart; replays append nothing.
- **Counters (`/api/metrics` persistence snapshot):**
  `journal_attempted`, `journal_succeeded`, `journal_failed`,
  `journal_skipped_unchanged`, `journal_delta_bytes_total`,
  `last_journal_delta_bytes`, `last_journal_stored_bytes`,
  `last_journal_serialize_ms`, `last_commit_latency_ms`,
  `max_commit_latency_ms`, `last_commit_header_bytes` (shallow
  `size_of::<World>()` control-block header copied by trial clone),
  `last_commit_cow_partition_copy_bytes` (measured inline bytes copied by
  actual COW partition clones during the commit),
  `last_commit_changed_cow_partitions` (real changed COW partitions only),
  `last_commit_raw_fields_written` (changed scalar header fields written;
  revision included) and `full_snapshot_serializes` (full encodes only),
  alongside existing save/lock/tick counters for checkpoints and fallbacks.
- **Extension contract:** later tasks adding persisted `World` state must add
  the field to the COW partition list in `engine/src/world/delta.rs`
  (`with_persisted_cow_partitions!`) with its serde skip predicate, or to the
  raw header snapshot + `insert_raw_patches` + `persisted_snapshot_field_names`
  for scalar fields; engine inventory tests cover the fixture keys plus
  skipped/default fields and `transaction_perf` asserts serialized keys are
  declared. Journal replay requires matching snapshot schema versions; a
  future schema bump must migrate/replace the checkpoint before appending
  new-schema deltas. New large state should use `CowSlot` so trial clones stay
  shallow and only changed partitions are serialized/appended.

### Platform-scoped trade locks

- **Platform-scoped trade locks:** Platform 1 is the Market order book;
  Platform 2 is VAULT730 and every other venue (Vault checkout/buyback, Shop
  trade, Exchange/Trade, OTC, Quiet Desk, Lot House, Wanted Board, Credit,
  rewards/quests, containers, trade-up, Armory and Games). `LockScope`
  (`market` blocks Market only, `non_market` blocks Platform 2 only, legacy
  `both` blocks both; omitted-on-serialize default for legacy snapshots) and
  `TradePlatform::acquisition_lock_scope()` write the opposite platform on
  acquisition/transfer: Market fills lock `non_market`; Platform 2
  acquisitions lock `market`; same-platform trades stay unlocked and
  transfers re-lock the receiver without inheriting seller locks. Liquidation
  lot buyers are the deliberate exception: liquidation acquisitions write
  `LockScope::Both` so a below-market liquidation hammer cannot be instantly
  resold to Vault buyback/Exchange/Market. Source
  durations remain purchase 30 game minutes and reward/container/trade-up/
  Armory 6 game hours, both scaled by the macro trade-lock multiplier. Seeds
  and partner/Quiet showcase locks stay `both`; Games prizes stay unlocked;
  non-tradables are rejected regardless of lock state. Engine venue checks
  use platform guards (`plan_sell_for`, `plan_stack_take_exact_for`,
  `available_units_for`, `is_locked_for`), and internal ops plus all escrow
  returns (orders/icebergs, Lot House `LotItem`, Quiet `BasisStackLot`,
  Credit collateral stacks, Market Maker consolidation) preserve per-stack
  scope/kind/expiry. Server DTOs expose `lock_scope`, `locked_market`,
  `locked_non_market`, `lock_kind` and `unlock_at_ms` (inventory,
  trade/partner read models, containers); legacy `locked` and derived
  `status`/`status=`/group-by retain any-active-lock semantics for
  compatibility and never authorize venue actions. Lock-expiry sweeps use
  scope-aware keys with legacy-key recognition and emit `trade_lock_expired`
  with platform-aware title/message, optional `lock_scope` extra and
  `/market` vs `/trade` deep links. `item_locked` errors add `lock_scope` to
  `item_id`/`unlock_at_ms` without adding error codes or lock kinds.
- **Metadata and drift:** new snapshots persist `snapshot_meta` with
  `catalog_version`/`catalog_fingerprint`, `catalog_structure_fingerprint`
  (sorted SKU/base ID sets), `content_version`/`content_fingerprint`
  and `config_fingerprint` (stable FNV-1a 64-bit hashes over deterministic
  serialization and the ordered content document list). The field is optional
  in serde: legacy snapshots without it are accepted, hydrated and have
  metadata attached in memory by bootstrap. The metadata is persisted with the
  next snapshot write (mutation/tick, recovery or catch-up checkpoint, or a
  dirty shutdown save); an idle clean restart remains revision-neutral, does
  not write, and logs the legacy warning again until such a write occurs. On
  load, bootstrap computes `snapshot_drift`; metadata mismatch is logged as a
  warning (not a fatal error) because hydration and catalog/content version
  sync explicitly support data upgrades, while the hydrated world is still
  validated against the loaded catalog (index completeness, market seeds,
  `catalog_version`, `catalog_schema_version`). A mismatch therefore never
  blocks a valid existing snapshot but is visible in startup logs.
- **Hydration isolation:** `hydrate_loaded_snapshot` runs the deterministic
  legacy load order: `hydrate_legacy_market` splits into
  `hydrate_rules_from_config` (unconditionally rebuilds market `seeds` from the
  loaded catalog, overlays persisted `MarketState::pricebook_references` live
  references deterministically, keeps persisted `MarketState::supply_tiers`
  tier metadata for virtual stock, and fills missing rules) →
  `hydrate_catalog_state`
  (unconditionally rebuilds the compact `CatalogIndex`, syncs `catalog_version`
  and `catalog_schema_version`, and compares `catalog_structure_fingerprint`
  to detect structural SKU/base-set changes without reacting to metadata-only
  edits) → `hydrate_seeded_venues`, followed by `hydrate_progression` and
  `hydrate_world_content` (events, firms, predictions, office, campaigns).
  Structural changes (and legacy snapshots with missing structure metadata)
  run a safe Trade Desk stackable-only backfill, preserving existing/sold
  showcase uniques. Decoded snapshots start with empty derived catalog/seeds
  maps, hydrate idempotently, and preserve existing actor/market
  state/revision. Hydration cancels any legacy sparse backed Market Maker
  open-order escrow and clears the retired `World.market_maker` marker
  (`seeded:false`; omitted for fresh/unseeded worlds) without re-seeding;
  executable liquidity comes from T35 account-backed desks. Bootstrap
  then validates the hydrated catalog index and seeds against the loaded
  catalog. Legacy snapshots that still contain the old serialized `catalog` or
  market `seeds` fields decode with those fields ignored and hydrate the same
  way.
- **Golden fixtures:** `crates/engine/tests/fixtures/snapshots/` contains
  `v2_current.json` (canonical current-schema world with metadata, omitting
  derived catalog/seeds), `v1_pre_bump.json` (pre-v2 golden exercising the
  `v1_to_v2` migration, legacy derived-map removal and hydration),
  `legacy_v1_minimal.json` (pre-metadata/newer-field snapshot exercising
  serde defaults and hydration), `future_v99.json` (future version rejection),
  `malformed_missing_version.json` and `malformed_v1_truncated.json`.
  Tests: `crates/engine/tests/snapshot_migrations.rs`,
  `crates/engine/tests/snapshot_codec_parity.rs` (golden/full/legacy codec
  roundtrip, deterministic re-encode and synthetic 1k/2k account compressed
  size budgets below 32 MiB), `crates/runtime/tests/characterization.rs`
  (pinned golden envelope bytes/fingerprints), `crates/persistence/tests/codec.rs`
  (generic raw-envelope corruption/bomb errors with local schema bounds),
  `crates/server/tests/api_snapshot_migrations.rs` and domain parser tests.
- **Version bump procedure:** additive optional fields with `#[serde(default)]`
  plus hydration do **not** require a version bump. Bump
  `WORLD_SCHEMA_VERSION` and add a contiguous `from -> to` step to
  `SNAPSHOT_MIGRATIONS` when a persisted field is renamed/removed, semantics
  change in a way hydration cannot express, or a non-optional field is added.
  Then: (1) update the step and its unit test; (2) capture a golden fixture
  from the previous version (before bumping) and assert it migrates
  deterministically to the new current fixture; (3) add/adjust regression
  tests for old/new/future/malformed cases; (4) update this section,
  `docs/API.md`/`docs/DEPLOY.md` where behavior is described; (5) keep the
  rollout/rollback rule in `docs/DEPLOY.md` (older binaries reject newer
  snapshots; restore the pre-upgrade dump to roll back). Coordinate snapshot
  field additions with persistence lifecycle changes (atomicity/catch-up).
  Any additive field that is serialized in the canonical snapshot changes
  the current golden fixture's roundtrip shape (now `v2_current.json`):
  regenerate the current golden fixture (and add a legacy fixture missing the
  field if hydration/default behavior matters) even when no schema-version
  bump is needed. Envelope format changes bump `SNAPSHOT_FORMAT_VERSION` in
  `crates/snapshot-codec/src/codec.rs` (re-exported by persistence) independently
  of `WORLD_SCHEMA_VERSION`.

### Runtime data validation

- `domain::catalog::parse_catalog`/`parse_catalog_value` run
  `Catalog::validate_runtime`: schema/version, empty-entity checks, unique ids
  (including containers) and cross-references (base → category/rarity/collection,
  SKU → base/category/rarity/price, container → base/SKU/key/drop targets),
  key requirement consistency (required key base/SKU present, keyless
  containers without key fields), non-positive drop probabilities / invalid
  StatTrak chances rejected and drop probability sums = 10 000 bps. Full
  text/image/curated-count validation remains in the importer validators.
- `domain::content::parse_content` validates all seven content envelopes share
  `schema_version`/`content_version`, config validates, runtime-consumed raw
  sections exist with the expected shapes (quests/paths/flags/campaign, events
  arrays/news channels, office themes/slots/guestbook, firms arrays/voices/
  flows) and quest ids are unique/non-empty.
- `engine::world::validate_runtime_data` adds cross-checks (config matches
  content bundle, all difficulties/contacts present, unique non-empty quest
  ids) before world initialization and bootstrap load.
- Optional offline PriceBook (`docs/PRICEBOOK.md`): server bootstrap loads
  `DATA_DIR/pricebook.json` once when present (missing is valid; malformed/
  invalid present fails bootstrap closed) and validates it with the same pure
  `domain::pricebook::validate_pricebook` shared with the importer. Boot/reset
  apply `World::apply_pricebook` at a world mutation boundary (idempotent by
  version + artifact SHA-256, rejects tick/catch-up interleaving; bootstrap
  uses `apply_pricebook_at_boot` before restart-recovery ticks): live
  listing medians for mapped catalog `(market_hash_name, phase?)` rows update
  effective market seeds/references while suggested-only/unavailable/missing
  rows keep/reset to catalog heuristics (including previously materialized
  states) and are counted as fallbacks. Every resolved mapped row also records
  a compact numeric supply tier (`0..=5` from listing quantity) in
  `MarketState::supply_tiers`; the shared effective supply helper applies
  class tables plus effective-reference-price and non-sticker rarity caps to
  drive deterministic virtual baseline stock/targets (`max(1, effective + 1)`;
  tier 0 is zero-stock finite floor with no campaign/event restock), unique
  offer counts, intake states, caps accounting and quotes (unmapped rows keep
  deterministic `1..=6`/`10..=60` fallback ranges with the same caps; the 10
  classified limited unmapped containers are finite stock `1` with no
  restock/events/campaigns/promos, and curated worlds use the same eager
  fallback/cap/target rules without lazy virtual stock). Container Vault sales
  also clamp to the shared EV house-edge acquisition floor
  (`crafting.containers.ev_house_edge_bps`, preview-consistent unique
  premium), including promo/campaign paths and promo creation clamps. Re-applying a rotated artifact captures old reference prices before
  overwriting seeds, rebuilds both maps and reconciles touched virtual stock
  overrides,
  unique sold slots, cumulative stackable virtual sold units (legacy snapshots
  derive the counter once during hydration) and concrete house stock against
  the new baseline. Materialized targets/intake states resync only for
  baseline/tier-changed SKUs and honor category/reserve `Limited` guards (no
  stale `Open`/`Full` guard state, no upgrading guarded `Limited` states).
  Applied metadata (`World::applied_pricebook`, including
  `supply_tier_format`/`supply_tier_mapped`/`supply_tier_counts`), live
  references (`MarketState::pricebook_references`) and tier metadata
  (`MarketState::supply_tiers`) persist with serde defaults/skip so snapshots
  without a PriceBook are unchanged and are validated against the catalog;
  `GET /api/market-data/status` reports availability/provenance/age/staleness/
  applied version+hash/coverage/entry/fallback/supply-tier counts. There is no
  network fetch or runtime hot reload.
- Optional games artifact (`docs/GAMES.md`): server bootstrap loads
  `DATA_DIR/games.json` once when present (missing leaves games unavailable;
  malformed, invalid, catalog-reference, event-tag or PriceBook-mismatched
  present files fail bootstrap closed). Every drop and hero SKU must resolve
  to a usable positive live-listing PriceBook median; the validated immutable
  `Arc<GamesCatalog>` is reattached transiently after hydration and operator/
  admin world resets (never persisted or fingerprinted), while persisted
  `World.games` state stays readable when the artifact is absent.
- Build/CI: `Dockerfile` builds `vault730-importer` in the build stage and runs
  `validate` + `validate-content` + `validate-games` over `data/` before the
  runtime image is created; CI already runs the validators and deterministic
  `gen-content`/games generation checks.
- Cross-crate schema compatibility:
  the config schema is canonical in `domain::content::config`: authoring
  `Config`/`Units` (exact committed authoring order, `deny_unknown_fields`,
  required top-level sections, always serializing `credit.insurance`) and
  runtime `GameConfig` (frozen field order/serde attrs for snapshot
  fingerprints, no `units`/`comments`, unknown top-level sections ignored)
  compose the same shared section structs. Shared section structs reject
  unknown nested fields but keep documented serde defaults for legacy/partial
  documents; the importer re-exports the canonical types (old names as aliases)
  and retains authoring policy validation including `units`/`comments`.
  `crates/importer/tests/runtime_schema_completeness.rs` loads the committed
  pack through importer and runtime models and checks envelope/version
  alignment, key config anchors, counts and engine hydration parser outputs,
  recursive field-by-field parity (importer↔domain config payloads with only
  documented envelope/authoring-only key and default `credit.insurance`
  omission normalization, all seven importer authoring payloads vs committed
  raw documents, and domain typed views vs raw subsets), golden runtime
  `config_fingerprint`/`content_fingerprint` + `GameConfig` serialization length
  pins, and importer→domain type identity.
  `crates/importer/tests/config_validator_parity.rs` differentially checks the
  importer and domain config validators on a mutation matrix (shared hard
  invariants, documented authoring-only divergences, safety property), and
  `crates/importer/tests/content_docs_drift.rs` guards `docs/CONTENT.md`
  against committed config sections and vocabulary constants. Contacts,
  quests, events, firms, office and agent-identity schemas remain behind the
  B8-1 parity guards and are incremental unification follow-up only.
  The server startup path intentionally avoids an `importer` dependency
  (`domain::content::parse_content` → `GameConfig::validate` +
  `engine::world::validate_runtime_data`); full authoring validation remains
  in CI/build. `crates/domain/tests/data_files.rs` covers runtime
  envelope/reference/container rejection and version alignment.

### Profile retirement and retention

`World::retire_profile` runs one deterministic, idempotent cleanup path before
marking the profile retired and bumping the revision:

| Subsystem | Retirement policy |
| --- | --- |
| Market | Cancel all open orders, icebergs and ladders; refund cash/locked units. |
| Exchange | Cancel every open offer where the profile is either side; Exchange offers hold no escrow (validated at settlement). |
| Wanted Board | Cancel open ads posted by the profile and refund remaining Vault escrow. |
| Quiet Desk | Cancel open deals and release private item/cash escrow; remove exposure and daily depth counters. Counterparty books/indications are platform-managed synthetic liquidity. |
| Lot House | Cancel live profile-owned bundles/auctions, refund their highest bidder and return consigned items; refund the profile's active bids on other live lots, reset those lots' price state and remove its watches. |
| Predictions | Remove all position rows; open/closed positions are settled at the current CPMM mark from pool cash then reserved house bankroll without price impact or fee. |
| Credit | Accrue interest, repay from available Vault Balance, release all collateral back to the profile and close the loan; unpaid secured debt becomes bounded House bad debt. No liquidation/notification path targets a retired profile. |
| Office / social | Remove office state/guestbook authorship, league membership, rival assignments and expire open rival challenges; clear watchlist and price-alert targets. Historical journal/ledger/notifications stay under the stable id. |
| Escrow safety | Any residual Market/Vault escrow balance is refunded with an audit ledger entry; profile escrow ends at zero. |

Retired profiles are retained by default so history and audit context remain
available. `World::delete_profile(profile_id, now_ms)` (operator
`POST /api/operator/profiles/{id}/delete` with typed `confirm_name`) performs
an atomic retire-cleanup + purge on a trial clone: it ends an active session
(including deferred catch-up semantics), runs the complete cleanup, returns
`ProfileDeleteBlocked { blockers }` without mutating if any open reference
remains, then removes the profile row and private per-profile state while
preserving terminal public history (Global Tape, public recent trades, ledger
records, terminal Wanted ads/fills, Lot House records/bids/settlements,
prediction tape entries, active prediction subject references and terminal
Exchange offers shared with another local profile). Private state removed:
owned inventory, progression, office/guestbook rows, credit account, trade
journal, offline report, league/rival/Quiet records, private Exchange/OTC
history, rolling vault intake quotas, idempotency cache entries and MIB
signals. Remaining profile Market/Vault balances are remitted to the external
sector with explicit ledger entries before the wallet row is removed, keeping
money conservation exact. Missing/already-deleted
profiles return `ProfileNotFound`. `World::purge_retired_profiles(before_ms,
limit)` (operator `POST /api/operator/profiles/purge`) removes quiesced
retired profiles in deterministic oldest-first batches applying the same
purge/history policy; each candidate is re-cleaned and skipped if any open
reference remains, while active/current profiles are never touched. Retiring a
profile whose active session is in
deferred catch-up preserves the unprocessed game interval by rebasing the
real-clock anchor backward before ending the session, so the next session
processes exactly the remaining deferred ticks (once) plus later elapsed time;
`catchup_progress` and active-session state are cleared.
The default retention window is
`DEFAULT_RETIRED_PROFILE_RETENTION_MS` = 30 days; operator requests may pass
an explicit `before_ms`/`limit` (max 500) or explicit retired `profile_ids`
(smoke cleanup). Bounded public histories (Global Tape, per-SKU recent trades,
ledger records, Wanted/Lot history and prediction tape) remain by design.
Active prediction markets
whose self-referential subject (`profile_upper_half`) belonged to a purged
profile keep their `params.profile_id` reference and resolve `NO` once the
profile is absent from league tables, matching its post-retirement behavior;
resolved/voided markets have the subject reference scrubbed. Operator retire
and delete use `commit_mutation` (single atomic saved trial) and operator purge
uses `commit_mutation_if` so failed snapshot saves roll back the trial and true
no-ops skip persistence.

Bounded structures keep snapshot size and tick scans predictable (windows are
sized in `data/content/config.json` or module constants): Global Tape retention
(5 000 entries), candles (500 tick candles per SKU), recent trades (100 per
SKU), terminal market order history (1 000), ledger tail (5 000), per-profile
journal (200)/notifications (100)/story (500)/contact messages (50 per
contact)/progression history (1 000), bounded lockers/rules (max 12/20),
watchlist seen-promo history (active + 64), price/vault history windows,
regime/index history (600 points), whale alerts (200), float estimates (120),
rivals/challenges/messages, prediction price/tape history, quiet ledger and
leaks, lot bid history and offline reports (latest per profile). `World` holds
no cached absolute timestamps that cannot be reconstructed across restarts;
the server persists volatile clock/session/heartbeat changes via a snapshot
fingerprint even when the engine revision did not bump.

Snapshot save/load and tick performance are measured in release mode by
`crates/server/tests/perf.rs`; see `docs/BALANCE.md` for numbers and budgets.

### Snapshot persistence pipeline, cadence and stats

- **Capture under lock, serialize/off-lock:** `World` clones are shallow for
  the immutable `Arc<CatalogIndex>` catalog metadata and cover only mutable
  state. `AppState` clones the world while holding the world mutex just long
  enough to capture a consistent point-in-time snapshot, then releases the
  mutex. `serde_json` value conversion, streaming FNV-1a fingerprinting/byte
  counting and `StoredWorld` construction run on Tokio's blocking pool
  (`tokio::task::spawn_blocking`) and the store write is awaited without the
  world mutex. Coalesced tick snapshots release `save_lock` after capture and
  run the unchanged check, canonical serialization and compression without it,
  then re-acquire `save_lock` for the final durable-identity check (persist
  epoch plus last-saved revision/fingerprint/marker unchanged), store write and
  bookkeeping. The epoch guard ensures a stale off-lock tick cannot overwrite a
  newer commit, a same-revision checkpoint or an operator reset even when its
  bumped revision would numerically exceed the current saved revision. The
  save/commit lock still serializes mutations, idle/catch-up saves and those
  final coalesced tick writes so snapshots cannot overlap; reads only take the
  world mutex. Ticker slices do not take `save_lock`: they serialize against
  trial-based world commits (mutation/catch-up/reset clone→swap) through
  `tick_commit_lock` and against snapshot capture through the world mutex.
  Coalesced persistence therefore never waits on `save_lock` behind a ticker
  slice: its unchanged check, serialization and final store write/bookkeeping
  avoid ticker engine contention, while its capture can still wait behind a
  ticker slice on the world mutex (reported as world-lock wait, not
  `persist_save_lock_wait_ms`, but still included in total save latency).
  Global lock order is `tick_commit_lock` → `save_lock` → `world`.
- **Immediate vs coalesced durability:** HTTP mutations
  (`commit_mutation`/`commit_mutation_if`/`commit_idempotent_mutation`),
  idle-session end, operator reset, catch-up checkpoints (every 200 ticks) and
  catch-up completion all persist immediately and fail as before. Only
  background tick-boundary snapshots are coalesced: `tick_once` marks one
  latest-wins pending flag and a single worker flushes at most once per
  `TICK_PERSIST_INTERVAL_MS` (env, default 15000 ms). The worker holds no
  queued snapshot copy; each flush captures the latest world under lock, so
  pending memory is O(1) and no saves overlap. A crash can therefore lose at
  most the tick-only interval window, while commands/session state remain
  durable immediately. The production worker reads the wall clock once at
  flush entry and uses that reading for both the pending/due check and the
  recorded attempt timestamp; deterministic tests pass an explicit fake
  timestamp to `flush_tick_persist_if_due`.
  `start_tick_persist_worker` is guarded against duplicate starts and is
  terminal after shutdown; background workers are spawned only after the
  listener binds so bind failure leaves none detached.
- **Failures and stale saves:** a failed coalesced tick save marks
  `persistence: "failed"` (readiness 503) and re-arms the pending flag with
  bounded exponential backoff (the configured cadence for the first retry,
  then doubling up to 30 s; the first consecutive failure logs at `warn`, later
  retries at `debug`). Readiness stays failed until a save succeeds; a later
  successful save clears it and resets the backoff. A coalesced tick save that
  loses a durable race is treated as stale (recorded as `save_skipped_stale`,
  not a failure): its post-serialization check finds the durable identity
  changed (newer commit, same-revision checkpoint or reset), its prepared
  revision is not newer than the saved revision, or the store returns an
  optimistic `RevisionConflict`. It never surfaces to clients, never degrades
  readiness, never rewrites saved revision/fingerprint/marker from the stale
  capture, keeps/advances the last-saved revision to the newer durable revision
  and re-arms pending so the next cadence writes the latest world with a fresh
  revision. Mutation conflicts/failures still return `500` and roll back the
  trial.
- **Readiness and cancellation ordering:** every readiness marker update
  (`mark_persistence_ok`/`mark_persistence_failed`) and last-saved bookkeeping
  write runs while `save_lock` is held, including `replace_world` (no marker
  update after the lock drops), so concurrent saves/resets cannot invert the
  marker. After a store write succeeds, revision/fingerprint bookkeeping and
  readiness are updated before awaiting the world lock for the trial/reset
  swap; if a handler future is cancelled while waiting for that lock, the next
  save sees the persisted revision and bumps past it to heal (the in-memory
  world can lag the store until that next save; final shutdown persistence
  reconciles it before release).
- **Shutdown:** SIGINT/SIGTERM cancels the shared `CancelToken`, joins the
  ticker/idle-watchdog/writer-keepalive tasks and any registered catch-up
  worker cooperatively (leaving resumable progress on interruption), then
  calls `AppState::shutdown_persistence()` to stop the tick persistence worker
  and await any in-flight coalesced save. The final snapshot is then persisted
  once — a revision-neutral checkpoint while catch-up progress is pending or
  `persist_world()` otherwise (a no-op when the drained save already persisted
  it) — and the exclusive writer guard is released even when the final save
  fails. The drain await has no internal timeout and is bounded by
  store/database timeouts and the compose stop grace period; pending unsaved
  tick state is left dirty for the final snapshot.
- **Stats and observability:** `state.persistence_metrics()` returns lock-free
  `save_attempted`/`save_succeeded`/`save_failed`/
  `save_skipped_unchanged`/`save_skipped_stale` counters,
  `tick_persist_requests`/`tick_persist_coalesced`/`tick_persist_flushes`,
  last duration/serialization/store-write ms, serialized bytes and save/world
  lock wait & hold last/max ms. Coalesced saves log at `debug` and failures at
  `warn` without per-tick info noise or secrets. Snapshot size bounds are
  `< 96 MiB` canonical JSON (measured ~56.4 MiB for the 7-day 38,330-SKU
  full catalog) and `< 32 MiB` compressed stored snapshot (measured ~4.2 MB),
  enforced by the server perf/snapshot tests; curated-world harness snapshots
  remain ~19–24 MB.
- **Integration hooks:** `/api/metrics` reads
  `state.persistence_metrics()` (mapping `save_succeeded`/`save_failed` and
  `last_save_duration_ms`/serialized bytes into the compatibility counters and
  exposing the full snapshot fields) plus
  `state.event_hub.subscriber_count()`/`connections_total()`/`resyncs_total()`/
  `replayed_events_total()` (not the legacy raw `state.events` channel), and
  `state.read_model_builds` (conditional-GET read-model build counter);
  `AppState::broadcast` increments the observability broadcast counter and the
  `/api/events` handler records hub connections/resyncs/replays; checkpoint
  helpers (`persist_checkpoint`/`prepare_checkpoint_snapshot_off_executor`)
  and shutdown drain route through the same off-lock preparation/save-lock
  helpers and call `shutdown_persistence()` alongside the catch-up join;
  `TICK_PERSIST_INTERVAL_MS` and `STARTUP_CATCHUP_MAX_TICKS` are validated by
  `config.rs` and passed through both local and Coolify compose files.

## Command flow (HTTP → engine → snapshot)

1. Axum extracts path/query/JSON (`ApiJson`, 64 KiB body limit) and DTOs;
   validation/shape failures return structured `ApiError` envelopes.
2. Handlers resolve the active session from the signed `vault_session` cookie
   (`session.rs` + `require_claims`/`verify_session`), then lock the world mutex
   (`AppState::world`). Public reads do not lock mutably; optional-cookie reads
   decode a valid active-session cookie for viewer fields.
3. All mutations call an engine operation (for example `place_order`,
   `execute_checkout`, `execute_quiet_indication`, `create_bundle_lot`,
   `join_league`, `advance_ticks`). Engine operations validate before/trial
   mutation so failures leave state untouched; successes return typed views or
   summaries.
4. Mutation handlers call `AppState::commit_mutation` (or
   `commit_mutation_if` when a command can legitimately be a no-op, or
   `commit_idempotent_mutation` for the five idempotency-key endpoints): under
   the `tick_commit_lock`, `save_lock` and world mutex it clones the world into a
   trial, runs the command on the trial, serializes and saves the snapshot with
   the optimistic revision check, and only after a successful store write swaps
   the trial into memory and updates the last-saved revision/fingerprint. A failed save
   discards the trial and returns `500 internal_error`, leaving the in-memory
   world identical and flipping `GET /api/ready` to 503 until a later store
   save succeeds; the returned `revision` is the persisted revision. Every
   commit/save/replace helper also checks the writer guard before any store
   write and fails closed with HTTP 503 `writer_lock_lost` (without changing
   in-memory or stored world) if this process lost the exclusive PostgreSQL
   writer lock.
   `commit_mutation_if` skips serialization/save/swap when the closure reports
   no change, so no-op requests never flush pending volatile clock changes.
   Read-only/preview/dry-run paths avoid the commit helper entirely: public
   pedigree reads check activation eligibility under a plain read lock,
   `inventory/rules/apply` dry-run uses the read-only engine preview, and
   trade-journal no-ops, missing contact-message marks, no-op notification
   marks, no-op lot watches and ack-without-report return without saving.
   Supported idempotent endpoints check the cache on the live world before
   cloning (replays do not clone or save; only mutating successes are cached)
   and store the bounded response cache in `World.idempotency` inside the same
   snapshot (`409 idempotency_key_reused` on a different body). Trial
   serialization runs after releasing the world mutex on Tokio's blocking
   pool; `tick_commit_lock` serializes the trial with ticker slices (and
   `save_lock` serializes snapshots/commits) so neither mutations nor ticks can
   interleave with the clone→apply→swap sequence. Background tick-boundary saves are coalesced
   through the latest-wins worker at `TICK_PERSIST_INTERVAL_MS` (default
   15000 ms); idle-session end, catch-up checkpoints/final save and shutdown
   use immediate `AppState::persist_world()` with the same lock and
   fingerprint bump path (see *Snapshot persistence pipeline, cadence and
   stats*). Operator reset uses `WorldStore::replace`, a single atomic
   unconditional upsert so failed resets leave the old stored snapshot intact.
   Handlers then broadcast a public SSE event
   (`revision`/`session`/`notification`/`tick` or catch-up events; quiet/private
   values never broadcast). Mutations return at least `revision` plus their
   result; lists return `{ items, total, ... }`.
5. Read models (`views.rs`, domain view modules in engine) compute derived
   summaries (net worth, balances, summaries, catalog joins) without mutating
   world state. Cleanup Batch A adds public catalog facets/top movers
   (`/api/market/facets`, `/api/market/movers`), server-persisted per-profile
   notification read state (`/api/me/notifications/read`,
   `/api/me/notifications/{id}/read`) and bounded live-marked portfolio history
   (`/api/portfolio/history`, samples at creation and each day boundary; live
   inventory/prediction marks used by `/api/me` and portfolio reads).

### Public read-model efficiency and live invalidation

- **Top-of-book snapshot:** `engine::valuation::TopOfBookSnapshot` captures
  public best bid/ask levels for every SKU in one pass over resting orders and,
  when a viewer is supplied, builds a second viewer-excluded map (two passes
  total for viewer requests). `World::quote_with_book`,
  `World::quote_lite_with_book` and the underlying
  `fvm_and_public_book_for_viewer_with_book` produce byte-identical results to
  the direct scan paths; snapshots are per-request/per-revision only (rebuilt
  after any order/tick mutation, never persisted or reused across revisions).
- **List/mover/detail paths:** `/api/market/items` builds one snapshot per
  request, filters statically and computes lightweight price/spread/volume
  keys before pagination, then constructs full summary cards only for the
  requested page; `/api/market/movers` scans lightweight quotes and materializes
  full rows for selected gainers/losers; market/vault detail variants reuse the
  same snapshot instead of scanning orders per variant. All read routes share
  one `CatalogIndex` built at bootstrap in `AppState` from the immutable
  parsed catalog (world replacement/reset leaves it untouched; swapping the
  catalog would require rebuilding both state fields together), so catalog
  lookups do not rebuild BTreeMaps per request.
  `/api/vault/items` uses compact `vault_list_key` pricing keys (shared with
  `sku_quote`) and builds full summaries only for the requested page;
  `/api/vault/intake` filters and paginates SKU rows before building summaries
  (default 100, max 500). `http_cache` provides strong SHA-256 ETags,
  RFC-9110 weak `If-None-Match` parsing (`*`, `W/`, lists, whitespace, duplicate
  headers, malformed tokens ignored) and cache policy headers: high-value reads
  (`/api/market/items`, market detail, movers, `/api/vault/items`, vault detail,
  `/api/catalog/lookup`, plus facets' body hash) return 304 with
  `Cache-Control`/`Vary: Cookie` before catalog/quote work. ETags include world
  revision + `world_time_ms`, immutable catalog/content versions, normalized
  query parameters and resolved viewer profile id for optional-cookie reads;
  validation/errors run first and never become 304. Anonymous public reads are
  `public, no-cache, must-revalidate`; viewer-specific reads are
  `private, no-cache` with `Vary: Cookie`.
- **Batch catalog lookup:** `GET /api/catalog/lookup?skus=...` resolves up to
  100 unique SKUs in one request with `MarketItemSummary` rows and a `missing`
  list; the web `useSkuLookup` hook chunks larger sets into bounded react-query
  cached batches instead of one detail request per SKU.
- **Compact Screener read model:** `GET /api/screener` builds one compact row
  per SKU (quote lite + consensus + effective Vault intake state) and caches
  the immutable snapshot per world revision/time/viewer in a bounded
  `ScreenerCache` (two entries); conditions, search, sorting, pagination and
  saved-screen summaries (`screens[]`, optional matching SKU ids for alerts,
  capped at 8 screens and 5,000 returned SKU ids per request with
  `skus_truncated` flags) run against the cached snapshot outside the world
  lock. The web Screener
  loads one filtered page per query instead of paging the entire catalog
  through `/api/market/items`, `/api/analyst/consensus` and
  `/api/vault/intake`; conditional GETs still avoid cache builds on 304.
- **Operator economy observability & controls (T50):**
  `GET /api/operator/economy/metrics` builds one aggregate snapshot
  (population, money supply/conservation/issuance, fees, wealth Gini/percentiles,
  venue fills/volume, SKU coverage/spread/depth/volatility, supply/float,
  rivalry/news/NPC games/seasonality, snapshot codec bytes, tick/commit latency,
  scheduler starvation/deadlines and deterministic alerts) cached per
  `(revision, world_time_ms)` in a two-entry `EconomyMetricsCache` and cleared on
  world reset; responses are aggregate-only (`aggregate_only_no_pii`).
  Persistence byte/save counters inside `runtime::snapshot` share that cache
  key, so same-revision coalesced saves may lag in repeated cached reads until
  the next revision/time cache entry. The
  operator controls `pause`/`step`/`population` persist through the same
  `commit_idempotent_mutation` single-writer path (typed confirm, optional
  `X-Idempotency-Key`, writer-lock fail-closed, audit log + SSE). `World`
  persists an additive `operator_paused` flag that freezes wall-clock ticks,
  offline catch-up and idle timeout while reads stay safe; manual stepping is
  bounded (1..=240 ticks) and only allowed while paused; population seed/scale
  validates T28a bands/max_active via `try_population_targets` and never wipes
  existing agents (destructive full wipe remains the guarded world reset).
  The operator dashboard tab renders these tables/charts/alerts with typed
  confirmation dialogs and reduced-motion-safe bars.
- **SSE ids/replay/resync:** `SseHub` embeds a per-process boot epoch in every
  event id (`<boot-epoch>-<seq>`) and a monotonic sequence within that epoch,
  assigns ids to every broadcast payload (all existing event kinds), appends to
  a bounded replay ring (`SSE_REPLAY_EVENTS`, default 256, max 4096), and fans
  out via a bounded broadcast channel (min 256/max 8192). The boot epoch
  isolates sequence spaces across restarts, so any `Last-Event-ID` from a
  previous process triggers `resync_required` even if its sequence falls inside
  the new process range. `/api/events` atomically subscribes then snapshots the
  ring under the hub lock: no `Last-Event-ID` sends the initial `revision`
  snapshot with the current `<epoch>-<latest_seq>` id (`<epoch>-0` before any
  event); a valid retained id in the current epoch replays every later event
  once then continues live; a caught-up id replays nothing;
  malformed/epoch-mismatch/future/evicted ids or a lagged subscriber receive a
  named `resync_required` event with current revision/status and string
  `current_event_id` (`client_lagged` renews the receiver at the resync
  boundary first so no gap can follow). Keepalive comments never carry ids.
  Keepalive/state ids are in-memory per process; only one API writer runs.
  `SseHub` exposes observability stats: `subscriber_count()`,
  `connections_total()`, `resyncs_total()`, `replayed_events_total()` plus
  `record_connection()` (called by the handler); the legacy `state.events` raw
  channel is only for existing white-box tests and must not be used for SSE
  subscriber metrics. See `docs/API.md` for the protocol, subscriber caps and
  metrics hooks.
- **Client invalidation:** `LiveEventsProvider` uses
  `LiveInvalidationScheduler`: tick-driven invalidation is throttled to 4 s and
  skips static facets and low-churn roots (profiles, quests, paths, contacts,
  journal, offline-report, pedigree). `market.lookup` participates in the 4 s
  tick refresh so lookup summary quote fields (FVM/24h change/sparkline) stay
  near-live. Revision/notification events keep the fast 250 ms broad
  invalidation (except screener/operator/bootstrap/trade-journal and the
  SSE-patched `world.status` query), and session events still invalidate
  everything. `resync_required` (named SSE event or JSON `type`) cancels
  pending throttled work and immediately invalidates all queries (which marks
  the active `/api/world/status` query stale and refetches it once, without a
  separate duplicate `refetchQueries`), resets throttled/revision tracking and
  SSE revision ref so `StatusRevisionBridge` does not double-invalidate that
  refetch. Transient
  EventSource errors rely on native reconnect (which sends `Last-Event-ID`);
  only a permanently `CLOSED` stream reopens, at most once with a single timer.
  `LiveEventsProvider` records the last SSE-applied revision so
  `StatusRevisionBridge` only treats *polled* revision changes as missed-event
  reconciliation, preventing SSE status patches from bypassing the tick
  throttle; `/api/world/status` polling remains the fallback and still
  reconciles missed revisions/reconnects.
- **Benchmarks:** `crates/server/tests/read_perf.rs` (ignored, release or debug)
  reports average HTTP timings/bytes for market items, movers, Vault items,
  Vault intake, detail and catalog lookup with 180 open limit orders; run with
  `cargo test -p server --test read_perf -- --ignored --nocapture`.

### Sessions, clock and offline catch-up

- `POST /api/session/select` enforces one active session; `replace: true`
  ends the previous profile session first. Offline elapsed real time since the
  last clock anchor is mapped to x1 ticks. Zero-tick, sub-tick and 1–2 tick
  gaps are applied synchronously so the session is immediately writable; more
  than 2 ticks uses deferred chunked catch-up: the response returns
  immediately with `catching_up = true`/`offline_report_pending = true` and a
  background Tokio task runs `World::advance_catchup_step(10)` chunks, yields
  between chunks, broadcasts throttled `catchup_progress` (≤4 Hz), persists
  revision-neutral checkpoints every 200 ticks (same stored revision, no
  simulation revision bump), then finishes with `catchup_completed`,
  `offline_report` ready and the profile's Offline Report. While a session or
  startup/restart recovery is catching up, writable mutations and session
  select/leave return `409 catching_up`; session-owned catch-up keeps its active
  session so reads remain available, while restart recovery has no active
  session (public reads remain available; session-scoped GETs return
  `409 no_active_session`); the idle watchdog does not end a catching-up
  session.
- The background clock ticker runs every 250 ms: while a session is active and
  not catching up it advances `world_time_ms` by elapsed real time × speed via
  `World::advance_online_to`, requests a coalesced snapshot when tick
  boundaries crossed and emits a throttled `tick` event. Coalesced tick saves
  flush at most every `TICK_PERSIST_INTERVAL_MS` (default 15000 ms) via a
  single-flight latest-wins worker, so high-speed ticks do not serialize and
  write the whole snapshot on every tick. Ticker slices take
  `tick_commit_lock` (plus the world mutex) instead of `save_lock` so they
  cannot interleave with a trial-based commit's clone/swap. Coalesced
  persistence therefore never waits on `save_lock` behind a ticker slice:
  unchanged check, off-lock serialization and final store write/bookkeeping
  avoid ticker engine contention, while capture can still wait on the world
  mutex for a ticker slice to finish (recorded as world-lock wait, not
  `persist_save_lock_wait_ms`, but still included in total save latency). The
  `tick_wait_save_lock_ms` histogram name is retained for API compatibility
  and records the per-slice wait for `tick_commit_lock`. The idle watchdog runs
  every second, ends a session after the configured inactivity window (30 s),
  returns speed to x1 and persists the session change immediately. Speed
  presets are `[1,5,10,25,100,250,1000]`; offline catch-up is always x1.
  Catch-up progress checkpoints every 200 ticks use a revision-neutral store
  checkpoint (`WorldStore::save_checkpoint`), updating the stored progress/time
  snapshot without advancing the simulation `revision`; normal mutation saves
  keep the strict `stored.revision < snapshot.revision` optimistic check. This
  keeps final revision and tape-entry revisions identical to unbounded
  synchronous recovery. Catch-up parity with live x1 is covered by
  server/engine tests.
- Graceful SIGINT/SIGTERM shutdown signals the shared cooperative
  `CancelToken`, stops and joins the ticker/idle-watchdog/keepalive tasks,
  cancels and awaits the active catch-up worker (session-owned or restart
  recovery), drains the coalesced tick persistence worker via
  `AppState::shutdown_persistence()` (including any in-flight save), then takes
  the single coherent final snapshot (revision-neutral checkpoint while
  catch-up progress is pending, otherwise normal persistence) under the
  save/world locks, releases the exclusive writer guard and connection, and
  drains HTTP connections. A worker stopped between chunks leaves resumable
  `catchup_progress` (or completed session state) in the final snapshot; no
  background task can mutate or persist concurrently with or after that save.

## Engine tick pipeline and hook order

`engine::sim::advance_ticks_with_context` processes crossed tick boundaries in
a fixed order. Hooks are pure and idempotent per tick index; the world clock
inside each tick is set to the tick boundary timestamp, then restored to the
batch end. `advance_ticks` is used by the clock ticker, offline catch-up, the
`/api/test/ticks` helper and the harness.

**Deterministic deadline pipeline (T48).** Every stage below runs through
`World::run_deadline_stage(crate::sim::deadlines::DeadlineStage::…)` with the
exact `tick_end_ms`, independently of the bounded agent action budget. The
persisted `World::deadlines` state records `ticks`, per-stage last tick,
`stage_runs`, `late_skips` and skipped-tick `missed_stage_ticks`; duplicate or
out-of-order stage invocations are counted as late skips and their idempotent
hook is not executed. Transient `World::deadline_last_tick_stats()` exposes
per-tick stage order and the configured `tick_deadline_ms` for T50/T58.
Deadlines (interest/loans/margin grace, offers/wanted/Quiet/lots, promos,
booms, predictions, Armory rotation) therefore fire on the first tick whose
boundary meets the deadline at x1, x1000 and chunked catch-up. Catch-up steps
apply at most `simulation.scheduler.max_catchup_ticks_per_batch` ticks per
batch (restart recovery loops batches within its tick budget). The T30
scheduler maintains a persisted incremental active-agent index
(`active_by_archetype` queues, `unserved_order`/`turn_order` fairness sets,
`first_seen_tick` baseline and persistent `agent_cursor`) updated on
initialization, births, splits, retire/bankrupt and rival bankruptcy hooks;
per-tick selection inspects only budget-bounded slots
(`scheduler_agents_visited`; `active_agents_scanned` is zero outside legacy
index rebuilds) using the deterministic level-major archetype-interleaved
order without rebuilding/cloning all active agents. Cap-saturated or fully
selected archetypes are excluded before ordinal math, overdue scanning uses a
persisted per-tick lower cursor and underflow-safe window math (`tick < window`
has no overdue agents), and each pick has a constant candidate-visit bound
with stale/cap-blocked skips counted toward the bounded stale budget. New agents accumulate the
fairness window from first activation, preventing birth false positives.
`speed`-scaled budgets
(`SpeedSemantics::scheduler_action_budget_bps`: x1 10 000 bps, x1000 3 076 bps
with a fairness window floor); `bot_scheduler_counters()` exposes cumulative
actions/starved/late-skip/fairness/max-gap/index counters and
`SpeedSemantics::replay_key`/`World::speed_replay_key()` bind seed, active
speed and `World::speed_epoch`.

For each history index `h` from 1 (oldest crossed tick) to `ticks`:

1. **Calendar boundaries** — `run_boundaries(tick_end_ms)`: week boundary
   (`on_week_boundary`, only when `last_week_index` changes; week is evaluated
   before day, including league settlement ordering and Gazette publication)
   and day boundary (`on_day_boundary`: daily resets, news/daily cycle, Armory
   rotation checks, league snapshots, prediction schedules, macro expirations).
2. **Venues** — `on_venues_tick(tick_end_ms)`: exchange/wanted offer expiry,
   Quiet Desk expiry/decay/indications/leak ticks, Lot House auction/lot
   expiry and settlement, venue actor hooks.
3. **Bots** — `on_sim_bots_actions(tick_end_ms)`: lazily initializes the
   finite-capital bot ecosystem on the first tick with a non-retired profile;
   deterministic per-firm cadence/actions across archetypes (market makers,
   flippers, snipers, collectors, whales, casual cohorts, unboxers/alchemists,
   analysts), Armory activity, rival competition, venue hooks (Exchange, OTC,
   Quiet, Lot House) and weekly budget accounting. Deeper MM-3 behavior is
   bounded per firm/tick over focus + hot + indexed owned + small
   deterministic samples (never a full catalog/inventory scan): snipers value
   resting unique asks by float/pattern/sticker/edition attributes against
   effective pricing and cash-out caps, then relist unlocked wins at
   fee-aware targets; unboxers trade/open specialist
   capsule/sticker/charm/agent/collectible containers with `PriceBook` supply
   tier/confidence guards (tier-0 finite/no-restock raises EV/discount bars)
   and list outputs; collector funds post bounded funded Wanted demand for
   souvenirs, missing collection SKUs, rare crafts and boosters; whales post
   bounded promo-capped Market bids for the same targets. All new paths use
   existing ownership/budget/escrow/lock/promo-aware caps and never mint
   faucet funds.
4. **VAULT730** — `on_vault_tick(tick_end_ms)`: meta popularity/demand update,
   smoothed intake targets, per-SKU/category intake state machine with
   hysteresis/cooldown, promos/clearance, house reserve recap, quota pruning,
   bounded provenance activation scan, and pending MIB reads (without
   draining the buffer).
5. **Credit** — `on_credit_tick(tick_end_ms)`: accrual, margin calls/grace,
   forced liquidation, bad debt and collateral marks.
6. **Market** — `on_market_tick(tick_end_ms)`: reference/FVM drift and mean
   reversion, event shock hooks, MIB collection/drain and attention/capital
   flow effects, plus the T35 sparse liquidity requote hook (refreshes only
   touched/expired mandates with unchanged quote ids preserved) and legacy
   backed Market Maker retirement/cleanup. The old `market_maker_core` venue
   and display-only `indicative_market_maker` no longer provide executable
   liquidity in enabled simulation worlds; disabled-mode indicative fallback
   stays marked `executable:false`.
7. **World events** — `on_world_events_tick(tick_end_ms)`: event director
   scheduling/selection/macro state, active-event-kind synchronization (R10),
   newsroom/Gazette/wires/rumors, rivals, analyst desk and league tick/settle
   hooks (including config-gated T33 narrative daily refresh).
8. **Predictions** — `on_predictions_tick(tick_end_ms)`: ensure active markets
   from templates, observe resolver inputs against snapshotted targets (R13),
   close trading at close time, resolve once and settle payouts/solvency.
9. **Regime/index/whale/watchlist/maintenance** — `on_sim_regime_tick`
   (index, smoothed regime probabilities, whale footprint detection from
   public fills only, float estimates), `on_sim_watchlist_tick` (price/promo
   alerts), `on_sim_bots_maintenance` (periodic bankruptcy/entrant handling,
   league bot snapshots/firm reports), `on_office_tick` (display cleanup).
10. **Progression LAST** — `on_progression_tick(tick_end_ms)`: quests,
    contacts/trust, campaign/path progress, achievements, Armory rotation and
    XP/credit updates, armory redemption→theme FVM coupling (final fix wave).
    Progression is deliberately last so every system's events/signals are
    visible to quests and trust.

The **Market Impact Bus (MIB)** collects typed signals (`TapePrint`,
`SupplyChange`, `DemandSignal`, `CapitalFlow`, `AttentionSignal`, `LeakSignal`,
`RumorSignal`, `ExternalFlow`, `ReputationSignal`) from all venues/Vault/bots;
subscribers include valuation/reference/FVM, meta/intake, bots, newsroom,
progression and SSE-facing revision events. Quiet Desk privacy invariant: quiet
settlements never append public tape entries, never move public reference/FVM
directly, and never broadcast SSE price data; deterministic QuietLeak records
(R9) are the only path to public newsroom rumor/whale-watch/exposé output.

**Heterogeneous information diffusion (T53):** `WorldEventsState::signals`
holds a bounded `SignalBoardState` (512 retained signal records, 4096 pending
deliveries hard caps plus config `simulation.news_diffusion` limits for
per-tick publishing `max_signals_per_tick`, separate fan-out/delivery
`max_deliveries_per_tick`, recipients, per-agent queue/attention, delay range,
noise bps and TTL). Events, newsroom articles (tone/neutral hash slices),
analyst consensus updates, wires and rumors publish structured signals with a
reveal tick; fan-out builds a 64-shard deterministic subscriber index once per
tick and selects bounded recipient subsets per signal with a bounded visit
budget (no full active-agent clone/sort per signal), applies per-agent
stream/seed hash delay, archetype attention weighting, private noise that
preserves sign and credibility scaling that preserves nonzero magnitude, and
delivers only due signals into the existing bounded T43 `AgentModelState`
signal queue. Pending-delivery overflow retains the earliest-due,
highest-attention priority prefix and drops the tail; per-agent and per-tick
delivery caps use the dedicated delivery config. Public reads
(`signal_board_overview`, `revealed_signals`, `signal_board` API field) expose
only revealed records plus last-tick route/delivery counters; future signals
never enter agent memory, quotes, forecasts or predictions before their
reveal. NPC rivalry stats (`LeaguesState::npc_rivalries`, max 256 pairs / 12
shared SKUs / 8 history snapshots) derive from real windowed tape fills plus
open/derived desk quotes using one explicitly ranked, deduplicated SKU list
capped at 64 (top 24 ranked quote SKUs plus deterministic quote-only sample,
max 8 firms/SKU), so quote-only standoffs create pairs and lexicographic key
order never drives selection. Compact bounded per-pair daily guards
(`npc_rivalry_daily_guards`, max 4096, retained across record eviction/churn)
keep reputation effects and stories at most once per pair per day. Pairs drive
bounded reputation, bid-side spread tightening (rivalry raises bid-side quote
pressure, narrowing spreads while preserving ask-side display) and partner
priority (rivals whose competition score reaches the documented intense
threshold `NPC_RIVALRY_PARTNER_MIN_SCORE = 2000` reorder peers even with ≤6
peers; bonus bounded 0..=500), archive inactive firms' pairs as tombstones, and
feed generated-firm `rivalry_watch` newsroom stories (leader and top contested
SKU attributed from actual shares/overlap weights; feed-only, no duplicate
spam and no extra agent signal spool) and Gazette NPC Rival Watch rows without
duplicate spam.

**Firm realism metadata and NPC challenges (T32):** each generated firm
carries additive identity metadata (`strategy_style`, `risk_tolerance_bps`,
`horizon_ticks`) distinct from T43 behavioral model parameters, plus bounded
career state (`career_tier` 1..=5, `promotions`, `demotions`,
`career_history[<=8]`), reputation/trust scalars (`reputation` -1000..=1000,
`trust_bps` 0..=10,000 neutral 5,000) updated deterministically per game day
from realized outcomes with bounded decay, rebrand history/aliases
(`former_names`/`former_slugs`/`rebrand_history[<=8]`; stable id/actor kept and
old refs resolve), and spin-off lineage (`parent_firm_id`/`lineage_root_id`/
`spin_off_generation` with bounded trait/metadata inheritance and separate
funded accounts). Older aliases beyond the bounded 8-per-type history are
evicted deterministically oldest-first; the public DTO exposes at most 16
combined aliases and at most 8 career/rebrand history rows. Snapshot hydration
(`hydrate_agent_realism`) clamps all T32 scalar bounds, prunes/dedupes histories
and aliases, clears future daily markers, and bounds NPC challenges/guards.
Reputation/trust feed bounded partner priority, interbank
credit risk pricing and order-flow spread tightening. NPC-vs-NPC challenges
(`LeaguesState::npc_challenges`, max 128, max 2 active per firm) derive from
active rivalry records, resolve on liquidity-share lead or 7-day TTL, archive
when a firm retires/bankrupts, and surface on public profile/rival views.

**Config-gated narratives/factions/legacy hall (T33):**
`simulation.narratives_enabled` gates `LeaguesState::narratives` (omitted while
empty): bounded deterministic faction/syndicate metadata (max 8 factions,
64 active/128 archived members each; metadata groupings only, every member
keeps its own ledger account and no pooled wallet exists), real cross-faction
tape flow aggregates (max 64), seasonal narrative arcs (max 32, aligned with
T55 season metadata) and legacy hall entries (max 128 with archived former
public stats, aliases, obituaries and faction links). Public
`GET /api/narratives` and `GET /api/legacy-hall` read models stay empty with
`enabled:false` when disabled. Disabling at runtime deterministically clears any
populated narrative state on the next refresh/tick (already-clean disabled
worlds do not bump revision), `to_snapshot_value` omits the key while disabled,
and re-enabling rebuilds metadata from current state.

### Matching, valuation and atomicity highlights

- Market matching is price-time priority; incoming taker orders execute at
  resting prices with partial fills, buyer pays order price, seller pays the
  difficulty fee tier on gross, self-match of the same owner is skipped/forbidden.
  Limit/market/iceberg/ladder/basket requests share escrow and validation
  helpers; baskets execute legs sequentially.
- Valuation uses integer cents/bps/micro only: catalog seed price, deterministic
  daily drift/mean reversion, per-print tape impact bounded by notional/liquidity
  weight/cap and venue weights, robust FVM target blending reference/market
  top-of-book/Vault quote/attribute premium with per-tick movement bounds.
- **All-SKU speed-aware dynamics (T40):** `valuation::dynamics::derived_market_state`
  is a pure O(1) deterministic function of seed/SKU/catalog anchor/liquidity and
  supply tiers, game time and integrated speed-time (`market.dynamics_speed_time_ms`).
  It combines slow 6h drift, 1h tick noise, per-tick jitter, causal momentum,
  volatility clustering, bounded pressure/event shocks (T42/T53 hooks) and
  `simulation.volatility` collars/per-tick caps. Untouched SKUs never enter
  `market.skus`; quotes, FVM, candles/stats, indicative depth, Vault pricing,
  regime volatility and the bounded 256-SKU V730 index sample derive on demand.
  T53 adds a bounded public event-shock hook (`event_shock_bps_for_sku`, direct
  active event targets only, already-started events only) and fundamental flow
  recording for event supply injection; event application is idempotent per
  event id (`applied_event_ids`, public `apply_event_channels_once` guard), so
  retries/duplicate ticks cannot double-mint or double-apply effects. The
  derived-pricing shock uses named constants: demand projection
  `EVENT_SHOCK_DEMAND_DIVISOR = 10`, derived attenuation
  `EVENT_SHOCK_DERIVED_SCALE_DIVISOR = 10`, and cap
  `EVENT_SHOCK_DERIVED_CAP_BPS = 500`, preserving small nonzero totals at
  ±1 bps and remaining speed-continuous at the same game time.
  Touched states (`market.skus`, hard-capped at 256, oldest non-quoted pruned)
  keep reference/FVM precedence and revert toward the derived baseline each tick.
  `SpeedSemantics::volatility_multiplier_bps` (bounded monotonic, 3.25x at x1000
  default) and `diffusion_multiplier_bps` (`sqrt(ticks)`) are shared with T48;
  speed changes are continuous because phase is speed-integrated. Single-tick
  advancement is linear phase-time and chunk invariant, while explicit
  multi-tick skipped-boundary jumps advance phase by bounded `sqrt(delta_ticks)`
  diffusion and the pure waveform amplitude is scaled to an analytic worst-case
  per-tick slope bound so `max_tick_move_bps` holds strictly for every
  seed/tier/speed (x1 and x1000). Touched references are clamped to derived
  collars; touched FVM keeps its separate valuation bounds.
- **Supply-chain fundamentals (T42):** `valuation::fundamental::{FundamentalInputs,
  FundamentalAnchor}` and `World::{fundamental_inputs, fundamental_anchor}` combine
  container/key drop EV (`container_ev_per_open_with_price`), trade-up output
  parity (`expected_trade_up_output_with_price`), sticker single-slot uplift
  (`sticker_single_slot_uplift_cents`), game intrinsic expected value
  (`expected_intrinsic_sku_value_cents`), Armory pass/credit cost only for SKUs
  actually in the cached current rotation membership
  (`armory_credit_cost_for_sku`/`armory_credit_value_cents`) and ledger
  supply/floats into a bounded `[0.5x, 2x]` anchor; EV/odds helpers remain the
  single source of truth. Trade-up output pools and variant lookups use
  precomputed `CatalogIndex` indexes (no per-anchor catalog scans/sorts).
  Container opens, trade-ups, sticker crafts/scrapes, Armory redemptions, game
  prizes and game upgrade stakes record sparse `World.fundamentals` flow
  counters (omitted from snapshots while empty) that drive
  `World::fundamental_pressure_bps` into T40's existing pressure hook and agent
  decisions (unboxer/alchemist/collector/market targets); planned lazy house
  baseline capacity counts as future supply (negative scarcity). Rollback uses
  targeted undo records (touched stacks/instances, affected ledger entries and
  unique ids, bounded queues/serials) rather than full-inventory clones.
  `simulation.fundamentals.enabled = false` fully gates anchors to market-only
  FVM, skips sparse flow recording/pressure and keeps agent fundamental helpers
  neutral; sparse flow state hydrates via serde defaults and stays
  O(active supply-chain SKUs).
- **Account-backed liquidity desks (T35):** `market::liquidity` reuses the
  active T28 `market_maker` firm accounts as deterministic sharded desks
  (`simulation.liquidity.desk_shards` / `min_desks_per_sku`), covering every
  tradable SKU with >=`min_desks_per_sku` distinct owners and none for
  non-tradables. Exotic multi-level bid/ask ladders are derived lazily from
  sparse persisted `QuoteMandate` records (no resting `Order` per derived
  quote; `market.orders` does not scale with catalog size), using T40 derived
  mid/volatility/spread, T42 fundamental pressure, promo-aware bid caps and
  per-desk inventory skew. Each level has deterministic `quote_id`, public
  owner label/source `liquidity_desk`, TTL/generation/revision and finite
  reserved cash (bids partitioned across assigned SKUs) or lazy ask units
  (T41-consistent concrete materialization only on fill, total ladder notional
  capped); fully issued lazy ask ladders restock deterministically at the sparse
  requote boundary so every tradable SKU keeps executable two-sided coverage
  over long simulations (each refill keeps generation/revision semantics and
  concrete minting per fill). Matching, preview, quote/book views merge derived liquidity with
  real book levels and enforce a globally non-crossing best bid < best ask
  across all desks/owners after skew/requote; fills use one frozen per-SKU
  ladder snapshot for the whole preview/execution walk (mandate skew/generation
  updates deferred until the atomic batch commits), settle atomically through
  Market settlement (desk wallet/inventory, supply ledger, tape/candles/FVM/
  PnL/public stats) with prevalidation/rollback-safe trial transaction,
  self-trade skipping and negative balance/inventory prevention. Requote
  preserves unchanged mandate ids and bumps whole-mandate generation/revision
  on changed/risky/expired levels (documented granularity). Opt-in `OrderRequest.quote_id` validates current
  quote ids and returns `market_quote_stale` (409) for expired/revision-stale
  ids. Vault house retail/buyback exposes concrete T41b house-account backing
  via `vault::vault_house_backing`. Sparse `World.liquidity` snapshots omit
  default state and hydrate/rebuild deterministically.
- VAULT730 pricing derives retail sale and buyback quotes with a hard guard
  `buyback <= sale × (1 − min_buyback_margin)` including active promos
  (suspending buyback if rounding cannot satisfy it), dynamic intake caps/quota
  and house treasury/reserve accounting.
- Unique instance attributes are deterministic from the world seed and SKU
  stream. Source-authored phased bases (`base.phase`: Ruby, Sapphire, Black
  Pearl, Emerald, Phase 1–4) always produce their matching pattern label/tier
  across seeded stock, virtual offers, container opens and trade-ups; unphased
  finish bases keep the paint-seed roll for Doppler, Fade, Case Hardened and
  Crimson Web.
- Every public fill (Market, Vault retail/buyback, Exchange, Wanted, OTC, Bundle,
  Auction, Liquidation) creates exactly one Global Tape print per SKU leg and a
  TapePrint MIB signal; Quiet Desk is private and off-tape.

## Rulings and architecture decisions

The implementation plan §0.3 and SDD ledger rulings apply across all tasks:

- **R1 (§0.3)**: Modular monolith — one `api` container hosts Axum plus the
  in-process engine behind a Tokio mutex; `engine` remains a pure crate with no
  HTTP/DB dependencies so a later process split is mechanical. PostgreSQL 18
  compact compressed `BYTEA` snapshot envelope + single service (no TimescaleDB/Valkey). REST + SSE instead of
  WebSocket. Full catalog (17,969 base items across 17 categories, 38,330 SKUs, 473
  containers) with cached WebP images.
- **R2**: Task 5 owns inventory instance/stack primitives, escrow and locks;
  Task 6 extends with lockers/containers/trade-up/stickers/provenance without
  breaking contracts.
- **R3**: Contact trust gating reads world contacts state/config thresholds
  (Tasks 6/7 helper; Task 8 full semantics); tests may prime direct state.
- **R4**: Net Worth and League Score include credit liabilities; loan
  disbursement is internal (not external inflow); Task 9 league hooks accept
  final net worth; Task 11 runs the integration tests.
- **R5**: Task 16 may add minimal Journal/Screener endpoints with tests/docs;
  no economic rules client-side.
- **R6**: Controller owns pushes, Coolify deployment and final verification;
  Task 18 finalized production manifests (`compose.coolify.yaml`), docs
  (`docs/DEPLOY.md`) and smoke (`scripts/post-deploy-smoke.sh`).
- **R7**: 5 extra quest objective kinds (`place_orders`, `read_article`,
  `witness_event`, `complete_quests`, `acquire_item`) accepted; all 29 kinds
  are implemented/validated.
- **R8**: Watchlist state/endpoints owned by Task 6, consumed by UI/alerts.
- **R9**: QuietLeak record + RumorSignal/LeakSignal hook is the leak output
  until Task 9 wires newsroom rendering (now consumed).
- **R10**: Task 8 active world-event-kinds hook is populated by Task 9 event
  director for quest `event_kinds` filters.
- **R11**: Performance targets measured in release mode and documented;
  vault tick orchestration preserves Task 6 per-tick semantics (no silent
  throttling). See `docs/BALANCE.md`.
- **R12**: Bot actors are unified with Task 7 seeded partner/venue accounts so
  hooks and bot wallets/inventory share finite-capital state.
- **R13**: Prediction resolver targets are snapshotted at market creation and
  settled against the snapshot plus real simulation `RegimeState` / house-backed
  solvency; no look-ahead or virtual bankroll.
- **Batch P (promotions & booms)**: VAULT730 auto-seeds 4–6 deterministic
  hero campaigns (plus 1 upcoming, 8-digit `camp_`/`promo_` serials) from
  `events.json` `promo_campaigns` with real per-SKU promo records/stock and
  enforces `promos.max_concurrent` globally across live active/scheduled
  campaign+clearance records (clearance also bounded by
  `max_clearance_concurrent`, using the live promo count). A deterministic
  boom scheduler drives category/collection booms/busts (`events.json`
  `boom_events`, effective cooldown `max(template, config cooldown)`,
  collection booms scoped strictly to collection SKUs/keys) through
  meta/demand/reference/FVM, bots, newsroom and promo tie-ins. One shared
  promo-aware max-buy-price helper caps every bot/venue channel paying users
  (Market buy/take/market-maker bid+ask, Wanted, BundleBuyNow/auction/
  liquidation lot components, OTC desk sells, Quiet counterparty Bid/general
  valuations, Exchange partner receipts); after expiry/early exhaustion a
  persisted per-SKU `promo_overhangs` window ramps the cap linearly from the
  promo sale to normal over `promos.promo_overhang_ms`, and over-cap bot
  quotes/ads are cancelled on activation and refreshed on the next tick. Unwind is natural: growth stops,
  non-bust booms only apply bounded downward reference cooling, busts apply no
  unwind reference shocks, meta/demand mean-revert, and supply waves are
  hard-capped strictly below SKU hard caps and category unit/FVM/house-share
  caps (never creating a new `FULL` state). Public promo/campaign/deals and
  world-status/bootstrap campaign/boom reads evaluate at effective projected
  idle time without mutating state. Both fresh bootstrap and hydration expose
  the bootstrap Sticker Boom in active event kinds/pending MIB signals; legacy
  hydration preserves existing state/MIB/rules and does not bump or roll back
  revision, deferring bot quote/wallet side effects to the first tick. See
  `docs/API.md` and `docs/BALANCE.md`.
- **Faza 4 (immersion & autonomous liveliness):** the event director keeps
  its deterministic 12-hour weighted flash/macro slots (base 1 800 bps ×
  difficulty `event_frequency_multiplier_micro`, active caps ≤3 flash / ≤2
  macro, per-kind active guards and template cooldowns) and adds a guaranteed
  daily market beat (`last_daily_beat_day` serde default) that starts one
  deterministic flash event — or a macro policy with 25% chance when free —
  on every game day with no flash/macro start yet. Flash/macro/boom/promo
  starts push bounded `event_started` / `boom_started` / `boom_bust_started` /
  `promo_started` profile notifications at most once per event/boom/campaign
  id (deduped by start id so distinct same-day starts each alert; suppressed
  on legacy hydration and `manual`/`test` triggers); scheduled
  `major`/`content_update` starts notify from the schedule path too. Public
  `GET /api/events` emits only generic `notification` invalidation frames
  (`{type, revision, world_time_ms}`); private titles/messages stay behind
  authenticated `/api/me`. Watchlists gain user-set `price_alerts` (above/below
  targets, once per crossing with re-arm, idempotent per tick, capped at 60
  rules/profile matching the tick scan, bounded ≤12 alerts/profile/tick);
  auction/liquidation lots alert owners/watchers/active bidders once in the
  final 30 game minutes (`lots.ending_notified`, pruned to live lots, capped
  at 24 global / 3 per profile per sweep); incoming Exchange offers notify the
  profile on both manual PvP offers and a deterministic autonomous midday
  partner-offer hook (one per profile/day, ≤8 offers/tick, idempotent per tick
  index/offer id, day-rotated profile scan). `event_start_notified`,
  `boom_start_notified` and `campaign_start_notified` are pruned to retained
  records. Event starts publish their event-kind wires when a matching
  `market_wire` template exists (currently `armory_drop`/`vault_flash_sale`)
  and use `head_boom` / `head_rumor_verdict` / `head_vault_today` in
  newsroom/recap generation. The deterministic tick
  pipeline records the daily check-in streak (`login_streak_days` /
  `best_login_streak_days` / `last_login_day`, cosmetic titles at 7/30 days,
  no cash stipend; first-ever check-in silent). Day boundaries write bounded
  `daily_recaps` (14, with `top_mover_name`) surfaced via `/api/calendar`,
  the Newsroom recap card and Offline Reports. `GET /api/profiles/{id}/public`
  exposes a public profile/showcase (titles, live stats, cosmetic showcase,
  recent public tape prints only). Legacy hydration refreshes stale event
  templates and titles/backfills campaigns/boom without bumping the row
  revision or bursting notifications. Web adds price-alert controls,
  notification Alerts/unread filters and deep links, a dismissible/replayable
  first-steps tour (launched from onboarding/Profile menu), command-palette
  recents + shortcuts cheat-sheet and reduced-motion-aware price flash.
- **R14**: Promo-purchased items carry an item/stack `promo_purchase` marker
  whose Vault buyback quote is capped at `floor(purchase_basis × (1 −
  min_buyback_margin))` for life (suspended if below the minimum), preserved
  through lockers/splits/escrow/collateral/returns and cleared on ownership
  transfer to another venue buyer. Closes the promo+buyback riskless loop
  after promo stock sells out or expires during the purchase lock; the marker
  is `#[serde(default)]` for older snapshots.

### Other implementation invariants

- Shared invariant registry (`engine::invariants`) exposes stable check ids for
  balances, inventory, supply-ledger partition/storage, exact money
  conservation, escrow/locks/collateral, market-book integrity (including
  executable account-owned bid/ask coverage on every scoped tradable SKU),
  Vault pricing/offers, promo-aware caps, quote capacity, cross-venue
  no-riskless-cross, self-trade/fill bounds, credit/deadline state, account
  isolation/eligibility (unique actors/accounts and no open obligations on
  inactive actors), and tape/ledger attribution. T58 runs it through
  `full_sim_invariants`, `full_sim_soak`, and the harness crate (deep cash/
  ledger/snapshot/deadline/archive/wealth bounds + machine-readable JSON
  summary); heavy 7-day soak, 1k/2k scale and 1k/2k compressed snapshot
  budgets are `#[ignore]` release nightly tests inside the existing budgets.
  Touched-SKU tick reversion distributes sub-cent fractional steps
  deterministically across ticks (honoring configured tick bps instead of
  forcing a cent every tick). Active boom target SKUs are protected above
  book-indexed entries in sparse touched-map eviction and pruning (including
  while boom runtimes are processed) so gradual reference ramps are not lost
  under high-turnover populations, and routine positive supply meta pressure
  is aggregated per meta key with a 20 bps/tick downward cap (armory and boom
  supply-wave event signals keep their weighted per-signal bounds). The
  world-events tick refreshes derived desk quotes and cancels stale overpriced
  automated bids/wanted ads plus undervalued automated asks (below Vault
  buyback) after reference/promo-cap shocks,
  reference-derived promo Vault retail prints stay on tape/candles/volume
  without feeding `apply_tape_print` (no self-referential discount devaluation),
  and Armory redemptions keep a 2x bounded armory-weighted shock on the minted
  SKU reference and theme meta while category/collection reference peers
  receive standard bounded supply pressure (so repeated bot redemptions
  cannot repeatedly shock a whole theme).

- One world, one active session; offline time at x1 equals online x1 replay
  (same seed/commands/time) apart from session/catch-up metadata.
- All money/odds/percentages are integer cents/bps/micro; no floating point in
  economic rules. No `unwrap()`/`expect()` on request paths; structured errors
  only; JSON body limit 64 KiB; secrets from env only.
- Quiet Ledger privacy is enforced at state + API + SSE layers: no public
  tape, newsroom, SSE or other-profile endpoint may expose quiet trades,
  private top-ups or balances. Operator legacy endpoints exist for aggregate
  audit/cancel only.
- Deterministic seeded RNG with stream separation per domain; tick hooks are
  idempotent per tick index; snapshot schema uses ordered version migrations,
  serde defaults/hydration and startup validation (see "Snapshot schema
  versioning and migrations" and "Runtime data validation").
- Static media served only from an allowlist of catalog image filenames plus
  `placeholder-item.svg`, with path traversal rejection, bounded streaming
  bodies (≤32 KiB per read, capped to `Content-Length`), quoted `ETag`
  (length + mtime)/`If-None-Match` 304 validation and `Cache-Control: public,
  max-age=86400, stale-while-revalidate=604800` (filenames are not
  content-hashed, so no `immutable`; symlink containment is an accepted
  residual for baked read-only data; Caddy `encode`/edge-cache alignment is
  documented in `docs/DEPLOY.md`).

## Testing, tooling and operations

- Rust tests live next to modules (`#[cfg(test)]`) and in crate integration
  suites: `crates/engine/tests/*` (per-system flows, invariants, riskless-loop
  and simulation checks), `crates/server/tests/*` (HTTP integration per domain,
  operator/persistence/SSE, Task 12 journeys, docs route inventory, ignored
  release perf benchmark) and `crates/persistence/tests`.
- Task 12 integration evidence: five HTTP journey suites
  (`api_journey_core.rs`, `api_journey_inventory_items.rs`,
  `api_journey_venues.rs`, `api_journey_progression_world.rs`,
  `api_journey_special.rs`) exercise the complete flow from
  bootstrap/profile/session through every system to operator retire/purge/reset,
  structured 401/403/409 errors, Quiet privacy and non-negative balances.
  `api_docs_inventory.rs` enforces that every registered route has
  method/path/auth documentation in `docs/API.md`.
- PostgreSQL integration tests are opt-in via `TEST_DATABASE_URL` and must run
  sequentially against a given database because they contend on the fixed
  database-scoped writer advisory key:
  `cargo test -p persistence --test postgres_store -- --ignored --test-threads=1`
  then `cargo test -p server --test postgres_single_writer -- --ignored --test-threads=1`.
  Never run those ignored binaries concurrently against the same database; each
  binary serializes its own lock tests, and parallel CI jobs should use
  isolated databases.
- Frontend verification (Tasks 13–17): `web` typecheck, oxlint, Vitest
  component/unit tests and a production Vite build; Playwright Chromium E2E
  suite (`web/e2e/01-profiles` … `06-a11y-responsive`) runs serially against a
  disposable in-memory API (`TEST_HELPERS=1`) + Vite dev server, covering
  profile/session, Market orders/ladder/iceberg/basket, VAULT730 cart
  conflict/checkout/buyback, inventory/lockers/containers/trade-up/stickers,
  Exchange/Quests/Armory, Quiet/Lot House/Predictions/Credit/Office/Operator,
  axe accessibility scans and 360–1680 px responsive/overflow checks.
- Non-production test helpers under `/api/test/*` are compiled only with the
  `test-helpers` Cargo feature and registered only with `TEST_HELPERS=1`; see
  `docs/API.md` for the full contract and examples.
- `vault730-harness --data-dir data` (or `cargo run --locked -p harness -- --data-dir data`) runs scripted profiles + bots
  across all difficulties without HTTP and prints balance metrics (short CI
  mode = 1 game day per difficulty; `--long` = 14 days; `--days N` override).
  The harness asserts non-negative balances, bot budgets, Vault buyback guard
  invariants and Quiet off-tape privacy, and stress scenarios measure
  accumulation impact and Vault flood intake states. See `docs/BALANCE.md`.
- T51 replay debugger: `engine::event_log::ReplayLog` stores a bounded
  versioned checkpoint snapshot plus structured committed-command entries
  (monotonic `seq`/`revision`, `tick`, command, optional agent/account/venue/
  amount, sanitized refs with sensitive keys redacted, ledger account deltas,
  deterministic entry fingerprint and deterministic top-level `WorldDelta`
  patch). Server commit paths reuse the T47 delta already prepared for durable
  journal appends on the hot path; a cheap persistence marker detects external
  ticks/clock/catch-up mutations and deterministically rebases the in-memory
  checkpoint before the next logged command. Count/byte caps prune oldest
  entries deterministically by advancing the checkpoint with their patches;
  oversized single patches rebase the checkpoint instead. Replay validates
  format/caps/checkpoint fingerprint and embedded tick/hydrated world metadata/
  seq/revision/tick/world-time monotonicity/entry fingerprints/retained byte
  total, applies retained patches and hydrates the world to an identical
  snapshot fingerprint (`World` snapshot JSON FNV-1a 64-bit). `tick` replay
  falls back to the checkpoint when all retained entries are later than the
  requested checkpoint tick. Operator debug reads use
  `GET /api/operator/economy/trace` (operator bearer auth; filters,
  reconstruction by revision/tick, names/catalog names/USD, incremental
  projection, no raw deltas/secrets/cookies/session material) and the offline
  `vault730-server trace --log <file>` CLI. `crates/engine/tests/replay_debugger.rs`,
  `crates/runtime/tests/replay_debugger.rs` and
  `crates/server/tests/api_replay_t51.rs` cover replay equality, invalid/
  non-monotonic/corrupt rejection, retention caps, redaction, incremental
  projections and auth/CLI contracts.
- T52 scenario runner/telemetry: `engine::scenario` provides strict
  `deny_unknown_fields` scenario batches with population/speed/volatility/
  rules overrides and deterministic isolated worlds at a fixed scenario epoch
  (no live world/store mutation; production single-writer unchanged). Access
  is gated by `simulation.scenario.enabled` (routes mounted only when true;
  default API/state unchanged) and telemetry export additionally by
  `simulation.telemetry.enabled`. `POST /api/operator/economy/scenarios/run`
  returns deterministic aggregate metrics; `POST /api/operator/economy/
  telemetry/export` returns capped (256 KiB per export, 512-sample cap,
  deterministic oldest-sample drop) aggregate-only redacted JSON with fixed
  field ordering and no profile/session/secret data. Offline CLI:
  `vault730-importer scenario --data-dir data --input scenarios.json
  [--telemetry] [--pretty]`. The optional web scenario editor is intentionally
  not shipped (engine/CLI/operator-route-only rationale in `docs/API.md`).
  Tests: `crates/engine/tests/scenario_p2.rs`,
  `crates/server/tests/api_scenario_t52.rs` and the importer scenario unit
  test.
- CI/Makefile: `cargo fmt --all -- --check`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `cargo clippy -p server --all-features
  --all-targets -- -D warnings`, `cargo test -p server --features test-helpers`,
  `cargo test --workspace --exclude server`, `importer validate`,
  `importer validate-content`, deterministic `gen-content` diff, short harness
  suite, route inventory test (within server tests), web typecheck/Vitest/lint/
  build, Playwright E2E (Chromium, axe responsive) and `docker compose config
  -q` for both local `compose.yaml` and production `compose.coolify.yaml`.
  Release commands for perf/harness are documented in `README.md` and
  `docs/BALANCE.md`.
- Deployment topology: `compose.yaml` is the local-dev stack — `api` (Rust
  multi-stage, non-root, `/data` read-only mount, healthcheck `/api/ready`) +
  `db` (built from `db/Dockerfile` on `postgres:18-alpine` with rebuilt
  `gosu` and upgraded Alpine packages, persisted `pgdata`, loopback-only host
  port for local dev) + `web` (Caddy serving SPA and proxying `/api/*`,
  `/api/events` SSE without buffering, `/events`, `/images/*`; CSP/security and
  cache headers; API media `ETag`/`Cache-Control` are forwarded by
  `reverse_proxy`, with Caddy `encode`/edge-cache alignment documented in
  `docs/DEPLOY.md`; web published on localhost:8080). `compose.coolify.yaml` is the
  production Coolify resource: only `web` is routed by Traefik on
  `market.local` via explicit labels on the external `coolify` network; `api`
  and `db` have no host ports, secrets are required env, `TEST_HELPERS` is
  pinned to `0`, containers have healthchecks/restart/log rotation/resource
  limits, and `pgdata` persists Postgres data. Exactly one `api` process must
  own the world/ticker/SSE hub (single writer; SSE ids and replay are
  process-local). Caddy proxies `/api/events` with `flush_interval -1` and must
  not buffer SSE or cache `/api/*`; ETag/304 revalidation and `Cache-Control`
  headers are produced by the API. The split Coolify topology
  (`vault730-db`, `vault730-api` with one API writer replica/private alias
  `api`, and `vault730-web`) uses separate resources; the single-writer
  advisory lock is mandatory for both topologies and horizontal API replicas
  are not supported in v1. See
  [`docs/DEPLOY.md`](DEPLOY.md) for the runbook, backups/restore, reset,
  upgrades/rollback and `scripts/post-deploy-smoke.sh`.
