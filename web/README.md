# VAULT730 web

React 19 + TypeScript (strict) + Vite + Tailwind CSS v4 frontend. Server state
will use TanStack Query and routing React Router (later tasks); this skeleton
has a branded placeholder built on the design tokens.

## Scripts

| Script        | What it does                                          |
| ------------- | ----------------------------------------------------- |
| `npm run dev` | Vite dev server on :5173; `/api`, `/images` proxied to `localhost:8080` |
| `npm run build` | Typecheck + production bundle to `dist/`            |
| `npm run preview` | Serve the production bundle                       |
| `npm run typecheck` | `tsc -b` (strict)                                |
| `npm test -- --run` | Vitest (+ Testing Library), one-shot             |
| `npm run lint` | oxlint                                                  |

## Conventions

- The API base path is `/api` everywhere; fetch relative, never absolute —
  Caddy and the dev proxy make it same-origin.
- Money arrives from the API as integer USD cents and is only ever rendered
  through `src/lib/format.ts` (`formatUsd`). The browser never computes
  prices, odds or balances.
- Design tokens (colors, fonts, radii) live in `src/index.css` `@theme`
  (§13.1): dark surfaces, gold = VAULT730, cyan = Market, JetBrains Mono for
  numbers, Space Grotesk for display type.
- Hand-maintained API response types will live in `src/api/types.ts` (added
  with the first real endpoints) and must match `docs/API.md`.
