# Operations Runbook — Chaos, Restore Drills & Alerts (T62)

> Related docs: [`docs/BACKUP.md`](BACKUP.md) · [`docs/DEPLOY.md`](DEPLOY.md) · [`docs/TESTING.md`](TESTING.md) · [`docs/ECONOMY_SIMULATION.md`](ECONOMY_SIMULATION.md) · [`docs/API.md`](API.md)

This runbook covers the nightly extended-soak/chaos/restore gates and the
operator procedures for crash recovery, restore drills, RTO/RPO and alert
triage. All automated gates use deterministic fixtures, in-memory/fault stores,
stub PostgreSQL tools or a throwaway PostgreSQL 18 service; none contact
production or the external network.

## Nightly gate map and budgets

| Job | Trigger | Content | Timeouts / budgets | Artifact (14 days) |
| --- | --- | --- | --- | --- |
| `rust-slow` | nightly `03:17 UTC` + dispatch | ignored release Postgres store/bootstrap, **`postgres_chaos`**, server perf, 30-day catch-up benchmark | job 80m (20m margin); steps 10/10/10/20/10m = 60m | `nightly-rust-logs` |
| `rust-harness` | same | full-sim invariants, x1000 fairness, 7-day soak, full-catalog harness probes | job 60m; steps 10/10/15/15m | `nightly-harness-logs` |
| `harness-long` | same | 2-week balance harness per difficulty | job 45m; step 35m | `nightly-harness-long-logs` |
| `soak-extended` | same | 14-day deterministic small-band soak + daily invariants/supply/wealth/scheduler checks | job 35m; step 30m; in-test budget **630 s** (45 s/day, release) | `nightly-soak-extended-logs` |
| `soak-30-day` | manual dispatch `soak_profile=extended-30d` | 30-day deterministic soak (`VAULT730_RUN_30D_SOAK=1`) | job 45m; step 40m; in-test budget **1,350 s** (45 s/day, release) | `nightly-soak-30d-logs` |
| `chaos-restore` | nightly + dispatch | persistence backup/restore equality, server crash/lock-loss/failed-save recovery, restore-drill/backup-restore stub script tests | job 35m (10m margin); steps 10/10/5m = 25m | `nightly-chaos-restore-logs` |

The 14-day tier runs nightly; the 30-day tier is a manual dispatch option to
keep the daily budget bounded. Debug builds use an 8x headroom multiplier for
the fast one-day smoke test in the workspace tests (`cargo test --workspace
--exclude server` plus the server suite with `--features test-helpers`); nightly release soaks
assert the tighter 45 s/day release budget and print a JSON metrics line with
`elapsed_ms`, `budget_ms`, `snapshot_uncompressed_bytes`,
`max_daily_supply_growth_abs_bps` (maximum absolute signed daily supply-change
bps), `supply_total_cents`, `bot_actions` and `max_fairness_gap_ticks`. Logs are tee'd to `nightly-logs/` and uploaded only
for 14 days; no production data or secrets are included.

### Local targeted commands

```sh
# Fast soak plan/budget contract + one-day smoke (debug ~1 min locally)
cargo test --locked -p engine --test soak_extended -- --nocapture

# Heavy tiers are nightly/manual only (release; record not-run locally)
cargo test --locked --release -p engine --test soak_extended -- --ignored --nocapture --test-threads=1 soak_14_day_release_budget_and_invariants
VAULT730_RUN_30D_SOAK=1 cargo test --locked --release -p engine --test soak_extended -- --ignored --nocapture --test-threads=1 soak_30_day_release_manual_budget_and_invariants

# Chaos/crash recovery (in-memory fault store, no DB/network)
cargo test --locked -p persistence --test chaos_restore -- --nocapture
cargo test --locked -p server --test chaos_recovery -- --nocapture
# Optional throwaway PostgreSQL service only:
TEST_DATABASE_URL=postgres://vault:vault@127.0.0.1:5432/vault \
  cargo test --locked -p persistence --test postgres_chaos -- --ignored --nocapture --test-threads=1

# Restore drill script dry-run / failure-exit tests (stub pg tools)
bash scripts/tests/test-restore-drill.sh
bash scripts/tests/test-backup-restore.sh
```

## Chaos and crash-recovery coverage

- `crates/engine/tests/soak_extended.rs` — day-boundary invariant registry
  (`check_world`), zero money conservation residual, supply-ledger validation,
  tracked external inflow equality, daily supply-growth bound (`<= 1,000 bps`),
  deadline stage/late-skip/missed-tick zero, scheduler starvation/fairness
  zero, all-archetype successful activity, bounded snapshot size and asserted
  wall-clock budget.
- `crates/persistence/tests/chaos_restore.rs` — exact backup envelope bytes
  restored into a fresh store decode to the original state; journal deltas +
  checkpoint before restore do not leak into the backup; truncated/bit-flipped
  backups are rejected by the codec before touching the target.
- `crates/persistence/tests/postgres_chaos.rs` (ignored, throwaway Postgres
  only) — uncommitted journal insert rolled back on connection loss leaves last
  committed revision; pool close/reconnect preserves checkpoint; restoring the
  backup envelope via replace yields byte-identical state.
- `crates/server/tests/chaos_recovery.rs` — injected journal-append failure
  rolls back live world and leaves the last committed snapshot; process-kill
  restart replays only committed state; lost writer lock fails `/api/ready`
  and rejects writes with `503 writer_lock_lost` before any store save;
  injected full-snapshot save failure rolls back world and fails readiness
  until a successful retry; restart with a fresh writer guard recovers.
- `crates/engine/tests/soak_extended.rs` budget unit test — `soak_plan` rejects
  0/31 days and asserts release/debug budgets.

## Restore drill procedure and RTO/RPO

**Drill cadence:** monthly and after backup/restore script, key, PostgreSQL
image or snapshot codec changes. Never point a drill at production or at the
source database; use a disposable scratch PostgreSQL 18 container/target.

**RPO/RTO baseline:** daily logical backup RPO is up to the last successful
schedule (03:00 UTC, typically ≤24 h); no PITR/WAL archiving is configured (see
[`docs/BACKUP.md`](BACKUP.md)). Restore-drill **RTO budget is 900,000 ms (15
minute)** for verify + restore + verification command into a scratch target
(`RESTORE_DRILL_RTO_BUDGET_MS` / `--rto-budget-ms`); the script exits non-zero
if exceeded.

```sh
# 1. Verify only (no target needed, no DB changes)
scripts/restore-db.sh --verify-only /var/backups/vault730/vault730-db-YYYYMMDDTHHMMSSZ.dump

# 2. Dry-run the drill against an explicit scratch URL (writes nothing)
scripts/restore-drill.sh \
  --dump /var/backups/vault730/vault730-db-YYYYMMDDTHHMMSSZ.dump \
  --target-url 'postgres://vault:drill-only-password@127.0.0.1:55432/vault' \
  --dry-run

# 3. Execute into the disposable scratch target with --yes, an optional
#    verification command, and JSON result (RTO checked automatically)
DATABASE_URL='' scripts/restore-drill.sh \
  --dump /var/backups/vault730/vault730-db-YYYYMMDDTHHMMSSZ.dump \
  --target-url 'postgres://vault:drill-only-password@127.0.0.1:55432/vault' \
  --yes --verify-cmd 'psql "$DRILL_DATABASE_URL" -Atc "select count(*) from world_state" | grep -qx 1' \
  --json
```

The drill script first runs `restore-db.sh --verify-only` (checksum mismatch
exits 6, archive failure exits 5), refuses `--target-url` equal to source
`DATABASE_URL` and requires `--yes` for an actual restore (exit 8 if missing),
then runs `restore-db.sh --yes` (propagating restore failure as exit 9), the
optional `--verify-cmd` with `DRILL_DATABASE_URL` exported (exit 10 on
non-zero), and finally enforces the RTO budget (exit 11 if exceeded). Output
never prints URLs/passwords; JSON success emits
`{"schema":"restore_drill.v1","status":"ok",...}`.

**Production restore procedure after a real incident** (see
[`docs/BACKUP.md`](BACKUP.md) and [`docs/DEPLOY.md`](DEPLOY.md)):

1. Stop the `api` resource (single writer) and freezes writes; keep exactly
   one replica after recovery.
2. Verify the dump pair (`--verify-only`) and ensure the target is the intended
   database (never run an unreviewed drill against production).
3. Restore with `scripts/restore-db.sh --yes <dump>` (or restore into a fresh
   database and repoint `DATABASE_URL`), then start one `api` replica.
4. Verify `/api/health` (`database: "ok"`), `/api/ready` (`ready: true`,
   `writer_lock: "ok"`) and run `scripts/post-deploy-smoke.sh` (read-only/full
   as appropriate). Record dump filename, checksum/verify result, restore
   duration and anomalies in the ops log.

## Alerts: thresholds and operator steps

Operator aggregate metrics are exposed by `GET /api/operator/economy/metrics`
(Bearer `OPERATOR_KEY`, redacted/aggregate only) and include
`alerts.thresholds` + sorted `alerts.items`:

| Alert code | Severity | Trigger | Operator first response |
| --- | --- | --- | --- |
| `conservation_residual` | critical | money residual != 0 | Pause world with `POST /api/operator/economy/pause {"confirm":"PAUSE"}`; inspect `/api/operator/economy/summary` and recent ledger/venue bounds; preserve logs/snapshot; do not deploy over it. |
| `wealth_gini_high` | warning | `gini_bps > 6500` | Check wealth window and concentration; review recent venue/agent activity; calibrate/tune economy (T44) or reset only with explicit approval. |
| `snapshot_size_high` | warning | `last_stored_bytes > 32 MiB` target | Check population/tape/candle/history caps, snapshot/compression metrics, disk; verify no runaway archive/state growth. |
| `scheduler_starvation_high` | warning | starvation bps > 1000 (with >=100 actions) | Inspect scheduler counters/fairness window and action budget config; confirm tick/deadline latency; scale budgets if needed. |
| `market_spread_wide` | warning | `avg_spread_bps > 1500` | Check liquidity desk coverage, volatility/regime state, stale quotes; pause/step if needed and inspect market metrics. |
| `deadline_pipeline_skips` | warning | late skips + missed stage ticks >= 1 | Check `GET /api/metrics` tick latency, server load, scheduler config; avoid catch-up backlog; restart after confirming healthy lock. |
| `tick_deadline_exceeded` | warning | observed tick max ms > `tick_deadline_ms` | Inspect CPU/load, tick latency metrics, catch-up batches; pause/step while investigating; do not scale horizontal writers. |
| `persistence_save_failed` | warning | `save_failed >= 1` | Verify `/api/ready` (`persistence`, `writer_lock`); check PostgreSQL health/disk/connection; failed writes fail closed and roll back; fix DB and retry/restart. |

Additional operator health endpoints: `/api/health` (liveness only, does not
fail on persistence/lock loss), `/api/ready` (`503` with
`reason=writer_lock_lost` / `persistence` failed / `catchup_worker_failed`),
`/api/operator/world` and `/api/operator/economy/summary`. Single-writer rule:
never run two API writers against one database; on writer-lock loss fail closed
and restart after confirming no other writer owns the lock. Backup failures
(`backup-db.sh` exit 4/5/6/7) and missing/stale offsite objects also alert via
the backup runbook in [`docs/BACKUP.md`](BACKUP.md).
