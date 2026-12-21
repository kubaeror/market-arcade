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
(Batch P re-run: total wall time 78.5 s including all three difficulties,
stress scenarios and the dedicated Sticker Boom lifecycle scenario; the
`sim_ms` column is per-difficulty engine time).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 23 689 | 25 523 | 26 608 |
| `catchup_7d_est_ms` (from throughput) | 11 844 | 12 761 | 13 304 |
| `snapshot_bytes` | 10 792 930 | 11 603 830 | 12 233 310 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` (scripted profile) | -240 | -324 | -413 |
| `net_worth_cents` (scripted profile, bankroll excluding injected fixture) | 192 149 | 61 763 | 11 010 |
| `quiet_deals` / `quiet_leaks` | 3 / 0 | 3 / 0 | 3 / 0 |
| `quiet_volume_cents` / `quiet_share_bps` | 1 572 / 4 | 1 562 / 4 | 1 566 / 3 |
| `armory_passes_bought` / `armory_redemptions` | 26 / 9 | 36 / 13 | 36 / 12 |
| `armory_theme_fvm_change_bps` | 1 541 | 785 | 843 |
| `lots_created` / `lots_settled` / `lot_clearing_bps` | 205 / 169 / 8 243 | 215 / 182 / 8 465 | 216 / 186 / 8 611 |
| `prediction_volume_cents` | 3 195 384 | 4 635 099 | 6 196 592 |
| `prediction_trades` / `prediction_resolved` | 746 / 11 | 988 / 11 | 1 000 / 11 |
| `credit_utilization_peak_bps` / `credit_utilization_end_bps` | 1 / 0 | 1 / 0 | 1 / 0 |
| `credit_outstanding_peak_cents` | 11 454 | 11 454 | 11 454 |
| `credit_liquidations` / `credit_open_loans` / `credit_repaid` | 0 / 0 / true | 0 / 0 / true | 0 / 0 / true |
| `injected_external_inflow_cents` (credit fixture) | 49 800 | 49 800 | 49 800 |
| `bots_active` / `bot_bankruptcies` / `bot_actions` | 28 / 0 / 2 354 | 34 / 0 / 3 005 | 39 / 0 / 3 738 |
| `bot_coverage_bps` (two-sided among quoted open books) | 2 291 | 2 678 | 2 542 |
| `vault_full_episodes` / `vault_non_open_samples` | 10 / 12 907 | 9 / 12 619 | 10 / 12 251 |
| `league_rows` / `league_score_range_cents` | 24 / 1 261 028 | 29 / 237 262 | 29 / 215 303 |
| `league_profile_score_cents` | 0 | 0 | 0 |
| `regime` / `active_events` | calm / 3 | calm / 3 | calm / 3 |
| `news_articles` / `gazette_issues` | 258 / 2 | 259 / 2 | 228 / 2 |
| `campaigns_active` / `campaigns_total` | 6 / 64 | 6 / 64 | 6 / 64 |
| `promos_active_peak` / `promos_active_end` | 36 / 30 | 36 / 31 | 36 / 29 |
| `booms_seen` / `active_boom_kinds` | 28 / capsule_boom,sticker_boom | 28 / capsule_boom,sticker_boom | 28 / capsule_boom,sticker_boom |

### Short CI run — debug, seed 730, 1 game day / 288 ticks

Command: `cargo run -p importer -- harness --data-dir data` (Batch P re-run:
total 35.0 s wall time; bounded for CI).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 6 600 | 7 457 | 7 512 |
| `snapshot_bytes` | 6 892 020 | 7 097 975 | 7 150 589 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` | 17 | 2 | -12 |
| `net_worth_cents` (excluding injected fixture) | 198 642 | 66 492 | 16 409 |
| `quiet_deals` / `quiet_volume_cents` / `quiet_share_bps` | 1 / 583 / 13 | 1 / 585 / 13 | 1 / 584 / 12 |
| `armory_passes` / `armory_redemptions` / `theme_fvm_change_bps` | 8 / 2 / 523 | 11 / 2 / 494 | 11 / 2 / 523 |
| `lots_created` / `lots_settled` | 16 / 13 | 17 / 15 | 17 / 15 |
| `prediction_volume_cents` / `resolved` | 623 751 / 1 | 857 922 / 1 | 1 153 281 / 1 |
| `credit_util_peak_bps` / `end_bps` / `outstanding_peak_cents` | 1 / 0 / 11 454 | 1 / 0 / 11 454 | 1 / 0 / 11 454 |
| `credit_open_loans` / `credit_repaid` / `injected_external_cents` | 0 / true / 49 800 | 0 / true / 49 800 | 0 / true / 49 800 |
| `bots_active` / `bot_actions` / `bot_coverage_bps` | 28 / 390 / 2 444 | 34 / 429 / 2 884 | 39 / 458 / 2 631 |
| `league_rows` | 24 | 27 | 27 |
| `news_articles` | 22 | 19 | 19 |
| `campaigns_active` / `campaigns_total` | 6 / 13 | 6 / 13 | 6 / 13 |
| `promos_active_peak` / `promos_active_end` | 36 / 31 | 36 / 31 | 36 / 31 |
| `booms_seen` / `active_boom_kinds` | 1 / collection_rally,sticker_boom | 1 / collection_rally,sticker_boom | 1 / collection_rally,sticker_boom |

### Stress scenarios (all difficulties)

Measured after the agent run (same seed 730; the flood scenario is identical
across difficulties because it creates a single-profile world; corner impact
varies where the initial boom/promo focus differs).

| Scenario | Metric | Value |
| --- | --- | --- |
| Corner / accumulation | `corner_sku` / `entry_impact_bps` / `exit_impact_bps` | casual & standard `sticker-356_stack` / -200 / 1200; hardcore `sticker-368_stack` / 76 / 606 |
| Vault flood (`collectible-6105_stack`, 120-unit minted stack, repeated 5-unit buybacks) | `flood_units_sold` | 10 |
| Vault flood | `flood_full_reached` | true (category reached `FULL`) |
| Vault flood | `flood_states_seen` / `flood_final_state` | `open->limited` / `limited` |

### Sticker Boom lifecycle scenario (Batch P, seed 730, Standard)

Dedicated harness scenario (`crates/importer/src/harness/boom.rs`): clears
the auto-bootstrapped boom, warms up bots, triggers `boom_sticker_boom`, then
advances through the mid-boom peak and the full unwind/end window. It asserts
bounded reference rise, FVM/meta/demand climb, public tape + bot activity,
promo tie-in campaign and supply-wave reversion; it is identical in short and
long runs because it is seed-driven.

| Metric | Value |
| --- | ---: |
| `targets` (sticker SKUs) | 22 |
| `pre_reference_cents` / `peak_reference_cents` / `end_reference_cents` | 246 / 442 / 246 |
| `peak_reference_rise_bps` / `end_reference_move_bps` | 7 967 / 0 |
| `pre_fvm_cents` / `peak_fvm_cents` / `end_fvm_cents` | 246 / 442 / 246 |
| `peak_fvm_rise_bps` | 7 967 |
| `category_popularity` pre → peak → end (bps) | 10 000 → 13 950 → 7 635 |
| target average `demand_bps` pre → peak → end | 9 735 → 12 761 → 7 763 |
| `tape_prints_during_boom` / `bot_actions_during_boom` | 246 / 362 |
| `supply_injected_qty` | 40 |
| `promo_campaign_active` / `promo_discount_max_bps` | true / 5 500 |

## Balance findings and calibration notes (Task 12 + Batch P)

- **Batch P config changes (`data/content/config.json`).** Promos: old
  `max_concurrent` 6, duration 1h–72h, stock 5–200, min discount 1000 bps,
  clearance 2500 bps; new `max_concurrent` 32 (including up to 8 clearance),
  clearance 1h–48h, stock 5–250, min 1500, max 6500, clearance 5000, plus
  hero campaign controls (min 4 / target 5 / max 6, featured 4–5 SKUs,
  duration 6h–36h, restock targets 3 unique / 14 stackable below soft cap, 1
  upcoming). New `booms` section: enabled, 6h cadence, 12h–36h duration,
  max 2 active, 2d cooldown, 50% bust follow-up, immediate bootstrap.
  `events.json` gains 9 `promo_campaigns` and 7 `boom_events` templates.
  `validate-content` and deterministic `gen-content` remain passing and
  byte-identical.
- **Promotions.** Fresh and hydrated legacy worlds auto-seed 4–6 active hero
  campaigns (plus 1 upcoming) mapped to real active SKU promos and stock
  top-ups; 28–36 active promo records are typical (campaign rows + clearance),
  and campaigns rotate deterministically with countdowns/stock. Every quote
  still satisfies the R14 buyback guard and promo-purchase marker; promo
  checkout and campaign stock depletion are covered by engine/server tests.
- **Booms.** Sticker/capsule/case/knife/collection booms climb gradually
  (+20–80% reference/FVM, strong meta/demand, bot volume and public tape),
  force their tied promo campaign live, inject a supply wave during unwind
  and fully unwind scheduled reference anchors back to entry so repeated
  booms do not permanently inflate prices (the lifecycle scenario ends at
  +0 bps reference move after a +7 967 bps peak; demand/popularity end below
  pre-boom baselines). Over 14 days the scheduler produced 28 booms/busts
  (cap 2 concurrent), kept 6 hero campaigns/29–33 active promos live, and the
  long-run armory theme FVM move returned to +785–1 541 bps (vs +7 791 before
  the unwind anchoring fix). Vault `FULL` episodes (9–10 over 14 days) come
  from boom supply waves meeting SKU hard caps; buybacks reopen normally
  through the existing hysteresis path and balances/bot budgets stay
  non-negative.
- **Earlier Task 12 calibration notes below remain applicable** (no-arbitrage
  guard, Quiet Desk fixture, Armory/credit fixtures, market/robots/league
  structure). The harness still asserts non-negative profile/venue/bot
  balances, bot budgets, the Vault buyback guard on sampled SKUs, Quiet
  off-tape privacy and the boom lifecycle bounds.

## Release performance measurements (R11)

Measured with `cargo test --release -p server --test perf -- --ignored
--nocapture` (`crates/server/tests/perf.rs`) on the development container
(Batch P re-run: 10 081 ms for 7-day offline catch-up, 1 591 ms for one x1000
game day; prior Task 18 values in parentheses).

| Check | Measured (Batch P) | Budget / note |
| --- | ---: | --- |
| 7-day offline catch-up (2 016 ticks, x1) | **10 081 ms** (8 263 ms) | release ≤ 12 s (R11); debug guard in engine tests ≤ 20 s/day |
| x1000 game-day tick batch (288 ticks) | **1 591 ms** (1 578 ms) | R11 target ≤ 2.5 s; test asserts `<= 2.5 s`; debug ≤ 20 s |
| Snapshot JSON size after 7-day world (incl. 5 000 tape entries, candles, bots) | **9 149 686 bytes (~9.15 MB)** (8.17 MB) | bounded histories; test asserts < 32 MB; harness 1-day snapshots ~6.9–7.2 MB, 14-day ~10.8–12.2 MB |
| Snapshot encode (`serde_json::to_vec`, average of 5) | **13 ms** (12 ms) | small; snapshot row fits JSONB comfortably |
| Snapshot decode (`from_slice` + `World::from_snapshot_value`) | **82 ms** (87 ms) | load once at startup |
| In-memory `WorldStore` save + load | **51 ms** (54 ms) | includes move/clone of snapshot value in test |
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
