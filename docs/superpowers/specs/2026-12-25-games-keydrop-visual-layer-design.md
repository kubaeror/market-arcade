# Games Arcade KeyDrop-Inspired Visual Layer — Design

Date: 2026-12-25
Status: Proposed (awaiting user approval)
Scope: visual layer only for the game cases browser, case detail/opening, Case
Battle and Upgrader surfaces. No API, engine, economy, odds, routing, copy or
gameplay behavior changes.

## 1. Intent

The three game surfaces currently share the app's CS.MONEY-inspired plum and
lavender storefront look: compact charcoal panels, modest borders and subdued
accents. The user wants them to feel closer to KeyDrop: a louder, brighter
arcade-casino identity with deep indigo/near-black backgrounds, electric
cyan/blue/violet highlights, warm amber/orange calls to action, glowing card
frames, bolder type hierarchy and snappier presentation-only motion, while the
rest of VAULT730 stays on its current storefront theme.

This is a visual layer only. All existing flows, server-authoritative odds,
prices, EV/RTP, wallet gates, idempotency, reveal timing, reduced-motion and
instant-resolve semantics stay intact.

## 2. Goals

- Add a scoped `games-theme` visual layer in `web/src/index.css`: new
  game-prefixed design tokens/utilities plus a scoped wrapper class. Do not
  modify existing global theme tokens or other pages.
- Restyle the requested surfaces with a coherent KeyDrop-inspired look:
  - game cases browser (`GamesCasesPage`, spotlight, cards, filters, states);
  - game case detail/opening (`GameCaseDetailPage`, open panel, odds/EV,
    outcome reveal, replay/result actions);
  - Case Battle (`GamesBattlesPage`, case picker, mode/table selector, quote
    ticket, seat reveal, winner summary);
  - Upgrader (`GamesUpgraderPage`, item picker, ladder builder, target picker,
    preview console, result panel).
- Introduce shared presentation-only game primitives/classes where they reduce
  duplication (panel, glow card, CTA, chip, chance gauge, reel stage).
- Keep all existing `data-testid`, `data-*`, `aria-*`, labels, copy, keyboard
  behavior and test expectations that are not purely presentational.
- Keep motion CSS-only and reduced-motion/instant-resolve safe; no new runtime
  dependencies; stay within the existing bundle budget.
- Maintain WCAG AA text contrast, visible focus rings, 10px minimum functional
  text and color-independent state cues.

## 3. Non-goals

- No backend/API/schema changes, no new endpoints, no changes to game case
  generation, odds, EV/RTP, battle quote/execute or upgrader preview/execute.
- No new game modes, battle lobbies, live feed features, payment/crypto UI or
  copy rewrites; existing explanatory/legal copy stays.
- No global palette/theme migration (Approach B rejected); no changes to Market,
  Vault, Trade, Inventory, Profile or other pages.
- No new fonts, icon libraries, animation libraries or images; use existing
  Inter, `lucide-react` icons, catalog images and CSS.
- No changes to existing reveal timers/chunking or `instant_resolve` /
  `prefers-reduced-motion` behavior.
- No fabricated reel items or fake odds; any opening-reel presentation uses only
  actual outcomes already returned by the server.

## 4. Approaches considered

- **A. Scoped Games theme (chosen):** add game-specific tokens/utilities and
  apply them only to the requested game surfaces; keep existing components and
  APIs, restyle DOM/classes and add presentation-only primitives. Contained
  blast radius, preserves the rest of the storefront, keeps tests/a11y intact.
- **B. Global theme refresh:** change `@theme` tokens app-wide to the KeyDrop
  palette. More uniform but touches every page and visual/test expectation
  outside the request; rejected.
- **C. Minimal accent pass:** only recolor cards/headers and add glow. Cheapest
  but too shallow for the KeyDrop arcade feel; rejected.

## 5. Visual system

### 5.1 Tokens and utilities (scoped)

Add `@theme` tokens prefixed `game-` in `web/src/index.css` (existing `--color-*`
tokens untouched), for example:

- Surfaces: `--color-game-bg: #070614`, `--color-game-panel: #110f27`,
  `--color-game-panel-2: #191638`, `--color-game-panel-3: #221d4a`.
- Lines/glow: `--color-game-line: rgb(126 220 255 / 0.16)`,
  `--color-game-line-strong: rgb(126 220 255 / 0.34)`,
  `--color-game-glow-cyan: rgb(53 231 255 / 0.35)`,
  `--color-game-glow-violet: rgb(139 92 255 / 0.38)`.
- Accents: `--color-game-cyan: #35e7ff`, `--color-game-blue: #3b82ff`,
  `--color-game-violet: #8b5cff`, `--color-game-magenta: #ff4fd8`,
  `--color-game-amber: #ffb020`, `--color-game-orange: #ff6a1a`,
  `--color-game-gold: #ffd166`, `--color-game-win: #2dff9a`,
  `--color-game-loss: #ff5c7a`.

Add scoped utility classes (e.g. under `@layer utilities`):

- `.games-theme` wrapper: game canvas/background accents, game text tokens and
  custom properties (`--games-accent` set per case/page from existing
  `card.theme.accent`), `color-scheme: dark`.
- `.games-panel`: glassy indigo panel with subtle cyan/violet border and inner
  highlight; `.games-panel-glow`: stronger gradient edge.
- `.games-hero`: radial cyan/violet/amber aura + faint grid/noise overlay.
- `.games-card`: elevated card with hover lift/border glow and accent sheen;
  `.games-card-accent` uses `--games-accent` for the radial glow/border.
- `.games-cta`: warm amber→orange gradient button surface with dark text and
  glow; `.games-cta-cool`: cyan→violet gradient variant for secondary primary
  actions.
- `.games-chip`: compact pill/chip with glass background; active state uses
  cyan/violet border + glow.
- `.games-gauge`: conic/linear chance gauge styles (SVG/CSS driven by existing
  `chance_bps`), `.games-reel-track`/`.games-reel-card` presentation-only reel
  motion.
- `.games-title`: bold display title with white→cyan→violet gradient text.
- Motion keyframes: soft glow pulse, card sheen, reel settle, gauge fill,
  winner pulse; all CSS-only and disabled by the existing reduced-motion rule
  plus explicit `motion-reduce:animate-none` where needed.

Typography keeps Inter/`font-display`: heavier weights, tighter display
tracking, uppercase wide-tracked micro-labels, larger price/chance numerals
using `.num` tabular numbers.

### 5.2 Scope application

Apply `className="games-theme ..."` to the root `PageShell` (or an equivalent
wrapper) on:

- `web/src/pages/games/GamesCasesPage.tsx`
- `web/src/pages/games/GameCaseDetailPage.tsx`
- `web/src/pages/games/GamesBattlesPage.tsx`
- `web/src/pages/games/GamesUpgraderPage.tsx`

Shared game components inherit the wrapper when rendered inside these pages;
reusable components rendered elsewhere (e.g. hub/feed) are not restyled unless
explicitly opted in. `PageShell` already accepts `className`, so no layout
primitive change is required.

## 6. Surface designs

### 6.1 Game cases browser

- Header becomes a KeyDrop-style arcade hero: gradient eyebrow (`VAULT730
  ARCADE`), large `.games-title` heading, concise existing subtitle, back link
  as ghost pill; subtle animated glow only on decorative layer.
- `GameCaseSpotlight`: wide hero banner with glowing accent stage, case art
  (catalog image when available, otherwise existing icon treatment), `CASE OF
  THE DAY` badge, title/description, stat tiles (Price, Reference EV, Live EV,
  RTP) and a gradient CTA linking to the case detail. Preserve all existing
  values/testids (`case-of-day`, `data-case-id`).
- `GameCaseCard`: glass panel with accent radial glow behind art, accent border
  glow on hover/focus-within, larger art stage with hover scale, season badge,
  rarity/family/pool/top-chance/event chips styled as game chips, price and
  EV/RTP stats, availability/lock badge, favorite star control with glow.
  Preserve `data-testid="game-case-card"`, `data-*` attributes, link and list
  layout (`layout="list"` restyled horizontally).
- `GameCaseFilters`: compact glass toolbar; filter controls/inputs get
  game-surface styling, active chips cyan/violet glow, view toggle segmented
  pill; preserve labels/testids/URL behavior.
- Loading skeleton, empty and error states use `games-panel` styling; copy and
  actions unchanged.

### 6.2 Case detail and opening

- Detail hero (`game-case-detail-card`): accent aura hero with case art/icon,
  large title, favorite button, price/availability/season chips and case
  description; keeps existing data attributes/testids.
- `GameCaseOpenPanel`: console-style panel with prominent quantity stepper,
  Price per open / Total cost / Vault balance tiles, game-styled warnings and a
  big `.games-cta` button (`Open case · $X`); preserve all labels, disabled
  reasons, testids and error/retry behavior.
- `GameCaseOddsTable` / `GameEvCalculator`: game panels with cyan/violet table
  headers, rarity accents and readable numeric alignment; content/values
  unchanged.
- Opening result stage: restyle `GameOutcomeGrid` cards with glass cards,
  glow border, accent icon tile, bold value and roll chip. Add a
  presentation-only opening stage around results for the existing
  `outcomes`/`revealedCount`/`instantResolve` state: a horizontal
  `games-reel-track` of actual outcome cards (reusing existing outcome data and
  lookup; no fabricated entries) that slides/settles via CSS, plus the existing
  grid below for full detail. When instant-resolve or reduced motion is active,
  render the final state immediately with no slide. Existing reveal chunking,
  timers, `game-outcome`/`game-outcome-grid` testids and result actions remain
  authoritative; the stage is decorative (`aria-hidden` on duplicate reel
  cards, or mark stage as presentation-only so screen readers use the existing
  grid).
- `GameReplayPanel`, `GameResultActions`, `GamePreferencesPanel` and quick
  repeat controls receive consistent game-panel/chip/button styling; all
  actions, labels and testids unchanged.

### 6.3 Case Battle

- Arena hero header: crossed-swords icon in glowing badge, `.games-title`
  heading, existing explanatory copy, History & replay pill button; decorative
  arena glow/grid.
- `BattleCasePicker`: selected sequence panel becomes a horizontal battle
  lineup with numbered slots, accent case thumbnails/names, reorder/remove
  controls and fee total; case options/cards get game-card glow, accent
  frames, compact chips and `.games-cta-cool`/secondary add buttons. Preserve
  `battle-case-picker`, `battle-case-sequence-panel`, `battle-sequence-item`,
  `battle-case-option` testids and ordering behavior.
- `BattleModeSelector`: Highest/Underdog become large selectable arena cards
  with icon, rule label and active cyan/violet glow; 1v1/3-way/4-way opponents
  become seat cards with active state; rules copy stays in a glass info panel.
  Preserve roles, `aria-pressed`, testids and behavior.
- Battle quote panel (`battle-quote-panel`): ticket-style sticky console with
  mode badge, large entry fee, case fee rows with accent thumbnails, bot roster
  rows with seat/name/badges, error list, and a prominent gradient Execute
  battle button; empty/loading/error states styled. Keep all existing values,
  labels, testids and retry/idempotency behavior.
- `BattleSeatReveal`: arena board with round sections and seat cells; pending
  cells show a subtle reel/shimmer placeholder, revealed cells use glowing
  outcome cards, winner seat gets gold/cyan border + trophy/crown accent, and
  the winner summary becomes a celebratory banner with seat totals. Preserve
  staged reveal timing (`REVEAL_CHUNK_MS`), Skip reveal, instant/reduced-motion
  behavior, `battle-seat-reveal`/`battle-reveal-*`/`battle-winner-summary`/
  `battle-seat-total` testids and text.
- Result actions below the battle use the same styled `GameOutcomeGrid` /
  `GameResultActions`.

### 6.4 Upgrader

- Hero header with `.games-title`, existing copy, History pill button;
  console-style two-column layout (stake/ladder/targets left, preview/result
  right) with subtle glow separators.
- `UpgraderItemPicker`: selected stake tray with count badge (`X / 20 units`),
  selected chips/removal, inventory cards with glass frames, value and lock
  states, selected cyan/violet glow; preserve disabled reasons, labels and
  testids.
- `UpgraderLadderBuilder`: numbered neon step rail/nodes, active step glow,
  per-step chance/EV line, add/remove controls and copy; preserve behavior,
  `upgrader-ladder-*` testids and copy text.
- `UpgraderTargetPicker`: search/filter panel in game style; preset multiplier
  pills (`×1.5`, `×2`, `×5`, `×10`, `50/50`) as glowing game chips; target rows
  with value/advisory chance/selected/favorite states; preserve all
  labels/testids/pagination/favorites.
- `UpgraderPreviewPanel`: centerpiece "upgrade console": large chance
  percentage and `games-gauge` (SVG arc or conic ring using `chance_bps`),
  stake→target value tiles with arrow/glow, raw vs capped chance, capped/floor
  badges, cumulative success/EV tiles, step list, and `.games-cta` Execute
  button. Preserve all text, values, testids, disabled reasons and
  loading/error behavior.
- Result panel (`upgrader-result`): win/lose glow aura, large status heading,
  stat tiles, delivered outcome card/actions, replay/new-upgrade buttons; keep
  existing testids/copy and animation gating (`animateResult`, reduced motion,
  instant resolve).

## 7. Accessibility and motion

- Text contrast on game surfaces meets WCAG AA (test dark text on amber CTA and
  light text on indigo panels); never rely on color alone for active/winner/
  locked states (keep badges/labels/aria).
- Preserve keyboard order, focus-visible outlines, `aria-pressed`, `aria-busy`,
  roles and live regions; decorative overlays are `aria-hidden` and
  `pointer-events-none`.
- No flashing/rapid auto-rotation; glow/sheen animations are subtle, finite or
  slow, and disabled under `prefers-reduced-motion`; existing reduced-motion
  and `instant_resolve` paths render final states immediately.
- Opening reel (if present) is decorative and duplicates actual outcome data;
  screen readers/tests continue to use the existing outcome grid/testids.
- Responsive: layouts remain usable at mobile/tablet widths; existing grids,
  drawers and overflow behavior stay; no horizontal page overflow.

## 8. Testing and verification

- Web checks: `npm --prefix web run typecheck`, `npm --prefix web run lint`,
  `npm --prefix web test -- --run`, `npm --prefix web run build`,
  `npm --prefix web run bundle:check`.
- Update any tests that assert changed presentational classes/structure; keep
  all behavioral assertions, testids, copy assertions and a11y roles intact.
- Add tests that:
  - the four game pages render the `games-theme` scope class and existing
    testids remain;
  - key visual primitives (hero/panel/card/CTA/gauge/reel) render in the
    expected states (active/locked/winner/lose, capped/floor);
  - opening reel is presentation-only, uses only actual outcomes, is hidden
    from accessibility tree, and does not change reveal counts/timers/actions;
  - reduced-motion/instant-resolve paths render without animation classes;
  - no global token changes leak to non-game pages (existing tests + smoke
    check).
- Run targeted existing Playwright E2E specs if affected (`games` related
  specs) or at least the web test suite; report any unrun checks.

## 9. Risks

- Large visual diff across shared game components can break brittle class/text
  assertions; update deliberately without weakening behavior tests.
- Contrast on gradient/glow surfaces and disabled states needs checking,
  especially amber CTA text and muted labels.
- Scope leakage via shared components (e.g. `GameCaseCard` on hub) could change
  other pages unintentionally; keep `games-theme` wrapper scoping explicit and
  verify hub/other pages unchanged.
- Presentation-only reel/animation must not delay actions, alter reveal
  timing/tests, or violate reduced motion; keep it CSS-driven and optional.
- Bundle budget: use CSS-only effects and existing assets; no new dependencies.
