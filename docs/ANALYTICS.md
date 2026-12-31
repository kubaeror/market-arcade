# Simulation Analytics & Determinism Calibration (T63)

> Related docs: [`docs/TESTING.md`](TESTING.md) · [`docs/BALANCE.md`](BALANCE.md) · [`docs/ECONOMY_SIMULATION.md`](ECONOMY_SIMULATION.md) · [`docs/RUNBOOKS.md`](RUNBOOKS.md)

This document covers the deterministic in-repo fuzz/mutation suite, the
cross-platform replay fingerprint matrix and the simulation analytics /
calibration report generator. All commands are offline, deterministic and use
committed fixtures or bounded synthetic inputs; none contact production or
external networks.

## Fuzz / mutation property suite

`crates/engine/tests/fuzz_mutation.rs` is a bounded deterministic corpus (no
external `cargo-fuzz` dependency required):

- malformed JSON strings for order, checkout, buyback and wanted requests are
  parsed without panics;
- a real mutable `splitmix64` RNG stream (state advanced on every draw, not a
  pure/correlated closure) generates boundary commands (`i64::MIN/MAX`,
  negative/zero quantities, empty/unknown/overlong/NUL SKUs and ids, extreme
  prices, unknown kinds/sides) with explicit empty (`0`) and oversized (`129`)
  `items`/`instance_ids` collections exercising `preview_order`/`place_order`,
  checkout preview/execute, buyback preview/execute and wanted create/cancel;
  every preview-only call is snapshot-compared to assert zero mutation, every
  rejected create/execute/place call is snapshot-compared to assert zero
  mutation, and accepted inputs must preserve the shared invariant registry
  (sampled `check_world`), exact money conservation, supply-ledger validation
  and non-negative profile balances;
- mutated curated `config.json` values are parsed/validated (rejected cleanly
  or accepted deterministically);
- mutated world snapshot JSON inputs hydrate via `World::from_snapshot_value`
  (clean rejection or an invariant-valid, exactly money-conserving, stably
  round-tripping world) with no panics. Current-schema hydrated snapshots with
  nonzero money conservation residual are rejected unless the explicit
  documented `legacy_untracked_house_reserve_exemption` applies (pristine empty
  legacy fixture: no profiles/agents/inventory/orders/tape/wanted/quiet/lots/
  predictions and zero tracked external counters, house-only default reserve);
  an explicit test covers both the legacy exemption and rejection of corrupted
  current-world conservation.

Bounds: iteration count defaults to **64**, can be overridden with
`VAULT730_FUZZ_ITERATIONS` and is clamped to **16..=512**; each test also
asserts a wall-clock ceiling of 120 s. CI `rust-engine` (selected when
`rust_engine` is true) runs the default 64 iterations in a named step
(10-minute step timeout) and nightly runs 256 release iterations in
`fuzz-analytics` (15-minute step timeout).

```sh
cargo test --locked -p engine --test fuzz_mutation -- --nocapture
VAULT730_FUZZ_ITERATIONS=256 cargo test --locked --release -p engine --test fuzz_mutation -- --nocapture
```

## Cross-platform replay determinism matrix

`crates/engine/tests/replay_determinism.rs` builds a fixed deterministic
scenario from the committed `testdata/curated` fixture (`seed=730`, fixed
`T0`, fixed speed/commands/12 ticks, small deterministic bands), normalizes
snapshot revisions and hashes a recursively key-sorted canonical JSON
serialization with portable 64-bit FNV-1a (`16` lowercase hex chars). It
asserts repeat equality, chunked (`3+4+5`) equality, different-seed and
different-tick mismatch sensitivity, tampered-snapshot detection and a 180 s
runtime bound. When `REPLAY_FINGERPRINT_OUT` is set it writes the artifact
(relative paths resolve from the repository root even though Cargo runs the
test binary from the crate directory):

```text
scenario=economy-depth-replay-v1
seed=730
ticks=12
schema_version=2
fingerprint=<16 hex chars>
target_os=<os>
target_arch=<arch>
```

Path-aware CI jobs in `.github/workflows/ci.yml` (selected only when the
`replay` suite flag is set by `scripts/ci/changed-suites.mjs`, e.g. changes to
engine/domain/snapshot-codec, `scripts/compare_replay_fingerprints.sh`, or a
full fallback):

- `replay-matrix` runs the test on three standard GitHub-hosted runners:
  `ubuntu-latest` (Linux x86_64), `macos-latest` (macOS hosted) and
  `windows-latest` (Windows x86_64), pinning `dtolnay/rust-toolchain` to
  `1.98.1`, `actions/checkout` to its verified commit SHA and
  `Swatinem/rust-cache` to its verified SHA. Each job uploads
  `replay-artifacts/replay-fingerprint.txt` as
  `replay-fingerprint-<target>` (7-day retention).
- `replay-compare` downloads all `replay-fingerprint-*` artifacts with the
  pinned `actions/download-artifact` SHA and runs
  `scripts/compare_replay_fingerprints.sh replay-artifacts 3`, which
  recursively validates scenario/seed/ticks/numeric schema_version/fingerprint
  fields (artifact schema version is derived from `WORLD_SCHEMA_VERSION` and
  asserted by the Rust test) and fails non-zero on any mismatch, malformed
  value, missing artifact or count shortfall.

Runner rationale: the `engine`/`domain` crates are pure Rust (no database,
network, OS time or RNG in rules); the test reads only committed repository
data, so the three standard hosted runner labels are feasible without custom
infrastructure. macOS/Windows jobs consume hosted-runner minutes (and may be
paid on private repositories); if budget becomes a constraint, the matrix can
be cut to Linux + one non-Linux runner or moved to `workflow_dispatch`/nightly
while keeping the same compare contract. Only the Linux x86_64 path is
executed locally in this repository's development environment; macOS/Windows
are verified by CI.

```sh
REPLAY_FINGERPRINT_OUT=/tmp/replay-fingerprint.txt \
  cargo test --locked -p engine --test replay_determinism -- --nocapture
bash scripts/tests/test-replay-fingerprint.sh
bash scripts/compare_replay_fingerprints.sh <artifacts-dir> 3
```

## Simulation analytics / calibration report

`scripts/sim_analytics.mjs` is a built-in-module-only Node ESM CLI that reads
one or more deterministic harness reports (`vault730-harness --json` output or
a bounded fixture with the same required subset), validates the schema,
computes per-scenario wealth/activity distributions and calibration checks, and
emits a stable canonical JSON report (`schema: "sim_analytics.v1"`). It never
reads wall-clock time, environment secrets or the network.

```sh
node scripts/sim_analytics.mjs \
  --input scripts/fixtures/sim_analytics/short_seed730.json \
  --input scripts/fixtures/sim_analytics/long_seed730.json --strict
node scripts/tests/test-sim-analytics.mjs
make sim-analytics
```

Input contract (strict; extra fields from the full harness report are ignored
and real `vault730-harness --json` output is accepted):

- top level: `seed` non-negative integer, `days` integer `1..=90`, `long`
  boolean, `total_ms` non-negative number, non-empty `agents` array (unique
  `difficulty` values), non-empty `invariant_matrix` object whose entries have
  boolean `passed` and non-negative `failures`/`runs`/`samples`;
- each agent: `difficulty`, `ticks`, integer `realized_profit_cents` /
  `net_worth_cents`, non-negative `bot_active`/`bot_actions` / `tape_fills_total`
  / `snapshot_compressed_bytes`, `quiet_share_bps`,
  `inflation_supply_growth_bps`, non-negative integer maps `population_bands`,
  `venue_fills`, `venue_volume_cents`, and `deep` containing conservation
  (`cash_conservation_residual_cents`, `supply_total_cents`,
  `external_net_inflow_cents`), deadline (`deadline_late_skips`,
  `deadline_missed_stage_ticks`, stage counters), snapshot round-trip and
  wealth distribution fields (`wealth_participants`, `wealth_gini_bps`,
  `wealth_top_1_share_bps`, `wealth_top_10_share_bps`,
  `wealth_total_net_worth_cents`).

Report output includes per-scenario `input_sha256`, sorted agents/maps,
`wealth_distribution` (net worth descending), `activity_distribution`
(aggregated venue fills/volume sorted by venue), `totals` and `calibration`:

- hard failure (always exit non-zero): any invariant matrix check failed or
  has failures, any `cash_conservation_residual_cents != 0`, or deadline
  late/missed skips;
- calibration bounds: Gini `<= 9500` bps, top-1 share `<= 8000` bps, top-10
  share `<= 9500` bps, `|inflation_supply_growth_bps| <= 1000 × days` bps (the
  T58 harness bound), positive activity/population, `participants_ok`
  (`wealth_participants_min > 0` across all difficulty agents), snapshot
  round-trip equality. String sorting/keys use code-point comparison (no
  locale/platform collation). Violations mark `calibration.status = "warn"`; default
  exit is 0 with the report emitted, `--strict` exits non-zero and reports the
  calibration warnings;
- malformed/missing input or CLI misuse exits non-zero (`1`/`2`) with a clear
  stderr message; `--output PATH` writes the same deterministic JSON as stdout.

The committed fixture pair
(`scripts/fixtures/sim_analytics/{short,long}_seed730.json`) and golden report
(`scripts/fixtures/sim_analytics/report.json`) exercise a 1-day vs 14-day
scenario comparison. They are synthetic calibration fixtures, not production
dumps. The committed fixture report is byte-compared by
`scripts/tests/test-sim-analytics.mjs`; limits: analytics consumes retained
harness metrics only (no raw per-account dumps/PII) and assumes the bounded
harness field caps (at most 38k catalog SKUs, 1k/2k populations) so report
size stays bounded by scenario/agent/venue counts.
