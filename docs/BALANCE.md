# VAULT730 Balance Harness & Performance

This document records the Task 12 headless balance evidence and the Task 18
final verification re-run, riskless-loop tests and release performance
measurements. Commands are reproducible from a clean checkout; all economic
values are integer cents/bps/micros.

> Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) ·
> [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/CATALOG.md`](CATALOG.md) ·
> [`docs/CONTENT.md`](CONTENT.md)

## Trade Desk pricing & seed shift (VAULT730 Trade 1:1)

- **TradeDesk multiplier (fix round 1):** `PartnerGives` is **9,000 bps** of
  FVM and `PartnerReceives` is **8,300 bps** (previously 9,700/9,000 in the
  first pass, originally 10,800/9,000). That keeps a ~7.0% FVM spread (~7.8%
  over give-side) while making the all-in purchase genuinely below the
  simulated Steam reference: desk margin 100 bps on give value plus 300 bps
  Exchange commission gives ≈ **9,360 bps FVM**, i.e. ~6.4% below the
  reference when FVM≈reference (and below 9,800 bps bound). The nominal
  card discount is ~10% before margin/commission. Old >Steam behavior is
  intentionally retired.
- **Cross-partner receive cap:** all non-profile models cap
  `PartnerReceives` at **8,500 bps FVM** (`PARTNER_RECEIVE_CAP_BPS`, after
  model multiplier/attribute bonus and before the promo-aware max buy price).
  Because 8,500 < Trade Desk give-side 9,000, buying from the desk and selling
  to Collector/Whale/FairValue/Generic is never profitable; Collector
  give-side premiums remain unchanged. R14/promo-aware guards are untouched.
- **Trade Desk seed:** deterministic tradable assortment is **288 total positions** at the current expanded
  catalog: **232 stackables** (tradable stickers/cases/charms/agents/
  music kits/pins/patches/graffiti; non-tradable keys, collectibles and
  souvenir-only stickers excluded) + **56 unique skin variants**
  (knives/gloves/pistols/rifles/SMGs/heavy; varied floats/editions/patterns,
  some with 1–5 real applied stickers whose seed cost is added to cost basis,
  4 trade-locked showcase instances) = **284 available + 4 locked** (expanded
  from the old 12 starter stacks; stackable count follows tradable catalog expansion). Fresh
  worlds seed it directly; legacy worlds backfill idempotently via
  `ensure_trade_desk_assortment` without resetting state, duplicating
  instances on retry after world time advances, or minting to profiles.
  Final Trade+Catalog+perf integration harness metrics are refreshed in the
  tables below (short + long, seed 730).

## Balance-audit hardening (BL11)

- **Cross-difficulty automated cap:** `effective_retail_ask_cents` (and the
  shared promo-aware `automated_max_buy_price` used by Exchange partners,
  Market/desk quotes, Wanted, OTC, Quiet and bots) now uses the **minimum**
  configured-difficulty Vault ask (`min_effective_retail_ask_cents`; Casual
  markup 1,000 bps currently) rather than Standard-only. This is the
  conservative viewer-independent cap: Hardcore/Standard pay more than Casual,
  and any cap above Casual’s ask would let a Casual buyer purchase Vault stock
  and cash out to an automated venue for a riskless spread. In virtual/full
  worlds, promo discounts still cap at the promo sale; `max_effective_retail_ask_cents`
  is retained as a diagnostic upper bound (min ≤ each viewer ask ≤ max).
- **Exchange commission base:** `exchange_commission_bps` (300 bps) applies to
  total partner-given value = partner-given items + `partner_topup_cents`;
  item→cash trades no longer pay zero commission. The shared helper is used by
  offer preview/settlement and trade suggestions (zero cash leg).
- **Certification fee vs premium:** fee is
  `max($5 flat, 1.5% FVM min $2, premium_bps × max(FVM, market reference))`,
  so the fee covers the full tier premium uplift granted on the item's
  reference/FVM basis, including reference-based Vault buyback when reference
  is far above FVM (and exceeds the ~82% buyback realization).
- **Prediction bankroll escrow:** market creation moves `house_bankroll_cents`
  from the liquid Treasury reserve into market escrow (reported as prediction
  escrow in money-supply metrics); settlement pays from the full escrow so
  concurrent resolutions/Treasury spends cannot haircut winners, returning
  unused escrow and residual pool cash to Treasury. CPMM math/fees unchanged;
  no new persisted World field. **Legacy prediction snapshot note:** worlds
  persisted before this rule may contain already-active markets whose
  `house_bankroll_cents` was never physically debited from the liquid reserve
  (no schema marker or migration is applied); their existing state is kept
  as-is, so a fresh reset/reseed is recommended when exact escrow/bankroll
  accounting is required.
- **Liquidation lot lock:** liquidation lot acquisitions write
  `LockScope::Both` purchase locks instead of Market-only, removing the
  instant Vault buyback/Exchange/Market resale edge until the standard
  purchase lock expires.
- **Retired backed MM config/docs:** see the MM-2 retired note below.
- **Armory strict live-FVM redemption caps:** offer costs and redemption caps
  are enforced against current live/reference FVM (per-offer `$8`, per-credit
  `$0.20`, per-pass 90% EV multiple, per-profile `$100` redeemable). Because
  offers can be generated close to a cap (~0–19¢ headroom), ordinary upward
  FVM drift can intentionally make an offer temporarily non-redeemable
  (`value_limit_reached: true`, `can_redeem: false`,
  `409 armory_offer_value_limit`) until FVM returns or the rotation refreshes;
  the strict EV cap is never weakened for drift.

## Balance verification metrics & rollout (BAL1–BAL12)

Final deterministic metrics were collected on seed 730 with the committed
`data/` catalog, `data/pricebook.json` and `data/content/config.json`
(temporary verification harness removed after the run; integer cents / bps).
Supply is summed over retail-sellable SKUs as `vault_stock_units × effective
reference`; container EV uses the shared preview-consistent helper at committed
PriceBook references and at catalog seed fallbacks; Armory EV uses the live-FVM
offer generator. Long 14-day performance/behavior tables above remain the last
full-simulation evidence; no new full-catalog 900-tick soak was re-run for this
final rollup (a 1-day seed-730 money/wealth observation is recorded under bot
economy below).

### Supply (seed 730 + committed PriceBook)

| Metric | Final value |
| --- | ---: |
| Retail-sellable SKUs | 36,802 |
| Total stock / reference FVM | **462,127 units / $4,818,946.76** |
| Stickers | 321,318 units / $1,074,429.00 |
| Cases & capsules | 7,148 units / $184,950.58 |
| Graffiti | 64,915 units / $34,124.70 |
| Agents | 458 units / $10,866.14 |
| Zero-stock SKUs (all tier-0 finite) | 7,686 |
| Limited containers (deterministic stock 1) | 10 |
| SKUs ≥ $1,000 holding ≥ 100 units | **0** |
| Category caps at/near cap | none (all `Open`) |

Sticker category usage is 321,318 units / $1,074,429.00 FVM / 2,141 bps
house share against effective caps 727,256 units / $2,244,835.92 FVM / 8,000
bps. Named examples verified end-to-end: `sticker-80_stack` (Vox Eminor Holo)
stock 1 / target 2 / soft 2 / hard 4; `crate-4273_stack` (Autograph Capsule
Dignitas Cologne 2016) stock 1 / target 2; `skin-4f8d99d09ded_fn_normal` (AWP
Dragon Lore FN) stock 1 / target 2; `'Blueberries' Buckshot | NSWC SEAL`
stock 8 / target 9; `Kilowatt Case` stock 80 / target 81; cheap sticker
`sticker-7193_stack` stock 400 / target 401; `graffiti-2435_stack`
(Sealed Graffiti | Zombie Hop, $15.02) stock 8. Tier-0 SKUs start at stock 0,
target 1 / soft 1 / hard 2 and accept buybacks back toward zero.

### Container opening EV, Armory rotation, Quiet/quest/event/invariant checks

- **Container EV (473 containers):** committed PriceBook references **0**
  violations at the 9,000-bps ceiling (0 positive vs raw acquisition, max
  EV/acquisition **9,000 bps**, aggregate positive gap 0); seed fallback
  references **0** violations (max 9,000 bps, gap 0). Before the BAL5 reprice
  the preview-consistent formula had 151/473 violations (max 43.19×,
  unweighted gap $1,777.69). Synthetic data edits are limited to 122
  PriceBook container `median`/`max` entries and 40 catalog container seeds
  (162 field updates / 156 unique SKUs).
- **Armory rotation EV (seed 730):** rotation 743 offers 12 SKUs with max
  offer FVM $7.07; total redeemable to profile limits $500.37 (2,585 credits,
  65 passes, $649.35 cost) = **7,705 bps**; best 5-pass basket $39.74 vs
  $49.95 = **7,955 bps**. Worst over sampled rotations 743–766: redeemable
  **7,835 bps**, 5-pass basket **8,008 bps**, all below the 9,000-bps cap;
  Vox Eminor Holo (FVM > $8) is excluded from every sampled rotation.
- **Quiet Desk pct exploit:** `give_pct_bps`/`receive_pct_bps` request fields
  are ignored; builder pcts derive from counterparty archetype defaults
  (buy receive ≥ FVM, sell give ≤ FVM). The 1/30000 both-legs exploit and an
  actual buy-then-return cycle lose money on every archetype (engine and HTTP
  regression tests).
- **Legacy quests/loot/events:** live-state Legacy contracts are one-time and
  re-claim is rejected with unchanged balances/XP; `legacy_4` is achievable at
  the $50 threshold within the $100 Armory cap; generic loot is bounded to
  premium-adjusted unit value 10..=500¢ (expected total ≤ 500¢, worst case
  ≤ 1,000¢; `camp_3_4` mean ~$1.48/unit, max $5, EV ~$2.95, worst $10);
  `case_discontinued` stops supply/buyback while held copies stay tradable/
  openable; `weapon_balance_patch` applies signed buff/nerf deltas;
  `pick_skus`/`collect_skus` sample the full filtered pool.
- **Venue invariants:** certification fee uses the reference-aware premium
  base so cash realization is fee-neutral/negative; prediction bankroll is
  escrowed from Treasury reserve and pays winners without haircut; liquidation
  acquisitions carry `LockScope::Both`; automated buy caps use the minimum
  configured (Casual 1,000 bps) retail ask across Exchange/Wanted/OTC/Quiet/
  Market/bots; Exchange commission applies to items + `partner_topup_cents`;
  backed MM is retired. These are covered by targeted engine/server suites
  (`riskless_loops`, `items_provenance`, `predictions_flow`, `lots_flow`,
  `exchange_flow`, `quiet_flow`, `progression_flow`, `world_events_flow`,
  `container_ev_ceiling`, `armory_pricing`, `virtual_stock`, `money_supply`).
- **Bot economy (BAL7 observation, seed-730 full catalog, 1 day / 288 ticks):**
  money supply $16,671,775.71 → $16,831,747.01 (+$159,971.30, ~+0.96%);
  cumulative issuance 1,692,911,585¢ of which entrant capital 1,545,164,455¢
  (91.7%), venue seeds 107,750,000¢ (6.4%), house capital 39,997,130¢ (2.4%);
  fees $36,556.02 (22.9% of net external inflow); 996 participants, Gini
  0.6307, top-10% share 55.03%, top-1% 0.91%; conservation residual 0.
  Recommendation (no code change in this PR): add a small configured recurring
  bot operating-cost/payroll sink or reduce entrant capital/birth cadence, then
  re-measure multi-day operator money/fees/wealth metrics before changing
  balance values.

### Rollout requirement

Production deployment requires a **fresh seed-730 world reset**. Legacy
snapshots are intentionally not migrated: they may hold old high stock
baselines / oversold virtual state, pre-reprice container promos, pre-escrow
active prediction markets, and old content/config fingerprints. After reset,
verify `/api/health` (38,330 SKUs / 473 containers), `/api/market-data/status`
(supply tiers applied), and read-only Vault/market smoke + operator metrics.

## Backed Market Maker venue (MM-2, retired)

- **Status:** the legacy single-actor backed venue (`market_maker_core`) is
  retired (T35). `World::market_maker_backed_enabled()` returns `false`
  unconditionally and executable Market Maker liquidity comes from the
  account-backed sharded desks (`market::liquidity`). Fresh worlds never seed
  `market_maker_core`, inventory or orders; any legacy persisted open state is
  disabled and its orders are cancelled during hydration.
- **Config compatibility:** `market_maker.backed_enabled` defaults to `false`
  and every `market_maker.backed_*`-era anchor (`capital_cents`,
  `max_active_skus`, `levels_per_side`, `unique_units_per_side`, `stack_units`,
  `requote_interval_ticks`, `quote_ttl_ticks`, `max_inventory_value_cents`,
  `category_exposure_cents`, `max_drawdown_bps`, `min_reserve_cents`) is
  retained only so existing config files and snapshots deserialize/validate
  unchanged; none of them activates or funds a venue. The indicative `enabled`
  ladder and its spread/tier/confidence/volatility anchors remain live and
  display-only.
- **Status API:** `/api/market-data/status` reports
  `market_maker.backed.enabled: false`, `seeded: false`, `status: "disabled"`
  with zero order/inventory counters and no actor id. Legacy stray orders are
  cancelled/rejected by invariants and never match.

## Deeper finite-capital bot behavior (MM-3)

- Bot decisions stay bounded per firm/tick over hot + focus + indexed owned +
  deterministic samples; `CatalogIndex` keeps derived collection/category/
  edition/container SKU vectors (not persisted) instead of per-tick full
  catalog scans, and container/stack checks use the transient owner index.
- Sniper unique orders are evaluated with attribute-adjusted fair value and
  cash-out caps (float, pattern tier/phase, sticker uplift capped by cost
  basis, edition-specific SKUs), promo-aware buy caps, budget/position limits,
  purchase locks and fee-aware relist targets; promo/cashout loops stay
  impossible because overpaying above the cash-out cap is rejected.
- VAULT730 virtual supply is price/rarity-aware: mapped `PriceBook` listing
  tiers use sticker `[0,8,24,64,160,400]`, other stackable
  `[0,4,8,16,36,80]` and unique `[0,2,3,4,6,10]` tables capped by effective
  reference price (`>= $1k` -> 1, `>= $100` -> 2, `>= $10` -> 8, `>= $1` ->
  40, `< $1` uncapped) and non-sticker rarity (`R>=6` -> 4, `R=5` -> 6);
  tier 0 is a zero-stock finite floor (`target 1`, `soft 1`, `hard 2`).
  Unmapped/curated fallback ranges are `1..=6` unique and `10..=60`
  stackable/sticker with the same caps and target `max(1, effective + 1)`.
  Full-catalog seed-730 production scale is ~462.1k units / ~$4.82M reference
  FVM (~321.3k sticker units / ~$1.07M), replacing the old 10.2M-unit /
  $168M sticker-heavy stock. The 10 unmapped/limited containers are classified
  finite with deterministic stock `1` (target 2/soft 2/hard 4, no
  restock/events/campaigns/promos) and discontinued containers are withdrawn
  to zero with Vault buyback suspended. Container opening EV is bounded by the
  `crafting.containers.ev_house_edge_bps` (1000 bps) house-edge floor across
  every Vault sale/quote/promo/campaign path, with preview EV including unique
  wear resolution and conservative float/pattern premium. Sticker category
  caps are recalibrated to `5000` units / `800,000` cents FVM / `4000` bps
  share defaults (virtual scaling raises them to ~727k units, ~$2.24M FVM and
  the 80% share ceiling). Rollout requires a fresh seed-730 world reset;
  legacy snapshots are not migrated.
- Unboxer/alchemist specialist paths open only inside EV thresholds adjusted
  by `PriceBook` supply tier/confidence (tier-0 finite supply raises the bar,
  caps opens and demands deeper specialist discounts; Scarce/Thin tiers add
  additional specialist buy edge guards), require expected fee-adjusted net
  listing proceeds above the ask, charge normal non-promo replacement cost
  for EV margin, and list outputs on the Market at fee-aware targets over
  prorated partial-stack basis while respecting locks/collateral.
- Bot order-book reads share one transient per-tick cache (cleared before
  tick return, never persisted); owned-stack/instance selections use bounded
  inspected index windows rather than collecting/sorting full inventories.
- Collector funds/whales add deterministic funded Wanted/Market-bid demand for
  souvenirs, collection completion, rare pattern/float crafts and booster
  containers; wanted ads charge the weekly budget and escrow from the finite
  Vault wallet, whale bids escrow finite Market cash, and no new path creates
  external inflow, Vault buyback/promo extraction, credit/collateral value or
  self/wash trades.

## Trade+ partner books & lock notifications (Faza 1 extras)

- **Bot/contact backfill:** `ensure_partner_bot_assortment` (idempotent,
  fresh + legacy worlds, partner actors only — never mints to profiles) adds
  18 deterministic stack SKUs (qty 12–51) + 24 varied unique skins per legacy
  bot (`bot_collector`, `bot_flipper`, `bot_whale`, `bot_sniper`), with floats
  drawn inside each SKU wear band, deterministic pattern seeds/labels, 1–3
  real applied seed stickers on every other unique (cost basis includes seed
  sticker prices) and 4 trade-locked showcase positions per bot. Contacts gain
  12 stacks + 10 uniques + 3 locked (Mara Voss, Viktor Orlov) or 8 stacks +
  6 uniques + 2 locked (other contacts). Resulting selectable positions
  (`partner_inventory`, excluding locked): bots **44–45 + 4 locked** each;
  Mara/Viktor **42 + 3 locked**; other contacts **17 + 2 locked** (old starter
  rows remain; stack SKU collisions merge deterministically). Pricing stays on
  existing partner models and the global `PARTNER_RECEIVE_CAP_BPS = 8_500`
  receive cap, so no cross-partner arbitrage or free mint is introduced.
- **Budget selection & suggestions:** `POST /api/exchange/trade/select-budget`
  greedily selects cheapest unlocked positions within budget/per-category
  limits (`max_per_category` default 2, `qty` stack cap default 1); deterministic
  and covered by engine/server tests. `POST /api/exchange/trade/suggest` uses
  exact preview valuation/margin/commission math (test asserts server preview
  parity for every returned suggestion) and never uses client totals.
- **Trade lock sweep:** `sweep_trade_lock_notifications` writes one
  `trade_lock_expired` notification per `(instance_id, unlock_at_ms, scope)` /
  `stack:stack_id:unlock_at_ms:scope` key (legacy pre-scope keys are recognized),
  with platform-aware copy and optional `lock_scope` extra for both locked instances **and stacks**
  (own items/stacks to owner; Trade Desk showcase to all profiles; other listed
  Trade partner actors — contacts and legacy bot firms — to profiles tracking
  the SKU in watchlist/favorites). Legacy hydration pre-marks already-expired
  locks so old snapshots never burst notifications on the first tick; sweep is
  idempotent on repeated sweeps/ticks and deep-links to `/trade`; covered by
  engine/server/web tests.
- **Booms hub:** `GET /api/booms` adds read-only active/upcoming/history/gainers
  data for `/sticker-boom`; no state mutation, no new balance paths. Final
  harness short/long metrics were re-run after Trade+ integration (below).

## Faza 4 immersion refresh (short harness, seed 730, 1 game day / 288 ticks)

Command: `cargo run --locked -p harness -- --data-dir data`
(debug, `total_ms=55 215` latest run; all invariants pass — non-negative profile/venue/bot
balances, bot budgets, buyback guard, promo-aware caps and Quiet off-tape
privacy). Faza 4 adds 2 flash event kinds (`armory_drop`, `vault_flash_sale`),
2 boom templates (`charm_agent_boom`, `rifle_meta_boom`), 4 hero campaign
templates and a guaranteed daily market beat on top of the 12-hour weighted
slots; event/promo/boom starts also emit bounded profile notifications.
Campaign/event promo creation is bounded by the global promo cap and clearance
cap, and hero campaign templates skip SKUs already in Vault `FULL` intake so
they remain purchasable/buyback-eligible. Bounded moves remain: booms keep the
same climb/unwind caps, flash events keep clamped reference shocks, and daily
streaks award cosmetic titles only (no cash stipend). Public SSE notification
frames remain redacted to generic invalidation hints (private inbox via
`/api/me`), price-alert rules are capped at 60/profile, bounded idempotency
sets are pruned, and deterministic autonomous incoming partner offers (one per
profile/day, ≤8/tick) add no new money creation paths; public broadcast and
notification caps remain bounded on long worlds/catch-up.

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 7 787 | 8 176 | 9 949 |
| `catchup_7d_est_ms` | 54 509 | 57 232 | 69 643 |
| `snapshot_bytes` | 19 107 995 | 19 367 405 | 19 460 677 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` | 16 | 2 | -11 |
| `net_worth_cents` (excl. fixture) | 198 752 | 68 677 | 18 597 |
| `quiet_deals` / `quiet_volume_cents` / `quiet_share_bps` | 2 / 2 243 / 40 | 2 / 2 243 / 38 | 2 / 2 243 / 33 |
| `armory_passes` / `armory_redemptions` / `theme_fvm_change_bps` | 8 / 2 / 0 | 11 / 2 / 0 | 11 / 2 / 0 |
| `lots_created` / `lots_settled` / `lot_clearing_bps` | 16 / 9 / 5 625 | 17 / 15 / 8 823 | 17 / 12 / 7 058 |
| `prediction_volume_cents` / `resolved` | 623 751 / 1 | 857 922 / 1 | 1 153 281 / 1 |
| `credit_util_peak_bps` / `end_bps` / `outstanding_peak_cents` | 1 / 0 / 11 454 | 1 / 0 / 11 454 | 1 / 0 / 11 454 |
| `credit_open_loans` / `credit_repaid` | 0 / true | 0 / true | 0 / true |
| `bots_active` / `bot_actions` / `bot_coverage_bps` | 28 / 470 / 1 846 | 34 / 538 / 2 105 | 39 / 590 / 1 975 |
| `vault_full_episodes` / `vault_non_open_samples` | 3 / 3 896 | 2 / 3 897 | 2 / 3 894 |
| `league_rows` / `league_profile_score_cents` | 24 / -1 248 | 27 / -1 323 | 27 / -1 403 |
| `regime` / `active_events` | recovery / 4 | recovery / 4 | recovery / 4 |
| `news_articles` / `gazette_issues` | 22 / 0 | 25 / 0 | 28 / 0 |
| `campaigns_active` / `campaigns_total` | 5 / 11 | 5 / 11 | 5 / 11 |
| `promos_active_peak` / `promos_active_end` | 32 / 30 | 32 / 30 | 32 / 30 |
| `booms_seen` / `active_boom_kinds` | 1 / rifle_meta_boom,sticker_boom | 1 / rifle_meta_boom,sticker_boom | 1 / rifle_meta_boom,sticker_boom |

Stress scenarios and the dedicated Sticker Boom lifecycle/promo-loop probes
are unchanged (corner entry/exit 33/33 casual-standard, 66/66 hardcore; flood
10 units sold, full reached, open→limited; boom peak rise 5 299 bps / end move
0 bps; promo loop best net -36¢ with 0 bot quotes above caps). The long-run
table below is the pre-F4 14-day baseline; release gates re-run the long
harness separately.

## Faza 2 storefront/card parity (no economic rule change)

- **Presentation/DTO only:** the shared `SkinCard`, CS.MONEY-style Market/Vault
  detail layouts, Inventory Storage grid and purple heroes change frontend
  rendering plus additive read-only DTO fields (`preview_float_micro`,
  `preview_wear`, `preview_edition`, `preview_stickers`, `delivery_lock_ms`,
  `promo_purchase`) and additive Market/Vault/Inventory list filters/sorts
  (`only_listed`/`has_ask`, `below_steam`, `promo`, `price_to_steam_asc`,
  inventory wear/edition/float range). No pricing, fees, lock duration, promo
  guard (R14), buyback or matching rule changed: `delivery_lock_ms` reads the
  existing effective purchase lock, `promo_purchase` mirrors existing engine
  markers, and preview fields select deterministic existing asks/retail
  instances.
- **Deals API:** `GET /api/vault/deals` adds a real-discount `Cases & Capsules`
  row alongside Knives below $X (ceiling derived from returned knife/glove sale
  prices), Sticker Boom, Best Deals and Under $5; all rows still come from
  live discounted Vault stock. Deterministic engine/server suites and the
  economic riskless-loop table are unaffected; no new money path exists.

## Headless harness

Implementation: `crates/harness/src/` (`lib.rs` for the library API,
`main.rs` for the thin `vault730-harness` CLI, `agent/` for the
scripted-agent simulation, `stress.rs` for corner/flood stress scenarios,
`boom/` for Sticker Boom and promo-loop scenarios).
It loads the committed `data/` files through the domain parsers, builds pure
engine worlds (`engine::world::initialize_new_world`) and never uses HTTP or a
database.

```sh
# Short CI suite: 1 game day (288 ticks) per difficulty, seed 730.
# Release mode is used for the full 38k-SKU catalog (debug exceeds CI budget).
cargo run --locked --release -p harness -- --data-dir data
make harness

# Long release suite: 14 game days (4 032 ticks) per difficulty.
cargo run --locked --release -p harness -- --long --data-dir data
make harness-long

# Explicit override (1..=90 days).
cargo run --locked --release -p harness -- --data-dir data --days 7
```

Each difficulty run creates a scripted primary profile and a second collector
profile, unlocks service contacts, joins the league, buys an Armory pass,
makes Vault purchases, takes a small Lombard loan against collateral, creates
and clears a Bundle Lot, executes Quiet Desk indication deals, trades
predictions, trades a hot SKU on the Market, and redeems reachable Armory
offers while the deterministic bot ecosystem (finite-capital market makers,
flippers, snipers, collectors, whales, cohorts, unboxers and analysts) runs the
normal tick pipeline. The harness asserts non-negative profile/venue/bot
balances, bot weekly budgets, the Vault buyback guard on sampled SKUs, that
Quiet settlements append no public tape entries, that promo-aware bot caps
hold in the active and post-expiry cooling probes, and runs the shared
cross-venue invariant registry (`engine::invariants`,
`crates/harness/src/invariants.rs`, reused by T58) on final agent,
stress, Sticker Boom and promo-loop worlds, reporting
`invariants_runs`/`checks`/`scope_skus`/`samples` in metrics.

### Long run — release, seed 730, 14 game days / 4 032 ticks

Command: `cargo run --locked --release -p harness -- --long --data-dir data`
(final Trade+Catalog+perf integration run: `total_ms=59 544` / 59.5 s
including all three difficulties, stress scenarios and the dedicated Sticker
Boom/promo-loop lifecycle scenarios; the `sim_ms` column is per-difficulty
engine time).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 18 117 | 18 540 | 18 609 |
| `catchup_7d_est_ms` (from throughput) | 9 058 | 9 270 | 9 304 |
| `snapshot_bytes` | 22 993 748 | 23 672 474 | 24 019 611 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` (scripted profile) | -241 | -324 | -412 |
| `net_worth_cents` (scripted profile, bankroll excluding injected fixture) | 195 279 | 65 368 | 15 205 |
| `quiet_deals` / `quiet_leaks` | 4 / 0 | 4 / 0 | 4 / 0 |
| `quiet_volume_cents` / `quiet_share_bps` | 4 885 / 11 | 4 885 / 11 | 4 885 / 10 |
| `armory_passes_bought` / `armory_redemptions` | 26 / 11 | 36 / 17 | 36 / 17 |
| `armory_theme_fvm_change_bps` | -4 310 | -4 480 | -4 442 |
| `lots_created` / `lots_settled` / `lot_clearing_bps` | 221 / 144 / 6 515 | 223 / 146 / 6 547 | 212 / 178 / 8 396 |
| `prediction_volume_cents` | 3 310 137 | 4 618 580 | 6 196 592 |
| `prediction_trades` / `prediction_resolved` | 747 / 11 | 988 / 11 | 1 000 / 11 |
| `credit_utilization_peak_bps` / `credit_utilization_end_bps` | 1 / 0 | 1 / 0 | 1 / 0 |
| `credit_outstanding_peak_cents` | 11 454 | 11 454 | 11 454 |
| `credit_liquidations` / `credit_open_loans` / `credit_repaid` | 0 / 0 / true | 0 / 0 / true | 0 / 0 / true |
| `injected_external_inflow_cents` (credit fixture) | 49 800 | 49 800 | 49 800 |
| `bots_active` / `bot_bankruptcies` / `bot_actions` | 28 / 0 / 2 416 | 34 / 0 / 2 994 | 39 / 0 / 3 462 |
| `bot_coverage_bps` (two-sided among quoted open books) | 1 578 | 1 860 | 1 739 |
| `vault_full_episodes` / `vault_non_open_samples` | 11 / 48 453 | 10 / 45 950 | 10 / 47 028 |
| `league_rows` / `league_score_range_cents` | 24 / 1 261 028 | 29 / 133 031 | 29 / 126 443 |
| `league_profile_score_cents` | 0 | 0 | 0 |
| `regime` / `active_events` | fear / 3 | fear / 3 | fear / 3 |
| `news_articles` / `gazette_issues` | 237 / 2 | 214 / 2 | 219 / 2 |
| `campaigns_active` / `campaigns_total` | 5 / 64 | 5 / 64 | 5 / 64 |
| `promos_active_peak` / `promos_active_end` | 32 / 29 | 32 / 28 | 32 / 28 |
| `booms_seen` / `active_boom_kinds` | 28 / capsule_boom,sticker_boom | 28 / capsule_boom,sticker_boom | 28 / capsule_boom,sticker_boom |

### Short CI run — debug, seed 730, 1 game day / 288 ticks

Command: `cargo run --locked -p harness -- --data-dir data` (final
Trade+Catalog+perf integration run: total 45.9 s wall time; bounded for CI).

| Metric | Casual | Standard | Hardcore |
| --- | ---: | ---: | ---: |
| `sim_ms` | 7 428 | 8 122 | 7 731 |
| `snapshot_bytes` | 19 007 638 | 19 233 722 | 19 278 345 |
| `time_to_first_profit_ticks` | 24 | 24 | none |
| `realized_profit_cents` | 16 | 2 | -11 |
| `net_worth_cents` (excluding injected fixture) | 198 752 | 68 460 | 18 380 |
| `quiet_deals` / `quiet_volume_cents` / `quiet_share_bps` | 2 / 2 243 / 35 | 2 / 2 243 / 36 | 2 / 2 243 / 34 |
| `armory_passes` / `armory_redemptions` / `theme_fvm_change_bps` | 8 / 2 / -19 | 11 / 2 / -19 | 11 / 2 / 0 |
| `lots_created` / `lots_settled` / `lot_clearing_bps` | 16 / 9 / 5 625 | 17 / 15 / 8 823 | 17 / 12 / 7 058 |
| `prediction_volume_cents` / `resolved` | 623 751 / 1 | 857 922 / 1 | 1 153 281 / 1 |
| `credit_util_peak_bps` / `end_bps` / `outstanding_peak_cents` | 1 / 0 / 11 454 | 1 / 0 / 11 454 | 1 / 0 / 11 454 |
| `credit_open_loans` / `credit_repaid` / `injected_external_cents` | 0 / true / 49 800 | 0 / true / 49 800 | 0 / true / 49 800 |
| `bots_active` / `bot_actions` / `bot_coverage_bps` | 28 / 438 / 2 222 | 34 / 484 / 2 424 | 39 / 501 / 2 191 |
| `vault_full_episodes` / `vault_non_open_samples` | 3 / 3 931 | 2 / 3 901 | 2 / 3 881 |
| `league_rows` / `league_profile_score_cents` | 24 / -1 248 | 27 / -1 540 | 27 / -1 620 |
| `regime` / `active_events` | fear / 2 | fear / 2 | fear / 2 |
| `news_articles` / `gazette_issues` | 21 / 0 | 20 / 0 | 21 / 0 |
| `campaigns_active` / `campaigns_total` | 5 / 11 | 5 / 11 | 5 / 11 |
| `promos_active_peak` / `promos_active_end` | 32 / 31 | 32 / 32 | 32 / 32 |
| `booms_seen` / `active_boom_kinds` | 1 / collection_rally,sticker_boom | 1 / collection_rally,sticker_boom | 1 / collection_rally,sticker_boom |

### Stress scenarios (all difficulties)

Measured after the agent run (same seed 730; the flood scenario is identical
across difficulties because it creates a single-profile world; the
collection-scoped booms also make the corner scenario identical across
difficulties).

| Scenario | Metric | Value |
| --- | --- | --- |
| Corner / accumulation | `corner_sku` / `entry_impact_bps` / `exit_impact_bps` | casual/standard `crate-4007_stack` / 33 / 33; hardcore 66 / 66 |
| Vault flood (`collectible-6105_stack`, 120-unit minted stack, repeated 5-unit buybacks) | `flood_units_sold` | 10 |
| Vault flood | `flood_full_reached` | true (category reached `FULL`) |
| Vault flood | `flood_states_seen` / `flood_final_state` | `open->limited` / `limited` |

### Sticker Boom lifecycle scenario (seed 730, Standard)

Dedicated harness scenario (`crates/harness/src/boom/`): clears
the auto-bootstrapped boom, warms up bots, triggers `boom_sticker_boom`, then
advances through the mid-boom peak and the full unwind/end window. It asserts
bounded reference/FVM rise, FVM/meta/demand climb, public tape + bot activity,
promo tie-in campaign (using the actual rolled `discount_bps.actual_bps`, not
the template max), supply-wave reversion, and end reference/FVM/popularity
within 1 000/1 000/2 000 bps of pre-boom baseline and demand within 2 000 bps
(the popularity settle tolerance was recalibrated from 1 500 to 2 000 bps after
Phase B non-tradable/promo eligibility changes: the full-catalog run settles
~1 540 bps above pre-boom while still fading from the peak)
(the supply wave is capped to pre-boom target stock so it cannot create a new
`FULL` state, which injects fewer cooling SupplyChange signals). It is
identical in short and long runs because it is seed-driven.

| Metric | Value |
| --- | ---: |
| `targets` (sticker SKUs) | 24 |
| `pre_reference_cents` / `peak_reference_cents` / `end_reference_cents` | 368 / 563 / 368 |
| `peak_reference_rise_bps` / `end_reference_move_bps` | 5 299 / 0 |
| `pre_fvm_cents` / `peak_fvm_cents` / `end_fvm_cents` | 368 / 563 / 368 |
| `peak_fvm_rise_bps` | 5 299 |
| `category_popularity` pre → peak → end (bps) | 10 520 → 14 209 → 11 858 |
| target average `demand_bps` pre → peak → end | 9 877 → 12 916 → 11 549 |
| `tape_prints_during_boom` / `bot_actions_during_boom` | 249 / 365 |
| `supply_injected_qty` | 19 |
| `promo_campaign_active` / `promo_discount_max_bps` | true / 5 037 |

### Promo→Market/Buyback loop scenario (seed 730, Standard)

The same harness runs a deterministic promo purchase → purchase-lock →
Market sell (active window and post-expiry cooling) / Vault buyback preview
probe (`run_promo_loop_scenario`) on `sticker-103_stack`, asserting every open
bot buy order and bot wanted ad is at or below the shared promo-aware cap, no
guaranteed resale profit while the promo is active or immediately after expiry,
and no guaranteed buyback profit after the promo purchase.

| Metric | Value |
| --- | ---: |
| `sku` / `promo_id` | `sticker-103_stack` / `promo_00000001` |
| `discount_bps` / `sale_cents` | 5 000 / 1 167 |
| `active_market_proceeds_cents` / `expired_market_proceeds_cents` / `buyback_proceeds_cents` | 1 062 / 1 059 / 1 131 |
| `active_best_net_cents` / `expired_best_net_cents` / `best_net_cents` | -105 / -108 / -36 |
| `overhang_cap_cents` (post-expiry cooling) | 1 134 |
| `active_bid_cents` / `active_ask_cents` / `active_spread_bps` | 1 118 / 1 119 / 9 |
| `bot_orders_above_promo` / `bot_wanted_above_promo` / `bot_quotes_above_cooling` | 0 / 0 / 0 |
| `promo_active_after_lock` / `promo_expired_in_cooling_probe` | true / true |

## Quest, loot and event balance hardening (BL10)

- **Legacy contracts:** all live-state Legacy contracts (`legacy_3`, `legacy_6`,
  `legacy_8`, `legacy_9`, `legacy_10`) are now one-time (`repeatable: false`);
  event-accumulated Legacy contracts (`legacy_1`, `legacy_2`, `legacy_4`,
  `legacy_5`, `legacy_7`) remain repeatable and require fresh progress after
  re-accept. Content validation rejects any repeatable quest carrying a
  live-state objective. `legacy_4` Armory-sourced profit threshold is lowered
  from `$200` to `$50` (5,000¢), achievable within the `$100` per-profile
  Armory redeemable cap and covered by the real capped Armory sale test.
- **Generic quest loot:** generic pools are bounded to premium-adjusted unit
  value `10..=500¢` (`GENERIC_LOOT_*` domain constants; unit FVM for stackables,
  including the maximum float/pattern attribute premium for non-stackable
  uniques) before deterministic sampling, with content validation enforcing
  expected total ≤ 500¢ and worst-case `quantity × max premium-adjusted unit
  value` ≤ 1,000¢ against catalog seed and committed PriceBook references. The prior rare-sticker uniform lottery (~3.2k tradable SKUs,
  mean ~$7.92/unit, max $3,442.94, `camp_3_4` qty 2 EV ~$15.84) becomes a
  bounded band (~$1.48/unit mean, max $5/unit, `camp_3_4` EV ~$2.95 and
  worst-case $10) while staying deterministic per salt.
- **Events:** `case_discontinued` now withdraws remaining Vault stock and
  marks the selected active stackable case/capsule discontinued/finite: no
  restock, event/boom supply, campaign restock, promos or Vault buyback, while
  held copies remain tradable and openable. `weapon_balance_patch` applies
  signed buff(+)/nerf(-) category, target popularity and reference deltas with
  signed metadata; `pick_skus`/`collect_skus` sample the full filtered catalog
  pool deterministically instead of the first 64 lexicographic SKUs.

## Balance findings and calibration notes (Task 12 + Batch P)

- **Batch P config changes (`data/content/config.json`).** Promos: old
  `max_concurrent` 6, duration 1h–72h, stock 5–200, min discount 1000 bps,
  clearance 2500 bps; new `max_concurrent` 32 global live cap across
  active+scheduled campaign and clearance promos (clearance additionally up to
  `max_clearance_concurrent` 8),
  clearance 1h–48h, stock 5–250, min 1500, max 6500, clearance 5000, plus
  hero campaign controls (min 4 / target 5 / max 6, featured 4–5 SKUs,
  duration 6h–36h, restock targets 3 unique / 14 stackable below soft cap, 1
  upcoming, `promo_overhang_ms` 172800000 (2d post-promo bot cap cooling)).
  New `booms` section: enabled, 6h cadence, 12h–36h duration,
  max 2 active, effective cooldown `max(template.cooldown_ms, booms.cooldown_ms)`
  (2d by default), 50% bust follow-up, immediate bootstrap.
  `events.json` gained 9 `promo_campaigns` and 7 `boom_events` templates in
  Batch P (extended by Faza 4 to 13 `promo_campaigns`, 9 `boom_events`, 19
  flash events and 28 titles; see the Faza 4 refresh section above).
  `validate-content` and deterministic `gen-content` remain passing and
  byte-identical.
- **Promotions.** Fresh and hydrated legacy worlds auto-seed 4–6 active hero
  campaigns (plus 1 upcoming) mapped to real active SKU promos and stock
  top-ups; the global `max_concurrent` cap (32) is enforced across live
  active+scheduled campaign/clearance records and is never exceeded in
  stress/tick tests; 28–32 active promo records are typical (campaign rows +
  clearance). Campaigns rotate deterministically with countdowns/stock,
  retrying the next template on generation failure; natural upcoming→active
  activation sets `last_promo_at_ms` and emits signals. Hydration seeds
  without bumping/rolling back revision while preserving existing
  state/MIB/rules; only legacy-default promo config migrates and fresh
  bootstrap exposes the initial Sticker Boom in `active_event_kinds`/MIB.
  One shared promo-aware max-buy-price helper caps all bot/venue channels
  paying users: Market bids/takes and market-maker bid+ask (both capped
  consistently, measured spread 9 bps on the harness promo SKU), Wanted ads,
  BundleBuyNow/auction/liquidation lots (component-wise for multi-item lots),
  OTC desk bids and the negotiated sell band (`min_unit_price_cents..=
  max_unit_price_cents` is capped at the promo-aware bid, so negotiating to
  the top of the band cannot bypass it), Quiet counterparty Bid/general-deal
  valuations, and Exchange partner receipts. After promo expiry or early
  exhaustion a persisted per-SKU `promo_overhangs` window (`promo_overhang_ms`
  default 2d) ramps the cap linearly from the promo sale back to normal;
  early exhaustion clamps the promo record end so cooling starts immediately
  and never re-triggers at the original end timestamp (the persisted map is
  authoritative; promo history is a legacy fallback only). Over-cap bot
  quotes/ads are cancelled on activation and each tick. Legacy hydration
  defers cancellations/refunds to the first tick. Market flipping of promo
  items remains possible as gameplay, but bots do not pay above the
  active/cooling cap and the harness promo-loop probe is negative in both the
  active window (-105¢) and immediately after expiry (-108¢), best net -36¢
  including buyback, with 0 bot quotes above promo/cooling caps. Engine tests
  cover active/expired Market, OTC (quoted and negotiated top-of-band), Quiet
  Bid, Wanted (active plus configured-long post-expiry probe), and active
  BundleBuyNow (single/multi-item), auction bids, liquidation bids and
  Exchange valuation, plus the linear persisted cooling formula and the
  early-exhaustion original-end regression; R14 buyback guard and
  promo-purchase marker (including across locker moves) remain enforced;
  promo checkout and campaign stock depletion are covered by engine/server
  tests. Lot House and Exchange post-expiry cooling are not separately
  exercised yet (they share the same helper; active-window caps are tested).
- **Booms.** Sticker/capsule/case/knife booms climb gradually (+20–80%
  reference/FVM, strong meta/demand, bot volume and public tape), force their
  tied promo campaign live, and unwind naturally: growth shocks stop at 60%,
  non-bust booms only apply bounded downward reference cooling (never upward
  shocks), busts apply no unwind reference shocks, meta/demand mean-revert,
  and the unwind supply wave is hard-capped strictly below SKU hard caps and
  category unit/FVM/house-share caps so it never creates a new `FULL` state.
  Collection booms scope FOMO/meta/demand/opening-frenzy and supply to the
  rolled collection without bumping category popularity. The lifecycle
  scenario ends at +0 bps reference/FVM move after a +5 299 bps peak, with
  category popularity +12.7% and demand +16.9% vs pre-boom baseline (fading
  from peak +35.1% popularity / +30.8% demand after the capped 19-unit supply
  wave). Over 14 days the scheduler produced 28 booms/busts (cap 2
  concurrent), kept 5 active hero campaigns/28-29 end promos live, and the
  long-run armory theme FVM move settled at -4 310..-4 480 bps; Vault `FULL`
  episodes stayed bounded at 10-11 per difficulty after the catalog expansion
  (3/2/2 in the 1-day run), with buybacks reopening normally through the
  existing hysteresis path and balances/bot budgets staying non-negative.
- **Earlier Task 12 calibration notes below remain applicable** (no-arbitrage
  guard, Quiet Desk fixture, Armory/credit fixtures, market/robots/league
  structure). The harness still asserts non-negative profile/venue/bot
  balances, bot budgets, the Vault buyback guard on sampled SKUs, Quiet
  off-tape privacy and the boom lifecycle bounds.

## Release performance measurements (R11)

Measured on the development container. Final Trade+Catalog+perf integration
run: `cargo test --release -p engine --test sim_flow throughput_budget --
--nocapture` (`1 806 ms` 1 game day, `11 204 ms` 7-day catch-up; isolated
pre-Trade+ perf run measured `1 487 ms` / `9 452 ms`). These R11 numbers and
the historical `≤ 12 s` / `≤ 2.5 s` engine budgets are measurements of the
curated 4,108-SKU test world, not the production `data/` catalog. The active
hardware-calibrated `sim_flow` release guards are wider than the historical R11
numbers: `≤ 15 s` for the x1000 one-day batch, `≤ 90 s` for 7-day catch-up and
`≤ 420 s` for 30-day catch-up (see `docs/TESTING.md`).

The server perf test (`crates/server/tests/perf.rs`) runs the current
38,330-SKU production catalog (seed 730, 1,000 active agents) and has separate
full-catalog release budgets: 7-day offline catch-up `≤ 600 s`, x1000 one-day
batch `≤ 120 s`, canonical JSON snapshot `< 96 MiB`, and compressed stored
snapshot `< 32 MiB`. Measured full-catalog release runs after the container-EV
hot-path fixes: 7-day catch-up `222.6–314.6 s`, one-day batch `37.2–56.9 s`,
canonical JSON `59,126,450 B` (~56.4 MiB), compressed snapshot `4,184,687 B`.
The 38,330-SKU catalog is 9.3× larger than the curated world, and the A4
full-catalog stage profile measured on the earlier full-catalog workload was
already ~65 ms/tick (~131 s per 7-day catch-up). That A4 reference predates the
later supply/bot/model feature load and the container-EV hot-path fixes, so it
is not a direct like-for-like target for the current catch-up run; the current
measured `222.6–314.6 s` range (~110–156 ms/tick average) reflects that heavier
workload and shared-host variance, and the `≤ 600 s` budget keeps ~2× headroom.
In either case the curated `≤ 12 s` / `≤ 2.5 s` budgets are not reachable for
the full-catalog scenario without changing the scenario.

| Check | Final measured | Budget / note |
| --- | ---: | --- |
| 7-day offline catch-up (2 016 ticks, x1) | **11 204 ms** curated engine test (pre-Trade+ 9 452 ms); **222.6–314.6 s** full-catalog server perf | historical R11 curated engine ≤ 12 s, active `sim_flow` release guard ≤ 90 s; full-catalog server perf ≤ 600 s |
| x1000 game-day tick batch (288 ticks) | **1 806 ms** curated engine test (pre-Trade+ 1 487 ms); **37.2–56.9 s** full-catalog server perf | historical R11 curated engine ≤ 2.5 s, active `sim_flow` release guard ≤ 15 s (debug ≤ 120 s); full-catalog server perf ≤ 120 s |
| Snapshot JSON size | curated harness **~19.0–19.3 MB** 1-day / **~23.0–24.0 MB** 14-day; full-catalog 7-day **~56.4 MiB** canonical JSON | bounded histories; full-catalog server perf asserts `< 96 MiB` canonical JSON and `< 32 MiB` compressed stored snapshot (`4.18 MB` measured) |
| Snapshot encode (`serde_json::to_vec`, average of 5) | **13 ms** (12 ms) curated; **105–165 ms** full-catalog canonical JSON | small; snapshot row fits JSONB comfortably |
| Snapshot decode (`from_slice` + `World::from_snapshot_value`) | **85 ms** (87 ms) curated; **640–846 ms** full-catalog | load once at startup |
| In-memory `WorldStore` save + load | **68 ms** (54 ms) curated; **162–194 ms** full-catalog | includes move/clone of snapshot value in test |
| 30-day offline catch-up (engine test, existing evidence from Task 11) | 46.09 s | historical R11 release ≤ 60 s; active `sim_flow` release guard ≤ 420 s (debug ≤ 600 s); `cargo test --release -p engine --test sim_flow release_30_day --ignored --nocapture` |
| T48 1,000-agent staged scheduler (24 ticks, 100 actions/tick, debug) | **17.8–19.9 s** (`speed_fairness` debug runs; 100 agent slots visited/tick at both 1k and 2k active) | test asserts debug < 60 s, release < 8 s; bounded 48-SKU book and ≤256 quiet inventory visits/tick |

Snapshot histories are bounded as described in `docs/ARCHITECTURE.md` (Global
Tape 5 000, 500 tick candles/SKU, 100 recent trades/SKU, 1 000 terminal market
orders, ledger tail 5 000, per-profile journal/notifications/story/contact
messages/progression history, regime/index history 600, whale alerts 200,
float estimates 120, quiet ledger/leaks, lot bid history, latest Offline Report
per profile, watchlist seen-promo history). These bounds keep 7-day and
14-day curated snapshots bounded (~19–24 MB with the expanded 4,108-SKU
catalog, as in the table above) and the 38,330-SKU full-catalog 7-day snapshot
at ~56 MiB canonical JSON / ~4.2 MB compressed without unbounded growth during
long catch-ups.

### Stage A baseline (A0, HEAD 5633eeee)

Release benchmark `cargo test --release --locked -p server --test perf_stage_a
-- --ignored --nocapture` (full `data/`, seed 730, 1 000 active agents, 900
single ticks, dev container): mean tick **748.9 ms**, p50 **396.9 ms**, p95
**1 896.4 ms** (1.90 s), p99 **3 774.1 ms** (3.77 s), max **4 396.4 ms**; first
100 vs last 100 mean ticks **295.4 → 1 168.8 ms** (**3.96×** trend). Snapshot
grew from **31.3 MB** JSON / **2.69 MB** compressed at tick 100 to **48.5 MB**
JSON / **3.82 MB** compressed at tick 900. The 900-tick benchmark test wall time
was **~678.6 s** (11m19s), so this test stays ignored for routine runs.

### Snapshot persistence efficiency and tick coalescing (P1-2 / H-1)

- **Cadence trade-off:** ticker tick boundaries previously persisted the full
  snapshot on every boundary; at high speed (~250 ms ticker) that approaches
  four full JSONB writes per second. Tick-only saves now coalesce through a
  single-flight, latest-wins worker at `TICK_PERSIST_INTERVAL_MS` (default
  **15 000 ms**), reducing steady-state high-speed tick write attempts by up to
  ~60× and bounding them to one save per interval with O(1) pending memory.
  Mutations, idle-session end, operator reset, catch-up checkpoints (every 200
  ticks), catch-up completion and shutdown remain immediately durable; a hard
  crash can lose at most the tick-only interval window. Failed coalesced tick
  saves mark readiness failed and retry with bounded exponential backoff
  (base cadence doubling up to 30 s; first failure warns, later retries debug);
  stale coalesced saves are dropped and retried latest (no client error).
- **Lock hold reduction (debug workspace measurement, fresh catalog world
  ~13.3 MB JSON):** `World::clone` (with `Arc<CatalogIndex>`, removing ~6 ms
  of deep catalog-index copy) measured ~15–20 ms in debug; `serde_json` value
  conversion measured ~229 ms and serialized-payload fingerprint/byte
  counting ~337–364 ms. Before P1-2 the lock-held prepare path did value
  conversion plus fingerprint serialization (~570 ms debug) under the world
  mutex; now the world mutex is held only for the snapshot clone (~15–20 ms
  debug, ~30× less) and serialization/fingerprinting/save run off the lock
  and off the async executor. Release build snapshot encode remains ~13 ms
  (table above) and `tests/perf.rs` now also prints `world_clone_avg_ms`,
  `snapshot_to_value_avg_ms` and `snapshot_fingerprint_avg_ms`; exact
  serialized bytes still match `serde_json::to_vec` and stay within the
  full-catalog budget (`< 96 MiB` canonical JSON, measured `59,126,450 B` for
  the 7-day 38,330-SKU world; compressed stored snapshot `< 32 MiB`, measured
  `4,184,687 B`; verified by `api_persistence_efficiency.rs` and the perf
  test).
- **Instrumentation:** `AppState::persistence_metrics()` exposes save
  attempted/succeeded/failed/skipped-unchanged/skipped-stale, tick
  requests/coalesced/flushes, last total/serialize/store-save ms, serialized
  bytes, and save/world lock wait & hold last/max ms for `/api/ready` health,
  logs and the `/api/metrics` endpoint. The new server integration
  suite `crates/server/tests/api_persistence_efficiency.rs` validates
  coalescing with a fake clock and live worker, stale-save safety, bounded
  retry backoff/readiness, shutdown drain, snapshot round-trip parity,
  reset/save readiness ordering and concurrent request/tick stress.

Heartbeat/catch-up SSE throttling is covered by the Task 11 server tests
(`api_sim.rs`); the Task 12 HTTP journeys also verify deferred catch-up
completes and produces an Offline Report.

## Earlier Task 18 verification (pre-Batch P, 2026-12-21)

The long release harness was re-run on the final branch commit:

```sh
cargo run --locked --release -p harness -- --long --data-dir data
```

Result: exit 0, seed 730, 14 game days / 4 032 ticks per difficulty;
`total_ms=68 117`, wall time 120.24 s including a 52.10 s release rebuild and
measured while the Playwright E2E suite was running concurrently. Per-difficulty
`sim_ms` was casual 19 108, standard 23 841, hardcore 24 120 (release). All
deterministic agent metrics match the Task 12 long-run table above exactly:
realized profit −256/−327/−404¢, net worth 193 806/63 978/15 745¢, 4 quiet
deals / 0 leaks per difficulty, Armory passes 26/36/36 with theme FVM −174 bps,
lots cleared 9 121/9 567/9 716 bps, predictions 11 resolved with volume
3 195 384/4 635 099/6 196 592¢, credit peak outstanding 58¢ / 1 open healthy
loan / 0 liquidations, bots active 28/34/39 with 0 bankruptcies and two-sided
coverage 17–21%, league cohorts 24/29/29 rows with the profile score 0 by R4,
regime `fear`, 2 Gazette issues. Stress scenarios were identical across
difficulties: corner entry/exit impact 39 bps, flood 10 units sold reaching
category `FULL` (`open->limited`, SKU final `limited`; the full
`FULL->REOPENING->OPEN` cycle is covered by engine intake tests).

The targeted no-arbitrage suite (`crates/engine/tests/riskless_loops.rs`) passed
5/5, and the full workspace suite passed 370 tests (0 failed, 3 ignored) with
the release perf test passing its release assertions. Inspection conclusion:
no riskless loop, no bot bankruptcy avalanche, Vault flood states behave as
designed, league scores exclude external inflows, and predictions/credit/lots
remain within their budgets. No `data/content/config.json` or content-pack
default was changed. The earlier Task 12/18 fixture-depth notes (0¢ Quiet cut,
58¢ loan utilization 0 bps, 0 scripted Armory redemptions) were resolved in
cleanup Batch A; fix round 1 removed all direct market-price mutation from the
Quiet harness, booked the collateral fixture as explicit injected external
inflow, and made the scripted loan actually repay (short/long metrics tables
above reflect the final deterministic values), with leak, redemption and
repayment/liquidation behavior also covered by targeted engine tests. `validate-content` and deterministic `gen-content`
remain byte-identical.

Short CI harness (`cargo run --locked -p harness -- --data-dir data`)
also passed (exit 0, `total_ms=28 807`, wall 29.03 s). An isolated idle re-run
of the release performance benchmark
(`cargo test --release -p server --test perf -- --ignored --nocapture`,
9.76 s test wall) measured: 7-day offline catch-up **7 994 ms** for 2 016 ticks,
x1000 game-day tick batch **1 460 ms** for 288 ticks, snapshot **8 298 607
bytes**, encode **10 ms**, decode **76 ms**, in-memory save+load **49 ms** —
all within the release test budgets and consistent with the Task 12 table
above (a concurrent-load run reported 11 911 ms / 2 158 ms; the idle run is
the release evidence).

## Economy-depth release measurements (T58/T60, full 38,330-SKU catalog)

Measured on the final economy-depth branch with the committed release config
(`population.enabled=true`, default 1,000 active agents, 2,000 stress) and
seed 730. Full-catalog release harness short run (1 simulated day per
difficulty, 15/15 invariant checks passing;
`cargo test --locked --release -p harness --test full_harness
machine_readable_harness_summary_serializes_invariant_matrix -- --ignored
--nocapture`, `total_ms=489,156`):

| Difficulty | `sim_ms` | Snapshot uncompressed | Snapshot compressed (stored) | Wealth participants / Gini / top1 / top10 | Supply growth |
| --- | ---: | ---: | ---: | --- | ---: |
| casual | 111,654 | 39,034,226 B | 3,239,921 B | 998 / 6,329 bps / 92 bps / 5,543 bps | 0 bps |
| standard | 105,501 | 39,032,403 B | 3,238,566 B | 998 / 6,332 bps / 92 bps / 5,544 bps | 0 bps |
| hardcore | 105,231 | 39,032,374 B | 3,238,882 B | 998 / 6,333 bps / 92 bps / 5,544 bps | 0 bps |

Sticker Boom lifecycle with the normal scheduled event mix: 24 targets,
reference 954 → peak 1,180 → end 932 cents (peak rise 2,369 bps, end move
−231 bps), popularity 9,985 → 13,383 → 9,041 bps, demand 10,000 → 10,107 →
10,255 bps, 6,735 tape prints, 10,195 bot actions, 23 supply injected, promo
active (max discount 4,913 bps), event mix 19:6:5:0. Stress runs passed 30/30
checks per difficulty (108,920 sampled checks each; corner entry/exit impact
−35/2,000 bps, flood `full_reached=true` immediately with 0 units sold under
the 1,000-agent starting world).

Production verification after the P0 release + write-choke fix (seed 730,
1,000 active agents, PostgreSQL single writer):

- tick latency before round 2: 2,929 ms first tick; after performance round 2:
  334 ms first tick, then 235 ms and 195 ms steady-state ticks (250 ms tick
  deadline target; first tick remains above target at 334 ms);
- screener cold read 2,634 ms before round 2 → 1,502 ms after, warm cache
  50 ms;
- snapshot checkpoint: 6,722,934 B serialized / ~657 KB stored compressed at
  the release checkpoint (codec v2 zstd; 32 MiB stored-byte alert threshold);
- world reset + seed 730 initialization: 2.76 s; `/api/health` catalog counts
  17,969 base items / 38,330 SKUs / 473 containers; `/api/ready` writer lock
  healthy.

The 1k/2k scale snapshot budgets in T58 are measured on the curated fixture
(full-catalog short harness snapshots above are ~39.0 MB uncompressed /
~3.24 MB compressed); full-catalog 1k/2k extrapolation remains a documented
risk for T62/follow-up, not silently claimed as measured.
