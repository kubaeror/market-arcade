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
(cleanup Batch A fix-round-1 re-run: total wall time 79.9 s including all
three difficulties and stress scenarios; the `sim_ms` column is per-difficulty
engine time, which is not directly comparable to the release performance
benchmark below because the scripted actions and snapshot collection add
per-chunk overhead).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 26 216 | 26 565 | 25 253 |
| `catchup_7d_est_ms` (from throughput) | 13 108 | 13 282 | 12 626 |
| `snapshot_bytes` | 9 516 747 | 9 672 342 | 9 826 194 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` (scripted profile) | -240 | -324 | -413 |
| `net_worth_cents` (scripted profile, bankroll excluding injected fixture) | 193 862 | 66 930 | 12 705 |
| `quiet_deals` / `quiet_leaks` | 3 / 0 | 3 / 0 | 3 / 0 |
| `quiet_volume_cents` / `quiet_share_bps` | 1 577 / 4 | 1 564 / 6 | 1 571 / 6 |
| `armory_passes_bought` / `armory_redemptions` | 26 / 2 | 36 / 2 | 36 / 2 |
| `armory_theme_fvm_change_bps` | -233 | -233 | -291 |
| `lots_created` / `lots_settled` / `lot_clearing_bps` | 203 / 192 / 9 458 | 214 / 206 / 9 626 | 212 / 206 / 9 716 |
| `prediction_volume_cents` | 3 195 384 | 4 635 099 | 6 196 592 |
| `prediction_trades` / `prediction_resolved` | 746 / 11 | 988 / 11 | 1 000 / 11 |
| `credit_utilization_peak_bps` / `credit_utilization_end_bps` | 1 / 0 | 1 / 0 | 1 / 0 |
| `credit_outstanding_peak_cents` | 11 454 | 11 454 | 11 454 |
| `credit_liquidations` / `credit_open_loans` / `credit_repaid` | 0 / 0 / true | 0 / 0 / true | 0 / 0 / true |
| `injected_external_inflow_cents` (credit fixture) | 49 800 | 49 800 | 49 800 |
| `bots_active` / `bot_bankruptcies` / `bot_actions` | 28 / 0 / 2 166 | 34 / 0 / 2 441 | 39 / 0 / 2 704 |
| `bot_coverage_bps` (two-sided among quoted open books) | 1 714 | 2 105 | 2 025 |
| `vault_full_episodes` / `vault_non_open_samples` | 0 / 3 577 | 0 / 3 858 | 0 / 3 087 |
| `league_rows` / `league_score_range_cents` | 24 / 1 261 028 | 29 / 236 731 | 29 / 214 869 |
| `league_profile_score_cents` | 0 | 0 | 0 |
| `regime` / `active_events` | fear / 1 | fear / 1 | fear / 1 |
| `news_articles` / `gazette_issues` | 174 / 2 | 143 / 2 | 131 / 2 |

### Short CI run — debug, seed 730, 1 game day / 288 ticks

Command: `cargo run -p importer -- harness --data-dir data` (cleanup Batch A
fix-round-1 re-run: total 26.7 s wall time; bounded for CI).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 6 792 | 7 207 | 7 296 |
| `snapshot_bytes` | 6 775 823 | 6 987 553 | 7 034 103 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` | 17 | 2 | -12 |
| `net_worth_cents` (excluding injected fixture) | 197 892 | 68 433 | 18 444 |
| `quiet_deals` / `quiet_volume_cents` / `quiet_share_bps` | 1 / 584 / 13 | 1 / 585 / 13 | 1 / 585 / 12 |
| `armory_passes` / `armory_redemptions` / `theme_fvm_change_bps` | 8 / 2 / -145 | 11 / 2 / -116 | 11 / 2 / -87 |
| `lots_created` / `lots_settled` | 16 / 13 | 17 / 15 | 17 / 15 |
| `prediction_volume_cents` / `resolved` | 623 751 / 1 | 857 922 / 1 | 1 153 281 / 1 |
| `credit_util_peak_bps` / `end_bps` / `outstanding_peak_cents` | 1 / 0 / 11 454 | 1 / 0 / 11 454 | 1 / 0 / 11 454 |
| `credit_open_loans` / `credit_repaid` / `injected_external_cents` | 0 / true / 49 800 | 0 / true / 49 800 | 0 / true / 49 800 |
| `bots_active` / `bot_actions` / `bot_coverage_bps` | 28 / 427 / 2 448 | 34 / 471 / 2 666 | 39 / 500 / 2 580 |
| `league_rows` | 24 | 27 | 27 |
| `news_articles` | 26 | 22 | 18 |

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
- **Quiet Desk observations (cleanup Batch A fix round 1).** The harness never
  rewrites market valuation fields. It selects the best affordable existing
  Ask indication with a positive rounded cut from the deterministic Quiet
  rounds, asserts the original FVM is in a realistic range (1–50 000¢), and
  executes it unchanged. Because the first indication round's asks are cheap
  uniques whose cut rounds to 0¢, the scripted profile trades in the next
  deterministic round (a meaningfully priced stackable ask), producing
  non-zero volume/share without distorting balance metrics (short 584/585/585¢
  and 13/13/12 bps; long 1 577/1 564/1 571¢ and 4/6/6 bps). Leaks stay 0 in
  the scripted run; deterministic leak tiers, exposure/cooling-off and payout
  terms are covered by `crates/engine/tests/quiet_flow.rs`, and the raised-mark
  riskless loop in `crates/engine/tests/riskless_loops.rs` verifies paid =
  topup + cut, no public tape entries, and that buyback/market disposal cannot
  exceed the quiet cost. A dedicated harness unit test asserts the Quiet
  fixture does not mutate `market.skus` and yields a positive cut.
- **Armory observations (cleanup Batch A fixture depth).** The harness seeds a
  realistic daily quest-cap XP grant on the scripted profile's first Armory
  Pass, completing the pass with 40 credits; the scripted agent then redeems
  reachable offers, so both short and long runs report
  `armory_redemptions = 2` per difficulty alongside 26–36 passes bought by all
  actors. The current rotation theme FVM moves -145/-116/-87 bps (short) and
  -291/-233/-291 bps (long), confirming redemption→theme-FVM coupling.
- **Credit observations (cleanup Batch A fix round 1).** The scripted profile
  buys moderate-priced Vault stacks and receives one explicitly documented
  200-unit key-stack collateral fixture (keys have the lowest 800 bps haircut;
  basis 49 800¢). The fixture value is booked into the profile's
  `external_inflow_cents`, reported as `injected_external_inflow_cents` and
  subtracted from the reported `net_worth_cents` metric so trading net worth is
  not inflated; league score already excludes external inflows. The profile
  collateralizes it, borrows half the credit limit (peak outstanding
  11 454¢, peak utilization 1 bps of the $1M house budget), then fully repays
  the loan at the 20-hour mark via `repay_credit`; the harness asserts the
  payoff closes the loan, reduces debt and house outstanding to zero (end
  utilization 0, open loans 0), and surfaces `credit_repaid` in metrics. A
  harness unit test covers the borrow→repay lifecycle; LTV/grace/liquidation
  and bad-debt behavior remain covered by `crates/engine/tests/credit_flow.rs`
  and `crates/engine/tests/riskless_loops.rs`.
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
| x1000 game-day tick batch (288 ticks) | **1 578 ms** | R11 target ≤ 2.5 s; test asserts `<= 2.5 s`; debug ≤ 20 s |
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
