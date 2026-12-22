# VAULT730 Known Issues & Deferred Inventory

> Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/BALANCE.md`](BALANCE.md) · [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md)

This file is the single inventory of consciously accepted residual behavior
and deferred follow-ups after the 2026-12-22 PR waves (#1–#29, #32) merged to
`main` @ `8da47e7`. There are no open deferred review Critical/Important
items from those batches; items below are intentional design choices,
operator-dependent checks or source-data limits, each with rationale/status
and verification reference.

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

## Residual observations and follow-ups after the merged wave

Non-blocking observations and consciously deferred items are tracked here.
The 2026-12-22 architecture audit's critical/high findings (fail-closed startup,
atomic commit/rollback, readiness/writer lock, bounded catch-up, retire/purge
cleanup, backups/restore tooling, metrics/access logs, read-model/N+1
reduction, ETag/304, SSE replay/resync, media streaming, CI PostgreSQL/image
scan/dependency audit) are implemented in the merged PRs; roadmap items not
started remain listed at the end.

| Source | Item | Status / plan |
| --- | --- | --- |
| #7/#19 P0 persistence/lock | CLI `reset` now takes the PostgreSQL writer advisory lock and uses atomic `WorldStore::replace` (no clear-then-save window) — resolved in #19. Repeated already-read contact mark / re-ack of an existing offline report can still save a revision-neutral/no-op snapshot | Reset resolved; no-op skip-save minor remains for a future persistence/read-model pass |
| #10 observability | Global client-error 10/min limiter can be starved by one noisy client; `http.in_flight` uses a drop guard; persist serialization-failure counter | Accepted for private-LAN diagnostics; optional token-bucket/metrics polish |
| #11 catch-up lifecycle | PostgreSQL checkpoint SQL integration test not in CI; chain/lifecycle tests use explicit checkpoints; custom-store fallback pays strict save | Unit/server coverage present; optional dedicated PG checkpoint test |
| #14 read models | `/api/world/status` fields still poll every 15 s while connected; benign out-of-order poll invalidations; catalog public debug assertion | Accepted; monitor client polling load |
| #16 auth/abuse hardening | Production operator must set `CADDY_TRUSTED_PROXIES` to the exact Traefik IP/CIDR(s); mutation request-body reads are bounded by Caddy `read_body 30s` rather than the API timeout; pedigree GET is a timeout-exempt lazy commit | Documented in `docs/DEPLOY.md`/`docs/API.md`; operator checklist item |
| #17 snapshot persistence | Readiness race test runtime realism; backoff timing measured from attempt start | Test-only acknowledgment |
| #18 media cache | Symlink containment is not canonicalized for baked read-only `data/`; no injected mid-stream error test; Caddy global `encode` may compress SVG and alter validators | Accepted for read-only production media; canonicalize/exclude encode if `DATA_DIR` becomes writable |
| #20 devcontainer | `github-cli` feature version defaults to latest within the pinned feature; full devcontainer boot not verified in this environment | Docs/verification follow-up; host workflow documented |
| #22/#23/#25 module/error splits | Partial historical `Task N` labels in older narrative docs/tests; config validation helper module-cycle note; error-extras test breadth/docs wording | Live-code placeholder/future-task comment labels cleaned in P0-6 docs-drift pass; optional further test breadth |
| #24 revisioned reads/SSE | `resyncs_total`/`replayed_events_total` count accepted/planned resyncs before frame delivery; `subscriber_count` briefly overcounts during lag swap | Metrics precision only; accepted |
| #27 quality gates/nightly | Nightly timing margins/timeout sum, bundle-size script CSS parse fallback, tie determinism, duplicate Vitest run in CI | Follow-up quality/test polish; gates fail safe |
| #28 offsite backup drill | `age`/offsite/encrypted restore drill tests use stub `age`/copy hooks; real offsite credentials, rclone/S3 bucket, key custody and live scratch-PG drill remain operator-dependent; Coolify daily local backup (03:00 UTC, retention 7) is configured | Operator runbook in `docs/BACKUP.md`; no secrets in repo |
| #29 web bundle polish | Route-prefetch gating, operator route prefetch, `MarketCard` memoization overstatement, `staleTime` on skipped roots, silent overlay fallback | Follow-up UX polish; budgets pass |
| Audit H-5/H-7 follow-ups | CI PostgreSQL integration, cargo/npm audits, pinned actions/base digests, Caddy Go pins, image builds/Trivy scans/SBOM now implemented; built-image smoke and `read_only`/`cap_drop`/`pids_limit`/non-root Caddy remain open | Documented in `docs/DEPLOY.md` remaining container hardening / `docs/DEPENDENCIES.md` |
| Audit H-8 observability | `/api/metrics`, `/api/client-errors`, JSON logs/request IDs/access logs and readiness have landed; no bundled Prometheus/alert-manager monitoring | Alert hooks documented in `docs/DEPLOY.md`; follow-up ops integration |
| Web quality/test follow-ups | Manual/periodic visual regression screenshots, WebKit/Firefox smoke, Lighthouse/Core Web Vitals budget and Rust coverage baseline remain deferred; `make check` is a fast local subset of CI | Documented in `docs/TESTING.md` |
| #3 dependencies | API runtime is now pinned `debian:trixie-slim` (hotfix #33, matching the trixie build stage after deploy caught `GLIBC_2.38`). Major migrations still planned: `sqlx 0.9`, Rust `1.100`, PostgreSQL `19` (needs PG18→19 volume/dump-restore plan), web major review; GHCR private-package access configured when switching Coolify apps to image tags | Documented in `docs/DEPENDENCIES.md`; dedicated PRs with checks |
| Remaining audit roadmap | P1-5 generated DTO/OpenAPI/TS contract, P2-6 content-authoring extraction, remaining P1-6 module splits (`world_events`/`world init`/server routes), P3-2/P3-3 follow-ups, F5 visual/operator/UX batch | Tracked in `docs/AUDIT-2026-12-22-PLAN.md` |
