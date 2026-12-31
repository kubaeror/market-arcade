# VAULT730 web

React 19 + TypeScript (strict) + Vite + Tailwind CSS v4 frontend for the
VAULT730 simulated skin market. Server state lives in TanStack Query, routing
in React Router, and the build is a static SPA served by Caddy (`/api/*` and
`/images/*` are proxied to the Rust API).

## Scripts

| Script              | What it does                                                          |
| ------------------- | --------------------------------------------------------------------- |
| `npm run dev`       | Vite dev server on :5173; `/api`, `/images` proxied to `localhost:8080` |
| `npm run build`     | Typecheck (`tsc -b`) + production bundle to `dist/`                   |
| `npm run preview`   | Serve the production bundle                                           |
| `npm run typecheck` | `tsc -b` (strict)                                                     |
| `npm test -- --run` | Vitest (+ Testing Library), one-shot                                  |
| `npm run test:coverage` | Vitest once with v8 coverage thresholds (CI uses this single run) |
| `npm run lint`      | oxlint with `--deny-warnings` (warnings fail the build)               |
| `npm run bundle:check` | Checks `dist/` against JS/CSS bundle-size budgets                  |
| `npm run e2e`       | Playwright Chromium E2E suite (starts isolated API + Vite dev stack)  |
| `npm run e2e:headed`| Same suite with a visible browser                                     |
| `npm run e2e:ui`    | Playwright interactive UI mode                                        |

## Quality gates

`npm run lint` fails on any warning (`oxlint --deny-warnings`). From the repo
root, `make lint` runs Rust fmt/clippy (workspace + server all-features) plus
web typecheck and lint, `make test` runs server tests with `--features
test-helpers`, the remaining workspace tests, validators, harness and web
typecheck/lint/Vitest/build
(excluding Rust fmt/clippy, content determinism, E2E and long harness/perf),
and `make check` adds content determinism plus both compose config validations
as a fast local subset (excludes E2E). Local CI helper targets are `make
ci-web` (typecheck, lint, single `test:coverage` run, build, bundle budget;
no npm audit), `make ci-e2e` (Playwright) and `make ci-meta`/`make ci-docs`;
`make ci-full` runs the broader local pass sequentially (long; excludes
`rust-engine` fuzz/invariants, replay matrix, audits and image builds — see
[`../docs/DEVELOPMENT.md`](../docs/DEVELOPMENT.md)).

CI (`.github/workflows/ci.yml`) is path-aware: changes under `web/` select
the `web` job (sparse `web` + `docs` checkout, `npm ci`, conditional
`npm audit` when `audit_web` applies, `npm run typecheck`, a single `npm run
test:coverage`, coverage summary/artifact, `npm run lint`, `npm run build`,
`npm run bundle:check`) and the dedicated `e2e` job (Playwright Chromium,
axe + responsive). `web/package.json`/lockfile changes also select
`audit-web`; image changes select the path-aware `pr-build-web` job in
`.github/workflows/images.yml` (read-only, no GHCR push, Trivy scan). Only a
PR containing `web/` changes runs these; other PRs skip them while `CI Gate`
stays green. Local devcontainer/stack quickstart and troubleshooting live in
[`../docs/DEVELOPMENT.md`](../docs/DEVELOPMENT.md).

## End-to-end tests (Playwright)

The suite lives in `e2e/` and is configured by `playwright.config.ts`. It
requires a Rust toolchain (the first run builds `vault730-server` in debug
mode) and Playwright Chromium (`npx playwright install chromium`, or
`npx playwright install --with-deps chromium` on CI/Linux).

`npm run e2e` starts two disposable local web servers and stops them after the
run:

1. `e2e/start-api.sh` builds with `cargo build -p server --features test-helpers`
   and launches `target/debug/vault730-server` with an in-memory world store
   (`DATABASE_URL` unset by an explicit `env -i` allowlist, so ambient
   dev/compose variables cannot leak in), fixed `WORLD_SEED=730`, and
   `TEST_HELPERS=1` on `127.0.0.1:8080`. The `/api/test/*` helper routes are
   **non-production only**; they are compiled only with `--features
   test-helpers`, absent unless `TEST_HELPERS=1` and must never be enabled on
   a shared/public deployment.
2. Vite dev server on `127.0.0.1:5173`, proxying `/api` and `/images` to the
   API.

Optional override env vars (kept consistent across the config, launcher,
helper fixture and Vite proxy): `E2E_API_PORT` / `E2E_API_URL`,
`E2E_WEB_URL`, `E2E_OPERATOR_KEY`, `E2E_SESSION_SECRET`. Defaults are local
loopback ports and disposable keys.

Because the world is a single active-session server, specs run serially
(`workers: 1`). Each test creates deterministic trader profiles through the
API, seeds funds/items/progression through the test helpers, and retires the
profiles in teardown so the fresh seed stays bounded. Test artifacts
(`playwright-report/`, `test-results/`) are gitignored; open the HTML report
with `npx playwright show-report`.

Trade+ adds `pages/booms/StickerBoomPage.tsx` (`/sticker-boom`, linked from
secondary navigation, ticker boom chip and Newsroom), `TradeUpSuggestions`,
`TradeBulkBar`, `TradeInspectModal` and open/closed registry icons. Primary
navigation uses `Trade` (`/trade`); the legacy secondary desks stay at
`/exchange` and are linked as `Exchange desks` in secondary navigation and the
command palette. Spec groups cover: profiles/onboarding/409 switch; Trade page
(`/trade`, 1:1 CS.MONEY trade UI, filters/sorts/saved filters/offer flow,
suggestions/inspect/bulk/lock/favorites), `/sticker-boom` boom hub;
Market search/filter,
limit buy/sell/cancel, ladder, iceberg and basket; VAULT730 cart conflict
revalidation + checkout, partial buyback, lockers, Container Bay, Trade-Up
and sticker craft; Exchange Trade Desk offer + Wanted fulfillment; Quiet Desk
locked/unlocked and private deal; Lot House bundle creation/purchase; quest
claim/choice and path declaration/switch; Armory pass + redeem; Predictions;
Credit borrow/repay; Office save; Newsroom/Tape/Gazette; world speed,
fast-forward Offline Report details; operator code generation → redeem; plus
axe WCAG 2 A/AA scans of key routes, dialog scroll-lock/focus/keyboard/mobile
nav checks, and horizontal-overflow checks at 360–1680 px. CI runs the same
suite in its path-aware `e2e` CI job (selected for `web`/`e2e` changes; see
`.github/workflows/ci.yml` and [`../docs/TESTING.md`](../docs/TESTING.md)).

## Architecture

- `src/api/` — typed same-origin fetch wrapper (`client.ts`, normalizes the
  `{error:{code,message}}` envelope into `ApiError`), endpoint functions
  (`endpoints.ts`), TanStack Query key factory (`queryKeys.ts`) and
  hand-maintained contracts (`types.ts`) mirroring `docs/API.md`.
- `src/hooks/` — query/mutation hooks, heartbeat, debounce, world clock
  interpolation and SSE connection state.
- `src/components/ui/` — design-system primitives: Button/ButtonLink
  (including the semantic `active` toggle tone), InstantSellButton, IconButton
  (xs/sm/md + round/control shapes), Card/Panel (compact + `feature` intro
  header variants), ItemRow (shared compact Exchange/Quiet/Inventory picker
  row), ItemFrame (shared rarity-tinted media frame with overlay slot),
  Badge/StatusBadge/DecisionBadge/RarityPill, Tabs/PageTabs/
  SegmentedControl/PageNav, SectionHeading, Pagination, ViewToggle,
  CatalogToolbar, filters (`Filters.tsx`: FilterSection/FilterField/
  FilterControls/FacetCheckbox/FilterChips/FilterDrawer/FilterSidebar), Table
  (with wrapper/compact overrides), Modal, Drawer, Tooltip,
  QuantityStepper/QuantityModal, ToastProvider,
  Skeleton/SkeletonGrid/SkeletonRows/SkeletonCard (default + skin geometry),
  Empty/Error/PageLoading/InlineEmpty states, SearchInput, Countdown, Select,
  ProgressBar, Sparkline, CandleChart, ItemImage, RarityBar, USD/Change
  helpers, ConfirmDialog. Modal/Drawer share a focus trap + Escape hook
  (`useDialog`).
- `src/components/layout/` — `PageShell` owns the three approved page widths
  (`wide` 1720 for Market/Vault/Trade/Exchange/Inventory/Trade-Up and secondary
  trading/library screens, `reading` 1320 for Credit/Predictions detail/Office/
  Operator, `public` 1200 for public office pages), responsive gutters and
  vertical rhythm; `PageHeader`/`StorefrontPageHeader` provide the compact page
  header with optional `hero` surface and supporting children for hero stats
  (Market and Vault use `StorefrontPageHeader`); the shared sticky offset is
  the CSS variable `--shell-sticky-top`. Also hosts the SSE
  `LiveEventsProvider` (`/api/events` with reconnect + throttled invalidation
  and `/api/world/status` polling fallback), `AppShell`, shell chrome,
  `TopBar`, `CategoryRail`, `TickerStrip`, command palette, notifications
  drawer, redeem-code modal, basket drawer, onboarding, catch-up overlay and
  offline report modal.
- `src/components/market/` — catalog cards/list rows (shared SkinCard), pulse
  strip, shared dense filters/saved views, order book, chart panel, trades,
  My orders drawer and the mode-split order ticket (`ticket/LimitTicket`,
  `MarketTicket`, `LadderTicket`, `IcebergTicket`, pure validators and shared
  preview rendering).
- `src/components/vault/` — VAULT730 storefront cards/list rows, compact
  flash deals/intake/campaign shelf, item detail price history and instance list, global cart drawer
  with revalidated checkout conflict modal, buy-now modal and shared
  sell-to-VAULT730 flow (intake/quota/alternatives).
- `src/components/inventory/` — inventory tiles/bundles, locker sidebar and
  editor, auto-file rules panel with dry-run preview, move locker modal,
  instance detail drawer (Overview/Pedigree/Actions), sticker craft modal,
  curator certification modal and bulk-market links.
- `src/components/containers/` — Container Bay tiles, odds/EV preview modal and
  sortable/filterable results modal with HIT styling and bulk actions.
- `src/components/tradeup/` — 10/5-slot contract builder grids, server preview
  summary (collection shares, outcomes, EV, normalized float) and reveal modal.
- `src/pages/` — profile picker + create/switch flows (`profiles/`), Market
  catalog (`market/MarketPage.tsx`), item detail (`market/MarketDetailPage.tsx`),
  VAULT730 storefront (`vault/VaultPage.tsx`, `vault/VaultDetailPage.tsx`),
  Inventory (`inventory/InventoryPage.tsx`), Container Bay
  (`inventory/ContainerBayPage.tsx`), Trade-Up (`tradeup/TradeUpPage.tsx`) and
  lazy-loaded route pages for Trade (`pages/trade/TradePage.tsx`, CS.MONEY 1:1
  workspace with `components/trade/*`), Exchange/Wanted/Quiet/Lot House,
  Quests/Paths/Journal, Network, Armory, Predictions, Credit, Office,
  Newsroom/Tape/Gazette,
  Portfolio/League/Rivals/Analyst, Screener, Replay and Operator. Route-level
  code splitting is configured in `src/routes.tsx` with `RouteSkeleton`
  fallbacks; charts expose `role="img"` text summaries and dialogs share
  focus-trap/scroll-lock/Escape behaviour via `useDialog`.
- `src/lib/` — formatting (`format.ts`), URL filter serialization (`filters.ts`,
  `vaultFilters.ts`, `inventoryFilters.ts`, `tradeFilters.ts`), Trade helpers
  (`trade.ts`: card adapters, variant line, lock countdown, top-ups), static catalog facet labels
  (`catalogFacets.ts`), safe storage wrappers, basket helpers, VAULT730 cart /
  sell / intake helpers, container and trade-up eligibility helpers, auto-file
  rule form conversions and inventory tile/move payload builders.

## Conventions

- All fetches use the `/api` base path through `src/api/client.ts`; components
  never call `fetch` directly. The browser only formats server-computed
  values — no client-side prices, odds, balances or outcomes.
- Money arrives as integer USD cents and renders through `formatUsd`
  (`$1,234.56`); percentages are basis points; floats are micro-units; world
  timestamps are milliseconds of game time.
- Mutations preview through their backend preview endpoints and refresh
  through SSE `revision`/tick events plus targeted query invalidation. Double
  submits are blocked with pending state.
- Design tokens live in `src/index.css` `@theme` (CS.MONEY-style storefront):
  deep canvas `#100F14`, page `#1C1A24`, panels `#282633`, raised
  `#312F3D/#403D4D`, purple `#806CF5` / lavender `#CCD2FF` / `#B7A7FF`,
  mint `#26FF85`, profit/loss/warn/info colors, rarity colors supplied by
  catalog/API, radius scale `card 9 / panel 14 / control 8 / inner 6 /
  chip 5`, and a type scale (`text-micro` 11px, `text-label`, `text-body` 12px,
  `text-body-lg` 13px, `text-price` 16px) with no functional text below 10px.
  Semantic surfaces (`menu`, `overlay`, `on-accent`, `on-mint`, hero gradient
  utilities) replace raw hex utilities; `--shell-header-height` /
  `--shell-sticky-top` drive sticky offsets. Fonts: Inter throughout (tabular
  numerals for prices/floats/percentages) via `@fontsource-variable/inter`.
- Design-system guards (`src/lib/designSystemGuards.test.ts`) fail new
  sub-10px text, raw hex utility classes or literal inline-style hex colors,
  arbitrary radii, page-root max-widths, legacy Badge tone aliases in literal
  or dynamic `tone={…}`/helper-map expressions, hand-rolled `role="tablist"` or
  unlabeled icon-only buttons outside the documented migration allowlists;
  component tests for the shared primitives live in
  `src/components/ui/primitives.test.tsx`,
  `src/components/ui/ItemRow.test.tsx` and
  `src/components/skins/CardParts.test.tsx`.
- Responsive shell: the top-bar command-palette search entry is visible at all
  breakpoints (icon-only below `2xl`, expanded with label/shortcut at `2xl`),
  Market/Vault balance pills collapse below `md` into the mobile navigation
  drawer and profile menu, and Trade keeps a compact collapsible offer bar with
  always-visible decision/error status on `<lg`.
- Shared storefront UI: `components/storefront/` holds the campaign hero
  carousel and horizontal deal rows used by the public landing and VAULT730
  storefront; `MarketHero` was replaced by the compact `StorefrontPageHeader`
  (also used by the Vault catalog). Market/VAULT730 show catalog + filter rail
  first, with promo/status/deal shelves below the catalog and the carousel
  compact on Vault. The shell header exposes the mint `InstantSellButton` flow
  (shared sell-to-VAULT730 modal). `/trade` uses the shared `PageShell`/
  `PageHeader`, `FilterSection`/`FacetCheckboxGroup`/`FilterChips`/`FilterDrawer`
  primitives and keeps its dense three-column workspace with a collapsible
  mobile offer bar (`TradeOfferBar`); Exchange/Quiet/Lots use `PageShell`,
  compact `PageHeader`, shared `Panel` intro headers and `ItemRow` pickers.
  Inventory/Container Bay/Trade-Up/Auto-Buy use compact `PageHeader`,
  `CatalogToolbar`/`ViewToggle`, shared `Select`/`FilterDrawer`/fields, `ItemFrame`
  card media and shared skeletons; secondary pages (Armory, Collections,
  Hall of Fame, Newsroom, Journal, Network, Quests, Predictions, Portfolio,
  Credit, Office, Operator, Screener, Replay, Sticker Boom) use `PageShell`
  widths, `PageHeader` (or the `hero-surface` token), shared `Table`/tabs/
  pagination and token colors. Only the profile picker/landing intrinsic
  widths, the OfficeScene decorative art hex palette and SkinCard's documented
  `rounded-[9px]` contract remain in the design-system guard allowlists.
- Campaign/deals wiring: `/api/vault/campaigns` drives the hero carousel and
  `/api/vault/deals` drives the storefront rows; `/vault?campaign=...&promo_only=true`
  CTA links translate to `only_sale=true` plus campaign filter metadata.
  `/api/market/facets` provides filter vocabulary (static fallback only on
  error/empty), `/api/market/movers` drives the ticker with a top-volume
  fallback, and notification read state persists through
  `POST /api/me/notifications/read` (localStorage only as offline fallback).
- Task 14 UI gaps adapted without backend changes (documented in the Task 14
  report): container odds/results carry SKU/base ids rather than display names
  or images (the UI humanizes ids and enriches from owned inventory after
  refetch), inventory entries expose certificate but not the `featured` flag or
  per-item realized P&L (shown in Pedigree/drawer explanations), and the
  buyback preview does not include the tier multiplier (loaded from the SKU
  quote when the sell modal is opened outside the detail page).
