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
  ▲                              ▲
persistence (SQLx/PostgreSQL)    importer (data tooling, validators, harness)
  ▲                              ▲
server  (Axum REST/SSE, sessions, CLI/admin, thin transport)
```

| Crate | Responsibility | Key modules |
| --- | --- | --- |
| `crates/domain` | Zero-I/O vocabulary and parsing: `Money` (i64 cents), `Bps`/`Micro` checked integer math, seeded `RngState`/`StreamRng`, enums (`Difficulty`, `Wallet`, `Venue`, `ContactId`, lock/objective/venue kinds), catalog/content JSON schemas, structured `DomainError`. No filesystem or network access. | `money.rs`, `rng.rs`, `catalog.rs`, `config.rs`, `content/` (config, contacts, quests, events, office, firms schema), `enums/`, `error.rs` |
| `crates/engine` | Pure deterministic game systems over one serializable `World`. All economic rules, matching, valuation, progression, bots and world events live here; every mutation is a public engine operation returning typed results/errors. | `world/` (`init.rs` world rules + initialization, `profiles.rs`, `session.rs`, `codes.rs`, `mod.rs`), `market/` (book/orders/ladder/iceberg/basket/matching/settlement/valuation hooks, candles, tape), `vault/` (pricing, intake, meta, promos, house, checkout, buyback, seed), `inventory/` (instances/stacks/escrow/locks/lockers/moves/rules/watchlist), `items/` (containers, trade-up, stickers, provenance/certification), `exchange/` (offers/OTC/partners/trade inventory query, rich seed/backfill), `wanted/`, `quiet/` (books/indications/deals/leak/tick), `lots/` (bundle/auction/liquidation settlement), `contacts.rs`, `progression/` (contacts/trust/perks, campaign/paths, quests evaluators/rewards, achievements, Armory, events), `world_events/` (director/calendar/macro, news/Gazette/wires/rumors, rivals/challenges, analyst, leagues), `predictions/` (CPMM/tick/resolve/trade), `credit/` (Lombard/accrual/margin/liquidation), `office/`, `sim.rs` + `sim/` (bots, regimes/whale/float, catch-up, offline report, watchlist), `mib.rs`, `tape.rs`, `valuation*.rs`, `venues*.rs`, `catalog_index.rs`, `subsystems.rs`, `profile.rs`, `ledger.rs`, `codes.rs`, `error.rs` |
| `crates/persistence` | Versioned JSONB world snapshot store and SQLx migrations: `WorldStore` trait (`load`, optimistic `save`, atomic unconditional `replace` for operator reset, `clear`, `seed`) with `PgWorldStore` and explicit `MemoryWorldStore`; single row `world_state(id=1, revision, saved_at, state JSONB)`. Store implementations do not decide boot fallback; fail-closed startup lives in `crates/server/src/bootstrap.rs`. | `db.rs`, `postgres.rs`, `store.rs`, `migrations/`, `error.rs` |
| `crates/server` | Thin Axum transport: fail-closed bootstrap (a configured `DATABASE_URL` must connect and migrate or startup aborts; `MemoryWorldStore` only without `DATABASE_URL` plus explicit `ALLOW_MEMORY_STORE=1` dev/E2E opt-in), wiring, signed `vault_session` cookie sessions, virtual-clock ticker/idle watchdog/deferred catch-up worker, off-lock snapshot serialization and coalesced tick persistence (`snapshot.rs`), SSE broadcaster, static `/images/*`, operator Bearer auth, structured `ApiError` envelopes, DTO/views, operator CLI helpers (`serve`/`migrate`/`reset`), optional `TEST_HELPERS=1` routes. No game rules. | `main.rs`, `admin.rs`, `bootstrap.rs`, `app.rs`, `state.rs`, `snapshot.rs`, `clock.rs`, `session.rs`, `sse.rs`, `operator_auth.rs`, `media.rs`, `error.rs`, `extract.rs`, `views.rs`, `dto/`, `routes/` (one module per domain: market, vault, inventory, items, exchange, wanted, quiet, lots, contacts, quests, armory, calendar, news, rivals, analyst, league, predictions, credit, office, sim, operator, world, profiles, portfolio, session, codes, health, test_helpers) |
| `crates/importer` | Developer/runtime-free tooling: CS2 catalog builder and image cache, content pack generator, validators (`validate`, `validate-content`), docs generators, and the headless balance harness (`harness`). Network access exists only in `import-catalog`. | `import.rs`, `source.rs`, `selection.rs`, `builder/`, `pricing.rs`, `drop_tables.rs`, `images.rs`, `fetch.rs`, `docs.rs`, `validate/`, `content/` (generate/validate), `harness/` (agent/stress/report) |
| `web/` | Frontend (Tasks 13–17) React 19 + TypeScript + Vite + Tailwind v4 + TanStack Query + React Router; renders API data only, formats USD on the client, SSE live updates, route-level code splitting. Pages for Market, VAULT730, Inventory/Container Bay/Lockers/Trade-Up/Stickers/Provenance, Exchange/Wanted/Quiet/Lot House, Network/Quests/Paths/Jobs/Armory, Predictions/Credit/Office, Newsroom/Gazette/Wires, Portfolio/League/Rivals/Analyst, Screener/Journal/Replay, Operator Control Room and Offline Report. Vitest component tests in `web/src/`, Playwright specs in `web/e2e/`. | `web/src/` |

## Data loading and startup

1. The server binary parses optional CLI subcommand (`serve` default, `migrate`,
   `reset`). Data is loaded from `DATA_DIR` (`data/` locally, `/data` in
   compose): `catalog.json` through `domain::catalog::parse_catalog` and the
   six `content/*.json` files through `domain::content::parse_content`.
   `GameConfig` is embedded in the content bundle.
2. `persistence::db::connect` acquires a SQLx pool when `DATABASE_URL` is set
   (bounded startup retry: up to 5 attempts with 0.5s→4s exponential backoff
   and warning logs, then startup fails non-zero with
   `DatabaseUnavailable` — never a silent memory fallback);
   migrations run automatically on `serve` and explicitly via
   `vault730-server migrate` and abort startup on error. A reachable database
   uses `PgWorldStore`. Without `DATABASE_URL`, bootstrap refuses to start
   unless `ALLOW_MEMORY_STORE=1` is set explicitly (local dev/E2E), in which
   case it uses `MemoryWorldStore` (`/api/health` reports
   `database: "unavailable"`, `/api/ready` reports `store: "memory"`,
   `database: "not_configured"`). `/api/health` is liveness (always 200 while
   serving); `/api/ready` is readiness (503 when the DB probe fails or the
   last snapshot save failed). Docker/compose healthchecks use `/api/ready`.
3. Empty store: `engine::world::initialize_new_world(catalog, content, config,
   seed, now_ms)` validates config, snapshots `WorldRules` from config, builds
   the catalog index and contact catalogue, seeds Vault stock, secondary venue
   partners/books, Quiet Desk counterparties/indications and progression/world
   content, then persists revision 1. Seed comes from `WORLD_SEED` or a random
   time/pid-derived `splitmix64` value.
4. Existing snapshot: `World::from_snapshot_value` decodes JSON (rejecting a
   newer `schema_version`), hydrates legacy market/progression/world content,
   verifies the row revision matches the snapshot revision, and runs
   `recover_after_restart(now)` — clears any persisted active session, finishes
   deferred catch-up if present, catches up elapsed real time offline at x1
   through the full tick pipeline and persists the recovered snapshot.
5. `AppState` holds `Arc<WorldStore>`, parsed catalog/content/config,
   `Arc<Mutex<World>>`, SSE broadcast channel, optional `PgPool`, allowlisted
   image names, operator/session secrets, commit/save lock, last-saved
   revision/fingerprint, last-persistence-failed flag (readiness), lock-free
   persistence stats, the coalesced tick persistence control (`TICK_PERSIST_INTERVAL_MS`,
   default 1500 ms) and the chunked catch-up task slot.
6. `vault730-server reset --confirm RESET [--seed N] [--data-dir PATH]
   [--demo-profile NAME --difficulty casual|standard|hardcore]` connects to
   PostgreSQL, runs migrations, initializes a fresh world for the seed (plus
   optional demo profile), clears the stored snapshot and saves it. The
   operator HTTP `POST /api/operator/world/reset` remains the in-process path
   (requires `{"confirm":"RESET"}` and optional `seed`).

## Game state, snapshots and bounded history

`World` is the single source of truth: schema/revision/seed/RNG, clock and
`WorldRules`, profiles, active session and speed, ledger, operator codes,
contact definitions, bots, market, Vault, tape, inventory, MIB, venues,
progression, world events, leagues, predictions, credit, office, offline
reports, catch-up progress, bounded idempotency-response cache and catalog
index. Snapshots use serde defaults so
newer fields hydrate older snapshots; server bootstrap hydrates legacy market
anchors and content-derived definitions.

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
  world mutex. The save/commit lock (`save_lock`) still serializes mutations,
  idle/catch-up saves and coalesced tick saves so snapshots cannot overlap or
  overwrite newer revisions; reads only take the world mutex.
- **Immediate vs coalesced durability:** HTTP mutations
  (`commit_mutation`/`commit_mutation_if`/`commit_idempotent_mutation`),
  idle-session end, operator reset, catch-up checkpoints (every 200 ticks) and
  catch-up completion all persist immediately and fail as before. Only
  background tick-boundary snapshots are coalesced: `tick_once` marks one
  latest-wins pending flag and a single worker flushes at most once per
  `TICK_PERSIST_INTERVAL_MS` (env, default 1500 ms). The worker holds no
  queued snapshot copy; each flush captures the latest world under lock, so
  pending memory is O(1) and no saves overlap. A crash can therefore lose at
  most the tick-only interval window, while commands/session state remain
  durable immediately. The production worker reads the wall clock **after**
  acquiring `save_lock` (so lock contention cannot record a stale cadence
  timestamp); deterministic tests pass an explicit fake timestamp to
  `flush_tick_persist_if_due`. `start_tick_persist_worker` is guarded against
  duplicate starts and is terminal after shutdown; background workers are
  spawned only after the listener binds so bind failure leaves none detached.
- **Failures and stale saves:** a failed coalesced tick save marks
  `persistence: "failed"` (readiness 503) and re-arms the pending flag with
  bounded exponential backoff (the configured cadence for the first retry,
  then doubling up to 30 s; the first consecutive failure logs at `warn`, later
  retries at `debug`). Readiness stays failed until a save succeeds; a later
  successful save clears it and resets the backoff. A coalesced tick save that
  hits an optimistic `RevisionConflict` is treated as stale (recorded as
  `save_skipped_stale`, not a failure): it never surfaces to clients,
  never degrades readiness, advances the last-saved revision to the store's
  newer revision and re-arms pending so the next cadence writes the latest
  world with a fresh revision. Mutation conflicts/failures still return `500`
  and roll back the trial.
- **Readiness and cancellation ordering:** every readiness marker update
  (`mark_persistence_ok`/`mark_persistence_failed`) and last-saved bookkeeping
  write runs while `save_lock` is held, including `replace_world` (no marker
  update after the lock drops), so concurrent saves/resets cannot invert the
  marker. After a store write succeeds, revision/fingerprint bookkeeping and
  readiness are updated before awaiting the world lock for the trial/reset
  swap; if a handler future is cancelled while waiting for that lock, the next
  save sees the persisted revision and bumps past it to heal (the in-memory
  world can lag the store until that next save, tracked as a residual for the
  cooperative-shutdown merge).
- **Shutdown:** SIGINT/SIGTERM stops the ticker/idle tasks, calls
  `AppState::shutdown_persistence()` to stop the tick persistence worker and
  await any in-flight coalesced save, then `persist_world()` writes the latest
  coherent world once (a no-op when the drained save already persisted it).
  The drain await has no internal timeout and is bounded by store/database
  timeouts and the compose stop grace period; pending unsaved tick state is
  left dirty for the final `persist_world`.
- **Stats and observability:** `state.persistence_metrics()` returns lock-free
  `save_attempted`/`save_succeeded`/`save_failed`/
  `save_skipped_unchanged`/`save_skipped_stale` counters,
  `tick_persist_requests`/`tick_persist_coalesced`/`tick_persist_flushes`,
  last duration/serialization/store-write ms, serialized bytes and save/world
  lock wait & hold last/max ms. Coalesced saves log at `debug` and failures at
  `warn` without per-tick info noise or secrets. Snapshot size bound remains
  `<32 MB` (enforced by the server snapshot tests).
- **Merge hooks (in-flight branches):** PR #10 `/api/metrics` should read
  `state.persistence_metrics()` (map `save_succeeded`/`save_failed` to its
  persistence counters and use `last_save_duration_ms`/serialized bytes);
  PR #11 `save_checkpoint`/`persist_checkpoint` and shutdown drain should route
  through the same off-lock preparation/save-lock helpers and call
  `shutdown_persistence()` from `shutdown_background_tasks` alongside the
  catch-up join; PR #16 config validation/compose env work should include
  `TICK_PERSIST_INTERVAL_MS` (already passed through local/Coolify compose).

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
   the `save_lock` and world mutex it clones the world into a trial, runs the
   command on the trial, serializes and saves the snapshot with the optimistic
   revision check, and only after a successful store write swaps the trial into
   memory and updates the last-saved revision/fingerprint. A failed save
   discards the trial and returns `500 internal_error`, leaving the in-memory
   world identical and flipping `GET /api/ready` to 503 until a later store
   save succeeds; the returned `revision` is the persisted revision.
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
   pool; the save lock still prevents concurrent mutations/ticks from
   interleaving with the trial. Background tick-boundary saves are coalesced
   through the latest-wins worker at `TICK_PERSIST_INTERVAL_MS` (default
   1500 ms); idle-session end, catch-up checkpoints/final save and shutdown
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

### Sessions, clock and offline catch-up

- `POST /api/session/select` enforces one active session; `replace: true`
  ends the previous profile session first. Offline elapsed real time since the
  last clock anchor is mapped to x1 ticks. Zero-tick/sub-tick catch-up is
  synchronous; ≥1 tick uses deferred chunked catch-up: the response returns
  immediately with `catching_up = true`/`offline_report_pending = true` and a
  background Tokio task runs `World::advance_catchup_step(10)` chunks, yields
  between chunks, broadcasts throttled `catchup_progress` (≤4 Hz), persists
  checkpoints every 200 ticks, then finishes with `catchup_completed`,
  `offline_report` ready and the profile's Offline Report. While catching up,
  writable mutations and select/leave return `409 catching_up`; reads remain
  available; the idle watchdog does not end a catching-up session.
- The background clock ticker runs every 250 ms: while a session is active and
  not catching up it advances `world_time_ms` by elapsed real time × speed via
  `World::advance_online_to`, requests a coalesced snapshot when tick
  boundaries crossed and emits a throttled `tick` event. Coalesced tick saves
  flush at most every `TICK_PERSIST_INTERVAL_MS` (default 1500 ms) via a
  single-flight latest-wins worker, so high-speed ticks do not serialize and
  write the whole snapshot on every tick. Tick mutations take `save_lock` so
  they cannot race a committed mutation's trial/swap. The idle watchdog runs
  every second, ends a session after the configured inactivity window (30 s),
  returns speed to x1 and persists the session change immediately. Speed
  presets are `[1,5,10,25,100,250,1000]`; offline catch-up is always x1.
  Catch-up checkpoints remain every 200 ticks. Catch-up parity with live x1 is
  covered by server/engine tests.
- Graceful SIGINT/SIGTERM shutdown aborts the ticker/idle tasks, drains the
  coalesced tick persistence worker (including any in-flight save), saves the
  final snapshot when dirty once and drains connections.

## Engine tick pipeline and hook order

`engine::sim::advance_ticks_with_context` processes crossed tick boundaries in
a fixed order. Hooks are pure and idempotent per tick index; the world clock
inside each tick is set to the tick boundary timestamp, then restored to the
batch end. `advance_ticks` is used by the clock ticker, offline catch-up, the
`/api/test/ticks` helper and the harness.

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
   Quiet, Lot House) and weekly budget accounting.
4. **VAULT730** — `on_vault_tick(tick_end_ms)`: meta popularity/demand update,
   smoothed intake targets, per-SKU/category intake state machine with
   hysteresis/cooldown, promos/clearance, house reserve recap, quota pruning,
   bounded provenance activation scan, and pending MIB reads (without
   draining the buffer).
5. **Credit** — `on_credit_tick(tick_end_ms)`: accrual, margin calls/grace,
   forced liquidation, bad debt and collateral marks.
6. **Market** — `on_market_tick(tick_end_ms)`: reference/FVM drift and mean
   reversion, event shock hooks, MIB collection/drain and attention/capital
   flow effects.
7. **World events** — `on_world_events_tick(tick_end_ms)`: event director
   scheduling/selection/macro state, active-event-kind synchronization (R10),
   newsroom/Gazette/wires/rumors, rivals, analyst desk and league tick/settle
   hooks.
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
- VAULT730 pricing derives retail sale and buyback quotes with a hard guard
  `buyback <= sale × (1 − min_buyback_margin)` including active promos
  (suspending buyback if rounding cannot satisfy it), dynamic intake caps/quota
  and house treasury/reserve accounting.
- Every public fill (Market, Vault retail/buyback, Exchange, Wanted, OTC, Bundle,
  Auction, Liquidation) creates exactly one Global Tape print per SKU leg and a
  TapePrint MIB signal; Quiet Desk is private and off-tape.

## Rulings and architecture decisions

The implementation plan §0.3 and SDD ledger rulings apply across all tasks:

- **R1 (§0.3)**: Modular monolith — one `api` container hosts Axum plus the
  in-process engine behind a Tokio mutex; `engine` remains a pure crate with no
  HTTP/DB dependencies so a later process split is mechanical. PostgreSQL 18
  JSONB snapshot + single service (no TimescaleDB/Valkey). REST + SSE instead of
  WebSocket. Curated catalog (550 base items across 16 categories, 4 108 SKUs, 29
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
- **R14**: Promo-purchased items carry an item/stack `promo_purchase` marker
  whose Vault buyback quote is capped at `floor(purchase_basis × (1 −
  min_buyback_margin))` for life (suspended if below the minimum), preserved
  through lockers/splits/escrow/collateral/returns and cleared on ownership
  transfer to another venue buyer. Closes the promo+buyback riskless loop
  after promo stock sells out or expires during the purchase lock; the marker
  is `#[serde(default)]` for older snapshots.

### Other implementation invariants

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
  idempotent per tick index; snapshot schema uses serde defaults/hydration.
- Static media served only from an allowlist of catalog image filenames plus
  `placeholder-item.svg`, with path traversal rejection and long cache headers.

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
  bootstrap/profile/session through every system to operator retire/reset,
  structured 401/403/409 errors, Quiet privacy and non-negative balances.
  `api_docs_inventory.rs` enforces that every registered route has
  method/path/auth documentation in `docs/API.md`.
- Frontend verification (Tasks 13–17): `web` typecheck, oxlint, Vitest
  component/unit tests and a production Vite build; Playwright Chromium E2E
  suite (`web/e2e/01-profiles` … `06-a11y-responsive`) runs serially against a
  disposable in-memory API (`TEST_HELPERS=1`) + Vite dev server, covering
  profile/session, Market orders/ladder/iceberg/basket, VAULT730 cart
  conflict/checkout/buyback, inventory/lockers/containers/trade-up/stickers,
  Exchange/Quests/Armory, Quiet/Lot House/Predictions/Credit/Office/Operator,
  axe accessibility scans and 360–1680 px responsive/overflow checks.
- Non-production test helpers under `/api/test/*` are registered only with
  `TEST_HELPERS=1`; see `docs/API.md` for the full contract and examples.
- `vault730-importer harness --data-dir data` runs scripted profiles + bots
  across all difficulties without HTTP and prints balance metrics (short CI
  mode = 1 game day per difficulty; `--long` = 14 days; `--days N` override).
  The harness asserts non-negative balances, bot budgets, Vault buyback guard
  invariants and Quiet off-tape privacy, and stress scenarios measure
  accumulation impact and Vault flood intake states. See `docs/BALANCE.md`.
- CI/Makefile: `cargo fmt --all -- --check`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `cargo test --workspace`, `importer validate`,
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
  `/api/events` SSE without buffering, `/events`, `/images/*`; CSP/security and cache
  headers; web published on localhost:8080). `compose.coolify.yaml` is the
  production Coolify resource: only `web` is routed by Traefik on
  `market.local` via explicit labels on the external `coolify` network; `api`
  and `db` have no host ports, secrets are required env, `TEST_HELPERS` is
  pinned to `0`, containers have healthchecks/restart/log rotation/resource
  limits, and `pgdata` persists Postgres data. See [`docs/DEPLOY.md`](DEPLOY.md)
  for the runbook, backups/restore, reset, upgrades/rollback and
  `scripts/post-deploy-smoke.sh`.
