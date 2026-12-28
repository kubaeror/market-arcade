# VAULT730 Known Issues & Deferred Inventory

## Post-release economy-depth backlog (2026-12-27)

The P0 economy-depth release and full 1,000-agent simulation shipped with the
following explicitly deferred P1/P2 plan tasks. They were not implemented or
documented as active features; their configuration schemas exist only as
disabled/staged contracts where noted in [`docs/CONTENT.md`](CONTENT.md):

- **T38** advanced order/friction profile (stops, pegged quotes, maker-taker,
  latency/trade-hold realism; `simulation.order_profile` contract only).
- **T39** RFQ/dark pool/streaming/SOR extensions (`rfq`/`stream` config
  contracts stay disabled by default).
- **T44** equilibrium/demand-cycle/forecast-accuracy/hedging depth.
- **T45** index baskets/event-linked derivatives/hedging instruments.
- **T51** shipped: bounded structured command/event log, deterministic
  checkpoint+log replay, redacted operator trace endpoint and offline replay
  CLI (`docs/API.md`, `docs/ARCHITECTURE.md`). No longer deferred.
- **T52** partially shipped: config-gated offline/operator multi-world
  scenario runner, strict scenario override validation, capped/redacted
  telemetry export routes and `vault730-importer scenario` CLI are shipped
  (disabled by default via `simulation.scenario.enabled` /
  `simulation.telemetry.enabled`). Still deferred: production multi-world
  sharding and the optional web `ScenarioEditor.tsx` operator editor.
- **T56** sponsorships, richer negotiation/analyst forecasts and prediction
  depth.
- **T57** tournaments, narrative markets and legacy-hall extensions.
- **T62** nightly extended chaos/restore/alert drills.
- **T63** fuzz/mutation/cross-platform replay and simulation analytics
  calibration.
- **T59 deferred matrix:** the exhaustive new Playwright E2E matrix for every
  economy-depth page/flow (grouping/bulk/directory/economy dashboard/order
  book) beyond the existing suite and focused component/unit coverage.

Known release boundaries: the curated test fixture keeps
`population.enabled=false` (and its own `config.json`) to test legacy 28-bot
fallback determinism while the committed generated `data/content/config.json`
enables the 1,000-agent population; 1k/2k snapshot budgets are measured on the
curated fixture and full-catalog 1k/2k extrapolation remains a documented risk;
nightly extended chaos/restore drills (T62) and fuzz/analytics (T63) remain
manual follow-ups. See [`docs/ECONOMY_SIMULATION.md`](ECONOMY_SIMULATION.md).

## 2026-12-21/22 deferred-minor pass

> Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/BALANCE.md`](BALANCE.md) · [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md)

This file is the single inventory of consciously accepted residual behavior
after the 2026-12-21/22 Trade/Trade+/Catalog/Promo/U1/U2/cleanup deferred-minor
pass. There are no open deferred review minors from those batches; the items
below are intentional design choices or source-data limits, each with its
rationale and verification reference.

## Resolved in the deferred-minor cleanup

| Area | Item | Resolution |
| --- | --- | --- |
| Trade+ | Give-side bulk budget apply did not clear profile top-up/auto-cover and sent receive-side category filters | `TradePage` clears top-up/auto-cover for both sides; `TradeBulkBar` sends `categories` only for receive-side selection; Vitest regression added (`TradePage.test.tsx`). |
| Trade+ | Partner bot assortment retry was flag-only | `ensure_partner_bot_assortment` now dedupes only its own `source == "partner_bot_assortment"` stacks by owner/SKU and instances by deterministic content key (owner/SKU/float/wear/edition/pattern seed), leaving legacy/`venue_initial` inventory untouched and preserving the fresh-world plan of 176 seeded stacks and 176 seeded instances; same RNG plan on retries, only missing sticker plans filled; fresh-count and retry convergence tests added (`trade_plus_flow.rs`). |
| Trade+ | `trade_lock_expired` tab classification implicit | Explicit Orders classification (`notificationTabFor`) with test; deep link still opens `/trade`. |
| Catalog | Fallback web facets missed expanded-catalog character rarities and new collections | `catalogFacets.ts` fallback now mirrors all 17 rarities and 42 collections; Vitest coverage added. |
| Catalog | Duplicate-name builder tolerance untested | Duplicate base names remain deterministic and tolerated in `build_catalog` when not needed for ambiguous container name matching; builder test added. |
| Catalog | `docs/CATALOG.md` lost the standard Related docs header when regenerated | Generator (`crates/importer/src/docs.rs`) emits the header and `docs/CATALOG.md` matches; generator/committed-doc test added. |
| Promo/P | OTC negotiated cooling top-of-band precision and missing cooling negotiation test | Normal +5% band edge is computed from the uncapped desk quote and passed through the promo-aware cap once, preserving proportional headroom during cooling while capping at active promo sale; dedicated cooling negotiation/execution test added (`promo_resale_loop.rs`). |
| Batch A | `WorldError::Snapshot` code string, harness typo, hardcoded FVM ceiling assertion, same-instant credit unit test | Snapshot engine code aligned to `internal_error` with API test; harness message/comment corrected; Quiet mark assertion bounded by live catalog price ceiling; credit unit test now borrows at T0 and repays after elapsed time. |
| U1 | Campaign banner showed campaign-definition chips instead of applied state | Banner chips now derive from effective URL filters so cleared filters disappear; campaign lifecycle test extended. |

## Accepted-by-design residual behavior

### Trade lock notification key scope
`trade_lock_notified` records a key before recipient enumeration, so a partner
unlock with zero tracked profiles marks the lock handled without creating a
notification. This matches once-per-item notification semantics and keeps the
sweep bounded to relevant profile/partner inventory (review note: Trade+ fix1
re-review residual 3). No player-facing behavior is missing for tracked
profiles; partner-only locks intentionally do not notify profiles.

### Promo cooling recovery window
After a promo ends or exhausts, the shared promo-aware bot/venue cap ramps
linearly from the promo sale price back to the normal channel cap over
`promos.promo_overhang_ms` (default 2 game days). Active promos and the start
of the cooling window are capped at/below the promo sale so immediate flipping
is never profitable (covered by `promo_resale_loop.rs` and the balance harness).
Later in the recovery window the cap intentionally rises so liquidity and
market-maker quotes normalize; reselling a locked promo purchase after that
recovery is ordinary market risk/reward, not an instant riskless flip. The
earlier parked minor was the OTC negotiated-band precision at this ramp, which
is fixed above.

### Catalog paint-seed attributes not fabricated
The committed catalog includes real source `pattern` names and real Doppler
`phase` values, but does not invent Fade or Case Hardened paint-seed
percentages or color-family tags because the ByMykel source has no such
fields. See [`docs/CATALOG.md`](CATALOG.md) seed-pricing notes.

### Harness credit fixture external inflow
The balance harness mints a 200-key collateral stack as a deterministic
fixture, books it explicitly in `profile.external_inflow_cents` and
`injected_external_inflow_cents`, and subtracts that inflow from reported net
worth so league/trading performance is not inflated. This is required to make
credit utilization non-zero on hardcore starting balances and is documented in
[`docs/BALANCE.md`](BALANCE.md).

### Image cache refresh path
Committed images are downscaled WebP served locally; the importer reuses
existing files by base id on offline imports. A future online `--refresh`
import may redownload source PNG/JPEG files unless the offline WebP
optimization step is added to the importer. This is an operational follow-up
only and does not affect the committed catalog or runtime.

## Residual observations collected after the 2026-12-22 PR wave

These are non-blocking observations from the open PR reviews/audits; none is a
functional bug in the merged/deployed baseline (`main` @ dadebcf). Tracked here
so they are not lost:

| Source PR/branch | Item | Status / plan |
| --- | --- | --- |
| #4 F2 SkinCard | List-mode checkbox overlays the image while the top row reserves a gap; `FloatField` commits on unchanged blur | Cosmetic; follow-up polish PR or fold into next UI batch |
| #7 P0 persistence/atomicity | CLI `reset_database` still clear-then-save; repeated already-read contact mark / re-ack existing offline report still saves; small doc wording/test note | Non-blocking; follow-up with P1 persistence/read-model work |
| #2 audit H-5/H-7 | Shas/digest pinning, Caddy `@latest` removal, cargo/npm/image audit + SBOM, CI PostgreSQL migration test service, built-image smoke, Dependabot/Renovate | Planned in `docs/AUDIT-2026-12-22-PLAN.md` P0-4 (not in #3) |
| #2 audit follow-ups | P0-5 observability/metrics/access-log baseline; P1 read-model scan/caching; snapshot write amplification; catch-up/shutdown drain; full retire cleanup; typed contract generation; large-module splits; web 97 lint warnings | Pr-sized roadmap P0–P3 in audit plan; #7 starts P0-1/P0-2, #6 starts P0-3 |
| #3 deps | Major migrations planned: `sqlx 0.9`, Rust `1.100`, Debian trixie runtime, PostgreSQL `19`, web major review; GHCR private-package access for Coolify | Documented in `docs/DEPENDENCIES.md`; run dedicated PRs with checks |
| #6 ops backup | Offsite/S3 copy hook and automated restore drill are operator follow-ups; local Coolify schedule configured daily 03:00 UTC retention 7 | Follow-up ops runbook/cron |
