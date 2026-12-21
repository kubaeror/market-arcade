# VAULT730 Balance Harness & Performance

This document records the Task 12 headless balance evidence and the Task 18
final verification re-run, riskless-loop tests and release performance
measurements. Commands are reproducible from a clean checkout; all economic
values are integer cents/bps/micros.

> Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) ·
> [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/CATALOG.md`](CATALOG.md) ·
> [`docs/CONTENT.md`](CONTENT.md)

## Headless harness

Implementation: `crates/importer/src/harness/` (`mod.rs`, `agent/` for the
scripted-agent simulation, `stress.rs` for corner/flood stress scenarios).
It loads the committed `data/` files through the domain parsers, builds pure
engine worlds (`engine::world::initialize_new_world`) and never uses HTTP or a
database.

```sh
# Short CI suite: 1 game day (288 ticks) per difficulty, seed 730.
cargo run -p importer -- harness --data-dir data
make harness

# Long release suite: 14 game days (4 032 ticks) per difficulty.
cargo run --release -p importer -- harness --long --data-dir data
make harness-long

# Explicit override (1..=90 days).
cargo run -p importer -- harness --data-dir data --days 7
```

Each difficulty run creates a scripted primary profile and a second collector
profile, unlocks service contacts, joins the league, buys an Armory pass,
makes Vault purchases, takes a small Lombard loan against collateral, creates
and clears a Bundle Lot, executes Quiet Desk indication deals, trades
predictions, trades a hot SKU on the Market, and redeems reachable Armory
offers while the deterministic bot ecosystem (finite-capital market makers,
flippers, snipers, collectors, whales, cohorts, unboxers and analysts) runs the
normal tick pipeline. The harness asserts non-negative profile/venue/bot
balances, bot weekly budgets, the Vault buyback guard on sampled SKUs, and
that Quiet settlements append no public tape entries.

### Long run — release, seed 730, 14 game days / 4 032 ticks

Command: `cargo run --release -p importer -- harness --long --data-dir data`
(Batch P fix-round re-run: `total_ms=76 620` / 76.6 s including all three
difficulties, stress scenarios and the dedicated Sticker Boom/promo-loop
lifecycle scenarios; the `sim_ms` column is per-difficulty engine time).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 22 848 | 24 973 | 25 978 |
| `catchup_7d_est_ms` (from throughput) | 11 424 | 12 486 | 12 989 |
| `snapshot_bytes` | 10 390 115 | 11 139 284 | 11 830 166 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` (scripted profile) | -240 | -324 | -413 |
| `net_worth_cents` (scripted profile, bankroll excluding injected fixture) | 191 198 | 61 487 | 12 902 |
| `quiet_deals` / `quiet_leaks` | 3 / 0 | 3 / 0 | 3 / 0 |
| `quiet_volume_cents` / `quiet_share_bps` | 1 565 / 4 | 1 554 / 4 | 1 553 / 4 |
| `armory_passes_bought` / `armory_redemptions` | 26 / 9 | 36 / 11 | 36 / 11 |
| `armory_theme_fvm_change_bps` | -3 140 | -3 110 | -3 721 |
| `lots_created` / `lots_settled` / `lot_clearing_bps` | 207 / 175 / 8 454 | 218 / 187 / 8 577 | 217 / 185 / 8 525 |
| `prediction_volume_cents` | 3 195 384 | 4 635 099 | 6 196 592 |
| `prediction_trades` / `prediction_resolved` | 746 / 11 | 988 / 11 | 1 000 / 11 |
| `credit_utilization_peak_bps` / `credit_utilization_end_bps` | 1 / 0 | 1 / 0 | 1 / 0 |
| `credit_outstanding_peak_cents` | 11 454 | 11 454 | 11 454 |
| `credit_liquidations` / `credit_open_loans` / `credit_repaid` | 0 / 0 / true | 0 / 0 / true | 0 / 0 / true |
| `injected_external_inflow_cents` (credit fixture) | 49 800 | 49 800 | 49 800 |
| `bots_active` / `bot_bankruptcies` / `bot_actions` | 28 / 0 / 2 154 | 34 / 0 / 2 870 | 39 / 0 / 3 607 |
| `bot_coverage_bps` (two-sided among quoted open books) | 2 352 | 2 857 | 2 461 |
| `vault_full_episodes` / `vault_non_open_samples` | 1 / 8 367 | 1 / 7 825 | 1 / 7 683 |
| `league_rows` / `league_score_range_cents` | 24 / 1 261 028 | 24 / 236 728 | 24 / 214 963 |
| `league_profile_score_cents` | 0 | 0 | 0 |
| `regime` / `active_events` | fear / 3 | fear / 3 | fear / 3 |
| `news_articles` / `gazette_issues` | 239 / 2 | 200 / 2 | 196 / 2 |
| `campaigns_active` / `campaigns_total` | 6 / 64 | 6 / 64 | 6 / 64 |
| `promos_active_peak` / `promos_active_end` | 32 / 28 | 32 / 29 | 32 / 30 |
| `booms_seen` / `active_boom_kinds` | 28 / capsule_boom,sticker_boom | 28 / capsule_boom,sticker_boom | 28 / capsule_boom,sticker_boom |

### Short CI run — debug, seed 730, 1 game day / 288 ticks

Command: `cargo run -p importer -- harness --data-dir data` (Batch P
fix-round re-run: total 39.5 s wall time; bounded for CI).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 7 361 | 8 057 | 8 402 |
| `snapshot_bytes` | 6 851 960 | 7 055 988 | 7 112 986 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` | 17 | 2 | -12 |
| `net_worth_cents` (excluding injected fixture) | 198 879 | 66 551 | 16 467 |
| `quiet_deals` / `quiet_volume_cents` / `quiet_share_bps` | 1 / 583 / 14 | 1 / 585 / 15 | 1 / 584 / 13 |
| `armory_passes` / `armory_redemptions` / `theme_fvm_change_bps` | 8 / 2 / 494 | 11 / 2 / 465 | 11 / 2 / 523 |
| `lots_created` / `lots_settled` | 16 / 13 | 17 / 15 | 17 / 15 |
| `prediction_volume_cents` / `resolved` | 623 751 / 1 | 857 922 / 1 | 1 153 281 / 1 |
| `credit_util_peak_bps` / `end_bps` / `outstanding_peak_cents` | 1 / 0 / 11 454 | 1 / 0 / 11 454 | 1 / 0 / 11 454 |
| `credit_open_loans` / `credit_repaid` / `injected_external_cents` | 0 / true / 49 800 | 0 / true / 49 800 | 0 / true / 49 800 |
| `bots_active` / `bot_actions` / `bot_coverage_bps` | 28 / 366 / 2 608 | 34 / 404 / 2 909 | 39 / 436 / 2 666 |
| `league_rows` | 24 | 27 | 27 |
| `news_articles` | 22 | 19 | 19 |
| `campaigns_active` / `campaigns_total` | 6 / 13 | 5 / 12 | 5 / 12 |
| `promos_active_peak` / `promos_active_end` | 32 / 28 | 32 / 29 | 32 / 29 |
| `booms_seen` / `active_boom_kinds` | 1 / collection_rally,sticker_boom | 1 / collection_rally,sticker_boom | 1 / collection_rally,sticker_boom |

### Stress scenarios (all difficulties)

Measured after the agent run (same seed 730; the flood scenario is identical
across difficulties because it creates a single-profile world; the fix-round
collection-scoped booms also make the corner scenario identical across
difficulties).

| Scenario | Metric | Value |
| --- | --- | --- |
| Corner / accumulation | `corner_sku` / `entry_impact_bps` / `exit_impact_bps` | all difficulties `sticker-368_stack` / -76 / 458 |
| Vault flood (`collectible-6105_stack`, 120-unit minted stack, repeated 5-unit buybacks) | `flood_units_sold` | 10 |
| Vault flood | `flood_full_reached` | true (category reached `FULL`) |
| Vault flood | `flood_states_seen` / `flood_final_state` | `open->limited` / `limited` |

### Sticker Boom lifecycle scenario (Batch P, seed 730, Standard)

Dedicated harness scenario (`crates/importer/src/harness/boom.rs`): clears
the auto-bootstrapped boom, warms up bots, triggers `boom_sticker_boom`, then
advances through the mid-boom peak and the full unwind/end window. It asserts
bounded reference/FVM rise, FVM/meta/demand climb, public tape + bot activity,
promo tie-in campaign (using the actual rolled `discount_bps.actual_bps`, not
the template max), supply-wave reversion, and end reference/FVM/meta/demand
within 1 000/1 000/1 500/1 500 bps of pre-boom baseline. It is identical in
short and long runs because it is seed-driven.

| Metric | Value |
| --- | ---: |
| `targets` (sticker SKUs) | 22 |
| `pre_reference_cents` / `peak_reference_cents` / `end_reference_cents` | 246 / 442 / 246 |
| `peak_reference_rise_bps` / `end_reference_move_bps` | 7 967 / 0 |
| `pre_fvm_cents` / `peak_fvm_cents` / `end_fvm_cents` | 246 / 441 / 247 |
| `peak_fvm_rise_bps` | 7 927 |
| `category_popularity` pre → peak → end (bps) | 10 513 → 14 203 → 10 972 |
| target average `demand_bps` pre → peak → end | 9 881 → 12 907 → 11 099 |
| `tape_prints_during_boom` / `bot_actions_during_boom` | 208 / 324 |
| `supply_injected_qty` | 40 |
| `promo_campaign_active` / `promo_discount_max_bps` | true / 5 063 |

### Promo→Market/Buyback loop scenario (seed 730, Standard)

The same harness also runs a deterministic promo purchase → purchase-lock →
immediate Market sell / Vault buyback preview probe
(`run_promo_loop_scenario`) and asserts every open bot buy order and bot wanted
ad on active promo SKUs is at or below the Vault promo sale quote, no
guaranteed resale profit while the promo is still active, and no guaranteed
buyback profit after the promo purchase.

| Metric | Value |
| --- | ---: |
| `sku` / `promo_id` | `sticker-46_stack` / `promo_00000024` |
| `discount_bps` | 5 063 |
| `cost_cents` | 238 |
| `market_proceeds_cents` / `buyback_proceeds_cents` | 0 / 230 |
| `best_net_cents` | -8 |
| `promo_active_after_lock` | true |
| `bot_orders_above_promo` / `bot_wanted_above_promo` | 0 / 0 |

## Balance findings and calibration notes (Task 12 + Batch P)

- **Batch P config changes (`data/content/config.json`).** Promos: old
  `max_concurrent` 6, duration 1h–72h, stock 5–200, min discount 1000 bps,
  clearance 2500 bps; new `max_concurrent` 32 global live cap across
  active+scheduled campaign and clearance promos (clearance additionally up to
  `max_clearance_concurrent` 8),
  clearance 1h–48h, stock 5–250, min 1500, max 6500, clearance 5000, plus
  hero campaign controls (min 4 / target 5 / max 6, featured 4–5 SKUs,
  duration 6h–36h, restock targets 3 unique / 14 stackable below soft cap, 1
  upcoming). New `booms` section: enabled, 6h cadence, 12h–36h duration,
  max 2 active, effective cooldown `max(template.cooldown_ms, booms.cooldown_ms)`
  (2d by default), 50% bust follow-up, immediate bootstrap.
  `events.json` gains 9 `promo_campaigns` and 7 `boom_events` templates.
  `validate-content` and deterministic `gen-content` remain passing and
  byte-identical.
- **Promotions.** Fresh and hydrated legacy worlds auto-seed 4–6 active hero
  campaigns (plus 1 upcoming) mapped to real active SKU promos and stock
  top-ups; the global `max_concurrent` cap (32) is enforced across live
  active+scheduled campaign/clearance records and is never exceeded in
  stress/tick tests; 28–32 active promo records are typical (campaign rows +
  clearance). Campaigns rotate deterministically with countdowns/stock,
  retrying the next template on generation failure; natural upcoming→active
  activation sets `last_promo_at_ms` and emits signals. Hydration seeds
  without bumping/rolling back revision while preserving existing
  state/MIB/rules; only legacy-default promo config migrates and fresh
  bootstrap exposes the initial Sticker Boom in `active_event_kinds`/MIB.
  Bots cap buy/wanted/market-maker prices at active promo sale quotes and
  over-promo bot wanted ads are cancelled on activation, closing the
  promo→wanted/market loop (the promo-loop probe loses 8 cents at best after
  purchase lock). Every quote still satisfies the R14 buyback guard and
  promo-purchase marker (including across locker moves); promo checkout and
  campaign stock depletion are covered by engine/server tests.
- **Booms.** Sticker/capsule/case/knife booms climb gradually (+20–80%
  reference/FVM, strong meta/demand, bot volume and public tape), force their
  tied promo campaign live, and unwind naturally: growth shocks stop at 60%,
  non-bust booms only apply bounded downward reference cooling (never upward
  shocks), busts apply no unwind reference shocks, meta/demand mean-revert,
  and the unwind supply wave is hard-capped strictly below SKU hard caps and
  category unit/FVM/house-share caps so it never creates a new `FULL` state.
  Collection booms scope FOMO/meta/demand/opening-frenzy and supply to the
  rolled collection without bumping category popularity. The lifecycle
  scenario ends at +0 bps reference move after a +7 967 bps peak, with FVM
  +41 bps, category popularity +4.4% and demand +12.3% vs pre-boom baseline.
  Over 14 days the scheduler produced 28 booms/busts (cap 2 concurrent), kept
  6 hero campaigns/28–30 end promos live, and the long-run armory theme FVM
  move settled at -3 110..-3 721 bps; Vault `FULL` episodes dropped to 1 per
  difficulty, with buybacks reopening normally through the existing
  hysteresis path and balances/bot budgets staying non-negative.
- **Earlier Task 12 calibration notes below remain applicable** (no-arbitrage
  guard, Quiet Desk fixture, Armory/credit fixtures, market/robots/league
  structure). The harness still asserts non-negative profile/venue/bot
  balances, bot budgets, the Vault buyback guard on sampled SKUs, Quiet
  off-tape privacy and the boom lifecycle bounds.

## Release performance measurements (R11)

Measured with `cargo test --release -p server --test perf -- --ignored
--nocapture` (`crates/server/tests/perf.rs`) on the development container
(Batch P fix-round re-run: 9 907 ms for 7-day offline catch-up, 1 658 ms for
one x1000 game day; prior Task 18 values in parentheses).

| Check | Measured (Batch P) | Budget / note |
| --- | ---: | --- |
| 7-day offline catch-up (2 016 ticks, x1) | **9 907 ms** (8 263 ms) | release ≤ 12 s (R11); debug guard in engine tests ≤ 20 s/day |
| x1000 game-day tick batch (288 ticks) | **1 658 ms** (1 578 ms) | R11 target ≤ 2.5 s; test asserts `<= 2.5 s`; debug ≤ 20 s |
| Snapshot JSON size after 7-day world (incl. 5 000 tape entries, candles, bots) | **9 022 571 bytes (~9.02 MB)** (8.17 MB) | bounded histories; test asserts < 32 MB; harness 1-day snapshots ~6.85–7.11 MB, 14-day ~10.39–11.83 MB |
| Snapshot encode (`serde_json::to_vec`, average of 5) | **11 ms** (12 ms) | small; snapshot row fits JSONB comfortably |
| Snapshot decode (`from_slice` + `World::from_snapshot_value`) | **89 ms** (87 ms) | load once at startup |
| In-memory `WorldStore` save + load | **61 ms** (54 ms) | includes move/clone of snapshot value in test |
| 30-day offline catch-up (engine test, existing evidence from Task 11) | 46.09 s | release ≤ 60 s; `cargo test --release -p engine --test sim_flow release_30_day --ignored --nocapture` |

Snapshot histories are bounded as described in `docs/ARCHITECTURE.md` (Global
Tape 5 000, 500 tick candles/SKU, 100 recent trades/SKU, 1 000 terminal market
orders, ledger tail 5 000, per-profile journal/notifications/story/contact
messages/progression history, regime/index history 600, whale alerts 200,
float estimates 120, quiet ledger/leaks, lot bid history, latest Offline Report
per profile, watchlist seen-promo history). These bounds keep 7-day and 14-day
snapshots around 10–12.3 MB (Batch P) without unbounded growth during long
catch-ups.

Heartbeat/catch-up SSE throttling is covered by the Task 11 server tests
(`api_sim.rs`); the Task 12 HTTP journeys also verify deferred catch-up
completes and produces an Offline Report.

## Earlier Task 18 verification (pre-Batch P, 2026-12-21)

The long release harness was re-run on the final branch commit:

```sh
cargo run --release -p importer -- harness --long --data-dir data
```

Result: exit 0, seed 730, 14 game days / 4 032 ticks per difficulty;
`total_ms=68 117`, wall time 120.24 s including a 52.10 s release rebuild and
measured while the Playwright E2E suite was running concurrently. Per-difficulty
`sim_ms` was casual 19 108, standard 23 841, hardcore 24 120 (release). All
deterministic agent metrics match the Task 12 long-run table above exactly:
realized profit −256/−327/−404¢, net worth 193 806/63 978/15 745¢, 4 quiet
deals / 0 leaks per difficulty, Armory passes 26/36/36 with theme FVM −174 bps,
lots cleared 9 121/9 567/9 716 bps, predictions 11 resolved with volume
3 195 384/4 635 099/6 196 592¢, credit peak outstanding 58¢ / 1 open healthy
loan / 0 liquidations, bots active 28/34/39 with 0 bankruptcies and two-sided
coverage 17–21%, league cohorts 24/29/29 rows with the profile score 0 by R4,
regime `fear`, 2 Gazette issues. Stress scenarios were identical across
difficulties: corner entry/exit impact 39 bps, flood 10 units sold reaching
category `FULL` (`open->limited`, SKU final `limited`; the full
`FULL->REOPENING->OPEN` cycle is covered by engine intake tests).

The targeted no-arbitrage suite (`crates/engine/tests/riskless_loops.rs`) passed
5/5, and the full workspace suite passed 370 tests (0 failed, 3 ignored) with
the release perf test passing its release assertions. Inspection conclusion:
no riskless loop, no bot bankruptcy avalanche, Vault flood states behave as
designed, league scores exclude external inflows, and predictions/credit/lots
remain within their budgets. No `data/content/config.json` or content-pack
default was changed. The earlier Task 12/18 fixture-depth notes (0¢ Quiet cut,
58¢ loan utilization 0 bps, 0 scripted Armory redemptions) were resolved in
cleanup Batch A; fix round 1 removed all direct market-price mutation from the
Quiet harness, booked the collateral fixture as explicit injected external
inflow, and made the scripted loan actually repay (short/long metrics tables
above reflect the final deterministic values), with leak, redemption and
repayment/liquidation behavior also covered by targeted engine tests. `validate-content` and deterministic `gen-content`
remain byte-identical.

Short CI harness (`cargo run --locked -p importer -- harness --data-dir data`)
also passed (exit 0, `total_ms=28 807`, wall 29.03 s). An isolated idle re-run
of the release performance benchmark
(`cargo test --release -p server --test perf -- --ignored --nocapture`,
9.76 s test wall) measured: 7-day offline catch-up **7 994 ms** for 2 016 ticks,
x1000 game-day tick batch **1 460 ms** for 288 ticks, snapshot **8 298 607
bytes**, encode **10 ms**, decode **76 ms**, in-memory save+load **49 ms** —
all within the release test budgets and consistent with the Task 12 table
above (a concurrent-load run reported 11 911 ms / 2 158 ms; the idle run is
the release evidence).
