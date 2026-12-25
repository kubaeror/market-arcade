# Inventory Stacking, Vault Bulk Quantity, Prints/Ticker/Trade, Sticker Stock/Buyback & Non-tradable Policy — Design

Date: 2026-12-25
Status: Approved (2026-12-25) — includes user amendments: souvenir-only stickers completely untradable, larger sticker stock, stronger buyback impact for all tradable items.
Scope: follow-ups discovered during production verification:

1. Stack identical stackable drops and consolidate already-broken inventory lots.
2. Add an on-card quantity slider to VAULT730 storefront stackable items.
3. Allow bulk purchase of skins without a unique float (catalog SKUs with no
   authored float bounds, e.g. vanilla knives).
4. Show `BUY`/`SELL` side and `PROMO` tags on public print surfaces.
5. Fix the header Tape ticker: real item names and auto-cycling prints.
6. Trade workspace layout: both item grids nearly half the screen, centered
   offer summary/price info and Trade button.
7. Trade stack quantity bug: the UI stepper displayed the full stack
   quantity even when selection stored qty 1, and clicking a stack selected
   qty 1. The player gave "the whole stack" as shown, but the offer payload
   contained qty 1 per stack. The engine correctly removed the 14 given unique
   skins and decremented each given sticker stack by 1; the remaining copies
   were other stack lots from 200 opened containers. Fix selection/display and
   default whole-stack selection in Trade and Shop trade.
8. Container PriceBook mapping bug: `build_container_base` passed
   `market_hash_name: None`, so all 486 container SKUs (including Cobblestone
   Souvenir Packages) never mapped to `data/pricebook.json` live medians and
   fell back to the $30-capped heuristic. PriceBook has realistic live medians
   (e.g. ESL One Katowice 2015 Cobblestone $968.38; DreamHack 2014 Cobblestone
   $10,232.86). Fix importer mapping, committed catalog data and boot re-apply
   so container prices resolve from PriceBook.
9. Float Museum ranking/display: it ranked by variant-range percentile (so a
   0.060009 Butterfly Ultraviolet at its 0.0600 variant minimum outranked a
   0.000043 Gamma Doppler), rounded floats to 4 decimals (0.060009 → 0.0600,
   0.000043 → 0.0000) and labeled range-percentile thresholds as global
   "Top 0.01% float". Change the board to rank globally by raw `float_micro`
   ascending, show precise floats and clarify range-percentile labels.
10. Non-tradable collectibles (all): every item in the `collectibles`
    category (`type=collectible`: coins, passes, stars, souvenir tokens,
    medals, trophies, badges; 604 base items) is still tradable and appears in
    Vault retail/promos. Make all collectibles non-tradable and hidden from
    Vault retail/promos/trading; keys remain non-tradable but
    retail-purchasable and pins remain tradable. Update copy/docs/tests (604
    collectibles + 39 keys = 643 non-tradable base items/SKUs).
11. Sticker stock: sticker virtual stock comes from PriceBook listing tiers
    `[1,4,8,16,36,80]` (plus `10..60` fallback), leaving most stickers at 1–16
    units and popular ones capped at 80 (production: 143,319 sticker units).
    Raise sticker stock substantially (target ~10M units, per-SKU 200–6,400)
    with sticker-aware category caps so buybacks remain accepted.
12. Buyback price impact: make Vault buyback (`skup`) visibly move prices for
    all tradable items (stackable and unique instances, all buyback paths):
    stronger buyback tape-print impact plus explicit decaying buyback
    sell-pressure in the Vault pricing/demand model.
13. Souvenir-only stickers: 924 stickers were never sold in capsules and exist
    only as factory-applied stickers on Souvenir package weapons (no-crate
    tournament team/autograph/event stickers from 2013–2019). They are in the
    catalog and still sold in Vault/Market (237 with live PriceBook entries,
    687 with heuristic prices/fallback stock) although the game has no
    acquisition path for them. Make them completely untradable, same policy as
    collectibles (non-tradable and non-retail-sellable, hidden from Vault
    retail/promos and every player venue), keeping catalog entries for legacy
    owned copies.

## 1. Intent

A player opened 200 containers and saw 200 separate qty-1 stack rows in
Inventory because every container/game drop mints a fresh `ItemStack` and the
engine never merges identical lots. The storefront only exposes the quantity
slider inside the item detail page, while the grid/list cards buy or add one
unit; vanilla knives with no authored float still present random instance
floats and cannot be bought in bulk. Recent public prints from active VAULT730
promos look like arbitrary prices because the UI hides the trade side and the
promo reference; the header ticker additionally falls back to generic SKU
labels and only shows two static prints. The Trade workspace gives the
inventory panel a narrow sidebar while the partner grid takes most of the
width, and the offer summary/Trade button are left-aligned.

The fix makes stacking real in the engine (not only cosmetic), preserves
platform-lock and promo-buyback protections, fixes existing saved inventory
without a world reset, makes floatless skins honestly floatless and
bulk-buyable, and keeps the UI compact, accessible and consistent.

Collectible coins, passes, stars, souvenir tokens, medals, trophies and badges
are still tradable in Vault retail even though the policy already treats some
collectible rewards as non-tradable; the rule should cover the whole
`collectibles` category while pins stay tradable. Sticker supply is too thin
(most SKUs at 1–16 units, top 80) and buyback barely moves sticker prices;
sticker stock should be much deeper while buyback prints and sell pressure
should visibly lower prices. Finally, 924 souvenir-only stickers (never in
capsules, only factory-applied on Souvenir weapons) still appear in Vault and
Market with no legitimate acquisition path and should be hidden from
sale/trading.

## 2. Goals

- One visible stack per compatible owner/SKU lot across Inventory, Container
  Bay, summary counts, sell/move/exchange flows, and container/game results.
- Existing compatible stacks in a loaded snapshot are consolidated
  deterministically and idempotently.
- Bulk opens defer auto-filing so same-batch drops merge before a locker is
  assigned; all auto-file flows pass the resolved locker into minting so a new
  drop merges into the correct locker.
- Stackable VAULT730 grid and list cards expose a quantity slider bounded by
  the same server-computed `maxOrderableQty` (stock + promo cap); it drives
  both Buy now and Add to cart without opening the detail page.
- Floatless unique skins (`!stackable` and both float bounds `None`) have no
  float/pattern premium, deterministic identical offers, and are purchasable
  by quantity through Vault storefront/cart/Buy now and Vault Shop trade
  receive. Inventory still stores them as unique instances (already bundled
  visually by SKU in Inventory).
- Public print tables show the trade side (`BUY`/`SELL`) and a `PROMO` badge
  when the print's `related_ids` contains a promo id (`promo_*`).
- Header TickerStrip resolves real catalog names for tape/promo SKUs and
  auto-cycles through fetched prints (pause on hover/focus; reduced-motion
  safe).
- Trade workspace shows inventory and partner/shop grids side by side at
  roughly half width each on desktop, with filters in a drawer/trigger and a
  centered offer summary + Trade button.
- Trade/Shop stack cards display the actual selected quantity in the stepper
  and select the whole available stack by default; confirmation/preview shows
  exact quantities.
- Container SKUs carry `market_hash_name` and resolve live PriceBook references
  at boot/new world; Cobblestone and other containers stop using the low
  heuristic fallback. PriceBook boot apply recomputes when catalog mappings
  change even if the artifact version/sha is unchanged.
- Float Museum ranks concrete unique instances globally by raw `float_micro`
  ascending (lowest float = rarest), then rarity tier/value/instance id;
  variant-range percentile remains shown as secondary context with precise
  float display and clear "of range" labels.
- All `collectibles`-category base items (604: coins, passes, stars, souvenir
  tokens, medals, trophies, badges; `type=collectible`) are non-tradable and
  hidden from Vault retail/promos/trading (same policy as the existing
  medal/trophy rule); keys remain non-tradable but retail-purchasable, pins
  stay tradable, and existing owned collectibles remain in inventory with
  `tradable: false`.
- Sticker virtual stock is much deeper: sticker SKUs use a sticker-specific
  supply-tier baseline (`[200, 400, 800, 1600, 3200, 6400]` units for tiers
  0..5) and a `200..800` deterministic fallback for unmapped stickers; sticker
  category unit/FVM caps are raised and the sticker house-share guard is
  intentionally relaxed so the category stays below cap and accepts buybacks.
  Existing worlds pick up the new sticker baselines at boot while preserving
  sold units and concrete house stock.
- Buyback materially moves prices for all tradable items (stackable and unique
  instances across every buyback path): `VaultBuyback` prints use a stronger
  venue weight and buyback-specific size reference (so single and bulk
  buybacks move the reference), and each buyback adds decaying sell-pressure
  that lowers the Vault sale price and next buyback quote independently of the
  larger stock tiers.
- The 924 souvenir-only stickers (no-crate tournament stickers from 2013–2019)
  are marked `souvenir_only` and are completely untradable, same policy as
  collectibles: non-tradable and non-retail-sellable; they stay in the catalog
  for snapshot/legacy compatibility but disappear from Vault retail/promos,
  Market, Exchange, Wanted, Quiet, Lots, auto-buy and trading; existing owned
  copies stay in inventory with `tradable: false`.
- No snapshot schema version bump is needed: additive behavior/hydration only
  (new catalog/snapshot/config fields use serde defaults).

## 3. Non-goals

- No change to unique-instance bundling behavior in Inventory
  (`buildInventoryTiles` already collapses identical unique SKUs into a bundle
  tile).
- No merging of lots with different lock metadata, promo flags, collateral
  markers, lockers, source, or origin. Those distinctions carry gameplay and
  buyback-cap meaning and stay separate cards.
- No new trade/checkout endpoints; existing checkout/shop endpoints gain
  additive bulk-line support for floatless unique SKUs.
- No quantity slider on Market order-book pages.
- No retroactive change to cost-basis totals or valuation; merging sums cost
  basis and quantities exactly.
- No external/Steam pricing integration.
- No change to the already-correct Exchange settlement removal logic; only the
  Trade UI selection/quantity display and default stack quantity are fixed.
- No new heuristic pricing tables for containers beyond the PriceBook fix.
- No new acquisition path for souvenir-only stickers (no sticker drops from
  souvenir packages, no scraping refund) and no removal of those entries from
  the catalog; they are hidden from venues and remain only for legacy owned
  copies/snapshot compatibility.
- No change to pins tradability; keys remain non-tradable but
  retail-purchasable.
- No new sticker pricing heuristics for souvenir-only stickers; they simply
  stop being sold.
- No change to the active-promo discount formula; buyback pressure affects
  normal sale/reference/buyback quotes while a promo remains promo-priced.
- No change to sticker crafting or scraping mechanics.

## 4. Stacking design

### 4.1 Merge key and behavior

A new internal stack-mint path accepts the complete lot metadata up front
(`locker_id`, `promo_purchase`, `collateral_id`) instead of callers mutating
those fields after mint. `insert_stack` first looks for an existing stack with
the same:

- `owner_id`, `sku`
- `source` **and** effective `origin_source()` (both must match exactly)
- `unlock_at_ms`, `lock_kind`, `lock_scope` (normalized lock fields)
- `locker_id`
- `promo_purchase`
- `collateral_id`

If found, it adds `qty` and `cost_basis_total_cents` (saturating), keeps the
existing stack id and earliest `acquired_at_ms`, and returns that id. Otherwise
it creates a new `stk_*` row as before. No owner-index update is needed when
merging into an existing row.

Callers that currently mint and then set `promo_purchase` or `collateral_id`
must pass those flags into the mint path so merge compatibility is evaluated at
insert time. Audit all post-mint flag callers: `vault/checkout/execute.rs`,
`exchange/shop_trade/execute.rs`, `credit/operations/mod.rs`,
`credit/operations/collateral.rs`, `inventory/mint.rs::return_stack_lots`,
`inventory/lockers/moves.rs`, and any other `mint_stack*` callers.
`StackLot` must carry `locker_id`, `collateral_id` and acquisition metadata
(serde defaults) through detach/return/take/move/escrow paths, and credit
collateral stack IDs (`Account.collateral_stacks`) must be remapped or kept
stable when consolidation merges rows; use one metadata-bearing mint
constructor so callers cannot post-mutate merge-key fields.

### 4.2 Auto-file ordering

- `auto_file_stack` callers resolve the matching locker **before minting**
  (shared helper preserving the existing `stack_unit_value_cents` lookup) and
  pass `locker_id` into the mint path, so new drops merge directly into an
  existing stack in that locker and return the canonical stack id. Call sites
  to update: `progression/quests/loot.rs`, `progression/armory/redeem.rs`,
  `games/prizes.rs`, `vault/checkout/execute.rs`,
  `exchange/shop_trade/execute.rs`, `items/containers/open.rs`.
- **Locker/merge invariant (must not move pre-existing stacks):** never mint a
  new drop with `locker_id: None` and then call `auto_file_stack` on a merged
  row, because it could merge into an existing unlocked stack and move
  pre-existing units. Resolve the destination locker for each SKU up front
  (including bulk container/game opens) and pass it into the mint path; make
  `auto_file_stack` a no-op when `locker_id` already matches. For bulk opens,
  resolve the locker once per SKU/rule before minting (same-batch drops share
  the resolved locker and merge there); return payloads carry the canonical
  stack id. Add a regression test: existing `locker_id: None` stack + new
  droppable/open batch + auto-file rule must not move the existing row.
- Container/game result payloads carry the canonical stack id (repeated for
  multiple drops of the same SKU is acceptable). Web outcome helpers must
  dedupe: `web/src/lib/outcomes.ts::marketLinksFromOutcomes` by SKU,
  `GameResultActions` batch-sell refs by `(kind, item_id)`, and outcome labels
  show canonical stack quantity; add tests for repeated canonical IDs.

### 4.3 Existing inventory consolidation

Add a deterministic, idempotent engine consolidation pass over all stacks
(owner/SKU/key order, canonical lowest stack id, preserving total qty and cost
basis, keeping earliest `acquired_at_ms`, updating/rebuilding/invalidating the
transient owner index). It runs during snapshot hydration
(`hydrate_loaded_snapshot` / `hydrate_legacy_market`) **after catalog rebuild**,
then `sanitize_non_tradable_state` may return stack lots, then consolidate again
**before venue seeding**, so a restart/deploy fixes existing compatible stacks
(including cleanup-returned lots) without a world reset. It is revision-neutral
(restores persisted `revision`) like other hydration steps, idempotent, and
leaves snapshots with no compatible duplicates unchanged.

### 4.4 Edge cases

- Different lock expiry/scope/kind: separate stacks (e.g., two separate opens
  at different world times with different unlock timestamps, or promo vs
  non-promo purchases). This preserves per-platform locks and the promo
  buyback cap.
- Same-batch 200-container open shares one `lock_until_ms` and merges into one
  stack per SKU.
- Cost basis: merged lot basis is the exact sum; partial stack sales/moves
  continue using existing proportional split helpers.
- Existing tests that intentionally create two lots with different metadata
  stay separate; tests creating identical lots twice should now assert a
  merged stack (update deliberately).

## 5. Vault quantity slider and floatless bulk purchase

### 5.1 Floatless unique SKUs

- Predicate: a catalog SKU is **floatless unique** when `!stackable` and both
  `min_float_micro` and `max_float_micro` are `None` (current catalog: 40
  vanilla knife normal/StatTrak SKUs). Define explicitly
  `bulk_purchasable = meta.stackable || sku_is_floatless_unique(meta)` (also
  expose `sku_is_floatless_unique`); use the same predicate in server DTOs and
  web. Add additive `bulk_purchasable: bool` to `VaultItemSummary` (flattened
  into detail) and `ShopCatalogItem`; tests cover stackable + floatless.
- Virtual offer pool for floatless SKUs produces identical offers:
  `float_micro = 0`, `pattern_seed = 0`, no pattern tier/label, deterministic
  slot ids unchanged. Build `count` identical offers directly (bypass the
  `draw_unique_float_attributes` / `seen_attrs` dedupe loop, which would
  collide on identical `(0, 0)` attributes). `unique_premiums` /
  `unique_premiums_cashout` skip float and pattern premiums for floatless SKUs
  (sticker/provenance rules unchanged), so every offer has the same SKU quote
  sale/buyback price. Audit direct premium callers outside those helpers:
  `crates/server/src/routes/hall_of_fame.rs` display value
  (`float_premium_bps`/`pattern_premium_bps`) and
  `crates/engine/src/games/value.rs` (`intrinsic_instance_value_cents`,
  expected premiums, games catalog) and centralize/exclude floatless there too.
  Add a shared floatless presentation/response rule: `FloatViewFields`
  (`crates/server/src/float_view.rs`) and card/detail/hall/shop views must not
  render false `0.0000` floats, range badges or percentiles for floatless
  instances; expose explicit floatless metadata/suppression consistently across
  Vault/Market/Inventory/Shop/Hall of Fame (Hall of Fame excludes floatless
  candidates or labels them separately), with tests per surface.
- Vault detail for a floatless SKU hides the per-instance picker (gate on
  `bulk_purchasable`, not `detail.stackable`) and shows the same quantity
  control/cart/Buy-now flow as stackables (`VaultDetailHero.tsx`,
  `VaultDetailPage.tsx`, `VaultPage.openQuickBuy(item, qty)` and
  `SimilarVaultItems` callback).
- Checkout:
  - `sku + qty` lines are accepted when `meta.stackable` or floatless unique.
  - Preview for floatless bulk line returns `kind: "bulk"`, unit price from
    `sku_quote` (promo included, no instance premiums), `available =
    vault_purchasable_stock_units_at` bounded by promo remaining, and normal
    promo/conflict fields.
  - Execute selects the first `qty` available house offers deterministically
    (`vault_available_offer_instances_at` order), transfers virtual offers via
    `mint_virtual_purchase_instance` + `vault_sell_virtual_slot` and concrete
    offers via owner transfer + `vault_adjust_stock(-1)`; applies purchase
    locks/basis per unit, auto-files, consumes promo qty, records one public
    print per line with qty, updates stock/MIB/history/progress, and returns
    all new ids in `purchased_instances` (no `purchased_stacks` entry).
  - `CheckoutResult.item_count` and total include bulk quantities; existing
    stack lines remain unchanged.
- Vault Shop trade receive: accept `sku + qty` receive lines for floatless
  unique SKUs with the same deterministic offer selection and per-unit basis.
  Contract: `ShopReceiveLineView.kind = "bulk"` (no `instance_id`), result
  `ShopReceivedLineResult.kind = "bulk"` (`instance_id = None`, `stack_id =
  None`), new instance ids returned in `ShopTradeResult.purchased_instances`
  (no `purchased_stacks` entry); preview/execute totals and promo consumption
  include qty. Shop catalog cards/stepper (`ShopTradeWorkspace.tsx`,
  `ShopResults.tsx`, `ShopItemCard.tsx`, `ShopInstancePicker` flow,
  `useShopTrade.ts`, `lib/shop.ts` card/request/terms/labels,
  `ShopOfferBar`/`ShopConfirmDialog`) treat `bulk_purchasable` floatless as
  quantity-stepper items instead of instance pickers.
- Cart: add a quantity line kind for bulk (`kind: "bulk"`) so
  `buildCheckoutRequest` sends `sku + qty` and preview matching works by SKU;
  `normalizeStoredCart` accepts/migrates the new kind safely; cart UI
  (`VaultCartLineRow`, `VaultCartDrawer`, `VaultBuyNowModal`,
  `CartConflictModal`) treats `previewLine.kind === "bulk"` like stack lines
  (quantity stepper/removal, unit total, promo/conflict fields).

### 5.2 Slider UI

- `VaultCard` (grid) and `VaultListRow` (list) keep a local selected quantity,
  clamped to `1..maxOrderableQty(item)`; reset/clamp when the server max
  changes. Slider is shown for `bulk_purchasable` items with `orderable > 1`
  and hidden when sold out or max is 1.
- Compact control: range input plus numeric `×N` readout (and accessible
  labels), consistent with the existing `QuantityStepper` styling; no separate
  detail-page navigation required.
- `Buy now` passes the selected quantity to `openQuickBuy(item, qty)` and the
  existing `VaultBuyNowModal` (server preview validates stock/promo/price).
  Button label shows the selected total.
- `Add to cart` adds the selected quantity; tooltip/toast mention the selected
  quantity.
- Unique instances with authored float bounds keep current instance-picker
  behavior.

## 6. Public print tags and header TickerStrip

### 6.1 Print tags

- Add shared web helpers for print side (`buy` → `BUY`, `sell` → `SELL`,
  other/missing → neutral fallback) and promo detection
  (`related_ids.some(id => id.startsWith('promo_'))`).
- Render compact badges alongside venue in public print tables: rival profile
  modal (`RivalProfileModal`), leaderboard profile preview
  (`ProfilePreviewModal`), Office public page recent prints
  (`OfficePublicPage`/`OfficePage`), Market recent trades
  (`RecentTradesPanel`), Vault recent trades (`VaultRecentTradesPanel`), and the
  global tape (`TapeTab`, adding a side/promo badge without breaking columns).
  `PROMO` badge title explains the print executed at an active VAULT730 promo
  price; side badge uses existing badge tones.
- Office public prints need an additive backend change:
  `PublicPrintView` (`crates/engine/src/world/public_profile.rs` and web type)
  currently has `side` but no `related_ids`; add additive `related_ids`
  (serde default empty) or `promo_id` so Office prints can show `PROMO`.
  Rival/profile previews use `TapeEntry` (already has `related_ids`). Add
  tests for helper + each surface.

### 6.2 TickerStrip

- `TickerStrip` fetches tape entries and currently calls
  `skuDisplayName(entry.sku)` for each chip (causing `Collectible #1032` /
  `Skin #...` fallbacks) and slices only two static entries. Resolve all
  fetched tape SKUs (and the active promo SKU) through `useSkuLookup` and
  render `itemDisplayName({ name, sku })`.
- Auto-cycle the visible tape chips through the fetched prints when more than
  two exist (e.g., rotate one/page every 5 seconds with a smooth transition).
  Pause rotation while the pointer/focus is within the tape segment; honor
  `prefers-reduced-motion` by disabling automatic rotation. Keep the existing
  Tape link to `/news?tab=tape` and BIG badge behavior. Tests cover
  `useSkuLookup` batch resolution (including active promo SKU), timer cleanup,
  pointer/focus pause, reduced-motion, BIG badge and Tape link.

## 7. Trade workspace layout

- Remove the persistent filter column and narrow inventory sidebar from the
  desktop workspace grid. Filters remain available through the existing
  `FilterDrawer` via a Filters trigger visible on all breakpoints (active
  count badge preserved).
- Desktop (`lg`/`xl`) main workspace is two near-equal columns
  (`grid-cols-2`, each `minmax(0,1fr)`): left = "Your inventory" panel, right
  = partner/shop inventory panel (toolbar + results + pagination). Both panels
  get consistent panel styling, independent vertical scrolling bounded to the
  viewport, and responsive card grids sized for half-width columns. Below
  `lg`, keep the current stacked/drawer fallback so mobile remains usable.
- Center the offer summary bar content: price summary blocks, status/blockers,
  terms inputs and the primary Trade button are centered in a bounded centered
  container (`mx-auto`, centered flex rows) on both `TradeOfferBar` and
  `ShopOfferBar`; on narrow screens they wrap cleanly and keep the button
  reachable. Sticky behavior and existing test ids/labels remain.
- Preserve the existing inventory drawer trigger for mobile and test ids
  (`trade-shell`, `trade-workspace-grid`, `trade-offer-bar`, etc.) with updated
  layout assertions. Concrete files: `TradeWorkspaceFrame.tsx` (remove desktop
  filter column; triggers visible all breakpoints; `grid-cols-2` at `lg`/`xl`),
  `TradeOfferBar.tsx`, `ShopOfferBar.tsx`, `TradePage.test.tsx` (update sticky
  class assertions).

## 8. Trade stack quantity selection bug

Root cause in web trade picker:
- `TradeInventoryPanel` selects a stack with qty `1` on click (and `1` in
  `Select all visible`), while `TradeItemCard` passes `item.qty` (the full
  stack total) as the `QuantityStepper` value. The stepper therefore shows
  e.g. `36` while `offer.give_stacks` contains `{sku, qty: 1}`.
- `TradeResults` / `useTradeOffer.toggleSiteItem` and `ShopTradeWorkspace`
  similarly select qty 1 on stack click, and `TradeItemCard` never receives the
  actual selected quantity.
- Fix:
  - Add `selectedQty` to `TradeItemCard` and use it for the stepper value
    (clamped `1..maxQty`); render an explicit `Selected X of N` readout so the
    actual quantity is unambiguous.
  - Clicking a stack card selects the **whole available stack quantity**
    (`maxQty`) by default (both give inventory and receive partner/shop
    stacks); clicking a selected stack clears it. `Select all visible` selects
    full stack quantities.
  - Stepper changes update selection qty immediately; confirmation/preview
    displays exact line quantities (Trade confirm dialog adds give/receive line
    qty summary; Shop dialog already lists lines).
  - Tests cover stepper value = selected qty, default full-stack selection,
    stepper reduction, payload `give_stacks` qty matches UI, and both Trade
    and Shop modes. Concrete call sites: `TradeInventoryPanel.tsx` (toggle and
    `selectAllVisible`), `TradeWorkspace.tsx::selectAllVisibleSite`,
    `useTradeOffer.ts::toggleSiteItem`, `ShopTradeWorkspace.tsx::handleToggleItem`,
    `TradeItemCard.tsx` (`selectedQty` prop), `TradeConfirmDialog` qty summary;
    update `TradeInventoryPanel.test`, `TradePage.test`, trade hook tests,
    `ShopTradeWorkspace.test`, `TradeItemCard.test`, `ShopItemCard.test`.

## 9. Container PriceBook mapping bug

Root cause:
- `crates/importer/src/builder/stackables.rs::build_container_base` passed
  `market_hash_name: None` instead of `krate.market_hash_name.clone()`, so all
  486 container base items/SKUs in `data/catalog.json` have
  `market_hash_name: null` (there are 482 `containers[]` entities; 4 container
  base items have no container entity). Source `crates.json` has 486 rows, 467
  with a `market_hash_name`.
- PriceBook boot apply matches by `(market_hash_name, version)`; containers
  therefore fell back to `stackable_seed_price_cents` heuristic (souvenir
  packages capped at 3,000 cents), ignoring live medians already present in
  `data/pricebook.json`.
- `apply_pricebook_inner` also returns `Unchanged` early when version + sha +
  supply-tier format match, so a catalog mapping fix with the same pricebook
  artifact would not re-resolve existing worlds at boot.

Fix:
- Importer passes `krate.market_hash_name.clone()` (and verify other stackable
  builders already pass their source `market_hash_name`; fill missing source
  fields only where source provides them).
- Regenerate/repair the committed `data/catalog.json` container SKUs so
  `market_hash_name` is populated from the pinned source data (467 of 486
  container SKUs gain a name; 19 remain null; 466 match PriceBook entries,
  including all 10 Cobblestone souvenir packages). Keep catalog
  version/schema semantics consistent with the importer/docs workflow; add
  validation/tests asserting container SKUs carry market hash names where
  source has them. Regeneration command must use `--full` (committed catalog is
  the 38,346-SKU full catalog) and keep `--generated-at
  2026-12-20T00:00:00Z`.
- Make PriceBook boot apply recompute references when catalog mappings change:
  add `AppliedPriceBook.mapping_fingerprint` (additive `#[serde(default)]`
  string, deterministic fingerprint over sorted `(sku, market_hash_name, phase?)`
  catalog mapping rows including `None` names/phases; empty legacy value forces
  recompute) and include it in the `Unchanged` early-return comparison in
  `market/pricebook.rs`. Compute the fingerprint **before** the early return.
  Engine currently has no `sha2` dependency: either add `sha2` to engine
  (update Cargo.lock/audit) or use an existing deterministic engine hash and
  document the choice; do not depend on server-only code. Unchanged artifact +
  unchanged mapping stays revision-neutral; changed mapping re-applies
  references/supply tiers at boot without a reset; new worlds use PriceBook
  references from creation. Document whether `/api/market-data/status` exposes
  the fingerprint (default: keep existing summary fields unchanged).
- Verify expected references from `data/pricebook.json`:
  ESL One Katowice 2015 Cobblestone Souvenir Package median 96,838 cents
  ($968.38), DreamHack 2014 Cobblestone Souvenir Package median 1,023,286 cents
  ($10,232.86); promo discounts apply to these references. Add regression tests
  for both SKUs, container mapping coverage, legacy summary without fingerprint
  re-applying, and unchanged mapping+sha remaining `Unchanged`. Update golden
  snapshot fixtures/fingerprints affected by the catalog change in the same
  batch.

## 10. Float Museum ranking and display

- Server `compare_float_rank` in
  `crates/server/src/routes/hall_of_fame.rs` changes from percentile-first to
  raw float-first: `a.instance.float_micro.cmp(&b.instance.float_micro)`, then
  rarity tier descending, display value descending, instance id ascending.
  Update `best_float` comparison (`hall_of_fame.rs` stats) to raw float first
  while retaining the selected instance's percentile unchanged; variant
  percentile remains in payloads as secondary info. Exclude floatless/absent
  bound instances from float ranking or label them explicitly (do not default
  missing bounds to 0..1M and invent rarity). Update `api_hall_of_fame.rs::assert_float_order`
  and expected stats/ranks.
- Frontend Float Museum shows float with micro precision (6 decimals, e.g.
  `0.060009`, `0.000043`) via a dedicated formatter (do not globally change
  the 4-decimal formatter used elsewhere); rename/annotate the percentile as
  "Variant position (of range)" and update `floatPercentileLabel` usage/title
  so it is clearly relative to the variant range. Show a short instance ref
  on Float Museum cards so two distinct instances with identical floats are
  visibly distinct.
- Clarify shared float badges/tier labels as range-based (e.g. `Top 0.01% of
  range`, `Top 0.1% of range`, `Top 1% of range`, …) while keeping `Min float`
  for exact minimum; update affected web tests and server ordering tests.

## 11. Non-tradable collectibles (all `collectibles` category)

- Replace the five-kind allowlist policy with a category/type predicate: every
  base item with `item_type == "collectible"` or `category == "collectibles"`
  is non-tradable regardless of `kind`. This covers all 604 collectible base
  items/SKUs: coins (`coin`, `pick_em_coin`, `map_contributor_coin`,
  `operation_coin`, `premier_season_coin`), passes (`tournament_pass`,
  `operation_pass`), `stars_for_operation`, `souvenir_token`, medals/trophies
  and the 2 null-kind badges. Pins (`item_type == "pin"`, `category == "pins"`,
  79 base items) stay tradable.
- Keys remain non-tradable via key classification (39 base items/SKUs) and stay
  retail-sellable at normal price (existing behavior). Total non-tradable base
  items/SKUs: 604 collectibles + 39 keys = 643.
- Shared predicate in `domain::catalog` (e.g.,
  `is_collectible_classification(item_type, category)`) used by
  `is_tradable_classification` and by `engine::catalog_index`:
  `sku_is_tradable`/`base_is_tradable` return false for collectibles, keys and
  souvenir-only stickers; `sku_is_retail_sellable` returns false for collectibles
  and souvenir-only stickers (hidden from Vault retail/promos/intake/buyback) and
  true for keys. Extend the classification signature or `is_base_item_tradable`
  to include `souvenir_only`; engine fallback for a missing base must check
  `meta.category` and `meta.souvenir_only`, not only `category != "keys"`.
  Update `crates/importer/src/docs.rs` and all `NON_TRADABLE_COLLECTIBLE_KINDS`
  consumers/tests in the same batch as the classification change (not later).
  Remove the old kind-list checks from engine/server/web comments and tests.
- Because all venue guards derive from the shared classification, collectibles
  disappear from Vault retail/promos/intake/buyback, Market, Exchange, Wanted,
  Quiet, Lots, auto-buy and trading surfaces; existing owned collectible
  stacks/instances remain in inventory with `tradable: false` (dynamic
  classification; `world/cleanup.rs` cancels stale orders/listings/auto-buy
  rules/ads on hydration as it does for other non-tradables).
- Exclude non-retail-sellable SKUs (collectibles and souvenir-only stickers)
  from category cap accounting in **both** concrete and virtual branches:
  ignore their stock/units/FVM in `compute_category_statuses` /
  `compute_category_statuses_virtual`, `vault_total_stock_fvm_cents`,
  the duplicate concrete loop in `vault_category_cap_status`, `rows`,
  stock/FVM totals used for house capital, and materialized overrides; keys
  remain counted. Prefer one shared accumulation helper to avoid divergent
  rules. Existing worlds may have concrete house stock/orders/promos for hidden
  SKUs, so recompute `vault.category_states` at the end of hydration after
  cleanup/migrations (not only during PriceBook apply). Cap-scaling denominator
  decision: keep `effective_virtual_category_cap`'s `category_skus` as the full
  catalog count (11,927 sticker SKUs) so sticker caps stay 14.55M units /
  ~$454M FVM; hidden stock is excluded from units/FVM/stock sums only. Add
  tests with concrete hidden stock asserting visible sums exclude it while cap
  scaling denominator stays the full catalog count.
- Update user-facing copy from "keys and collectible medals/trophies" to
  "keys, collectibles and souvenir-only stickers" (`NON_TRADABLE_REASON`,
  `NON_TRADABLE_ERROR_MESSAGE`, hardcoded copy in
  `MarketDetailPage.tsx`, `VaultDetailSidePanels.tsx`, `ShopResults.tsx`,
  `BorrowCollateralPanel.tsx`, market/Vault/trade/credit/venue empty-state
  notes), docs (`CATALOG.md`, `API.md`, `BALANCE.md`, importer docs template),
  domain/importer/server/web tests and counts: 604 collectibles + 39 keys = 643
  without souvenir-only, and 1,567 total with 924 souvenir-only. Update
  `crates/domain/tests/data_files.rs` (currently expects 39+362) and
  `crates/engine/tests/tradability.rs` old-kind assertions.

## 12. Sticker stock increase

Root cause: virtual stackable stock uses
`STACKABLE_BASE_UNITS = [1,4,8,16,36,80]` for every stackable category, with
`[10,60]` fallback for unmapped SKUs. Most sticker SKUs map to PriceBook tiers
0–3 (1–16 units), only 286 reach 80, and unmapped stickers get 10–60;
production has 143,319 sticker units (top 80).

- Add category-aware virtual supply baselines in `vault/supply.rs`:
  `STICKER_STACKABLE_BASE_UNITS = [200, 400, 800, 1600, 3200, 6400]` (tier
  0..5) and sticker fallback range `[200, 800]` for unmapped stickers. Sticker
  `target_units` stays `base + 1`. Other stackable categories keep the current
  table; unique tiers unchanged.
- **Fallback target invariant (P0):** unmapped stickers have no `SupplyTier`;
  their `200..800` fallback stock must pair with a category-aware fallback
  target equal to fallback baseline + 1 (not catalog-tier
  `base_target_units` 6..24, which would put them over `k_hard` and mark them
  `Full`). Route target computation through the same category-aware helper in
  `vault_derived_sku_state`, reconcile, `derived_intake_state*`, `intake/caps`,
  `meta/tick`, `market/indicative` and `seed`. Assert every unmapped sticker has
  stock below hard cap and intake state not `Full`.
- Extend the baseline helper with category input (e.g.,
  `virtual_base_stock_with_tier_for_category`) and update **all** callers so
  sticker stock/targets are consistent everywhere: `virtual_stock.rs`
  (`vault_derived_sku_state`, reconcile, `hydrate_virtual_sold_units`,
  `vault_virtual_base_stock_for`, target helpers), `intake/caps.rs`
  (`compute_category_statuses_virtual`, target/stock helpers),
  `seed.rs`, `vault/meta/tick.rs` (`tier.target_units(meta_sku.stackable)`),
  `market/indicative.rs` (`tier.base_units(seed.stackable)`) and
  `vault/intake/states.rs` (`target_units_micro_for_supply_tier`). Add
  category-aware `SupplyTier::base_units`/`target_units` variants; update
  existing tests constructing synthetic sticker SKUs.
- Raise sticker category caps in `data/content/config.json` (and domain
  defaults + importer `config_build.rs`): `max_units` 4,000 → 100,000,
  `max_fvm_cents` 3,000,000 → 80,000,000, `max_share_house_bps` 600 → 15,000.
  In virtual mode this scales to ~14.55M unit cap and ~$454M FVM cap at current
  reference scale; the >10,000 share cap is intentionally relaxed for stickers
  (`effective_virtual_category_cap` already preserves explicitly relaxed caps)
  because ~10M sticker units / ~$160M FVM would otherwise exceed the 80% share
  ceiling and mark the category `Full`, blocking buybacks. The scaling
  denominator stays the catalog sticker SKU count (11,927) even though hidden
  souvenir-only stock is excluded from units/FVM sums.
- **Existing config migration (P0):** `hydrate_rules_from_config` only replaces
  whole default sections, so existing snapshots keep old sticker caps and old
  buyback weight. Add explicit legacy-value migrations in hydration (only when
  the loaded value matches the exact old default, preserving unrelated
  non-default overrides): sticker caps `(4,000, 3,000,000, 600)` →
  `(100,000, 80,000,000, 15,000)` and
  `venue_weights_bps.vault_buyback 6,000` → `10,000`; give every new config
  field a **field-level** serde default (where the struct has no struct-level
  default). Update golden fixtures/fingerprints (`v1_current.json`,
  `snapshot_migrations.rs`, `games_snapshot.rs`) in the same batch that changes
  config/catalog; recompute `vault.category_states` at the end of hydration
  after migrations/hidden-stock exclusion. Add migration tests with a snapshot
  containing non-default unrelated fields.
- Expected stock: sticker baseline total ~10.0M units across ~11,003 sold
  sticker SKUs after souvenir-only exclusion; per-SKU 200 (tier 0 / fallback
  floor) up to 6,400 (tier 5). Buyback headroom remains in caps.
- **Existing-world baseline migration (P0):** changing the baseline table must
  not require a reset, and must work for worlds with or without an
  `AppliedPriceBook`. Add a persisted baseline version (e.g.,
  `VaultState.supply_baseline_version: u32`, serde default 0; set current
  version in seed/new-world paths so fresh worlds are not treated as legacy) —
  do not rely on bumping `SUPPLY_TIER_FORMAT_VERSION` alone. Add a dedicated
  hydration migration function before/reconciled with PriceBook supply
  handling. When version is old:
  1. compute the legacy baseline using a frozen old helper
     (`[1,4,8,16,36,80]` table, `[10,60]` fallback; not the new helper);
  2. scan the union of `vault.skus` and `vault.stock_units` (SKUs with only a
     stock override and no materialized state must migrate too) and derive
     legacy `virtual_sold_units` from the legacy baseline **before** switching
     to the new baseline (otherwise old stock overrides look like huge sales);
  3. preserve concrete house stock (buybacks), set `virtual_remaining =
     max(new_baseline - sold_units, 0)`, stock override = concrete + remaining
     (drop override when equal to new baseline);
  4. resync materialized `SkuVaultState.target_units_micro`/intake state and
     recompute category states; set the new baseline version so a second
     hydration is a no-op. Hydration stays deterministic/idempotent and
     revision-neutral when nothing changes. Test legacy snapshot with a
     stock-only override, missing `vault.skus` entry and missing
     `virtual_sold_units`.
- Tests: sticker tier table/fallback and category-aware target callers,
  category cap scaling/relaxed share, existing-world baseline/config migration
  preserves sold units/concrete stock, legacy snapshot derivation, sticker
  category not `Full` after baseline application, buyback still accepted;
  update existing virtual stock/caps/intake/pricebook tests that hardcode old
  sticker stock/caps (largest test-churn area).

## 13. Buyback price impact (`skup`) — all tradable items

Root cause/gap: buyback already records a `VaultBuyback` tape print and adds
stock, but impact is weak: venue weight 6,000 bps and `size_reference_units`
200/80/25 per liquidity tier, so a single-unit buyback moves the reference only
~0.02–0.2% (or 1 cent min); with larger sticker stock, stock-relative supply
pressure becomes even smaller, and buyback does not feed demand/sell-pressure.
Buyback must visibly affect price for every tradable item (stackable SKUs and
unique skin instances), on every buyback path (Vault buyback execute, Shop
Trade/Exchange buyback prints; liquidation keeps its own venue weight).

- Tape print: raise `valuation.tape_impact.venue_weights_bps.vault_buyback`
  from 6,000 to 10,000 and add
  `valuation.tape_impact.vault_buyback_size_reference_units` default
  `{high: 8, medium: 4, low: 2}` used instead of `size_reference_units` for
  `Venue::VaultBuyback` prints in `valuation::apply_tape_print`. Single-unit
  move depends on distance/margin (roughly 0.5–2.5% at typical quotes; capped
  at `max_print_impact_bps = 250` per print); bulk buybacks hit the cap;
  existing tick mean reversion still fades impact over time. Tests assert the
  exact formula and per-print cap, not prose percentages.
- Explicit buyback sell-pressure: add `SkuVaultState::buyback_pressure_bps`
  (serde default 0) and config fields under `vault.pricing`:
  `buyback_pressure_per_unit_bps` default 300 and
  `buyback_pressure_max_bps` default 3,000. Every executed buyback line —
  stack lines and unique instance lines, plus Shop Trade/Exchange buyback
  prints and sim/game sell paths going through `execute_buyback` — adds
  `min(max, per_unit * qty)` to the SKU's pressure (clamped at max) through a
  shared helper called by all `Venue::VaultBuyback` print sites. The helper
  must use `vault_ensure_sku_state` so untouched virtual SKUs materialize state;
  liquidation keeps its own venue weight and must **not** add buyback pressure
  (test). In `sku_sale_bps` subtract `buyback_pressure_bps` from the sale bps
  (after promo short-circuit; floor 500 bps), and include it in the buyback
  quote `raw_ratio` (`10_000 - margin - overstock - pressure`, clamped
  0..10_000) so the next buyback quote also falls. `instance_quote` uses the
  same SKU sale/buyback basis, so unique skins inherit pressure too. Pressure
  decays each meta tick by `pressure -= max(pressure / 64, 1)` while positive
  (reaches 0 in bounded ticks; do not stall at 1..63 bps) so effects fade over
  game hours while demand/stock mean reversion also applies; decay must
  preserve pressure across unrelated state recomputes.
- Effects: buying back 1 item adds ~300 bps sell-pressure (~3% Vault sale
  price drop) plus tape-print reference drop and stock increase; 10 units
  reach the 3,000 bps cap (visible drop) plus max print impact; applies to
  stickers, cases/capsules, pins, patches, graffiti, charms, agents, music kits,
  containers and unique skins/knives/gloves. Active promo prices stay
  promo-priced; pressure still lowers reference/next buyback quote and applies
  when promo ends. Non-tradable items (keys, collectibles, souvenir-only
  stickers) have buyback disabled as today and are unaffected.
- Config plumbing and legacy migration: add fields to `domain`
  `TapeImpactValuation` / `VaultPricingConfig` with **field-level** serde
  defaults (`TapeImpactValuation` has no struct-level default; legacy fixtures
  must decode), importer `TapeImpactRules` / `VaultPricing` +
  `config_build.rs`, regenerate `data/content/config.json`, update docs
  `CONTENT.md`/`API.md`. Add hydration migration for legacy
  `venue_weights_bps.vault_buyback 6,000 -> 10,000` (only when it matches the
  old default) and update golden fixtures/fingerprints (`v1_current.json`,
  `snapshot_migrations.rs`, `games_snapshot.rs`) in the config batch.
  `SkuVaultState::buyback_pressure_bps` is additive (no snapshot version bump).
- Tests: single/bulk buyback reference moves per exact formula and cap;
  pressure raises/lowers sale and next buyback quote for both stackables and
  unique instances; all buyback print paths add pressure (Vault buyback stack +
  instance, Shop Trade/Exchange, sim/games); liquidation excluded; decay
  reaches 0; promo sale price unaffected; legacy config JSON defaults and
  legacy snapshot weight migration; existing pricing/shop/buyback/games
  expectations updated deliberately; sticker stock stays below category cap so
  buyback accepted.

## 14. Souvenir-only stickers

Finding: source `stickers.json` has 11,927 stickers; 924 have `crates: []` and
a `tournament` field (team 486, autograph 400, event 38; majors 2013–2019,
including 12 `2013 DreamHack Winter` stickers and 37 from 2014 DreamHack
Winter; effects Gold 641 / Other 243 / Foil 40). These are stickers that were
never sold in capsules and only existed factory-applied on Souvenir package
weapons (e.g., `Sticker | NAF (Gold) | Cologne 2016`,
`Sticker | Astralis | Atlanta 2017`, `Sticker | 100 Thieves | Boston 2018`,
Katowice 2014 foil team stickers). The 225 no-crate non-tournament stickers
(e.g., `Howling Dawn`, `King on the Field`) are not souvenir-only and stay
tradable. All 924 are present in `data/catalog.json` as stackable sticker
SKUs, none appear in any container drop table, 237 have a `market_hash_name`
and all 237 match PriceBook entries, and 687 have no
`market_hash_name`/PriceBook entry (heuristic seed price + fallback stock
10–60). Production Vault lists them for sale (e.g., `sticker-1408_stack` stock
47 / sale 384 / ref 446; `sticker-1846_stack` stock 40 / state full).
Additionally, `data/games.json` still lists souvenir-only `sticker-306_stack`
and `sticker-20_stack` in game-case drop tables, and game prize minting has no
tradability guard (`games/cases.rs::open_game_case`, `games/prizes.rs`,
`games/value.rs::is_games_eligible_sku`), so they are also obtainable as game
prizes. The game has no acquisition path for standalone souvenir-only stickers
(selected sticker capsules do not contain them, souvenir package drops do not
attach stickers, scraping destroys applied stickers, and game pools must not
grant them), so they must not be sold, traded or minted.

- Importer: centralize a sticker predicate
  (`sticker.crates.is_empty() && sticker.tournament.is_some()`), use it in both
  `build_sticker` and `build_sticker_full` (curated path too), mark base item
  `souvenir_only: true`, add additive `BaseItem::souvenir_only`
  (`#[serde(default)]`, skipped when false or serialized explicitly) and SKU
  tag `souvenir_only`, update importer model/validation, regenerate
  `data/catalog.json` (924 base items/SKUs tagged; keep them in the catalog for
  snapshot compatibility). Update `docs/CATALOG.md` via importer docs
  regeneration.
- Domain/engine classification: extend the shared tradability predicate so
  `souvenir_only` stickers are completely untradable, same policy as
  collectibles: non-tradable and non-retail-sellable, hidden from Vault
  retail/promos/intake/buyback and every player venue (keys still
  retail-sellable, pins tradable). Carry `souvenir_only` in runtime
  `BaseMeta`/`SkuMeta` from the catalog at boot (no snapshot version bump).
  Existing worlds immediately hide them from Vault retail/promos/intake/buyback,
  Market, Exchange, Wanted, Quiet, Lots, auto-buy and trading;
  `world/cleanup.rs` cancels stale orders/listings/auto-buy rules/ads; active
  promo views/eligibility guards exclude them. Existing player-owned copies
  remain in inventory with `tradable: false`. Exclude hidden souvenir-only stock
  from sticker category cap units/FVM in **both** concrete and virtual cap
  accounting (section 11 hidden-stock exclusion) so sticker caps are not
  polluted; test with concrete hidden stock.
- Games: exclude `souvenir_only` SKUs in the game generator/blueprint validator
  (`crates/importer/src/games/`), regenerate `data/games.json` and
  `docs/GAMES.md`, update EV/RTP/odds tests and game copy; add a defensive
  runtime guard in `games/cases.rs::open_game_case`, `games/prizes.rs` and
  `games/value.rs::is_games_eligible_sku`; validate/drop legacy game favorites
  targeting souvenir-only SKUs. Add data tests asserting no souvenir-only SKU
  appears in any game drop table/hero SKU. Audit existing collectible/key game
  targets separately and document the policy if non-tradable collectibles
  remain valid reward prizes (they are owned rewards, not market items).
- Counts: 924 souvenir-only stickers non-tradable + non-retail-sellable; Vault
  retail sticker SKUs drop from 11,927 to 11,003; total non-tradable base
  items = 604 collectibles + 39 keys + 924 souvenir-only = 1,567.
- Copy: update non-tradable reason/error copy to mention keys, collectibles and
  souvenir-only stickers; docs (`CATALOG.md`, `API.md`, `BALANCE.md`, importer
  docs) and web/server tests updated. The `souvenir_only` catalog tag is kept
  for lookup/filtering; no extra UI filter is required for hiding.
- Tests: importer detection counts exactly 924 and representative names; none
  in container drop tables; catalog validation/fixture tests; engine
  tradability/retail-sellable false for souvenir-only, true for pins and
  keys-retail-sellable; Vault/Market list/detail API excludes them; owned
  legacy inventory copy shows `tradable: false`; sticker category caps exclude
  hidden stock.

## 15. Testing and verification

- Rust engine tests: merge on identical mint, no merge across lock/promo/
  collateral/locker/source differences, cost basis and qty preservation, bulk
  container open with repeated stackable drop yields one stack, game-case bulk
  open merges, hydration consolidation is deterministic/idempotent and fixes
  existing duplicate lots, auto-file flows return canonical id.
- Rust engine/server tests for floatless bulk: virtual offers uniform price/no
  premiums, checkout preview/execute bulk qty transfers distinct offers,
  promo/stock bounds, Shop trade receive bulk, API `bulk_purchasable` flag.
- Web unit tests: VaultCard/VaultListRow slider bounds, hidden states, Buy now
  qty, Add to cart qty, max clamp, floatless bulk cards/detail/cart; print
  helper and badge rendering; TickerStrip lookup names + rotation/pause; Trade
  layout/offer bar centered markup, Trade/Shop stack selection qty + stepper
  display + payload; existing inventory tile tests unchanged.
- Rust importer/engine tests: container `market_hash_name` mapping, PriceBook
  boot re-apply after catalog mapping change, Cobblestone reference/promo
  prices resolve from live medians, full catalog validation/golden checks.
- Float Museum tests: raw-float global ordering (0.000043 before 0.060009),
  duplicate-float distinct instances still listed with instance refs, 6-decimal
  display, range-based badge/percentile labels, updated stats.
- Non-tradable collectibles tests: domain classification/counts (604
  collectibles + 39 keys = 643; all collectible kinds and null-kind badges
  non-tradable, pins tradable), catalog data test, Vault catalog/promos exclude
  all collectible SKUs, existing owned collectible inventory `tradable: false`,
  hidden stock excluded from category caps, updated copy.
- Sticker stock tests: sticker tier table/fallback bounds, sticker category cap
  scaling and relaxed share guard, existing-world reconciliation preserves
  sold units and concrete house stock, sticker category stays below cap and
  accepts buyback, stock totals match expected range.
- Buyback impact tests: single/bulk buyback reference movement and per-print
  cap, sell-pressure added on stack/unique buybacks, sale/next-buyback quote
  drop, tick decay, promo price unaffected, legacy config defaults.
- Souvenir-only sticker tests: importer detection exactly 924 with
  representative names, none in container drops **or game drop tables/hero
  SKUs**, `souvenir_only` catalog flag/tag and validation, engine/API
  tradability + retail-sellability false, game runtime/eligibility guard rejects
  them, Vault/Market list/detail excludes them, owned legacy inventory
  `tradable: false`, hidden stock excluded from sticker caps.
- Migration/regression tests: unmapped sticker fallback target keeps intake not
  `Full`; legacy config migration preserves unrelated overrides; legacy
  baseline migration scans union of `vault.skus`/`vault.stock_units`, derives
  legacy `virtual_sold_units`, second hydration no-op/revision-neutral; auto-file
  never moves pre-existing `locker_id: None` stack; outcome batch-sell/market
  links dedupe canonical stack IDs; StackLot metadata/collateral ID remap;
  PriceBook fingerprint transition `None -> Some` and legacy fingerprintless
  summary re-apply; buyback `plan.rs` suspension interaction and pressure
  preservation across recomputes.
- Run full Rust tests/format/clippy, web lint/typecheck/Vitest/build/bundle
  budget. Full verification parity: `make check` (includes `gen-content-check`,
  `gen-games-check`, compose configs), `cargo run --locked --release -p importer
  -- harness --data-dir data`, and targeted Playwright E2E (`03-vault-inventory`,
  `07-trade`, `09-exchange-trade`, `10-shop-trade`, `11-platform-locks`,
  `06-a11y-responsive`) or `make e2e`. Update docs (`CATALOG.md` regenerated by
  importer after `docs.rs` changes, `CONTENT.md`, `API.md`, `BALANCE.md`,
  `GAMES.md`/`PRICEBOOK.md` if affected) and web fixtures/tests for new fields
  and copy.

## 16. Risks

- Mint merge changes engine semantics; careful audit of post-mint mutations
  (`promo_purchase`, `collateral_id`, `locker_id`) and tests that assume every
  mint creates a new id.
- Hydration consolidation must not alter locks/promo/collateral lots or total
  value/basis, and must stay deterministic across loads.
- Floatless bulk checkout must never select locked/escrowed/collateral offers
  and must preserve promo caps, cost basis totals and tape/MIB consistency.
- Slider state must not exceed refreshed stock/promo caps; server preview stays
  authoritative on checkout.
- Ticker rotation must not steal focus/clickability or violate reduced-motion
  preferences; Trade layout must keep keyboard/filter/inventory access intact.
- Raising sticker stock and relaxing the sticker share cap changes virtual
  category FVM/capital-share math; verify category state never flips `Full`
  (which would block buybacks) and that boot reconciliation preserves sold
  units/concrete house stock on existing snapshots. Legacy config migration
  (sticker caps + buyback weight) and legacy baseline/virtual_sold_units
  derivation must be tested; without them existing worlds keep old caps and
  block sticker buybacks.
- Golden snapshot fixtures (`v1_current.json`, `snapshot_migrations.rs`
  fingerprints, `games_snapshot.rs`) must be updated in the same batch as
  catalog/config changes, with legacy serde-default coverage retained.
- Buyback pressure/tape-impact tuning affects sale and buyback quotes across
  stackable and unique items; keep caps/decay bounded (decay must reach 0),
  ensure promo pricing is unchanged while active, exclude liquidation, and
  update existing pricing/buyback/games test expectations deliberately.
- Souvenir-only sticker detection depends on source `crates`/`tournament`
  data; validate the exact 924 set against pinned source and ensure catalog
  regeneration does not change unrelated tags/prices; hidden SKUs must stay in
  the catalog for legacy inventory/snapshot compatibility and be excluded from
  both concrete and virtual category cap accounting.
- Office public prints require additive `PublicPrintView.related_ids` backend
  change; keep it serde-default/backward compatible and update web types/tests.
