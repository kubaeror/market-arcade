# VAULT730 Known Issues & Deferred Inventory

## Post-release economy-depth P1/P2 status

Shipped in the backlog follow-up (all config-gated/default-disabled where applicable; schemas and contracts in [`docs/CONTENT.md`](CONTENT.md) and [`docs/API.md`](API.md)):

- **T38** advanced order/friction profile: stops/stop-limits/trailing stops, pegged quotes, maker/taker fees with house-funded rebates, bounded latency, `game_30m`/`realism_7d` trade-hold selectors.
- **T39** RFQ/dark pool, bounded order-book SSE snapshot/delta stream and deterministic fee-net SOR preview.
- **T44** deep fundamentals: demand cycles/shocks, forecast accuracy/bias/score tracking and bounded manual portfolio hedging (engine-only).
- **T45** config-gated index-basket/event-linked derivative instruments with real collateral escrow/CPMM/settlement (engine-only).
- **T51** bounded structured event/command log, deterministic checkpoint+log replay, redacted operator trace endpoint and offline replay CLI.
- **T52 (partial)** config-gated offline/operator scenario runner, strict override validation, capped/redacted telemetry export routes and `vault730-importer scenario` CLI.
- **T56** realism systems: sponsorships/ownership/league prizes, public analyst forecast track records and rumor cycles, negotiation/counteroffers/auction/prediction depth, read-only `/api/realism/overview` / `/api/analyst/track-records` and profile/analyst web panels. Sponsorship creation and Wanted counteroffer/response mutation APIs are engine-only manual APIs in this release (no HTTP mutation routes or automatic tick/bot callers).
- **T57** narrative/regulatory/tournament event markets: `events.json` templates, `/api/event-markets`, T45/prediction settlement linkage and legacy-hall extension.
- **T62** nightly extended soak/chaos/restore drills and runbooks (`docs/RUNBOOKS.md`).
- **T63** bounded fuzz/mutation suite, cross-platform replay parity CI and simulation analytics (`docs/ANALYTICS.md`).

Still deferred after this pass:

- **T52 (remaining)** production multi-world sharding and the optional web `ScenarioEditor.tsx` operator editor.
- **T59 deferred matrix** exhaustive new Playwright E2E matrix beyond the existing suite and focused coverage.

Known release boundaries: the curated test fixture keeps
`population.enabled=false` (and its own `config.json`) to test legacy 28-bot
fallback determinism while the committed generated `data/content/config.json`
enables the 1,000-agent population; 1k/2k snapshot budgets are measured on the
curated fixture and full-catalog 1k/2k extrapolation remains a documented risk.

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
