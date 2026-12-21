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
(total wall time 61.0 s including all three difficulties and stress scenarios;
the `sim_ms` column is per-difficulty engine time, which is not directly
comparable to the release performance benchmark below because the scripted
actions and snapshot collection add per-chunk overhead).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 19 771 | 19 234 | 21 042 |
| `catchup_7d_est_ms` (from throughput) | 9 885 | 9 617 | 10 521 |
| `snapshot_bytes` | 9 472 220 | 9 592 887 | 9 759 375 |
| `time_to_first_profit_ticks` | 24 | none | none |
| `realized_profit_cents` (scripted profile) | -256 | -327 | -404 |
| `net_worth_cents` (scripted profile) | 193 806 | 63 978 | 15 745 |
| `quiet_deals` / `quiet_leaks` | 4 / 0 | 4 / 0 | 4 / 0 |
| `quiet_volume_cents` / `quiet_share_bps` | 45 / 0 | 36 / 0 | 36 / 0 |
| `armory_passes_bought` / `armory_redemptions` | 26 / 0 | 36 / 0 | 36 / 0 |
| `armory_theme_fvm_change_bps` | -174 | -174 | -174 |
| `lots_created` / `lots_settled` / `lot_clearing_bps` | 205 / 187 / 9 121 | 208 / 199 / 9 567 | 212 / 206 / 9 716 |
| `prediction_volume_cents` | 3 195 384 | 4 635 099 | 6 196 592 |
| `prediction_trades` / `prediction_resolved` | 746 / 11 | 988 / 11 | 1 000 / 11 |
| `credit_utilization_peak_bps` / `credit_utilization_end_bps` | 0 / 0 | 0 / 0 | 0 / 0 |
| `credit_outstanding_peak_cents` | 58 | 58 | 58 |
| `credit_liquidations` / `credit_open_loans` | 0 / 1 | 0 / 1 | 0 / 1 |
| `bots_active` / `bot_bankruptcies` / `bot_actions` | 28 / 0 / 2 161 | 34 / 0 / 2 423 | 39 / 0 / 2 699 |
| `bot_coverage_bps` (two-sided among quoted open books) | 1 739 | 2 133 | 2 025 |
| `vault_full_episodes` / `vault_non_open_samples` | 0 / 3 719 | 0 / 3 284 | 0 / 4 072 |
| `league_rows` / `league_score_range_cents` | 24 / 1 261 028 | 29 / 236 730 | 29 / 214 861 |
| `league_profile_score_cents` | 0 | 0 | 0 |
| `regime` / `active_events` | fear / 1 | fear / 1 | fear / 1 |
| `news_articles` / `gazette_issues` | 173 / 2 | 137 / 2 | 132 / 2 |

### Short CI run — debug, seed 730, 1 game day / 288 ticks

Command: `cargo run -p importer -- harness --data-dir data` (total 24.8 s
wall time; bounded for CI).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 6 071 | 6 723 | 6 979 |
| `snapshot_bytes` | 6 768 699 | 6 975 533 | 7 039 517 |
| `time_to_first_profit_ticks` | 24 | none | none |
| `realized_profit_cents` | 1 | -1 | -3 |
| `quiet_deals` / `quiet_volume_cents` | 2 / 24 | 2 / 16 | 2 / 16 |
| `lots_created` / `lots_settled` | 16 / 12 | 17 / 15 | 16 / 15 |
| `prediction_volume_cents` / `resolved` | 623 751 / 1 | 857 922 / 1 | 1 153 281 / 1 |
| `credit_outstanding_peak_cents` | 58 | 58 | 58 |
| `bots_active` / `bot_actions` / `bot_coverage_bps` | 28 / 419 / 2 448 | 34 / 462 / 2 758 | 39 / 499 / 2 539 |
| `league_rows` | 24 | 27 | 27 |
| `news_articles` | 27 | 23 | 19 |

### Stress scenarios (all difficulties)

Measured per difficulty after the agent run (same seed 730; values identical
across difficulties because the stress worlds are single-profile setups):

| Scenario | Metric | Value |
| --- | --- | --- |
| Corner / accumulation (`crate-4012_stack`, 24 warm-up ticks then market buys for available asks) | `corner_entry_impact_bps` / `corner_exit_impact_bps` | 39 / 39 |
| Vault flood (`collectible-6105_stack`, 120-unit minted stack, repeated 5-unit buybacks) | `flood_units_sold` | 10 |
| Vault flood | `flood_full_reached` | true (category reached `FULL`) |
| Vault flood | `flood_states_seen` / `flood_final_state` | `open->limited` / `limited` |

The flood stress selects an open stackable SKU with the smallest remaining
hard-cap gap so the intake state machine transitions during the bounded run;
the category reaches `FULL` while the SKU itself remains `LIMITED` (category
and SKU states are independent). A full `FULL -> REOPENING -> OPEN` cycle is
exercised by the engine intake tests and can be observed by running the harness
with a larger `--days` window.

## Balance findings and calibration notes (Task 12)

- **No `data/content/config.json` or content-pack defaults were changed.**
  The harness showed no egregious default imbalance requiring a config edit;
  `validate-content` and deterministic `gen-content` remain byte-identical.
- **Promo+buyback riskless loop fixed in engine (R14).** The targeted
  `crates/engine/tests/riskless_loops.rs` test found that a promo-bought item
  could be sold back to VAULT730 above its purchase price once the limited
  promo stock sold out or expired during the 30-minute purchase lock. Promo
  purchases now carry a `promo_purchase` marker (instance/stack/stack-lot) whose
  Vault buyback quote is capped at `floor(purchase_basis × (1 −
  min_buyback_margin))` for life (suspended if below minimum), preserved
  through lockers/splits/escrow/collateral/returns and cleared on transfer to
  another venue buyer. The marker is `#[serde(default)]` for older snapshots.
  Details and ruling: `docs/API.md` "Buyback promo-purchase guard" and ledger
  R14.
- **Quiet Desk observations.** The 14-day scripted run completes four quiet
  indication deals with zero leaks; notional share is ~0 bps because the
  seeded indications target cheap variants (FVM 2–11¢) where the percentage
  cut rounds to 0¢, and the scripted profile executes only one-unit indication
  deals. The riskless-loop test raises the mark of a chosen ask SKU to exercise
  a positive cut and verifies paid = topup + cut, no public tape entries, and
  that buyback/market disposal cannot exceed the quiet cost. Leak tiers,
  exposure/cooling-off and delayed reference drift are covered by
  `crates/engine/tests/quiet_flow.rs` and `sim_flow.rs`. Tuning the seeded
  indication price distribution (so cuts are material on round one) is a
  candidate follow-up; the current behavior is recorded here rather than
  changing gameplay defaults in Task 12.
- **Armory observations.** Passes are bought by the scripted profile and bots
  (26–36 across 14 days) and the current rotation's offer hero FVM moves −174
  bps, showing that Armory flows couple to the market. Scripted/bot
  redemptions stayed at 0 in the harness because available XP did not reach
  the cheapest offer cost; Armory pass completion, credit accounting,
  redemption limits and redemption→theme-FVM coupling are covered by
  `crates/engine/tests/progression_flow.rs` and `sim_flow.rs`/`sim_review_flow.rs`.
- **Credit observations.** The scripted profile borrows ~58¢ against its small
  collateral (because the helper starts with a tiny cheap stack), so utilization
  in bps of the $1M house budget rounds to 0 (outstanding 58¢); the loan stays
  open and healthy and no liquidation occurs in the normal scripted run.
  LTV/grace/liquidation/bad-debt behavior and utilization tightening are
  covered by `crates/engine/tests/credit_flow.rs`.
- **Market/robots/league.** Lots clear at 91–97% over 14 days; predictions
  resolve 11 markets with growing volume by difficulty; active bots 28–39 with
  zero bankruptcies over this 14-day window; two-sided coverage among quoted
  books is 17–21%; league cohorts have 24–29 rows with score spread ~$2.1k–
  $12.6k and the scripted profile's zero net score reflects external inflows
  being excluded (R4). Bot bankruptcy/cohort fairness edge cases are covered by
  `sim_flow.rs`, `sim_review_flow.rs` and league tests in
  `world_events_flow.rs`.
- **No arbitrage loops (targeted tests).** `crates/engine/tests/riskless_loops.rs`
  covers: promo+immediate buyback loss + guard holds for every SKU;
  Quiet cut/disposal routes cannot create instant profit and never append
  public tape; bundle self-buy/auction self-bid rejected and round-trip pays
  commission (cash only decreases by fees/sinks); credit+prediction round-trip
  loses fees, does not change external inflows, and never prints tape;
  container EV is a bounded expectation over 10,000-bps odds and inputs are
  consumed; trade-up 10→1 consumes inputs, inherits cost basis, has bounded EV
  and cannot be re-executed with consumed ids. Promo-bought stack flag
  propagation through escrow returns/locker splits is covered by the engine
  promo test path (`doc`/API note) and the full workspace suite.

## Release performance measurements (R11)

Measured with `cargo test --release -p server --test perf -- --ignored
--nocapture` (`crates/server/tests/perf.rs`) on the development container
(1 574 ms for one x1000 game day, 8 263 ms for 7-day offline catch-up).

| Check | Measured | Budget / note |
| --- | ---: | --- |
| 7-day offline catch-up (2 016 ticks, x1) | **8 263 ms** | release ≤ 12 s (R11); debug guard in engine tests ≤ 20 s/day |
| x1000 game-day tick batch (288 ticks) | **1 578 ms** | R11 target ≤ 2.5 s; test asserts truncated `as_secs() <= 2`; debug ≤ 20 s |
| Snapshot JSON size after 7-day world (incl. 5 000 tape entries, candles, bots) | **8 174 908 bytes (~8.17 MB)** | bounded histories; test asserts < 32 MB; harness 1-day snapshots ~6.8–7.0 MB, 14-day ~9.5–9.8 MB |
| Snapshot encode (`serde_json::to_vec`, average of 5) | **12 ms** | small; snapshot row fits JSONB comfortably |
| Snapshot decode (`from_slice` + `World::from_snapshot_value`) | **87 ms** | load once at startup |
| In-memory `WorldStore` save + load | **54 ms** | includes move/clone of snapshot value in test |
| 30-day offline catch-up (engine test, existing evidence from Task 11) | 46.09 s | release ≤ 60 s; `cargo test --release -p engine --test sim_flow release_30_day --ignored --nocapture` |

Snapshot histories are bounded as described in `docs/ARCHITECTURE.md` (Global
Tape 5 000, 500 tick candles/SKU, 100 recent trades/SKU, 1 000 terminal market
orders, ledger tail 5 000, per-profile journal/notifications/story/contact
messages/progression history, regime/index history 600, whale alerts 200,
float estimates 120, quiet ledger/leaks, lot bid history, latest Offline Report
per profile, watchlist seen-promo history). These bounds keep 7-day and 14-day
snapshots below ~10 MB without unbounded growth during long catch-ups.

Heartbeat/catch-up SSE throttling is covered by the Task 11 server tests
(`api_sim.rs`); the Task 12 HTTP journeys also verify deferred catch-up
completes and produces an Offline Report.

## Task 18 final balance verification (2026-12-21)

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
default was changed; the Task 12 harness-fixture observations (cheap quiet
indications yielding a 0¢ cut, the scripted profile's 58¢ loan, and no
scripted Armory redemption because XP/offer costs do not meet in the short
script) remain fixture-depth notes, with positive-cut/exposure/leak behavior,
LTV/liquidation, and Armory redemption→theme-FVM coupling covered by the
targeted engine tests. `validate-content` and deterministic `gen-content`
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
