# Economy Depth, All-SKU Liquidity, Grouping, Bulk Actions & Data Cleanup — Design

Date: 2026-12-26
Status: Proposed (awaiting user approval)
Branch: `feat/economy-depth-grouping`
Base: `main` @ `93e4bdb1`
Related specs: `2026-12-25-inventory-stacking-vault-qty-promo-prints-design.md`,
`2026-12-25-games-keydrop-visual-layer-design.md`

## 1. Intent

Follow-up after the production verification of the stacking/tradability release
and the KeyDrop games layer. The user reported:

1. Data correctness problems: unreleased 2026 Major capsules and default /
   exclusive music kits are present in the catalog/economy as tradable items.
2. Item names rendered from code (`Skin #6739b9d43b7d`, `Sticker #1787`) instead
   of real in-game/catalog names on several surfaces.
3. No grouping in Trade / confirmation / bulk flows despite Inventory already
   bundling same-SKU unique instances: wants to trade e.g. 10 identical skins
   in the same wear as one group for another item.
4. Vault must allow buying all skins of a given condition/SKU in one action
   rather than clicking each concrete instance separately.
5. Bulk listing/selling on Market and Vault (and grouped auto-sell to Vault for
   case/game drops) at quantity, e.g. after opening 100 cases: `53× skin A`,
   `50× skin B`.
6. Deeper, better, more realistic Market simulation (offers, order selection,
   price discovery) for **every** item and the same depth on Vault.
7. Bigger price fluctuations for every item, especially when the game tick /
   world clock is accelerated.
8. Public rival/firm profiles (e.g. Daybreak Flips, Tide Market) show 0 public
   prints, $0 tape volume and 0 rivalry score although the firms are active —
   find and fix the attribution/activity causes.
9. Full database wipe ("zaorać całą bazę") is explicitly allowed for this
   release.

## 2. Goals

- Remove bogus/unobtainable catalog entries and prevent re-import.
- Show the real catalog display name everywhere a player sees an item; raw ids
  only in technical/operator/debug surfaces.
- One shared grouping model (`group key = SKU`, i.e. base item + wear + edition)
  across Inventory, Trade, Vault, game results and bulk actions.
- Trade grouped unique instances with quantity selection and aggregate the
  confirmation lines by group with real names.
- Buy all / select quantity of concrete Vault offers (unique variants with
  distinct floats/patterns/prices and stackable depth) in one atomic checkout.
- Bulk list groups on Market in one flow; bulk sell groups to Vault in one flow;
  group game/case drops and explicitly auto-sell groups below a chosen threshold.
- Every tradable SKU has deterministic, executable, bounded simulated liquidity
  on Market and Vault: multiple offers/bids with depth, selectable offers/levels,
  price impact, realistic spread/dynamics and no riskless loops or snapshot
  explosion.
- Preserve determinism, single-writer lock, escrow/locks, fees, tape/candles,
  promos/intake/buyback guards and <32 MB snapshot budget.
- Fix public rival attribution/activity: named bot firms never hide behind
  shared legacy seed actors; active firms (including market makers) show real
  prints/volume and shared-SKU ledgers populate.
- Every item's price fluctuates visibly more, with deterministically amplified
  volatility under accelerated world speed, bounded/mean-reverting and free of
  arbitrage loops.
- Deployment may fully wipe the database and reseed a fresh world; no legacy
  data migration is required.

## 3. Non-goals

- No full agent-based simulation with tens of thousands of materialized bot
  orders/positions for 38k SKUs. Liquidity is generated lazily and sparsely.
- No external network/price feed at runtime (offline PriceBook snapshot only).
- No silent/unannounced auto-selling: auto-sell runs only through the explicit
  saved opt-in threshold preference (`auto_sell_threshold_cents`) or an explicit
  result action, and always shows which groups were sold/skipped.
- No changes to non-tradable policy beyond excluding the known bad items:
  collectibles, keys, souvenir-only stickers stay non-tradable; souvenir-only
  stickers remain hidden; pins remain tradable unless a new data issue is found.
- No new trade/checkout endpoints where existing atomic paths can be extended
  additively; keep existing API/test-id/copy semantics unless stated.
- No requirement to migrate old saves/production data: a full DB wipe is
  approved; legacy snapshot hydration stays panic-free/robust in tests but is
  not a supported data-migration path for this release.

## 4. Data correctness cleanup

Verified online (Valve news 2026-05-21, HLTV, Dust2, Insider Gaming, Skinscanner
2026-12): since IEM Cologne 2026 Valve removed Major sticker capsules in favor
of the token-based Major Shop; PGL Singapore 2026 uses the same shop with fixed
prices and also has no capsules. Some game-file/third-party sites index
container definitions, but they are not obtainable capsules. Default/exclusive
music kits have no market name and are not tradable in CS2.

### 4.1 Exclusions in full-catalog importer

- Unreleased capsule containers (remove base item, SKU, container record, stock,
  images references; keep stickers/graffiti/collectibles of those events):
  - Cologne 2026: `crate-4040`, `crate-5316`, `crate-5329`, `crate-5317`,
    `crate-5318`
  - Singapore 2026: `crate-5416`, `crate-5423`, `crate-5425`, `crate-5417`,
    `crate-5418`
- Non-tradable default/exclusive music kits (remove from catalog economy; we do
  not have a music-kit equip system):
  - `music_kit-1` Valve, Counter-Strike 2
  - `music_kit-2`, `music_kit-70` Valve, CS:GO
  - `music_kit-40` Halo, The Master Chief Collection
  - `music_kit-42` Half-Life: Alyx, Anti-Citizen
  - `music_kit-51` Darren Korb, Hades Music Kit
- Explicit exclude lists in the full-catalog importer with sourced comments, so
  source refreshes cannot resurface them; validators/tests assert they are
  absent and that Cologne/Singapore stickers, graffiti, coins, passes and
  trophies remain (collectibles stay non-tradable).
- Regenerate `data/catalog.json` (and dependent games/content validation),
  update golden counts/fixtures/docs; production requires a fresh-world reset.
  Expected current-data impact: -16 base items (`17,985 → 17,969`), -16 SKUs
  (`38,346 → 38,330`), -10 containers (`482 → 472`); no remaining games refs
  (these had 0) and no games/content regenerate change beyond catalog-backed
  validation/docs/goldens.
- Add a catalog lint/test that checks every `containers[]` entry is obtainable
  per source/known exclusions (no marketplace-name-less 2026 Major capsules).

### 4.2 Fresh-world reset / full database wipe (approved)

- Catalog item removal, bot actor/capital changes and new simulation state
  change counts/fingerprints. The user explicitly approved wiping the entire
  database ("zaorać całą bazę") for this release; no legacy save/data
  migration is required.
- Deploy procedure: stop old API (single-writer advisory lock), back up only if
  requested, wipe the database/schema (full reset equivalent) and run
  migrations, deploy/restart API, seed a fresh world with seed 730, then verify
  `/api/ready` + writer lock, zero stale profiles, excluded SKUs absent/404
  from Vault/Market, `crates/importer` validators and smoke. This is an explicit
  confirmed destructive step, never implicit on normal restarts.

### 4.3 Sticker eligibility: no stickers on knives or gloves

- Real CS2 rule: only weapon skins (pistols/rifles/SMGs/heavy and default
  weapons) can take stickers; **knives**, **gloves** and agents have no sticker
  slots. Current engine only checks `!meta.stackable` (unique instance), seed
  generators apply stickers to arbitrary unique variants and Vault/inventory UI
  displays `4 free sticker slots` for every unique instance.
- Fix in engine: shared `sticker_slots_for_sku`/eligibility helper keyed on
  catalog base category (`knives`, `gloves`, `agents` have 0 slots; weapon
  skins have configured max slots). Enforce in sticker preview/apply
  validation, seed sticker application (Trade Desk partner/desk/other seeded
  uniques), valuation uplift/EV assumptions, and any auto-seed path; allow
  scraping an already-applied legacy sticker only as cleanup if needed.
- Fix in web/API: `InstanceDetailDrawer`/`StickerCraftModal` disable Apply with
  a clear reason for knives/gloves; `VaultInstanceList` and inventory/trade
  cards do not advertise free sticker slots on ineligible items; hide/omit
  sticker slot summaries.
- Legacy snapshots: full DB wipe/fresh reset clears seeded illegal stickers;
  since wiping is approved (§4.2), supporting old illegal stickers is not
  required. Keep hydration panic-free and cover rejection for knife/glove SKUs,
  allowed gun skin apply/scrape, seed outputs containing no stickers on
  knives/gloves and valuation ignoring illegal slots.

### 4.4 Public firm/rival attribution and empty-profile root cause

Production diagnosis (fresh reset, world_time `1798325344363`, 409 tape prints):

- **Daybreak Flips** is a tier-1 "thin" flipper yet shows a leaderboard net worth
  of 32,194,851 cents, while `/api/rivals/daybreak_flips` returns 0 prints and
  $0 volume. Root cause: `bot_seeded_partner_actor`
  (`crates/engine/src/sim/bots/init/inventory.rs:159-173`) makes the first
  registered flipper reuse the Task 7 legacy seed actor `bot_flipper`
  (`register.rs:14-21`), inheriting its old seeded inventory/cash.
  `rival_actor_aliases(firm_id)` (`world_events/rivals/mod.rs`) only checks
  `daybreak_flips`, `bot_daybreak_flips`, `firm_daybreak_flips`, so the
  `bot_flipper` prints (9 on tape) are invisible to `ledger.rs`, profiles and
  challenges; `bot_daybreak_flips` itself has 0 tape entries. The same hazard
  exists for generic seed actors `bot_collector`, `bot_whale`, `bot_sniper`
  (the first firm of each archetype can inherit them, their stock and their
  inflated net worth).
- **Tide Market** (market maker) has actor `bot_tide_market` but 0 tape entries.
  Root cause: `bot_market_maker` (`sim/bots/actions/market.rs:7-135`) only
  cancels and posts resting quotes every cadence, never takes; asks sit above
  FVM+spread while other bots' taker thresholds sit below FVM (unless a boom),
  so nobody crosses. `/api/tape?venue=market` has total=0 since reset (Vault
  retail/exchange/auction/bundle carry all 409 prints). Market-maker firms thus
  never accumulate public prints despite quoting/liquidity work.
- **Rivalry score / shared SKUs** stay 0 because the ledger is computed only
  from public tape prints on shared SKUs (and Daybreak's prints are hidden by
  the alias bug).

Fix:

- Named bot firms never reuse generic legacy venue seed accounts. Seed each
  named firm under its own canonical actor `bot_<firm_id>` (analysts keep
  `bot_analyst_*`) with finite tier-appropriate capital/inventory; legacy /
  secondary-venue seed actors remain separate venue participants and must not
  become an unnamed hidden owner of a rival's tape or wealth.
- Add one canonical resolver `firm_actor_id` / `firm_actor_aliases` used by
  rivals, ledger, profile, capital condition, challenges, league public stats
  and notifications; resolve from the bot registry/seed mapping (plus legacy
  aliases for old snapshots), never hand-build only `bot_<id>` strings. Any
  shared/legacy actor must attribute explicitly 1:1, never to two firms.
- Fix Market participation via §8 executable liquidity and bot behavior so
  market makers/liquidity actors get real fills/prints (hit by bots/flow or
  crossing at valid prices; no fake tape entries). After a short warm-up,
  active firms across archetypes incl. market makers must show >0
  prints/volume and shared-SKU ledgers/rivalry scores must populate; leftover
  zeros only for genuinely inactive firms with explicit "no public activity
  yet" copy.
- Tests: unit test legacy/shared alias attribution (actor lookup/profile/
  ledger/league), fresh-seed invariant that every named firm actor is unique
  and owned capital matches tier, deterministic warm-up integration asserting
  Market venue prints and non-empty Daybreak/Tide-style profiles, API/UI test
  for non-zero profile card stats.

## 5. Real item names everywhere

- Found leak class: responses/rows that carry only `sku`/`instance_id` are fed
  to `itemDisplayName({ sku })`/`skuDisplayName`, which intentionally formats
  readable fallbacks like `Skin #6739b9d43b7d (Factory New)` or `Sticker #1787`.
  `TradeConfirmDialog` does this on `ExchangeLineQuote`; `GameResultActions`
  does it for outcome labels; `GameOutcomeGrid`/`MyOrdersDrawer` have similar
  gaps. A subagent audit (`/tmp/opencode/name-audit.md`) enumerates all sites.
- Fix approach:
  - Additive server DTO fields where preview/result/history endpoints lack
    names (e.g. `ExchangeLineQuote.name`, `wear`, `edition`; game result
    outcome names where absent) from the same `CatalogIndex` display_name.
  - Shared web name resolution: a `useCatalogNames(skus)` batch lookup backed by
    `/api/catalog/lookup` with a cache, plus a pure `resolveItemName` helper;
    components with item props pass `name` explicitly.
  - Fix all player-facing surfaces in the audit: confirmation dialogs, offer
    drawer/history, notifications, wanted ads, Quiet Desk, Lot House, Market
    orders/tape, Vault cart/conflict/recent trades, inventory modals/toasts,
    trade-up/sticker craft, games outcomes/results/replay/upgrader, predictions,
    credit/collateral, armory, quests/rewards, Office/public pages; keep raw
    SKU/instance id only in explicit details/debug/operator screens and data
    attributes.
  - Regression tests: render tests assert real names and no `#hash`/raw SKU in
    primary labels; an optional lint/test scans player-facing strings/templates.
- Audit findings folded in (subagent report at `/tmp/opencode/name-audit.md`,
  read-only; worktree base `93e4bdb1`):
  - **P0 surfaces:** `GameResultActions`/game sell previews (fallback outcome
    and line names, raw SKU in rows/errors); Exchange `TradeConfirmDialog`
    lines; Vault `SellPreviewSection` buyback/title; Vault/Shop conflict lines
    and messages; `MyOrdersDrawer`/order/ladder/iceberg labels; Shop
    offer/issue helpers; Exchange partner unique instances (`OfferCard` has no
    name in payload); Wanted cards/fulfillment/history criteria and titles.
  - **P1 surfaces:** Replay labels/details, Quiet Desk/history/indications,
    Lot House titles, prediction resolver params, Screener alerts, Rivals
    shared-SKU chips, sticker names (prefer `sticker_previews`/`name`,
    `container_key_name`, planned sticker names), quest reward loot, credit
    collateral, auto-buy rules/presets, offline report/journal/wires/daily
    recap/office/basket fallbacks.
  - **P2 hygiene:** raw SKU/instance IDs only in explicit technical/details
    drawers or tooltips; sanitize ARIA labels and secondary metadata; loading
    states use neutral placeholders, never raw IDs.
  - **Server fields:** add `display_name`/name maps to preview/history/offer/
    lot/quiet/wanted/game-result DTOs where client lookup cannot resolve
    (partner offer instances, Quiet Deal instance arrays, preview lines); use
    catalog names in engine strings (games alerts, trade-up output, offer
    notifications).

### 5.1 Cent ↔ dollar conversion and money formatting audit

- The backend/economy remains integer **cents** (`_cents` fields, no floats in
  money math); every player-facing display must convert cents → USD through the
  shared formatters (`formatUsd`, `formatSignedUsd`, `formatPredictionCents` as
  appropriate), and every editable dollar field must convert USD → cents via
  `parseUsdToCents` / `centsToInput`, never ad-hoc `/100`/`toFixed`/`*100`.
- Audit all price displays, inputs and confirmation/summary rows (Market
  tickets/previews, Vault cards/detail/cart/conflict/buyback/intake, bulk list
  and auto-sell threshold fields, Trade offers/top-ups, Quiet Desk, Wanted ads,
  Lot House/Auctions, Credit/Lombard, predictions, games costs/EV/results,
  notifications/toasts/game feed values, portfolio/leaderboard). Fix raw cents,
  off-by-100 errors, missing decimals and inconsistent rounding.
- Avoid raw cents in user-facing server/error strings: return structured errors
  or format server-side as USD (`$X.YZ`); keep raw fields only in API payloads
  and technical debug/operator views.
- Add boundary/round-trip tests (`0.01`, large balances, signed values, inputs
  with/without `$`/commas) and a list/format guard; new bulk/simulation UI must
  use the same helpers (no separate inline conversion logic).
- Confirmed server raw-cents/raw-SKU player strings: Vault checkout/buyback
  notifications+journal; Shop trade plan/execute/conflict messages; watchlist
  alerts; Market settlement notifications; auto-buy notification/journal;
  container open notification/journal; provenance notes; certification; credit
  borrow/repay/liquidation/history; offline report margin/liquidation; quest
  reward summary; `WorldError` Display variants (`InsufficientFunds`,
  `InsufficientShopValue`, `LotBidTooLow`, `HouseCreditBudgetExceeded`, OTC
  ticket band, `InsufficientItems`); game watchlist/trade-up strings. Fix at
  source to format USD (shared formatter) and/or expose structured fields the
  UI formats; raw cents stay only in numeric API fields/debug output.
- Confirmed divergent dollar inputs: `ui/Filters.tsx PriceField`,
  `market/PriceAlertControl.tsx`, `containers/ContainerResultsModal.tsx` use
  local `Number(...)`/`Math.round(*100)` (extra decimals, scientific
  notation, inconsistent zero) — replace with shared `parseUsdToCents`/
  `centsToInput`. Also replace duplicate `(cents / 100).toFixed(2)` in Lot/
  Credit/Trade/Quiet forms and CSV helper with shared cents helpers. Keep
  prediction `¢` convention explicitly documented; replay `¢` either
  documented or switched to `formatUsd`. `quests.ts` `hold_float_percent`
  is an overloaded percent, not money. No raw `_cents` field is rendered
  directly in JSX; charts use the correct formatters.
- Add server message/notification tests asserting no "cents" wording or raw
  SKU for catalog-known items, and web render tests for P0/P1 surfaces.

## 6. Grouping, quantities, Trade & Vault buy-all

### 6.1 Shared model

- Group key: `sku` (includes edition StatTrak/Souvenir and wear). Stackable SKU
  has existing stack quantity; unique SKU groups concrete instances.
- Group summary: display name (`catalog.display_name`), count, unit value/price
  min–max, float min–max (uniques), lock/non-tradable counts, expandable list.
- Selection semantics: clicking a group card selects the whole group; quantity
  stepper/slider selects `1..N`; partial selection is deterministic and
  cheapest/lowest-value-first by default:
  - give side: lowest unit FVM/partner value first (preserve best floats);
  - receive side: lowest partner ask/price first;
  - for Vault buy: lowest ask/offer price first (cheapest concrete offers);
  - sell side: highest buyback value first for partial sell.
  Users can expand a group to hand-pick specific instances/floats (checkboxes),
  overriding the default subset. The server always receives exact instance ids
  or stack sku+qty.

### 6.2 Inventory

- Existing `buildInventoryTiles` grouping by SKU stays the default (group by
  Stack). Extend `InventoryBundleCard`/selection with quantity `Select N of M`,
  group-level bulk bar selection, and quick actions (Sell all to Vault, List on
  Market) using the selected subset; expansion lists individual instances.
- Keep existing locked/non-tradable/certificate/pnl/expand behaviour; `groupBy`
  options unchanged.

### 6.3 Trade (Exchange builder + shared inventory panel)

- `TradeInventoryPanel` (used by Exchange and Shop trade) groups unique instances
  by SKU like Inventory: one bundle card `×N`, expandable instances, quantity
  stepper `Selected X of N`; stack cards keep existing whole-stack default and
  stepper. Payload still enumerates concrete `instance_id`s / `{sku,qty}`.
- Receive/site results: aggregate duplicate unique SKU rows into group cards
  with the same selection semantics where the partner/venue actually has
  multiple concrete instances (Shop receive keeps concrete instance picker when
  offers differ per instance).
- `TradeConfirmDialog`: aggregate `give_lines`/`receive_lines` by group key
  (SKU) summing qty, showing real display name + `×N`; totals unchanged; tests
  cover 40 identical unique lines → 1 line. Also fixes raw-name display there.
- Preview/offer/deposit totals remain server-authoritative; no market/engine
  changes for grouping.

### 6.4 Vault buy-all

- Vault instance list for unique SKUs gets selection controls: per-offer
  checkbox, select all, quantity `Buy N of M` (cheapest-first) and a prominent
  `Buy all N · $total` action; opens the Buy-now modal in multi-line mode and
  executes one atomic checkout with all selected `instance_id` lines (existing
  checkout supports multiple instance lines). Preview/conflict/idempotency/locks
  and promo rules stay server-side.
- Stackable/floatless cards keep qty slider; deeper Vault offer-book pricing
  (Section 8) drives weighted totals.
- On Vault cards/detail where a SKU has multiple offers, show from-price/range
  and offer count/depth instead of a single immutable unit price.

### 6.5 Consistent Select all / Clear in every inventory picker

- Every UI that lets the player pick owned inventory items gets a consistent
  `Select all` (+ `Clear`) control, selection scope stated in the label
  (`Select all` for unfiltered lists, `Select all visible`/`shown` when a
  filter/search is active), disabled when there are no selectable items, and
  respecting server/UI caps, groups, locks, non-tradable rules and trade-up
  slot limits.
- Cover all pickers: Trade/Shop give inventory (retain/standardize existing),
  Upgrader item picker, Wanted ad fulfillment, Quiet Deal builder, Lot House
  bundle/auction/consignment modals, Instant Sell/bulk Vault modal, container
  open/bulk selectors, Market owned-instance pickers and new Vault offer
  selection (`Select all offers` + `Buy all N`). Selecting all picks whole
  groups by default (expandable to tune), reports count/value, and never
  selects blocked/locked/non-tradable entries.

## 7. Mass listing, grouped selling & game drops

### 7.1 Inventory → Market bulk listing

- Replace the current multi-SKU link-only helper with a real `BulkListMarketModal`
  opened from Inventory bulk bar (and single-SKU group quick action):
  - rows grouped by SKU: display name, qty (stack qty or selected unique ids),
    count, default limit price (editable; prefill best bid/reference), per-row
    estimated proceeds after fee; support multiple selected SKU groups at once;
  - preview via existing Market order preview/basket preview (sequence of limit
    sell orders; max basket legs per existing config, split/queue when more or
    report row errors); execute sequentially/atomic per leg, show per-row result,
    invalidate inventory/market/tape/games; respect locks, fees, non-tradable.
  - Keep existing single-SKU Market detail ticket; `List on Market` no longer
    only shows links. "Sell to Market" for immediate market/IOC can remain the
    ticket route or reuse modal with order type; not all-or-nothing across SKUs.
- `Add to basket` supports selected groups (one sell leg per SKU) within the
  basket leg cap, same as listing defaults.

### 7.2 Vault grouped buyback / sell

- `SellToVaultModal` groups candidates by SKU: one row `Name ×N` with expand,
  quantity selector (`1..available` for stacks; selected instances for unique
  groups, highest buyback first default), group total and intake/quota state;
  `Select all available` selects all groups/instances. Preview/execute remains
  one atomic buyback request with exact instance ids and stack quantities;
  locked/promo/non-tradable rules stay enforced.

### 7.3 Case/game drops grouping & auto-sell

- `GameOutcomeGrid` and `GameResultActions` group outcomes by SKU:
  - display grouped cards `Name ×N` (e.g. `53× AK-47 | Redline (FT)`,
    `50× ...`) with image, count, float range, total estimated value; expand to
    individual outcome details; single outcomes show as today; use real names;
  - reveal animation still reveals groups/individuals progressively (grouped
    summary appears as outcomes reveal; reduced-motion/instant final state kept);
  - actions operate on groups and exact refs: per-group `Sell all ×N`, batch
    `Sell all`, `Sell all below $X` (threshold per unit/outcome), and an
    explicit `Auto-sell groups below $X` action; confirmation preview lists
    grouped names ×N plus totals;
  - wire the saved `auto_sell_threshold_cents` preference as an opt-in: when
    set, eligible dropped groups under the threshold are sold to Vault
    automatically after the result is created (server-authoritative batch
    sell/atomic path, same guards; result screen shows sold groups/skipped
    items and proceeds), default off. Promo-purchase, lock and non-tradable
    blockers skip affected groups exactly as today; never sell protected items;
  - server batch sell remains exact per-item refs (stacks carry qty; unique
    instances each get their own item_id/qty 1) — aggregation is display/action
    shaping; response summaries grouped; update DTO/tests/E2E.
- Inventory already bundles same-SKU uniques; align the same group key/name
  display/quantity selection across surfaces.

## 8. Deeper Market & Vault simulation for every SKU

### 8.1 Current limitations

- Market: every SKU has a deterministic **display-only** indicative ladder
  (`indicative_market_maker`); real escrowed liquidity (`backed_market_maker`)
  exists only for up to 32 active SKUs. Other SKUs have an empty executable book,
  so offers cannot be selected/traded; MM inventory is seeded with a fixed
  amount and only active SKU quotes are real.
- Vault: virtual stock is derived per SKU (baseline stock + deterministic
  unique offer pool of up to 255 slots), but the shelf exposes a single house
  quote per SKU, unique offers are a flat list with per-instance prices, and
  there is no ask/bid depth or offer selection for stackables; buyback is one
  unit price with pressure in a separate path.

### 8.2 Chosen approach: unified lazy simulated liquidity engine

Alternatives considered:
- Materialize all 38k SKUs' resting orders/inventory/accounts: far exceeds
  snapshot budget and tick budget; rejected.
- Full independent bot-agent simulation for all SKUs: huge CPU/snapshot and
  non-deterministic complexity; rejected.
- **Lazy venue-backed simulation** (chosen): compact per-SKU state + on-demand
  deterministic offer synthesis + real settlement through existing engine
  paths; sparse persistence only for touched/active SKUs. The same engine feeds
  both Market and Vault with venue-specific parameters. Untouched SKUs derive
  their whole state deterministically from `(world seed, sku, catalog/PriceBook
  supply tier, liquidity tier, regime, world tick bucket)` in O(1) with no
  snapshot entry.

Core pieces:
1. **SkuLiquidityState (sparse, additive snapshot map):** per touched SKU:
   `version`, `last_tick`, `mid_offset_bps` (deviation from FVM/reference
   anchor), `spread_bps`, `volatility_bps`, `flow_imbalance_bps`, `momentum_bps`,
   `inventory_skew_bps`, `depth_multiplier_bps`, `last_trade_price_cents`,
   maybe small bounded history of recent flow buckets; fixed-size struct (~64
   bytes) and cap on number of persisted entries (e.g. touched recently /
   recently traded; default baseline derived lazily for evicted/touched-old
   SKUs; configurable cap so snapshots stay <32 MB). Legacy snapshots hydrate
   with empty map/defaults.
2. **Virtual venue backing:** simulated liquidity providers are real venue
   actors (house/MM/virtual specialists) with finite configurable capital,
   reserves, per-SKU/per-category inventory/quote caps, replenishment only from
   venue budgets/fees — no external faucet. Their concrete inventory/escrow for
   touched offers is lazily materialized only when a player/real order touches
   it; untouched quote capacity is deterministic virtual inventory capped by
   supply tier/liquidity. Settlement uses existing atomic order/escrow/matching/
   accounting paths (real tape/candles/ledger, locks, fees, portfolio FVM).
3. **Offer synthesis:** for a SKU on demand, generate a bounded set of offers:
   - Market: `N` bid and ask levels (config default 4–6 per side, quantities
     weighted, price steps from spread/volatility/step_bps), plus individual
     virtual offers/lots where useful (unique variants with concrete
     float/pattern previews, distinct seller cohorts) so user can pick a level or
     a concrete offer. Each offer has stable `offer_id` derived from
     `(sku, side, quote_generation/bucket, slot)` + `price_cents`, `qty`,
     `source`, optional instance preview; deterministic and idempotent within a
     quote window; requote/TTL invalidates stale quote ids (conflict 409 like
     existing previews).
   - Vault: ask-side retail offers (stackables: multi-level asks; uniques:
     concrete offer slots with deterministic float/wear/edition/pattern/price/
     remaining, no 255-slot u8 cap — use u32 slot ids with bounded active
     count), bid-side buyback offers/levels with depth and intake/stock-state
     driven prices. Promos overlay per-unit/per-offer respecting promo caps and
     `promo_purchase` anti-arbitrage guards.
4. **Execution & order selection:**
   - Market: order ticket/UI can click a depth row or concrete offer to prefill
     limit price/qty, choose `Fill`/select multiple offers; market orders walk
     the virtual+real merged book with weighted average/slippage preview;
     limit orders crossing virtual quotes fill immediately (price-time
     priority, partial fills) and update state; resting player limits stay in
     the real book. Tape/candles/MIB reflect fills (tagged source).
   - Vault: Buy now/bulk buy preview selects offers cheapest-first (or chosen
     offers/level) up to qty, returns weighted price/total/promo detail; execute
     atomically mints/releases exact instances/stacks, updates liquidity state
     (flow/inventory/price impact). Sell-to-Vault preview selects best bids/
     levels (highest-first) with qty, applies intake/quota/buyback pressure and
     caps; execute atomically settles. `Buy all N` simply requests qty equal to
     all available offers for the SKU.
   - Unknown/legacy SKUs: old indicative/display path can remain as read-only
     fallback when simulation disabled, but with simulation enabled every
     tradable SKU returns executable offers; non-tradable/excluded SKUs return
     no venue offers.
5. **Realistic dynamics:** per-tick updates only for bounded touched/active SKUs
   plus lazily-closed-form evolution for untouched SKUs at read: mid mean
   reversion to FVM/reference anchor plus momentum/noise; volatility clustering
   from recent flow; spread widens with volatility/uncertainty/supply tier/
   confidence and narrows with depth; inventory skew from net flow/venue
   position; price impact per fill proportional to qty/depth/volatility; regime/
   event shocks (existing macro/regime state) + optional participant cohorts
   (market maker vs momentum vs patient collector) affecting depth/skew. All
   deterministic from seed/tick, bounded per tick (`max_move_bps`), no
   wall-clock/RNG from OS.
6. **Boundedness & invariants:**
   - O(levels) read/execute per SKU; per-tick work bounded by active/touched cap
     (no 38k scan); sparse state cap; snapshot <32 MB and hydration idempotent;
     no unbounded tape/candles (existing caps).
   - No self-trade; no negative balances/inventory; escrow/locks/collateral/
     credit valuation coherent; existing trader/bot MM/house paths remain
     compatible (real orders merge/sort with virtual depth; backed MM quotes
     for active SKUs become special participants instead of separate model).
   - Cross-venue no-arbitrage: Market/Vault bid ≤ ask with fees/spread;
     buyback/promos/guards/caps prevent riskless loops; cross-venue price
     sanity within bounded bps of shared anchor; harness invariants expanded.
   - Deterministic replay/lock ordering; snapshot serde defaults for sparse map;
     if existing production world is kept, hydration derives baseline; fresh
     reset strongly recommended with catalog cleanup anyway.

### 8.3 Market UI/API

- Extend book responses (`/api/market/items/{sku}/book`, list/detail summaries)
  with executable virtual offer liquidity + best bid/ask for every tradable SKU;
  keep existing real order book (own orders, MM) merged and labelled, replace
  `IndicativeBookPanel` display-only copy with actionable offers/depth (click
  row/offer to prefill ticket, quantity↔offers preview, source/participant
  tags, "select offer" for unique offers with float preview).
- Market cards show real best bid/ask/depth source; ticket previews quote exact
  selected offers or ladder walk; 409 quote-expired/conflict revalidation same
  pattern as Vault checkout.
- Add endpoint/API fields for offer levels/details, previews remain server-
  authoritative; update API docs/types/tests.

### 8.4 Vault UI/API

- Vault detail/list cards show ask ranges/depth and offer counts; unique SKU
  detail lists concrete selectable offers (float/pattern/price/availability),
  quantity/select all/Buy all; stackable/floatless cards/slider use depth-based
  preview; buyback side shows selectable bid depth/levels for sell modal.
- Vault preview/execute endpoints gain offer/level selection fields additively
  (or qty-driven best-offers selection with optional price-limit/offer ids);
  existing previews preserve shape/responses for old clients with new additive
  offer summaries. Promo/pressure/intake updates flow through the same state.

### 8.5 Bigger price fluctuations for every item (speed-aware)

- Requirement: every tradable SKU must visibly fluctuate more than today (not
  only the top-32 active SKUs or the index), and acceleration (world speed
  x5…x1000) must amplify those fluctuations further while staying bounded and
  deterministic.
- Dynamics design:
  - Stationary mean-reverting mid/reference process per SKU: FVM/reference
    anchor from PriceBook/catalog + deterministic two-scale noise (slow drift +
    fast tick noise), momentum, volatility clustering and bounded jump/pressure
    from flow/events. Raise defaults vs current config
    (`daily_drift_max_bps` 150, per-tick mean reversion 5, max tick move 300)
    to target typical 24h ranges roughly 5–15% low-liquidity and 2–6%
    high-liquidity (concrete tuned defaults in config; hard collars e.g.
    0.35×–2.5× anchor and per-tick move cap ~300–500 bps).
  - All-SKU lazy path: untouched SKUs derive current noise/mid/volatility in
    O(1) from `(seed, sku, tick_index/bucket, active speed)` instead of a
    38k-SKU tick scan or materialized state; touched SKUs update sparse
    `SkuLiquidityState` each tick within the bounded active/touched cap.
    Candles, offer/buyback/Vault retail quotes and Market ladders all read the
    same derived mid + spread/impact state so every item's card/detail/chart
    moves coherently.
  - Accelerated tick: scale noise/momentum amplitude (and modestly spread
    premium) by a monotonic bounded factor from active session speed /
    ticks-per-clock-advance (e.g. up to ~3–4× at high speeds), with
    sqrt(ticks) diffusion across catch-up batches so x1000 visibly swings
    harder/faster without runaway inflation, negative prices or instant
    spike-to-collar moves. Base x1 stays realistic/deterministic; bots,
    promos/espionage guards use the same volatility state (wider spreads/limits
    under high vol, no riskless loops).
- Tests/harness: all sampled tiers/SKUs (incl. untouched) move over a day;
  accelerated run has strictly larger realized ranges than x1 over a
  comparable window; prices stay positive/bounded/deterministic; sparse
  snapshot size intact; no arbitrage/promo/buyback/liquidation invariant break;
  x1000 catch-up bounded in CPU and price/depth.

## 9. Phasing / deliverables (high level; detailed plan after approval)

1. **Catalog cleanup + sticker eligibility + reset readiness:** importer
   exclusions (10 capsules, 6 music kits), regenerate catalog/validators/
   goldens/docs; full DB wipe + fresh seed 730 rollout checks; shared
   sticker-slot eligibility helper (no stickers/slots on knives/gloves/agents),
   engine validation, seed cleanup, valuation/UI.
2. **Naming + money audit:** DTO display names/name resolver, fix all P0/P1
   raw-name surfaces (§5); server USD copy/structured errors, shared input
   parsers, replay/CSV consistency, round-trip tests (§5.1).
3. **Rivals/public activity attribution:** canonical firm→actor resolver,
   unique `bot_<firm_id>` seeding, remove shared legacy account reuse/wealth
   leak; ledger/profile/league/notifications use it; Market-maker fills via
   phase 6/7 liquidity; tests for Daybreak/Tide-style profiles (§4.4).
4. **Grouping & trade/Vault buy-all:** shared group helpers; Inventory bundle
   qty/actions; Trade grouped cards/selection/confirm aggregation; Vault offer
   selection + Buy all; consistent Select all/Clear across all inventory
   pickers; tests.
5. **Bulk selling/listing + game drops:** Inventory bulk Market listing modal,
   grouped Vault buyback modal, game result grouping & explicit auto-sell;
   tests/E2E.
6. **Liquidity engine core + volatility dynamics:** sparse
   `SkuLiquidityState`, deterministic virtual venues/offer synthesis for
   Market+Vault, execution/accounting integration, sparse snapshot/hydration,
   speed-aware all-SKU volatility (§8.5), bot/MM participation fills,
   invariants/harness, docs.
7. **Market all-SKU offers/UI:** executable book for every tradable SKU,
   offer/level selection, ticket/card integration, replace display-only
   indicative panel; tests.
8. **Vault depth/offers parity:** ask/bid depth, concrete unique offer list with
   u32 slots/floats/prices, weighted previews, buy/sell selection/buy-all
   integration with deeper prices; tests.
9. **Polish/verification/deploy:** participant cohorts/flow/momentum/event
   realism, performance/snapshot checks, full harness long/short, web
   typecheck/lint/tests/build/bundle/E2E, docs, final review, confirmed full DB
   wipe + fresh-world seed 730 deploy with post-deploy verification.

Phases 1–5 are independent of the simulation engine and can ship first while
engine work is built/tested; phase 6 feeds phases 7–9 and resolves Market Maker
prints. Each phase can land as a separate PR/branch once planned.

## 10. Verification and rollout

- Rust: workspace tests, clippy `-D warnings` with pinned 1.98.1, fmt, catalog/
  content/games validators, determinism checks, harness short+long release with
  new invariants; targeted property/riskless-loop tests for all tiers/venues;
  snapshot size/perf checks.
- Web: typecheck, lint, full Vitest, build, bundle:check (update budgets
  deliberately), Playwright games/E2E/axe/responsive where affected.
- Data: validate excluded ids absent, real names, counts/goldens updated.
- Rivals: post-reset warm-up asserts `/api/rivals/daybreak_flips` and
  `tide_market`-style profiles have non-zero prints/volume; every named firm
  actor unique; Market venue tape prints >0; shared-SKU ledger/rivalry scores
  populate; no hidden alias attribution.
- Volatility: deterministic samples across tiers/all-SKU untouched + touched;
  x1000 realized ranges > x1; bounds/positive prices/snapshot cap/no riskless
  loop; charts/offers move coherently.
- Naming/money: catalog-name renders on all P0/P1 surfaces; server player
  strings have no raw cents or raw SKUs; input round-trips via shared helpers.
- Deploy: production requires a confirmed full DB wipe / fresh seed 730
  (catalog, bot and simulation state changed); stop old API (single-writer),
  wipe schema/data, run migrations, deploy api+web, verify health/ready/
  writer_lock, zero stale profiles, excluded items absent, sample offer
  selection, rival profiles, volatility, smoke/harness.

## 11. Calls made by us (user said "co wolisz")

- Group key = SKU (skin + wear + edition); partial-group default picks lowest
  value/cheapest first; expandable instance list for manual override.
- Grouping applies to Trade give inventory/site results, confirmation lines,
  Inventory tiles, Vault offer selection, game results, bulk modals; Shop
  concrete instance picker stays when offers differ per instance.
- Market bulk listing is a real modal creating one sell limit order per SKU
  group (sequential, per-row results), replacing the links-only helper; no
  cross-SKU all-or-nothing claim.
- Game auto-sell groups by SKU and sells explicitly (`Sell all` / `Sell all
  below $X` / `Auto-sell groups below $X`); the saved threshold preference is
  an opt-in auto-sell after results with visible sold/skipped summary, never a
  hidden mutation; blocked/promo/locked outcomes stay protected.
- Money remains integer cents in APIs/engine; all player displays convert via
  shared `formatUsd`-family helpers and all editable dollar fields round-trip
  via `parseUsdToCents`/`centsToInput`; audit/fix any raw-cent displays and
  server error copy.
- Sticker slots exist only on eligible weapon skins, never knives/gloves/
  agents; engine, seeders, valuation and UI share one eligibility rule.
- Every inventory picker gets a consistent Select all/Clear control with
  explicit visible/all scope and group-aware selection (respecting caps and
  exclusions); Vault unique offers get `Select all offers`/`Buy all N`.
- Simulation approach: lazy venue-backed offer synthesis with sparse per-SKU
  state, not materialized all-SKU orders or full agent sim; executable offers
  for every tradable SKU on both Market and Vault; bounded snapshot/tick.
- Excluded unreleased capsules and all 6 non-tradable default/exclusive music
  kits (not just 3 Valve kits) from catalog economy; stickers/graffiti/
  collectibles of those events stay (collectibles non-tradable).
- Full database wipe is explicitly approved ("zaorać całą bazę"); deployment
  wipes schema/data and seeds fresh world 730, no legacy data migration;
  hydration stays panic-free but old illegal stickers/data need not migrate.
- Rivals: active named firms own unique `bot_<firm_id>` actors and
  tier-appropriate capital (no shared legacy venue-seed account hidden behind
  a rival id); canonical actor resolver drives profile/ledger/league; market
  makers must get real public fills via simulation (no fake prints);
  Daybreak Flips / Tide Market empty cards are fixed and regression-tested.
- Volatility: every tradable SKU gets larger deterministic mean-reverting price
  swings; acceleration (up to x1000) amplifies noise/momentum with bounded
  factor and collars; untouched SKUs derive O(1) lazily; target typical 24h
  ranges ~5–15% low-liquidity / ~2–6% high-liquidity; spreads/depth/bot limits/
  promo guards adapt; harness enforces bounds and no riskless loops.
- Name/money audit findings (P0/P1/P2 surfaces, raw-cent server strings,
  divergent dollar parsers; audit report at `/tmp/opencode/name-audit.md`) are
  folded into phases 1–2 above.
