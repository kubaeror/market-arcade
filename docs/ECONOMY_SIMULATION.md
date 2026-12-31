# VAULT730 Economy Simulation & Observability

> Related docs: [`README.md`](../README.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/API.md`](API.md) · [`docs/CONTENT.md`](CONTENT.md) · [`docs/BALANCE.md`](BALANCE.md) · [`docs/TESTING.md`](TESTING.md) · [`docs/DEPLOY.md`](DEPLOY.md)

This document is the operator/developer map for the full autonomous-agent
economy shipped in the economy-depth release. It summarizes the implemented
systems, configuration and limits, observability, and known boundaries.
Authoritative field-by-field contracts live in [`docs/API.md`](API.md),
[`docs/CONTENT.md`](CONTENT.md) and the generated `data/content/config.json`.

## What runs in the world

- **Single deterministic engine.** `crates/engine` owns the tick loop, accounts,
  order books, supply ledger, prices, firms, venues, games, credit and
  persistence state. Same seed, content, rules, command stream and speed produce
  the same state. No wall clock, OS RNG, network or file I/O runs inside engine
  rules.
- **Default release population.** The committed generated
  `data/content/config.json` enables `simulation.population` (1,000 active
  agents at fresh seed 730, including curated founder firms against their bands;
  `stress_multiplier_bps=20000` yields the 2,000-agent stress target). The
  domain serde fallback stays `false` for partial/legacy documents and the
  curated test fixture explicitly disables population to exercise the legacy
  28-bot roster path.
- **Bounded lifecycle.** Procedural firms are born/retired on configured
  cadences with bounded births/retirements per tick, archived tombstones,
  replenishment delay and max active/archived caps. Every firm/rival owns one
  isolated actor account with its own wallet, inventory, orders, PnL and
  profile; legacy venue bots stay as venue accounts, never as firm actors.
- **Generated identity pools.** `data/content/agent_identities.json` supplies
  deterministic names/slugs/initials/avatars/traits for generated firms and
  analyst identities; archetype bands cover market makers (liquidity desks),
  flippers, snipers, collector funds, whales, unboxer/alchemists, casual
  cohorts and analysts.

## P1 realism systems (T56, config-gated)

`simulation.realism` is disabled by default (`enabled=false`, default section
omitted from serialized `config.json`) and leaves state, snapshots and read
routes unchanged when disabled. Enabled bounds: `max_sponsor_contracts=32`,
`max_sponsor_payments=128`, `max_sponsor_stories=32`,
`max_sponsor_payment_cents=1_000_000`, `max_sponsor_duration_ticks=4032`,
`max_negotiation_rounds=3`, `max_negotiation_records=128`,
`max_auction_events=32`, `auction_snipe_shade_bps=250`,
`max_prediction_participation_records=64`,
`prediction_information_bonus_cap_bps=500`, `rumor_cycle_interval_ticks=288`,
`rumor_cycle_ttl_ticks=288`, `max_active_rumor_cycles=4`,
`max_rumor_cycles=32`.

- **Server scope note:** `create_sponsor_contract` and Wanted
  `counter_wanted_ad` / `respond_wanted_counter` are engine-only manual APIs in
  this release (no HTTP mutation routes or automatic tick/bot callers).
  Auction-strategy planning/execution APIs are engine-only and also run
  automatically from the realism tick when enabled.
  `/api/realism/overview`, `/api/analyst/track-records` and agent profile fields
  are read-only views and show sponsorship/negotiation state created through
  those engine APIs.
- **Sponsorships / ownership / league prizes.** `World::create_sponsor_contract`
  supports `sponsorship`, `ownership_stake` and `league_prize` contracts with
  caps, installment schedule and expiry. First installment pays immediately for
  sponsorship/ownership; league prizes pay once at expiry to the deterministic
  league leader (or explicit recipient). Internal sponsors use real
  Vault/Market accounts and `LedgerKind::Sponsorship/OwnershipStake/LeaguePrize`;
  external sponsors (`external_sector`/`investor:*`) use tracked
  `ExternalFundingKind::Sponsorship` + `LedgerKind::ExternalFlow` and increment
  `minted_sponsorship_cents`. Insufficient-funds and cap/payment errors leave
  state unchanged without negative balances; stories record bounded
  season-linked public narration.
- **Analyst track records & rumor cycles.** Public track records read T44
  `forecasts.stats` and `analyst_forecast_metrics()` exactly (no second model);
  rumor cycles deterministically open/resolve bounded `RumorRecord`s linked to
  analysts, publish T53 `Rumor` signals/news and never expose outcomes before
  their scheduled resolution.
- **Negotiation, auctions and prediction depth.** Exchange/Quiet/Wanted
  counteroffers are bounded by `max_negotiation_rounds`; Wanted counteroffers
  adjust escrow and settle real matching inventory at the negotiated price.
  Auction strategy produces shaded/sniping bids via `plan_auction_bid` and real
  `place_lot_bid` (anti-snipe extensions preserved). Prediction trades record
  per-market/per-archetype participation and bounded information scores across
  all participating agent archetypes. All T56 history/state is capped and
  omission-safe in snapshots.

## P2 narrative/regulatory/tournament event markets (T57, config-gated)

`simulation.market_events` is disabled by default and omitted from serialized
defaults. Defaults: `schedule_interval_ticks=288`, `lead_ticks=0`,
`min_duration_ticks=2`, `max_duration_ticks=144`, `max_active_events=4`,
`max_history_events=32`, `max_target_skus=4`, `max_demand_shock_bps=1500`,
`max_supply_shock_bps=500`, `max_attention_bps=2500`, family toggles
`tournament_enabled`/`regulatory_enabled`/`narrative_enabled=true`.

- **Content.** `events.json` carries `tournament_events` (2),
  `regulatory_events` (2) and `narrative_events` (2) templates plus three
  linked `market_event_outcome` prediction templates; see
  [`docs/CONTENT.md`](CONTENT.md). `validate-content`/`gen-content` validate
  and generate them deterministically.
- **Scheduling & effects.** `World::on_market_events_tick` lazily schedules
  deterministic events on the configured cadence using deterministic
  `weight_bps`-weighted template selection, applies bounded reference,
  meta/attention and T53 signal effects at start (no money/item minting), and
  resolves deterministic YES/NO outcomes at scheduled time. Outcome state is
  hidden from public views and snapshots until resolution; no lookahead leaks.
  Template `channels` are descriptive public audit tags and `params` are
  validated content metadata not branched on by runtime effects.
- **Settlement linkage.** A YES resolution publishes a `WorldEvent` with the
  template `outcome_event_kind` and persists a bounded durable event-id →
  resolution record (independent of public history eviction). T45 event-linked
  instruments settle through their existing escrow/ledger path
  (`resolve_instrument_outcome_at` consults T57 resolutions first) and
  prediction markets with `resolve_kind=market_event_outcome` read the
  persisted family outcome through normal prediction settlement, including
  late settlements after history rows have been evicted.
- **Bounded state & legacy hall.** Live events/history/targets/effects and the
  durable resolution index are capped and omitted from snapshots while empty
  or disabled (enabled-but-idle tick guards do not emit state); toggling the
  flag off strips the snapshot field and clears stale state deterministically.
  `GET /api/event-markets` exposes the bounded public view. The existing T33
  legacy hall is extended additively (`season_champions` and
  `narrative_event_history` in `GET /api/legacy-hall`/LegacyHall UI) rather
  than duplicating the hall.

## Money, accounting and supply

- **Tracked money supply.** Every cash leg (starting capital, entrant funding,
  top-ups, transfers, trade settlement, fees, credit/interbank issuance and
  repayment, refunds) updates explicit wallets and the external/treasury ledger
  counters. `GET /api/operator/economy/metrics` reports conservation status,
  the full supply snapshot, fee buckets, and wealth distribution; invariant
  checks require zero conservation residual.
- **Recipient crediting.** Top-ups and transfers credit the actual recipient
  account (profile or agent) immediately, including refunds and idempotent
  replays. House only keeps fees when it is the counterparty/fee recipient.
- **Credit and interbank.** Credit, collateral, liquidation, interbank
  borrowing/offers and insurance/default-auction state are conserved and
  validated by invariants; optional operating costs/dividends/investors are
  gated by `simulation.agent_business` (disabled by default).
- **Global supply ledger.** `engine::supply_ledger` tracks minted/burned/live
  units, unique-instance registry, ownership buckets, escrow/locked/collateral
  and float partition reconciliation. `GET /api/float/{sku}` exposes the
  per-SKU float; `validate_invariants` rejects phantom/missing stock or
  partition mismatch.

## Market microstructure and prices

- **Indexed books.** Orders are indexed per SKU/side/price level; matching
  scales with book levels rather than scanning the whole order table. All
  orders keep escrow/locks and atomic fail-closed behavior.
- **Account-backed liquidity.** Market-maker firms are assigned to liquidity
  desk shards and quote real escrowed inventory/cash. Lazy/derived desk quotes
  are materialized as concrete account orders when touched, settled atomically
  against that account and backed by supply-ledger issuance; there is no
  anonymous/display-only executable liquidity while population is enabled.
  Key limits in the committed config: 32 desk shards, at least 2 desks per
  tradable SKU, 3 levels per side, quote TTL 5 ticks, requote interval 1 tick,
  max quote units 100, max quote notional 5,000,000 cents, max desk inventory
  250,000 units, max 8,192 quotes per desk.
- **Executable depth reads.** `GET /api/market/items/{sku}/book` and the
  Vault/Market read models expose executable depth/offer fields backed by real
  account orders; stale quote ids are rejected with `409` conflict semantics
  where the endpoint supports revalidation.
- **All-SKU price dynamics.** `engine::valuation::dynamics` provides O(1)
  deterministic derived mid/vol/spread for every untouched SKU, plus touched
  SKU dynamics with speed-aware phase and integer bps constraints
  (`daily_drift_max_bps=1200`, `daily_mean_reversion_bps=800`,
  `tick_mean_reversion_bps=25`, `max_tick_move_bps=500`, collars 3500–25000
  bps, momentum 1500 bps, volatility clustering 2000 bps, event shock 5000 bps,
  speed amplification cap 35000 bps, target daily ranges 500–1500 bps low
  liquidity / 200–600 bps high liquidity). Cross-venue no-riskless-cross and
  promo-aware caps remain enforced.
- **Fundamentals and agents.** Supply-chain demand/supply pressure,
  heterogeneous agent behavior models (bounded traits/memory/attention/learning
  state), analyst consensus, news diffusion, rival challenges and optional NPC
  game demand/seasonality feed prices and flows through the same conserved
  order/inventory paths.

## Scheduling, time and determinism

- **Speed semantics.** The scheduler is a deterministic bounded weighted
  round-robin with fairness windows, per-agent/archetype/venue action caps and
  an incremental active-agent index. Speed scaling (x1, x1000 and offline
  catch-up chunks) changes action-budget share without starving agents or
  changing final state; deadlines run in a fixed 13-stage pipeline independent
  of the action budget.
- **Deadlines and budgets.** Default committed values:
  `agent_actions_per_tick=500`, `fairness_window_ticks=20`,
  `max_actions_per_agent_per_tick=4`, per-archetype cap 120, per-venue cap 160,
  tick deadline 250 ms, catch-up deadline 5,000 ms, max 64 catch-up ticks per
  batch. Skip/late/missed counters are exposed in metrics and alerts.
- **Idempotency and atomicity.** Mutations use `X-Idempotency-Key` bounded
  records, optimistic concurrency/revision checks, transactional COW commits
  and atomic failure rollback. A tick executes orders in place with a
  tick-boundary backup; a post-mutation failure unwinds, restores the backup
  and replays the tick atomically in trial-clone safe mode.

## Persistence and read models

- **Snapshot + journal.** Runtime state is saved as schema-versioned compact
  snapshots with zstd compression (T46 codec) and durable copy-on-write delta
  journal entries (T47) between full checkpoints; serialization runs off the
  async lock with coalesced persistence and stale/unchanged save counters.
  Snapshot size/encoding/write budgets and operator metrics use the stored
  compressed-target alert threshold (32 MiB).
- **Single writer.** The server holds a PostgreSQL advisory writer lock;
  losing it fails readiness/writes closed. Legacy snapshots are booted through
  deterministic migrations; journal fast paths are disabled until a current
  schema full save completes.
- **Paginated reads.** Shared cursor pagination, item/projection caps,
  rollups, ETag/conditional GET, bounded caches and SSE coalescing cover
  directory, market/Vault, screens and portfolio reads. Screener and economy
  metrics caches are keyed by revision/world-time context so same-revision
  time advances do not serve stale data.

## Operator controls and observability

All operator routes require `Authorization: Bearer OPERATOR_KEY`:

- `GET /api/operator/economy/metrics` — cached aggregate-only snapshot with
  sections `cache`, `controls`, `population`, `money`, `fees`, `wealth`,
  `venues`, `market_quality`, `supply`, `activity`, `runtime` and `alerts`.
  Alerts cover conservation residual, wealth Gini, snapshot size, scheduler
  starvation, spread, deadline skips, tick deadline and save failures.
- `POST /api/operator/economy/pause` — typed pause/resume
  (`confirm: "PAUSE"|"RESUME"`) that persists the flag, freezes wall-clock ticks,
  catch-up and idle timeout while reads stay available.
- `POST /api/operator/economy/step` — bounded manual step while paused
  (`confirm: "STEP"`, `ticks: 1..=240`), persisting revision and latency.
- `POST /api/operator/economy/population` — bounded `seed`/`scale` roster
  controls (seed only when population is enabled and uninitialized; never
  wipes existing agents).
- `POST /api/operator/world/reset` — guarded full world reset
  (`confirm: "RESET"`, seed selection) used for the release seed 730 reset;
  see [`docs/DEPLOY.md`](DEPLOY.md) for the stop-old-API/wipe/seed procedure.
- `GET /api/operator/world`, `/api/operator/economy/summary`,
  `/api/operator/economy/ledger` and the Economy Dashboard UI
  (`/operator` economy section) expose world/ledger/accounting views.

Public/read surfaces include `GET /api/agents` and `/api/agents/{id}`
(generated firm directory/profiles), `/api/market/items/{sku}/book`,
`/api/float/{sku}`, `/api/portfolio/history`, `/api/me/economy/ledger`,
news/analyst/calendar/rival/league endpoints and SSE streams. See
[`docs/API.md`](API.md) for the complete route and error table.

## Configuration and limits

The full typed schema and all defaults live in
[`docs/CONTENT.md`](CONTENT.md) §`simulation`. Summary:

- `population`: release config enabled; 8 canonical bands summing to 1,000
  (market_maker 100, flipper 220, sniper 120, collector_fund 90, whale 50,
  unboxer_alchemist 120, casual_cohort 250, analyst 50), founders included,
  stress multiplier 20,000 bps (2,000 active), max_active 2,000,
  max_archived 4,000, birth/retire cadence 12/288 ticks, replenish delay 72
  ticks, max 4 births/retirements per tick. When enabled, all canonical
  archetypes must be present with positive counts, and both the band total
  and stress-scaled total must fit within `max_active` (`total > max_active`
  is rejected).
- `scheduler`, `liquidity`, `volatility`, `agent_models`, `fundamentals`
  (with optional T44 `demand_cycles_enabled`/`forecast_tracking_enabled`,
  default false), `news_diffusion`, `rivalry`, `calendar`,
  `narratives_enabled=true`, `agent_business` (disabled by default), optional
  `instruments` (T45, disabled by default and omitted from serialized
  defaults), `realism` (T56, disabled by default) and `market_events` (T57,
  disabled by default) are validated identically by domain and importer.
  `game_demand`
  and optional `rfq`/`stream`/`telemetry`/`scenario`/advanced-order contracts
  stay disabled by default. T44/T45 runtime state is bounded and omitted while
  empty; both are engine-only APIs (no HTTP/web surface in this release).
- Content/catalog counts at release: 17,969 base items, 38,330 SKUs, 473
  containers (unreleased 2026 capsules and excluded music kits removed).
- Domain money fields are integer cents/bps with checked/saturating helpers;
  no floats in engine/API money paths.

## Verification harness and budgets

- Shared invariant registry: `engine::invariants` (cash/inventory/supply
  conservation and partitions, escrow/locks/collateral, book integrity and
  all-tradable account-owned bid/ask coverage, Vault/promo/buyback caps,
  cross-venue and attribution checks, account isolation, credit/deadlines,
  deterministic reload/replay).
- Fast PR gate: `cargo test --locked -p engine --test full_sim_invariants`
  and the release short harness (`cargo run --locked --release -p importer --
  harness --json --data-dir data`).
- Nightly/ignored release gates: 7-day soak and 1k/2k scale budgets
  (`full_sim_soak`), full-catalog all-tradable sweep and snapshot budgets
  (`full_harness`), plus 2-week `harness --long`. Measured release short
  harness (seed 730, 1 simulated day, full 38k catalog): ~105–112 s sim per
  difficulty, snapshot ~39.0 MB uncompressed / ~3.24 MB compressed,
  all 15 invariant checks passing; production seed 730 reset measurement was
  ~6.7 MB serialized / ~0.66 MB stored at the release checkpoint. Exact
  commands, budgets and wealth/inflation observations are in
  [`docs/TESTING.md`](TESTING.md) and [`docs/BALANCE.md`](BALANCE.md).
- T62 operations gates: 14-day nightly / manual 30-day extended deterministic
  soak (`soak_extended`), chaos/crash/lock-loss/failed-save recovery tests,
  persistence backup/restore equality, restore-drill script and runbooks in
  [`docs/RUNBOOKS.md`](RUNBOOKS.md).
- T63 quality gates: bounded fuzz/mutation property suite (`fuzz_mutation`),
  Linux replay fingerprint gate (`replay_determinism`; optional local artifact
  comparison via `scripts/compare_replay_fingerprints.sh`) and deterministic
  simulation analytics calibration (`scripts/sim_analytics.mjs`); see
  [`docs/ANALYTICS.md`](ANALYTICS.md).

## Known boundaries and deferred backlog

Implemented P0 surfaces include the 1,000-agent population, isolated accounts,
conserved money/supply, indexed books, account-backed liquidity, all-SKU
dynamics, bounded scheduler/deadlines, compact snapshot + COW journal,
paginated reads/caches, operator metrics/controls/dashboard, news/rivalry,
seasonality, NPC game demand, credit/interbank/insurance, the T38
config-gated advanced order/friction profile (stops, stop-limits, trailing
stops, pegged quotes, maker/taker fees with house-funded rebates, bounded
latency queues and `game_30m`/`realism_7d` trade-hold selectors), the T39
config-gated RFQ/dark pool, bounded SSE book snapshot/delta stream and
deterministic fee-net SOR preview, T44 deep fundamentals (demand cycles/shocks,
forecast accuracy tracking, bounded manual portfolio hedging), T45 config-gated
index-basket/event-linked derivative instruments (engine-only, omitted from
serialized defaults while empty), T51 bounded structured event/command log +
deterministic checkpoint+log replay + redacted operator trace endpoint and
offline replay CLI, the config-gated T52 scenario runner/strict overrides/
capped redacted telemetry export/`vault730-importer scenario` CLI, and the UI
flows through T33/T50. All T38/T39/T44/T45/T51/T52 surfaces default disabled
(except read-only profile/SOR/preview endpoints) and preserve legacy behavior
when off. Trade-hold selection is reflected consistently in `/api/me`
`lock_rules` (`purchase_lock_ms = world.purchase_lock_ms()`) and
`/api/market/order-profile` `trade_hold_ms`; RFQ/dark-pool retention caps
bound terminal requests/quotes/trades without pruning open escrowed state.
T56 realism (sponsorships/ownership/league prizes, public analyst track
records/rumor cycles, negotiation/auction/prediction depth with
`/api/realism/overview` and `/api/analyst/track-records`) and T57 narrative/
regulatory/tournament event markets (`/api/event-markets`, T45/T57 content
hooks and legacy-hall extension) are implemented and documented above and in
`docs/CONTENT.md`/`docs/API.md`; both default disabled. Still deferred:
`T52` production multi-world sharding and the optional web `ScenarioEditor.tsx`
editor. The 1k/2k snapshot
budgets are measured on the curated fixture; full-catalog 1k/2k extrapolation
remains a documented pre-release risk. T62/T63 operations/quality gates are
implemented and documented in [`docs/RUNBOOKS.md`](RUNBOOKS.md) and
[`docs/ANALYTICS.md`](ANALYTICS.md). See [`docs/DEFERRED.md`](DEFERRED.md) for
the maintained backlog inventory.
