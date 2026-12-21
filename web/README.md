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
| `npm run lint`      | oxlint                                                                |

## Architecture

- `src/api/` — typed same-origin fetch wrapper (`client.ts`, normalizes the
  `{error:{code,message}}` envelope into `ApiError`), endpoint functions
  (`endpoints.ts`), TanStack Query key factory (`queryKeys.ts`) and
  hand-maintained contracts (`types.ts`) mirroring `docs/API.md`.
- `src/hooks/` — query/mutation hooks, heartbeat, debounce, world clock
  interpolation and SSE connection state.
- `src/components/ui/` — design-system primitives: Button, IconButton,
  Card/Panel, Badge/RarityPill, Tabs, Table, Modal, Drawer, Tooltip,
  QuantityStepper/QuantityModal, ToastProvider, Skeleton, Empty/Error states,
  SearchInput, Countdown, Select, ProgressBar, Sparkline, CandleChart,
  ItemImage, RarityBar, USD/Change helpers, ConfirmDialog. Modal/Drawer share
  a focus trap + Escape hook (`useDialog`).
- `src/components/layout/` — `LiveEventsProvider` (SSE `/api/events` with
  reconnect + throttled invalidation and `/api/world/status` polling fallback),
  `AppShell`, `TopBar`, `CategoryRail`, `TickerStrip`, command palette,
  notifications drawer, redeem-code modal, basket drawer, onboarding,
  catch-up overlay and offline report modal.
- `src/components/market/` — catalog cards/list rows, hero carousel, pulse
  strip, filters/saved views, order book, chart panel, trades, My orders
  drawer and the mode-split order ticket (`ticket/LimitTicket`,
  `MarketTicket`, `LadderTicket`, `IcebergTicket`, pure validators and shared
  preview rendering).
- `src/pages/` — profile picker + create/switch flows (`profiles/`), Market
  catalog (`market/MarketPage.tsx`), item detail (`market/MarketDetailPage.tsx`)
  and branded placeholder pages for later build waves.
- `src/lib/` — formatting (`format.ts`), URL filter serialization
  (`filters.ts`), static catalog facet labels (`catalogFacets.ts`), safe
  storage wrappers and basket helpers.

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
- Design tokens live in `src/index.css` `@theme` (§13.1/13.2): dark surfaces
  `#0B0E12/#12171F/#1A212C`, text/muted, gold `#F5C451` = VAULT730, cyan
  `#39D0C3` = Market, profit/loss/warn/info colors, rarity colors supplied by
  catalog/API, 12–16 px radii. Fonts: Space Grotesk (display), Inter (body),
  JetBrains Mono (tabular numbers) via `@fontsource-variable` packages with
  fallbacks.
- Known backend gaps adapted in the UI (documented in the Task 13 report):
  the catalog exposes no facets endpoint (static facet labels mirror the
  committed launch catalog; unknown ids still render humanized), there is no
  notification mark-read route (read state is local per profile), and "top
  movers" are selected for display from the top-volume catalog page; no game
  logic is computed client-side.
