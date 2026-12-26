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
10. Every rival/firm must have its own separate account (wallet, inventory,
    orders, PnL, public profile) — "każde konto rywala osobno".
11. Full agent-based simulation at big scale: hundreds–thousands of separate
    autonomous accounts, dynamically generated flippers/traders entering,
    competing and retiring; no fake/display-only liquidity.
12. When the player adds a top-up ("dopłata") to someone in a trade (and in
    every other cash transfer), the recipient's actual balance must increase
    immediately and be usable/visible.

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
- Full agent-based simulation: every tradable SKU has executable, account-owned
  liquidity on Market and Vault from multiple independent agent accounts with
  real wallets/inventory/orders; selectable offers/levels/depth, price impact,
  realistic spreads/dynamics and no riskless loops.
- Huge population scale: default ~1,000 active autonomous accounts (vs 28
  today), configurable and stress-tested at 2,000 active; thousands of
  historical identities over time through procedural generation, births,
  bankruptcies, acquisitions/spin-offs and retirements. Each has its own
  separate account and public profile.
- Preserve determinism, single-writer lock, escrow/locks, fees, tape/candles,
  promos/intake/buyback guards and <32 MB snapshot budget.
- Fix public rival attribution/activity: every firm owns a unique actor/account
  (never shared legacy seed accounts); active firms including market makers
  make real fills/prints and shared-SKU ledgers populate; generated firms work
  in rivals/league/directory.
- Every trade/settlement transfer (top-up either direction, counter delta,
  Quiet deal, Wanted reward, lot/auction/bundle sale, Market/Shop/Trade Desk)
  credits the actual recipient account immediately, conserves money, and makes
  funds visible/usable; no top-up disappears into a house/fee sink.
- Every item's price fluctuates visibly more, with deterministically amplified
  volatility under accelerated world speed, bounded/mean-reverting and free of
  arbitrage loops.
- Deployment may fully wipe the database and reseed a fresh world; no legacy
  data migration is required.

## 3. Non-goals

- No display-only/anonymous liquidity or fake prints; every quote/fill belongs
  to a concrete escrow-backed account with finite wallet/inventory. Compact
  encoding/lazy quote derivation from account state is allowed for scale, but
  liquidity is never detached from a real account.
- No unbounded growth: active population, per-agent positions/orders, archived
  identities, tape/candles and snapshot bytes are capped/configurable; full
  simulation does not mean unbounded history. Full DB wipe permits a new
  compact snapshot encoding.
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

- Real CS2 rule (since Feb 2024): weapon skins (pistols/rifles/SMGs/heavy and
  default weapons) can take up to **5** stickers; **knives**, **gloves** and
  **agents** have **0** sticker slots. Current engine only checks
  `!meta.stackable` (unique instance), caps at 4 everywhere, seed generators
  apply stickers to arbitrary unique variants, `bot_sticker_craft` only checks
  `stickers.len() < 4`, and Vault/inventory UI displays `4 free sticker slots`
  for every unique instance.
- Fix in engine: shared `sticker_slots_for_sku`/`sticker_max_slots` helper
  keyed on catalog base category (`knives`, `gloves`, `agents` = 0; eligible
  weapon skins = 5). Enforce in sticker preview/apply validation,
  `bot_sticker_craft` target selection, seed sticker application (Trade Desk
  partner/desk/other seeded uniques), valuation uplift/EV assumptions, and any
  auto-seed path; allow scraping an already-applied legacy sticker only as
  cleanup if needed. Update UI slot/copy/tests to 5/0.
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

- **Every account separate ("każde konto rywala osobno"):** each active firm
  (founder or procedurally generated) owns a unique canonical actor/account
  `bot_<firm_id>` (analysts `bot_analyst_*`) with its own wallets, inventory,
  orders, loans, PnL, memory, profile and league/rival identity. Never reuse
  legacy generic seed actors (`bot_flipper`, `bot_whale`, `bot_sniper`,
  `bot_collector`) or share one actor/account between two firms; legacy /
  secondary-venue seed actors stay separate venue participants and never appear
  as the hidden owner of a rival's tape/wealth. Fresh seeding gives each firm
  tier-appropriate capital/inventory (fixes Daybreak's inherited 32M¢ stock).
  Full account model/dynamic generation is specified in §8.
- Add one canonical resolver `firm_actor_id` / `firm_actor_aliases` used by
  rivals, ledger, profile, capital condition, challenges, league public stats
  and notifications; resolve from the bot/agent registry (plus legacy aliases
  only for tolerated old snapshots), never hand-build only `bot_<id>` strings.
  Public views resolve dynamic generated firms from the agent directory, not
  only the static `firms.json` roster; rival assignment pools draw from active
  generated firms by path/tier and reassign when a rival retires/bankrupts.
- Fix Market participation via §8 full simulation/account-backed liquidity so
  market makers/liquidity desks and active agents get real fills/prints (hit
  by other agents/players or crossing at valid prices; no fake tape entries).
  After a short warm-up, active firms across archetypes incl. market makers
  must show >0 prints/volume and shared-SKU ledgers/rivalry scores must
  populate; leftover zeros only for genuinely inactive/new firms with explicit
  "no public activity yet" copy.
- Tests: unit test unique actor/account isolation and legacy-alias resolution
  (actor lookup/profile/ledger/league), fresh-seed invariant every firm actor
  is unique and owned capital matches tier, deterministic warm-up integration
  asserting Market venue prints and non-empty Daybreak/Tide-style profiles,
  generated-firm profile/league/rival tests, API/UI test for non-zero profile
  card stats.

### 4.5 Trade top-ups, transfers and recipient balances (hard invariant)

User requirement: "jak dopłacam przy trade komuś to ma mu się zwiększać balans
itp" — adding a top-up to someone must increase their balance, and every other
transfer must behave the same.

- Audit status: Exchange settlement (`exchange/settlement.rs`) already debits
  profile/partner Vault for `effective_topup` / `partner_topup_cents` and
  credits the counterparty profile/actor; Quiet settlement
  (`quiet/settle.rs`) credits counterparty original/extra topups and profile
  counterparty topup; Market escrow credits sellers; Wanted fulfillment credits
  sellers; lot settlement credits sellers/proceeds. The credit legs exist in
  core paths, but there is no single cross-venue invariant/contract and gaps
  remain around generated-agent treasury/budget visibility, immediate public
  net-worth/portfolio refresh, UI receipt delta visibility, and tests for every
  recipient type/flow. Verify/repair end-to-end:
  - Every cash leg credits the **actual recipient account** wallet
    (profile balances or autonomous agent wallet). House/Trade Desk receives
    cash only when it is the actual counterparty; fees go to house explicitly;
    a top-up can never be burned or silently routed to house.
  - Counteroffer top-up deltas credit the correct recipient; decline/cancel/
    expiry refunds the exact payer from escrow once (idempotent, no double
    credit/loss); both directions (profile→counterparty and
    counterparty→profile) work for profiles, contacts, generated agents and
    Trade Desk.
  - Immediate effect: recipient available balance/Vault Balance, ledger and
    net worth/public portfolio update at settlement; autonomous agents can
    spend received top-ups/sale proceeds from their next action (treasury/
    weekly budget/capital accounts updated, not stuck until maintenance);
    receipts/tapes/journals display the balance change for both sides.
  - Conservation invariant: transfer legs sum to zero across buyer/seller
    (fees only to house); items conserved except sanctioned house/Vault
    mint/retire; no negative wallets/inventory; escrow/locks/idempotency hold.
  - Tests: before/after balances on both sides for Exchange (profile↔profile,
    profile↔generated agent, profile↔contact, profile↔Trade Desk), Quiet Deal
    (original, counter delta, counterparty top-up, cut), Market buy/sell,
    Wanted fulfill/cancel, Lot/Bundle/Auction/Liquidation, Shop/Trade Desk;
    assert recipient's balance/net worth rises by the exact amount, persists
    across reload, agent spends it on its next action, and conservation holds
    in a randomized settlement harness.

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

- Population is only 28 active named firms from static `config.bots.counts.casual`
  (3 market makers, 4 flippers, 2 snipers, 4 collectors, 2 whales, 4 unboxers,
  3 casual, analysts) — not hundreds/thousands; entrants appear only after a
  bankruptcy as generic `Phoenix <archetype>` names inheriting the same
  archetype's tier/categories, and first firms of some archetypes reuse legacy
  seed actors/accounts instead of owning isolated ones.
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
- Market venue has had 0 tape prints since reset: market makers only cancel/post
  resting quotes and never get filled (§4.4), so rival public profiles are empty.

### 8.2 Chosen approach: full autonomous agent simulation at scale

The user explicitly chose **full simulation** with separate accounts per rival
and dynamically generated flippers/traders ("Pełna symulacja. Flipperzy
dynamicznie generowani itp."), rejecting sparse anonymous virtual liquidity.
The engine may compactly encode/schedule state for scale, but every account,
quote, fill and balance movement must be real and tied to a concrete agent or
house account.

Population & account model:

1. **AgentAccount (real separate account per firm):** unique id/actor_id/slug,
   display name/initials/color/tagline/bio/archetype/strategy params, home
   categories/focus SKUs, risk profile, capital tier, status
   (active/former/bankrupt/retired), wallets (Market + Vault), inventory
   (instances/stacks with cost basis/locks/collateral), open orders, loans/
   collateral, fees/realized+unrealized PnL, weekly budget/treasury,
   memory/observations/preferences, reputation/relationships, league/rival
   membership. No shared legacy accounts/aliases; every firm has fully separate
   balances/holdings/orders and public profile.
2. **Scale target:** default **~1,000 active autonomous accounts** (vs 28
   today), configurable and stress-tested at **2,000 active**. Default bands:
   ~100 liquidity desks/market makers, ~220 flippers, ~120 snipers, ~90
   collectors, ~50 whales, ~120 unboxers, ~250 casual cohorts, ~50 analysts.
   Include founders from `firms.json` plus procedural firms to hit the target.
   Across a season thousands of distinct identities exist (active + archived).
   Agent state uses compact integer-ID tables; static identity attributes derive
   deterministically from seed/serial to avoid string-heavy bloat.
3. **Procedural identity & dynamic lifecycle:** generate unique names/brands/
   initials/colors/taglines/bios/strategies/capital tiers from
   `(world seed, archetype, serial)` (no duplicate/reused identities; no
   dependence on 28 canned firms). During play new agents enter (opportunities,
   hot SKUs, spread/volume, regime, population gaps, spin-offs/acquisitions),
   grow/change strategy, go bankrupt/liquidate, retire or return as former;
   automatic replenishment maintains archetype bands. Generated firms are
   full first-class participants: rivals, Exchange partners, league members/
   leaderboard rows, directory/search profiles, notifications and tape actors.
   `rivals_view`/`rival_profile_view`/rival assignment resolve dynamic active
   agents; when a rival retires/bankrupts, archive its public history and
   reassign a rival. Former identities stay resolvable for old tape/league
   references via compact tombstones; never delete history stats required by
   old prints.

Full account-backed liquidity & every SKU:

4. **Account-owned offers only:** every Market bid/ask and Vault retail/buyback
   offer belongs to a concrete escrow-backed account (liquidity desk/agent,
   House retail book, or another agent). Legacy display-only indicative ladders
   and anonymous virtual offers/fills are removed when simulation is enabled; if
   a read-only fallback is kept for degraded mode, it is marked
   non-executable and never records fake prints. Every tradable SKU has
   executable offers from multiple independent liquidity accounts; non-tradable/
   excluded SKUs have none.
5. **Liquidity desks & agent strategies:** sharded category/SKU liquidity desks
   (market-maker accounts) have real finite wallets/inventory/quote limits and
   standing quote mandates so every tradable SKU is covered. They quote dynamic
   spreads/depth from account state/volatility; flippers/snipers/collectors/
   whales/unboxers/casual cohorts trade real holdings/bids, hit/cross quotes,
   relist, collect, open cases, use Wanted/Exchange/OTC/Vault as before.
   Accounts replenish capital/inventory only from real PnL/fees/inflows/
   top-ups (no external faucet). Compactly deriving a desk's standing quotes
   from its account state is allowed, but each quote is owned by that account,
   reserves finite cash/inventory capacity, and settles atomically against its
   wallet/inventory when filled; never anonymous venue liquidity.
6. **Depth, offer selection & execution:** per SKU expose multiple price levels/
   offers with qty, owner account/public label, source, and concrete unique
   attributes (float/pattern/edition/price/slot) where relevant. Market: click
   level/offer to prefill ticket; market orders walk account-owned depth with
   weighted-average/slippage preview; limit orders crossing resting agent/desk
   quotes fill immediately at price-time priority (partial fills allowed),
   otherwise rest in the real book. Vault: ask-side multilevel retail offers +
   concrete unique offer slots with u32 ids (no 255-slot cap), bid-side
   buyback depth/levels; preview/execute pick cheapest asks / highest bids or
   chosen offer ids, apply promo/intake/stock/pressure guards, settle
   atomically. Quote ids/TTL are deterministic/idempotent; stale ids conflict
   409 like existing previews. Every fill debits/credits both accounts and
   updates tape/candles/reference/MIB/league/rivals/notifications.
7. **Realistic dynamics & every fill:** account inventory/flows create
   momentum, mean reversion, volatility clustering, spread widening/narrowing,
   inventory skew and event/regime shocks; desks/agents react to the same
   volatility state (wider spreads/smaller size under stress); dynamic entrants
   respond to spreads/opportunities. No self-trade, no negative balances/
   inventory, bounded positions/open orders, no riskless loops. Deterministic
   from seed/tick.

Scale, performance & state budgets:

8. **Compact snapshot:** integer IDs, compact agents/positions/orders/accounts,
   derived static attributes; caps for active accounts, per-account positions/
   open orders, archived identities, tape/candles; sparse per-SKU liquidity/
   quote caches derivable/evictable. Full DB wipe allows a compact/new snapshot
   encoding if needed; hard budget <32 MB at default 1,000 active accounts
   (stress 2,000 documented), hydration deterministic/panic-free.
9. **Bounded scheduler:** no per-tick 38k×1,000 scan. Deterministic priority/
   cadence scheduler runs a bounded slice of agents per tick (desks/MMs plus
   sampled flippers/traders) using opportunity/hot-SKU queues and indexed
   order/inventory books; per-account actions evaluate bounded focus +
   touched-level work. Speed x1000 catch-up must stay within a documented
   release benchmark at default scale (measure/record in docs/BALANCE) and
   multi-day harness remains deterministic within test budgets.
10. **Invariants preserved:** single-writer lock, escrow/locks/collateral/
    credit, fees, cross-venue no-arbitrage (bid≤ask with fees/spread; buyback/
    promo guards/no riskless loops), tape/candle caps, hydration/idempotency,
    deterministic replay, per-venue conservation and separate-account isolation.

### 8.3 Market UI/API

- Extend book responses (`/api/market/items/{sku}/book`, list/detail summaries)
  with executable **account-owned** offer liquidity + best bid/ask for every
  tradable SKU; keep existing real order book (own orders, agents, desks)
  merged and labelled with public account/source tags; replace the display-only
  `IndicativeBookPanel` with actionable offers/depth (click row/offer to
  prefill ticket, quantity↔offers preview, "select offer" for unique offers
  with float preview). No anonymous/unbacked offers.
- Market cards show real best bid/ask/depth/source; ticket previews quote exact
  selected offers or ladder walk; 409 quote-expired/conflict revalidation same
  pattern as Vault checkout; tape/receipts attribute the concrete counterparty
  account (public name).
- Add endpoint/API fields for offer levels/details/owner, previews remain
  server-authoritative; update API docs/types/tests; dynamic/generated accounts
  appear via normal names/profiles.

### 8.4 Vault UI/API

- Vault detail/list cards show ask ranges/depth and offer counts; unique SKU
  detail lists concrete selectable offers (float/pattern/price/availability,
  owner account where non-house), quantity/select all/Buy all; stackable/
  floatless cards/slider use depth-based preview; buyback side shows selectable
  bid depth/levels for sell modal. All offers remain account-backed (house
  retail/desk accounts), settle against their wallets/inventory.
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
  - All-SKU dynamics: untouched SKUs derive current noise/mid/volatility in
    O(1) from `(seed, sku, tick_index/bucket, active speed)` instead of a
    38k-SKU tick scan or materialized state; touched SKUs update sparse
    liquidity state within the bounded active/touched cap. Assigned liquidity
    desk/agent accounts quote against the derived mid/vol, so every item's
    candles, cards, details, Market ladders and Vault quotes move coherently
    and any fill settles those real accounts.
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
   sticker-slot eligibility helper (5 slots on eligible weapon skins, 0 on
   knives/gloves/agents), engine validation, bot craft target filter, seed
   cleanup, valuation/UI.
2. **Naming + money audit:** DTO display names/name resolver, fix all P0/P1
   raw-name surfaces (§5); server USD copy/structured errors, shared input
   parsers, replay/CSV consistency, round-trip tests (§5.1).
3. **Transfers, top-ups & balance accounting:** implement/verify §4.5 across
   every settlement path and recipient type; immediate recipient balance/net
   worth/agent treasury updates, receipts/tape visibility, conservation/refund
   tests/harness; remove implicit faucet provisioning and replace with explicit
   external-sector/treasury funding accounts + world money-supply accounting.
   (Independent of simulation rewrite.)
4. **Grouping & trade/Vault buy-all:** shared group helpers; Inventory bundle
   qty/actions; Trade grouped cards/selection/confirm aggregation; Vault offer
   selection + Buy all; consistent Select all/Clear across all inventory
   pickers; tests.
5. **Bulk selling/listing + game drops:** Inventory bulk Market listing modal,
   grouped Vault buyback modal, game result grouping & explicit auto-sell;
   tests/E2E.
6. **Full autonomous agent engine + scale:** AgentAccount separation (one
   account per firm/rival, no shared legacy actors), procedural identity
   generator and population bands (~1,000 active default, 2,000 stress),
   dynamic flippers/entrants/bankruptcies/retirements and archive, generated
   firms wired into rivals/league/directory/Exchange partners/Wanted/Quiet/
   public profiles with dynamic rival reassignment; live per-agent accounting/
   risk budgets/PnL; macro external-sector funding + money-supply ledger;
   compact persistence/transaction architecture and bounded fair scheduler;
   full-asset isolation/accounting/conservation tests + harness (§4.4, §8.2,
   §12 P0 2/6/7/8/10).
7. **Account-backed Market/Vault liquidity + multi-venue agents + UI parity:**
   indexed per-SKU order books/matching (O(levels), price-time queues, no
   cancel-all flicker), sharded liquidity desks/agent strategies covering every
   tradable SKU; real account-owned offers/bids/fills/settlement; depth/offer/
   level selection and u32 unique offer slots; global supply/float/unique-
   instance ledger and case/trade-up/sticker/armory supply chain; continuous
   participation across Exchange/OTC/Quiet/Wanted/Lots/Predictions/Games;
   Market/Vault API+UI integration replacing display-only/indicative panels,
   owner attribution in tape/receipts, active market makers/agents print;
   tests (§8.3, §8.4, §12 P0 1/3/5).
8. **Dynamics, realism, scale & deploy:** faster all-SKU price fluctuations
   (speed-aware §8.5), heterogeneous beliefs/fundamentals/news diffusion/
   seasonality/NPC rivalries (§12 P0 4/11), UI/API pagination+observability,
   snapshot/commit/matching perf benchmarks at 1,000 active (2,000 stress),
   multi-week soak/invariant harness, full harness short+long, web typecheck/
   lint/tests/build/bundle/E2E, docs, final review, confirmed full DB wipe +
   fresh-world seed 730 deploy with post-deploy verification.

Phases 1–5 can ship before the simulation rewrite while phases 6–8 are built;
phase 6 feeds phase 7, which resolves Market Maker/rival public activity.
Each phase can land as a separate PR/branch once planned.

## 10. Verification and rollout

- Rust: workspace tests, clippy `-D warnings` with pinned 1.98.1, fmt, catalog/
  content/games validators, determinism checks, harness short+long release with
  new invariants; targeted property/riskless-loop tests for all tiers/venues;
  snapshot size/perf checks.
- Web: typecheck, lint, full Vitest, build, bundle:check (update budgets
  deliberately), Playwright games/E2E/axe/responsive where affected; dynamic/
  generated firm profiles/league/directory/rivals render correctly.
- Data: validate excluded ids absent, real names, counts/goldens updated.
- Accounts & scale: fresh seed reaches default ~1,000 active accounts (stress
  2,000); every firm has a unique actor id/account/wallet/inventory/profile and
  no shared legacy actor; generated flippers/entrants/retirees appear over a
  multi-day run and former profiles stay resolvable; generated firms work in
  rivals/league/directory/Exchange partner lists; rival assignment reassigns
  after retirement; snapshot <32 MB at default scale, deterministic, bounded
  scheduler (no 38k×agents scan), documented x1000 catch-up benchmark.
- Full simulation liquidity: every tradable SKU has executable account-owned
  offers/bids on Market and Vault; every fill names concrete buyer/seller
  accounts and updates both wallets/inventories/tape/candles/PnL/league/rivals;
  no display-only/anonymous offers or fake prints; no negative balances/
  inventory/self-trade; active firms incl. market makers get real prints
  (Market venue tape >0); shared-SKU rival ledgers/rivalry scores populate;
  Daybreak/Tide-style profiles non-zero.
- Transfers/top-ups: before/after balance assertions on both sides for every
  venue and recipient type (profile/generated agent/contact/Trade Desk);
  recipient balance+net worth rise by exact amount, agent spends received
  funds next action, refunds/idempotency/conservation hold; top-ups never
  vanish into house unless house is counterparty.
- Full-sim gap items (§12 P0): every venue/archetype has continuous real
  economic activity; generated firms first-class in leaderboard/rivals/league/
  directory; indexed order book matching O(levels) with no cancel-all flicker;
  all-SKU price formation from account flows/fundamentals; conserved global
  supply/float/unique ledger with true 5-slot sticker eligibility; no implicit
  money faucets and tracked external-sector/money supply; live per-agent
  accounting/risk budgets; mutation/commit persistence benchmarked at 1,000/
  2,000 agents without full-world clone blowups; fair deterministic scheduler
  and deadline preservation across x1/x1000/catch-up; NPC news/rival dynamics;
  multi-week soak with wealth/inflation bounds and zero account/conservation
  violations; paginated/observable UI/API.
- Volatility: deterministic samples across tiers/all-SKU untouched + touched;
  x1000 realized ranges > x1; bounds/positive prices/snapshot cap/no riskless
  loop; charts/offers move coherently.
- Naming/money: catalog-name renders on all P0/P1 surfaces; server player
  strings have no raw cents or raw SKUs; input round-trips via shared helpers.
- Deploy: production requires a confirmed full DB wipe / fresh seed 730
  (catalog, agent/account and simulation state changed); stop old API
  (single-writer), wipe schema/data, run migrations, deploy api+web, verify
  health/ready/writer_lock, zero stale profiles, excluded items absent, sample
  offer selection, generated/rival profiles, top-up recipient balance,
  volatility, smoke/harness.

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
- Excluded unreleased capsules and all 6 non-tradable default/exclusive music
  kits (not just 3 Valve kits) from catalog economy; stickers/graffiti/
  collectibles of those events stay (collectibles non-tradable).
- Full database wipe is explicitly approved ("zaorać całą bazę"); deployment
  wipes schema/data and seeds fresh world 730, no legacy data migration;
  hydration stays panic-free but old illegal stickers/data need not migrate.
- Full simulation approach: every account is real/separate with own wallet,
  inventory, orders, PnL, memory, profile; default ~1,000 active accounts
  (bands: ~100 liquidity desks/market makers, ~220 flippers, ~120 snipers,
  ~90 collectors, ~50 whales, ~120 unboxers, ~250 casual cohort, ~50 analysts)
  and stress test at 2,000; founders from `firms.json` plus procedural
  generated identities; dynamic births/retirements/bankruptcies; every quote
  belongs to an account (no display-only/lazy anonymous liquidity).
- Rivals: each account is isolated; unique actor/account ids, no shared legacy
  venue seed accounts; canonical resolver and dynamic active roster drive
  profile/ledger/league/challenges; retired rivals archived/reassigned; market
  makers/agents get real fills via full simulation; Daybreak/Tide-style empty
  cards fixed and regression-tested.
- Top-ups/transfers: token goes to the actual counterparty account, not house
  or void; recipient Vault Balance/wallet, net worth and (for agents) usable
  capital/budget update immediately; all settlement paths audited, conservation
  and before/after balance tests added. Existing Exchange/Quiet credit legs are
  verified/extended, all other flows fixed where missing.
- Volatility: every tradable SKU gets larger deterministic mean-reverting price
  swings; acceleration (up to x1000) amplifies noise/momentum with bounded
  factor and collars; untouched SKUs derive price process O(1) but quotes/fills
  come from real assigned accounts; target typical 24h ranges ~5–15%
  low-liquidity / ~2–6% high-liquidity; spreads/depth/agent limits/promo
  guards adapt; harness enforces bounds and no riskless loops.
- Name/money audit findings (P0/P1/P2 surfaces, raw-cent server strings,
  divergent dollar parsers; audit report at `/tmp/opencode/name-audit.md`) are
  folded into phases 1–2 above.
- Full-simulation gap audit (§12) is accepted as part of scope: P0 gaps
  (agent participation across all venues, indexed order book/matching, global
  supply/float ledger, macro money/external-sector accounting, live per-agent
  accounting/risk budgets, compact incremental persistence, heterogeneous
  beliefs/news, 5-slot sticker eligibility) must be implemented/tested before
  calling the result a "full simulation"; P1 realism upgrades are tracked and
  scheduled without weakening P0 invariants.

## 12. Full-simulation & realism gap audit (checked 2026-12-26)

Audit of current engine + current spec against "full simulation, huge scale,
realism". Already covered: per-rival isolated accounts, ~1,000 active/2,000
stress population, procedural dynamic firms, account-owned liquidity for every
SKU, speed-aware volatility, transfer/top-up credit invariant, full DB wipe,
name/money cleanup, grouping/bulk actions. Confirmed missing items:

### P0 — required before this is a credible full simulation

1. **Agent participation & venue coverage.** Bot venue activity is a single
   global round-robin: `bot_venue_activity_for_tick`
   (`sim/bots/venues/mod.rs:179-210`) wakes only ONE eligible firm every 4
   ticks, cycling 9 venue slots (Exchange/OTC/Quiet/Bundle/Auction/
   Liquidation/Circle); bots don't fulfill Wanted ads (only create), don't post
   Quiet indications (only take house indications), don't create/counter
   Exchange offers beyond that single slot, don't play Games
   battles/upgrader/cases, and only analyst+whale archetypes trade predictions
   (`sim/bots/archetypes/predictions.rs`, `market.rs`). Only ~5 focus SKUs per
   firm and 4 per market maker; legacy backed MM is one actor capped at 128 SKUs
   (`market/backed.rs`). Required: continuous multi-venue agent ecosystems
   (makers/takers/arbitrageurs/collectors/unboxers/casuals/analysts) acting
   from opportunities + indexed event queues, not one global action per 4
   ticks; bots create/fill/cancel Wanted, Quiet, Exchange/OTC, lots/auctions,
   predictions, containers/trade-ups/sticker crafts/armory and (where sensible)
   game sinks; every active firm should show real economic activity.
2. **Dynamic population actually wired everywhere.** Current roster is static
   `firms.json` (28) and `spawn_bot_entrant` only runs after bankruptcy of a
   former firm (7-day delay, 8-name pool, inherits same-archetype tier/
   categories). Leaderboard (`leagues/views.rs`) and rival resolution
   (`world_events/rivals/mod.rs`, `ledger.rs`) read `leagues.content.firms` /
   pools, not generated agents. Required: generated firms first-class in
   leaderboard (paginated/searchable), rivals, league divisions, Exchange
   partner lists, Wanted/Quiet/public profiles and old-tape history; archive
   tombstones; content validators/goldens updated; identity generator with
   unique names/slugs/initials/colors/bios/strategies (no collisions/abuse).
3. **Market microstructure & matching performance.** Matching/preview linearly
   scans ALL open orders across the world per fill/preview
   (`market/matching.rs` `collect_virtual_orders`/`choose_best_index`) and
   the book is a global `BTreeMap<order_id, Order>`; there is no per-SKU
   price-level index/price-time queue. At 1,000 agents/orders this is O(total
   orders × fills). Required: indexed per-SKU order books (price levels +
   FIFO queues), O(levels) quote/match/preview, partial fills, cancel/replace
   priority, quote TTL/requote without cancel-all flicker (currently
   `bot_market_maker` cancels ALL firm orders every cadence in
   `sim/bots/actions/market.rs`), maker/taker fee economics, self-trade
   prevention, iceberg/hidden-size priority, and account-backed multi-level
   ladders.
4. **All-SKU price formation & heterogeneous agents.** `on_market_tick`
   reprices only materialized `market.skus` states (`market/tick.rs`), so the
   vast majority of 38k SKUs remain static at seed until touched; backed MM
   quotes a single actor/limited list. Agents share one FVM/catalog model with
   small bias/margins; no heterogeneous beliefs, fundamental/supply-demand
   models (case EV, trade-up parity, float/pattern scarcity, collection/
   event/news forecasts), private signals, learning/strategy evolution, or
   inventory-risk optimization. Required: deterministic all-SKU price process
   driven by real account flows + fundamentals; differentiated agent models/
   horizons/risk preferences; event/news/analyst information diffusing
   heterogeneously; no anonymous prices.
5. **Global supply, unique instances & float ledger.** Vault/house stock is a
   per-SKU virtual baseline (`vault/virtual_stock.rs`) and unique offers are
   deterministic slot attributes; float estimates are proxies (500 stackable/
   25 unique) rather than minted circulation. Case openings/keys/trade-ups/
   sticker crafts/armory redemptions are only `unboxer_alchemist` activity;
   no end-to-end supply chain or global unique-instance inventory/float/
   pattern/provenance ledger connecting Market/Vault/lots/Exchange/agents.
   Required: one conserved world supply ledger per SKU (circulating, house,
   escrow, locked, converted/destroyed via cases/trade-ups/stickers), true
   case/drop/wear/float distributions or explicitly modeled supply inflows,
   unique instance identity/ownership shared across all venues, and price/
   valuation inputs from actual supply/demand/floats.
   - Also fix `bot_sticker_craft` eligibility (currently only
     `stickers.len() < 4`, no knife/glove/agent exclusion; use 5 slots on
     eligible weapon skins, 0 on knives/gloves/agents).
6. **Money supply, external sector & agent funding.** Money is minted directly:
   `ensure_venue_account` auto-provisions arbitrary actor ids with default
   balances (contacts 5M/3M cents, bots 1M/1M, unknown 500k/500k; see
   `venues.rs:221-244`) and `bot_register` writes account balances without a
   funding source (`sim/bots/init/register.rs:69-90`); bot entrants/fees/promos/
   house stock have no macro funding ledger. Required: explicit external-sector/
   treasury/investor accounts funding entrants, house seed stock and promos;
   total money supply and per-venue conservation tracked/audited; no implicit
   faucets; dynamic entry capital sourced (not minted); monitor inflation/
   wealth concentration.
7. **Live per-agent accounting, risk & budgets.** Bots use a static weekly
   budget set from initial capital once at registration (not scaled by current
   equity/cash/top-ups/profits), and net worth/leaderboard snapshots update
   only in periodic maintenance (~every 72 ticks). Required: real-time account
   wallet/PnL/cost-basis/PnL-by-strategy-venue, risk limits (position/exposure/
   inventory/drawdown) based on live equity, received top-ups/sale proceeds
   immediately spendable/budgeted, public net worth/stats updated on
   settlement, full transfer conservation/tests (§4.5). Decide scope for
   agent-to-agent credit/funding/operating costs (P1).
8. **Transaction/persistence architecture for 1k–2k agents.** Every mutation
   clones the entire World (`commit_mutation_if`, `server/state.rs`) and
   serializes+saves the full snapshot as PostgreSQL JSONB; tick persistence and
   read APIs similarly capture/serialize under lock. At 1,000+ agents with
   inventories/orders/live accounts this will exceed latency/memory budgets.
   Required: compact/binary or compressed snapshot format (full wipe allows
   schema redesign), copy-on-write/incremental/delta commits or transactional
   accounts (avoid full-world clone per action), off-thread snapshots/
   checkpoints with bounded durability cadence, compact integer entity indexes
   rebuilt on hydration, and APIs that avoid full-world cloning/payload bloat;
   benchmark at 1,000/2,000 active and x1000 catch-up.
9. **Scale UI/API/observability.** Leaderboard currently returns all
   participants unpaginated; generated firms need directory/search/pagination/
   virtualized tables, public profiles, counterparty attribution and balance
   deltas in receipts; operator/API metrics needed for population by archetype,
   births/deaths, money supply, fees/PnL distribution, fills per venue, SKU
   coverage/spread/depth/volatility, snapshot bytes/tick latency, failed/
   starved agent actions; SSE backpressure/coalescing at high print volume;
   tape/candles capped/rolled up/downsampled so 1,000 agents don't flood
   history or break charts.
10. **Time/fairness/determinism under accelerated speed.** Bounded scheduler
    must be deterministic, fair/no-starvation and preserve all deadlines
    (interest, loans, auctions, lots, predictions, offers, promos) at x1…
    x1000 and during offline catch-up, with documented semantics for speed-
    amplified volatility; tests compare same seed/speed/replay and validate
    fair agent action distribution across catch-up batches. Add time-of-day/
    weekday/session/event-burst activity seasonality for agents (casuals
    evenings/weekends, collectors around campaigns, news bursts).
11. **News/events/rivals realism.** Most agents react only to shared
    regime/boom/promo/hot lists; news/wires/Gazette/analysts/sentiment don't
    feed private heterogeneous decisions. Rivalry ledger is tape-overlap score
    only; no NPC-vs-NPC rivalry/challenges, liquidity-share/price wars,
    reputation/client flow, sponsorships, acquisition/ownership dynamics.
    Required: information diffusion/heterogeneous reactions, event probability/
    surprise effects, narrative/rival stats that reflect quote/fill competition
    and firm lifecycle, NPC challenges/rivalries (not only player).
12. **Invariant/soak verification.** Add world-level randomized conservation
    (cash/items/minted/burned), account isolation/no shared actors, every
    tradable SKU executable quote/fill coverage, population/wealth distribution
    bounds (no runaway concentration/inflation), no dead/stuck agents, snapshot
    round-trip/compression/hydration/determinism, crash recovery, multi-week
    soak, and UI E2E with generated firms/top-ups.

### P1 — realism upgrades (schedule after P0)

- Agent-to-agent credit/deposits/funding, margin/leverage/risk-based credit
  pricing, defaults/contagion beyond house Lombard; optional operating costs,
  dividends, external investors/fund flows.
- Richer order types/frictions: stop/stop-limit/trailing orders, pegged MM
  quotes, maker/taker rebates, latency/adverse selection, configurable trade
  holds/fees (current purchase lock 30m vs realistic 7-day holds; decide game
  vs realism profile), price limits/circuit-breakers if desired.
- True sticker slot policy already P0: 5 slots on weapon skins, 0 on knives/
  gloves/agents; sticker scrape/craft economics; verify all seeders/bots/UI.
- Deeper prediction markets (order book/AMM depth, diverse participant beliefs,
  event calendar/resolution sources), richer Wanted/Quiet/OTC negotiation,
  auction strategy/sniping, consignment/inventory financing.
- Deeper firm identity/personality generator (distinct strategy parameters,
  risk horizons, category preferences, voices/bios, history, brand/reputation,
  seasonal league stories, sponsors/ownership/spin-offs), plus anti-offensive/
  duplicate name filtering and localization-safe copy.
- Economy dashboard/operator tools: seed/scale/pause/adjust population, inspect
  agent decisions/ledgers, live macro/supply/flow charts, alerting on money
  anomalies or skipped ticks.
- Richer game-economy demand simulation (NPC case battles/upgrader/container
  openings/sticker crafts/armory) calibrated so case/key/sticker/trade-up
  supply-demand chains breathe without dominating player agency.
