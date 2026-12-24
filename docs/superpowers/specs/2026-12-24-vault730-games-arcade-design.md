# VAULT730 Games Arcade — Design

Date: 2026-12-24
Status: Proposed (awaiting user approval)
Scope: A games layer inside VAULT730: Upgrader, ~100 game cases, Case Battles against bots, and the directly related history/feed/season/progression surfaces.

## 1. Intent

VAULT730 is a single-player, deterministic CS2 skin-market simulation. Players already
trade on an order-book Market, buy/sell from the VAULT730 storefront, open the 482
Valve containers, and use Trade-Up contracts. The goal is to add the kind of games found
on modern CS2 case sites, but as first-class citizens of the same simulated economy:

- **Upgrader**: stake up to 20 inventory items for a single, more valuable target item,
  with an explicit chance derived from server values, a 5% house edge, and an 80% cap.
- **Game cases**: about 100 curated/seasonal cases across explicit odds families
  (regular, 1%, 5%, 10%, 50/50, 0.1% ultra rare), bought from the house and opening into
  the real inventory.
- **Case Battles**: the player competes against 1–3 economy bots in a deterministic,
  instantly resolved case-opening battle; the winner takes all opened items.
- Related surfaces: seasonal/event case rotation, Case of the Day, result actions,
  public live-drop feed, personal history and deterministic audit/replay, game stats,
  Arcade Pass/season missions/game-owned achievements & titles, derived leaderboards,
  watchlist/Wanted match alerts and preferences/favorites.

Everything is simulated. There is no real money, crypto, payments, Steam integration, or
external service. A "house edge" is only an internal sink/EV parameter.

## 2. Goals

1. One economy: games use the existing **Vault wallet** (`Wallet::Vault`) and the existing
   inventory (`ItemInstance` / `ItemStack`). Game outcomes are normal catalog items that
   can be sold on the Market, Vault buyback, lockers, trade-ups, etc.
2. Server-authoritative values and odds: chance, drop rolls, target values, entry fees,
   and winners are computed in the Rust engine. The browser only renders server results.
3. Determinism and persistence: every operation is seed/serial derived, atomic,
   idempotent where exposed as HTTP mutations, survives snapshot save/restart/hydration,
   and keeps old snapshots and golden fixtures valid when no games have been played.
4. Transparent odds and economics: every case exposes its explicit drop table, price,
   live estimated EV/RTP, and family; Upgrader shows stake value, target value, house
   edge, computed chance, max 80% cap, and exact roll in history. No hidden or dynamic
   odds.
5. Fun and breadth: 100 authored/generated cases across the requested families and pool
   types (56 percentage-based; standard covers all 6 rarity tiers and knife-only/glove-
   only/etc. focuses), seasonal/event rotation and Case of the Day, fast bulk opening up
   to 100, mathematical random Case Battles in `highest` and `underdog` modes, upgrader
   presets/favorites/auto-upgrade ladder, result sell/list actions, EV calculator/replay,
   favorites/preferences, Arcade Pass/season missions/achievements/titles/leaderboards,
   and watchlist/Wanted alerts.
6. No exploits: no free-money loop, no promo-laundering through games, no bypassing item
   locks/escrow/collateral, no unfunded bot stakes, no unbounded snapshot growth.
7. Mathematical randomness everywhere: every drop/roll/battle outcome comes from explicit
   integer probabilities and independent deterministic stream draws; nothing predetermines
   winners or skews modes; all cosmetic progression rewards never create EV.

## 3. Non-goals and anti-goals

- No real-money gambling, deposits, withdrawals, payment providers, KYC, or external APIs.
- No second currency or second inventory. No "game coins" and no synthetic items outside
  the catalog.
- No modifying the 482 existing Valve containers or their drop tables; those remain in
  Container Bay. Game cases are a separate game content artifact.
- No human-vs-human networking, chat, matchmaking queues, or persistent pending battle
  rooms in v1. Battles resolve atomically in one engine call; the client animates the
  returned result.
- No best-of-3/5 battle variants, themed/restricted battle modes, bot difficulty tiers
  or 2v2/team battles in v1 (excluded request item 8); supported battles are free-for-all
  Highest or Underdog: 1v1, 3-player (player + 2 bots) or 4-player (player + 3 bots).
- No simulated responsible-play budget/session-limit/self-exclusion controls in v1
  (excluded request item 10).
- No balance top-up in Upgrader in v1 (stake is inventory items only). Adding balance
  later must reuse the same value/basis rules.
- No autonomous bots playing game cases/upgrader/battles in v1. Bots participate only
  as opponents in player-initiated Case Battles.
- No borrowing/credit/promo eligibility for game purchases or stakes.
- No fake live feed items: the feed contains only real recorded game results.
- No cash, item, free-case or credit rewards from Arcade Pass/missions/achievements
  (cosmetic titles/badges only).
- Anti-goals: creating cash or items from nothing, double-spending on retry/restart,
  breaking Market/Vault pricing or promo buyback protections, turning games into a
  risk-free conversion path for promo-priced inventory, or predetermined/rigged battle
  outcomes.

## 4. Constraints from the current system

- `crates/domain` is pure vocabulary/schema; `crates/engine` is pure deterministic logic
  over `World`; `crates/server` is thin HTTP/SSE; `crates/importer` owns offline artifacts.
- All runtime randomness comes from `StreamRng::derive(world.seed, stream_label, serial)`
  and serials persisted in the world. No wall-clock randomness in outcomes.
- World time is virtual game time (`world_time_ms`); locks use game time. Mutations
  receive `now_ms` for real timestamps/notifications.
- Snapshot schema is `WORLD_SCHEMA_VERSION = 1`; compatibility relies on `serde(default)`
  and `skip_serializing_if`. A `World` field that is skipped when empty keeps the golden
  snapshot fixture unchanged until games are used.
- Existing item lifecycle primitives must be reused: lock/escrow/collateral checks,
  stack consumption with basis allocation, instance minting (`mint_instance` /
  `mint_stack`), provenance, auto-file, MIB supply/attention signals, notifications,
  journal, ledger/treasury helpers, safe bot minting; games do not add quest
  `ProgressEvent`/ObjectiveKind variants in v1.
- Existing API conventions: session cookie auth for player mutations, `X-Idempotency-Key`,
  structured error envelopes and error-code index in `docs/API.md`, revision/tick SSE
  invalidation, deterministic tests, web route-level code splitting and bundle budgets.
- Test fixture `testdata/curated/` has only ~550 base items. Games definitions must not
  break it: game data is loaded from a separate optional artifact, not added to the
  required core content pack.

## 5. Approaches considered

### A. Layered Games module + separate offline `data/games.json` artifact (chosen)

- New engine module `crates/engine/src/games/` with game content catalog, game state,
  case opening, upgrader, battles, validation and read models.
- `data/games.json` is a generated, committed, offline artifact (like the PriceBook
  pattern) validated fail-closed by the server if present, produced and checked by importer
  CLIs. Existing catalog/content/pricebook files are untouched.
- New server routes `/api/games/*` and a new web `/games` hub. Existing containers, Vault,
  Market, Trade-Up pages are untouched except navigation/links and shared components.
- Trade-off: a new schema, generator, loader and engine module; in exchange, the real
  catalog stays clean, curated tests remain isolated, seasonal/battle/EV metadata fits
  naturally, and games can be regenerated/validated independently.

### B. Extend the catalog's Container system with ~100 synthetic containers (rejected)

- Add game cases as catalog containers and reuse `open_containers`.
- Rejected because: (1) catalog is source-pinned to the real CS2 dataset and is validated
  for provenance; synthetic cases would pollute it; (2) regenerating the 54 MB catalog
  and fingerprints for non-Valve content is noisy; (3) containers lack seasonal windows,
  EV/RTP disclosure, battle metadata, and direct-wallet purchase semantics; (4) upgrader
  and battles still need a new engine module, so the saving is minimal.

### C. Standalone game service with its own state (rejected)

- Rejected because the requirement is explicitly that the games are part of VAULT730's
  economy; a second wallet/inventory would duplicate the domain, snapshot and economy.

## 6. Decisions and numeric rules

These are fixed for implementation. Values that are implementation constants are listed
here so content, docs, UI and tests agree.

### 6.1 Wallet, pricing and cash accounting

- Games debit and credit **only `Wallet::Vault`**; Market wallet is not used. Game
  winnings are items, not cash; games never credit a wallet.
- Case purchase / battle entry fees are debited from the player's Vault wallet and
  booked as Vault house revenue through the existing house-treasury/ledger conventions
  (new ledger reason strings or equivalent). No promo, credit or rakeback applies.
- Game cash intake must not create or destroy money silently: the exact player/bot debit
  equals the house treasury/ledger increase.
- **Intrinsic game value** is the single valuation contract for Upgrader stakes,
  target/prize expected value, case generation EV/RTP and results. It excludes sticker
  uplift and provenance premium entirely (closes sticker/provenance conversion loops):
  - Stackable SKU/unit: usable PriceBook/FVM reference price (see reference-price rule
    below), no sticker/provenance.
  - Unique instance: `base_reference * (10_000 + float_premium_bps +
    pattern_premium_bps) / 10_000` half-up, using the actual rolled `float_micro` /
    `pattern_tier` and the existing `vault::pricing` caps/premium functions; no sticker
    or provenance premium.
  - Unique SKU expected prize value: same formula with expected float premium under the
    real engine float distribution (`FloatTailWeights::DEFAULT` weighted tails) over
    that variant's bounds/wear band and expected pattern premium under `pattern_for`
    rules (authored phases + Doppler/Fade/Case Hardened/Crimson Web probabilities +
    `crafting.unique_pricing` caps). One shared implementation (engine helper used by
    importer; importer already depends on engine) and parity test; known small
    rounding/collision-reroll approximation is documented and tested by empirical
    sample mean tolerance, never duplicated as a second formula.
  - No-float/vanilla unique SKUs (null wear/min/max bounds; 40 vanilla knives) are
    **excluded** from case drops and Upgrader targets; they must never be minted
    through the unique-float roller (no phantom float premium).
  - PriceBook rule: only SKUs with a usable real PriceBook reference/quote (positive
    live/reference/median price, not fallback `1`, not unavailable/illiquid;
    suggested-only rows are excluded from game pools/targets by default and flagged if
    ever exposed in the picker) are eligible. Runtime EV/RTP uses the same server price
    source; docs disclose FVM-estimated EV vs actual buyback proceeds after margin/fees.
  - Stickers and provenance on staked items are ignored for stake value and remain on
    the consumed item; fresh game prizes have no stickers and inactive provenance.
    Actual delivered items still display `instance_value_cents` in inventory/Market,
    but all game chance/EV/basis math uses intrinsic value only.
- All arithmetic uses checked/saturating integer helpers (`i128` for products) and floors
  unless stated otherwise. Bounded constants:
  - Upgrader house edge: **500 bps (5%)** (fixed constant).
  - Upgrader max chance: **8000 bps (80%)**; min eligible raw chance: **100 bps (1%)**.
  - Upgrader max stake: **20 item units** per request.
  - Case bulk open: 1..=100 units per request (max 100 at once).
  - Battle seats: 1..=4 (player + 1..=3 bots); rounds/cases: 1..=5.
  - Max case drop-table entries: 24 per case; probabilities are integer bps summing to
    10,000 exactly.
  - Max per-profile history: 50 game records; max global live-feed entries: 50.
  - Case rarity tiers (ordered `common < uncommon < rare < epic < legendary < mythic`):
    explicit generated field `rarity` on each case definition, validated and exposed in
    every case card/detail/battle/feed DTO.
  - Case pool-type focus (explicit field `pool_type`, validated against every drop
    entry's catalog category): `knife_only` (only `knives`), `glove_only` (only `gloves`),
    `sticker_only` (only `stickers`), `agent_only` (only `agents`), `charm_only` (only
    `charms`), `weapon_only` (only `rifles`/`pistols`/`smgs`/`heavy`/`equipment`),
    `mixed` (any of the 15 eligible categories). Standard cases must use the exact
    distribution below; other families may set explicit focused types or `mixed`, always
    validated against their drop tables.
  - Bounded display strings in records/DTOs (ids/names/skus/images) to prevent snapshot
    bloat; reject oversized request arrays/strings.
- Game prizes (case outcomes, Upgrader targets, battle outcomes) are **minted unlocked**
  (no new `LockKind`, no trade lock) so result actions can immediately keep, sell to VAULT
  buyback, or list on the Market through existing flows. Inputs to Upgrader still must be
  unlocked and free of existing reservations; existing lock rules are unchanged. Anti-abuse
  rests on the house edge, existing Market/buyback margins/fees, `promo_purchase=false`,
  carried cost basis and provenance/MIB accounting.

### 6.2 Upgrader

**Inputs**
- 1..=20 item units from the player's inventory: unique `instance_ids` and/or stack
  withdrawals `{sku, qty}` (qty > 0). Duplicate instance ids are rejected; total units
  = instance count + sum stack qty ≤ 20.
- Every input must be owned by the profile and free of locks, Market/Vault/Exchange/
  Quiet/Lot escrow, collateral, or any other reservation, using the existing availability
  checks. Promo-purchased items (`promo_purchase == true`) are **blocked** from Upgrader
  stakes to prevent converting a discounted promo basis into a clean target.
- Stack requests `{sku, qty}` operate on the existing separate `ItemStack` records
  (lots) owned by the profile. Duplicate stack SKU lines and non-stackable SKUs are
  rejected. Filter lots to those that are fully available (not locked, not collateral,
  not escrowed in Market/Exchange/Quiet/Lot reservations, not promo-purchased), sort
  eligible lots deterministically by `(acquired_at_ms, id)`, allocate requested units
  across them, and reject the whole request (`upgrade_item_unavailable`) if eligible
  units are insufficient. Locked/promo lots are left untouched. Carried cost basis uses
  the exact consumed share with existing half-up allocation, preserving remaining lot
  basis; consumed units emit negative MIB supply signals. Preview reports
  eligible/requested units and expected basis allocation.
- Preview is read-only and returns input display/quantities, intrinsic stake value,
  target candidate data, raw/capped chance, cap/floor flags, and `{valid:false, errors}`
  for expected business validation (malformed/auth requests use normal 4xx errors).

**Target**
- Exactly one target SKU from the explicit catalog category allowlist (15 categories:
  `knives`, `gloves`, `rifles`, `pistols`, `smgs`, `heavy`, `equipment` (Zeus skins),
  `stickers`, `charms`, `agents`, `music_kits`, `pins`, `patches`, `graffiti`,
  `collectibles`). Only `cases_capsules` and `keys` are excluded. The SKU must resolve
  in the catalog, pass the usable-reference-price rule, and must not be a vanilla/
  no-float unique SKU.
- Target value is the expected intrinsic prize value for `target_sku` (see 6.1; expected
  float/pattern premium from the real engine distribution included, stickers/provenance
  excluded). Target must be strictly more valuable than the intrinsic stake value.
- On a win, one target unit of the **exact target SKU** is delivered (never resolved to
  a different wear variant): unique SKUs mint a unique instance whose float is clamped
  to that SKU's authored variant bounds ∩ wear band and pattern follows `pattern_for`;
  stackable SKUs mint a stack of qty 1. The instance is delivered unlocked with
  `source = "upgrader"`, and cost basis = sum of the consumed inputs' cost bases
  (allocated across stack lots). `auto_file_*` runs and provenance creation is recorded.
  Actual delivered estimated value is computed with intrinsic value for reporting; it
  may differ from expected target value due to rolled float/pattern; history reports
  both expected and actual value.

**Chance formula**
- Let `S = stake_value_cents` (actual intrinsic input value), `T = expected intrinsic
  prize value` of the target SKU (6.1), `E = 500` bps.
- `raw_bps = floor(S * (10_000 - E) / T)` (computed in `i128`; units work out directly to
  bps, e.g. S=10,000, T=20,000 → 4,750 = 47.5%).
- Require `T > S` and `raw_bps >= 100`; otherwise reject with a specific validation error
  (`upgrade_target_too_cheap` / `upgrade_chance_too_low`). Do **not** clamp low chances
  upward (that would give the player positive EV).
- `chance_bps = min(raw_bps, 8000)`. Chances above 80% are capped (house-favorable).
- The roll is `roll_bps = rng.below(10_000)` from
  `StreamRng::derive(seed, "games_upgrade", serial)`. Win iff `roll_bps < chance_bps`.
- Preview shows the same computed values; no hidden rounding. Internal chance is the
  integer bps value; display may round but history stores exact bps.

**Presets, favorites and calculator**
- UI presets `×1.5`, `×2`, `×5`, `×10` and `50/50` are helper filters on the target
  picker: given the current stake value, the server target-list endpoint returns targets
  whose expected prize value is nearest the requested multiplier (or whose computed
  chance is nearest 50% for the 50/50 preset), sorted deterministically. Presets only
  suggest targets; the displayed/executed chance always comes from the exact formula
  above and respects the 80% cap / 1% floor.
- Favorite targets are stored in profile game preferences (bounded, validated) and can
  be pinned in the target picker.
- The EV/chance calculator uses the same preview/target endpoints and case EV/RTP data;
  it is read-only and never mutates inventory, wallet or serials.

**Execution and results**
- Atomic: validate everything (profile/inputs/availability/target/funds not relevant)
  before mutating. Consume all stake inputs permanently (remove instances/stack units
  with their basis; emit MIB supply signals and provenance/source accounting as
  appropriate) and increment the games serial once.
- On win, mint the target item as above. On loss, no item is minted; both outcomes consume
  the stake.
- Return input display summaries, target display data, stake/target values, `chance_bps`,
  `roll_bps`, `won`, delivered item refs/value/basis, message, world_time_ms, revision.
- Persist a history record with the roll audit data; notify/journal (`game_upgrade_win` /
  `game_upgrade_loss` or existing journal pattern), emit progression event.

**Auto-upgrade ladder**
- An optional atomic **Upgrade Plan** is an all-or-nothing consecutive-win ladder of
  1..=5 target steps (`steps[i].target_sku`) from the same initial 1..=20-unit stake.
  There is no plan-level `stop_on_win` flag: a 1-step plan already stops after its win;
  choosing N steps means every step must win and the final target pays.
  First-step chance uses actual intrinsic stake value; each subsequent step uses the
  previous target's expected intrinsic prize value as its stake value (single-target
  formula unchanged; 5% edge and 80% cap / 1% floor applied per step; any step with raw
  chance < 1% fails validation before any mutation).
- All steps roll sequentially from the single `games_upgrade` stream for the request's
  serial; inputs are consumed once and the serial increments once. Intermediate targets
  are never minted; on terminal winning step (the last step), only that step's target
  is minted with the initial inputs' carried basis (same target minting rules). A loss
  at any step ends the plan and forfeits the stake; no item is minted. History stores
  one record with per-step target, chance, roll, win/loss and terminal result; preview
  shows per-step chance/EV, cumulative success probability (product of step chances) and
  compounded house-edge EV, and never mutates. No loops, no engine-internal retry, no
  balance top-up.

### 6.3 Game cases

**Artifact and families**
- `data/games.json` (schema versioned) contains metadata, season definitions, upgrader
  target policy constants are engine code, and exactly **100 case definitions**.
- Family counts (exact, validated; percentage-based families intentionally dominate):
  - `standard`: 24 cases — classic multi-tier tables; top-tier probability is explicit
    (not fixed to a single family value). Standard cases must cover **all 6 case rarity
    tiers exactly 4 times each** (24 total) and the exact `pool_type` mix:
    **4 `knife_only`, 3 `glove_only`, 3 `sticker_only`, 2 `agent_only`, 1 `charm_only`,
    6 `weapon_only`, 5 `mixed`**. Drop tables in every focused type contain only SKUs
    from that type's allowed categories (e.g. a knife-only case drops knives only).
  - `seasonal`: 20 cases — 5 per season across 4 seasons.
  - `chance_1`: 14 cases — entries flagged `is_top_tier` sum to exactly 100 bps (1%).
  - `chance_5`: 12 cases — top tier sums to exactly 500 bps (5%).
  - `chance_10`: 12 cases — top tier sums to exactly 1,000 bps (10%).
  - `coinflip_50_50`: 8 cases — exactly 2 drop entries, each 5,000 bps; a 50/50 case.
  - `ultra_0_1`: 10 cases — top tier sums to exactly 10 bps (0.1% ultra rare).
- Total = 24 + 20 + 14 + 12 + 12 + 8 + 10 = **100 definitions**; **56** are percentage-
  based families (14+12+12+8+10) and 44 are standard/seasonal. With 5 seasonal cases
  active at a time, 85 cases are purchasable while 15 seasonal cases are shown as
  locked/archived for their off-season. Families are filterable; every case displays its
  family, rarity and top-tier probability.

**Case definition fields** (minimum): id (`gcase_...` stable), name, description, family,
`rarity` (one of the 6 ordered tiers; deterministic generator/blueprint assignment;
standard exact 4 per tier; other families collectively cover all tiers; documented as
case tier, not item rarity or better odds), `pool_type` (category focus from 6.1,
validated against drop-table categories and standard exact mix/rarity coverage),
price_cents, season_id (seasonal only), optional `event_tag` (seasonal only, ≤4 cases
total, ≤1 per season), theme palette/icon key, hero SKU id(s) for cover art (valid
eligible SKUs, ≤4, catalog item images; no new binary assets required), drop_table
entries `{sku, probability_bps, is_top_tier}` (2..=24 entries; coinflip exactly 2;
duplicate SKUs forbidden; canonical deterministic sort e.g. probability desc then SKU;
probabilities positive ints summing 10,000), `top_chance_bps` (= exact sum of
`is_top_tier` entry bps; every case requires ≥1 top-tier entry; exact per-family values
for chance_1/5/10/ultra and coinflip=5000 flagged on high-value entry), `target_rtp_bps`,
`reference_ev_cents`, `computed_rtp_bps`, optional tags (bounded lengths). Prices are
fixed integers; entry SKUs must resolve to eligible catalog items with usable PriceBook
reference prices, exclude vanilla/no-float uniques, and obey the `pool_type` category
restriction.

**Roll and delivery**
- Opening one case costs `price_cents` from Vault wallet (house revenue booked), consumes
  one unit per open. Bulk qty **1..=100** is atomic for the whole request: validate all
  funds (`qty * price_cents` checked/saturating) upfront, debit total once, roll
  sequentially from `StreamRng::derive(seed, "games_case_open", serial)` (one
  `below(10_000)` per open plus shared unique attribute generation where needed), and
  increment the serial once per request (not per open) so retries/restarts cannot
  reissue rolls. Each open's roll and chosen SKU are returned and compactly audited.
- Choose the first drop entry whose cumulative probability exceeds the roll.
- **Mathematical randomness for every case open**: each opening (single or each of the
  up to 100 bulk opens) is an independent draw with replacement from the case's explicit
  integer `probability_bps` table (sum exactly 10,000). There is no pity timer, no
  guaranteed/forced drop, no escalating or history-dependent odds, no profile/time/bot/
  wallet/seed-bias, no deduplication or anti-repeat weighting, no hidden weights, and the
  roll never depends on which outcome is rare or on prior results. Two openings of the
  same case can repeat the same SKU freely; each bulk roll uses the same fixed
  probabilities. Artifact version fixes probabilities for the whole run (season/event/
  Case of the Day/pool_type/rarity never change probabilities); only Market-driven
  live value/RTP display may drift, never the odds. Randomness is deterministic from
  `(seed, stream, serial)` for replay/persistence only, and tests verify frequency
  bounds and exact boundary mapping.
- Deliver each outcome as a normal unlocked inventory item of the **exact chosen SKU**
  (never resolve to another wear variant): stackable → stack qty 1 of that SKU; unique
  → unique instance with float clamped to that SKU's authored variant bounds ∩ its wear
  band and pattern via `pattern_for` (same exact-SKU contract as 6.2; vanilla/no-float
  uniques are never in drop tables). Cost basis = that single case's open price for the
  corresponding outcome (so bulk opens allocate price per outcome). Source `"game_case"`,
  auto-file, provenance creation, MIB supply signal, big-pull detection as per existing
  thresholds (emit AttentionSignal if large). Outcome items are immediately tradable/
  sellable via existing Vault buyback and Market listing flows (result actions, 6.5).
- On insufficient funds/unknown/unavailable case (season/event/games unavailable),
  reject before any mutation.
- **Compact bulk wire DTO**: opening returns all up to 100 outcomes in a compact form
  containing only keys/numbers needed for settlement and rendering (`kind` instance/
  stack, `item_id`/`stack_id`, `sku`, `estimated_value_cents`, `roll_bps`, compact
  unique float/pattern keys if needed); names, images, rarity and display labels are
  resolved client-side from the already-loaded catalog/case DTOs (with SKU fallback).
  The serialized response is budgeted (≤32 KiB for qty=100; test asserts actual bytes)
  and fits the existing persisted idempotency cache (whose 2 MB is a **global** cap
  across ≤256 entries, not per-entry). Idempotency stores this compact canonical result,
  never full display blobs; replay after restart returns identical compact outcomes
  without re-charging/re-rolling.
- **Compact per-outcome persisted history**: one history record per bulk request retains
  a compact per-outcome audit tuple for every opened case (item ref/kind, SKU, estimated
  intrinsic value, roll_bps, compact unique float/pattern keys) capped at ≤100 tuples
  and **≤12 KiB serialized per record** (bounded strings); no display names/images/
  repeated blobs are stored (UI resolves from catalog with SKU fallback). This preserves
  full per-outcome replay parity (`live response` vs `history` re-read/replay test) and
  avoids the old top-10-only loss. Stats counters increment by qty.

**Seasons**
- Deterministic calendar using existing `progression::time::day_index`/`day_start_ms`
  (UTC-epoch-aligned game days, no parallel day semantics): seasons are 30 game days
  long starting at day 0; cycle order in `games.json` (4 seasons, e.g. Spring/Summer/
  Autumn/Winter with themes). `season_index = (day_index / 30) % 4`; countdown computed
  in world time. All season transitions are derived read-only.
- Seasonal case is available only when `case.season_id == current_season_id`. Off-season
  cases are still returned by catalog/detail as `available: false` with rotation info, but
  cannot be opened. No mutation is required at season boundaries (derived on read).
- Event-linked cases: optional `event_tag` is allowed only on seasonal cases (≤4 cases
  total, ≤1 per season) and must reference an existing **long-lived** world event kind or
  boom template whose duration is ≥12 game hours (never flash/short events); availability
  requires matching season window AND an active matching event/boom in world state,
  otherwise the case is shown locked with an explicit reason. Availability is derived
  read-only from `world_events`; execution revalidates and returns
  `game_case_unavailable_event`. All non-event cases remain purchasable; validate at
  least 80 cases are always purchasable in every season/day regardless of event state.
- Case of the Day: deterministic spotlight from `(game_day_index, sorted ids of currently
  season-available **non-event-gated** cases)` so event start/end cannot change or relock
  the spotlight mid-day. Presentation only — price, odds, EV and RTP equal the normal
  case; no discount/free case.

**Economic transparency and generation**
- Game cases are generated offline by an importer command from the committed catalog,
  usable PriceBook reference prices and the committed deterministic blueprint table of
  100 cases (family/rarity/pool_type/name/theme/price band and explicit drop items). The
  generator writes explicit sorted drop tables, computes reference EV and prices, and is
  byte-identical on rerun.
- At generation, each case's reference EV uses the shared expected intrinsic prize value
  helper (6.1) at reference prices; unique entries use expected float/pattern premium
  from the real engine distribution, stackables their reference price; no
  sticker/provenance. `price_cents` is chosen so reference RTP is in **8,500–9,200 bps
  (85–92%)** (house edge 8–15%; `price >= reference_ev`). Artifact stores `price_cents`,
  `reference_ev_cents`, `target_rtp_bps`, `computed_rtp_bps`. Validation enforces these
  and all probability/SKU/family/pool/rarity/price rules.
- At runtime, case API computes live estimated EV/RTP from current server price source
  using the same intrinsic helper so players see transparent estimated odds. Live RTP is
  informational and may drift with the Market (including theoretically >100%); reference
  RTP and live RTP are both labelled, and docs/calculator show FVM-estimated EV vs
  approximate proceeds after Vault buyback margin or Market fees. Fixed price never
  changes mid-run; actual opened outcomes use intrinsic value for game reporting (full
  `instance_value_cents` may additionally reflect later stickers/provenance in inventory/
  Market).
- No game case is itself an inventory item or Market-listed; only its prizes are items.
- Artifact loading/packaging: server loads `data/games.json` if present (fail-closed if
  malformed); absent => games unavailable (`games_unavailable` for mutations, public
  read endpoints report unavailable while any persisted history stays readable without
  requiring the artifact); curated tests run without games artifact or with a small
  curated-compatible test fixture; full-catalog tests load full artifact; Docker/compose
  data packaging includes `data/games.json`; `Arc<GamesCatalog>` is transient/skipped and
  rebuilt on hydration, with old snapshot/golden compatibility tests both with and
  without games state.

### 6.4 Case Battles

**Formats**
- Request: selected case sequence `case_ids: [..]` length 1..=5 (repetition allowed),
  `opponents: 1..=3`, and `mode: "highest" | "underdog"` (default `highest`). Seats:
  seat 0 = player, seats 1..N = deterministically selected bots. Free-for-all:
  - `highest`: highest total outcome value wins all (standard case battle).
  - `underdog`: **lowest** total outcome value wins all ("kto ma najmniej, zgarnia
    wszystko").
- Every case battle is mathematically random: each seat's each case opening is an
  independent draw from the selected case's explicit drop-table probabilities; there is
  no predetermined winner, no seat/actor/ranking bias, no forced bot result. Bots affect
  only eligibility/entry payment and their seat; their outcomes come from the same random
  streams as the player's. Bot selection itself is deterministic only so the same
  snapshot/replay yields the same table, not to bias outcomes.
- Each seat opens every case in the sequence once (rounds in order). Entry fee per seat =
  sum of `price_cents` for the sequence. All seats pay exactly the same entry fee —
  both modes have identical cost and identical drop probabilities.
- Client may preview a quote (entry fee, eligible bot names/count, cases, mode, rules)
  before executing; execution is one atomic request.

**Bot opponents**
- Eligible bots are existing active, non-analyst `BotFirm`s (`is_active()`,
  `!is_analyst`, not retired/bankrupt) with actor venue account,
  `venue_balance(actor_id, Wallet::Vault) >= entry_fee`, and effective current-week
  weekly budget remaining >= entry_fee. Effective week/budget uses **`world_time_ms`
  game time** (`progression::time::week_index`) — never real `now_ms`. Quote/list uses a
  read-only effective-budget helper that does not call mutating week-rollover logic.
- Selection is deterministic: rank eligible bots by hash of
  `(world.seed, planned_battle_serial, actor_id)` (tiebreak actor_id), take first N.
  Quote is non-binding: balances/budgets/serial can change before execute; execution
  re-evaluates eligibility, rolls bot week if needed, and selects the table atomically.
  If fewer than `opponents` eligible, reject `insufficient_battle_bots` before mutation;
  no partial table, no subsidy. Quote preview shows roster names/archetypes/capital
  status and may change at execute.
- Bot debit: Vault venue balance decreases by entry fee; `weekly_spent_cents` increases
  by entry fee (after any game-time week rollover); booking matches player/house
  accounting. Bot battle stats are stored in a bounded games bot-stats map for
  leaderboards (per-bot counters/earliest timestamps, no unbounded maps; cleaned when
  bots retire/bankrupt or are purged) and no bot items are sent to profile-only helpers.
  Bot winnings are minted into their normal actor-owned inventory with a bot-safe mint
  path (no profile notifications/lockers/quests/preferences/auto-file profile calls) and
  supply signals. Long-run bot liquidity test/UX documents `insufficient_battle_bots`
  with no replenishment.

**Execution and winner**
- Validate player funds/inputs and select bots first; atomically debit all entry fees
  (player + bots) into house revenue, then increment serial once.
- For each seat in deterministic order (seat 0 player, then bots sorted by seat order),
  for each case in sequence order, roll outcomes independently from the battle stream
  (`StreamRng::derive(seed, "games_battle", serial)` with documented deterministic
  ordering; record per-open roll values). Outcomes are valued with the same estimated
  values as case openings at roll time. Every roll uses an independent `below(10_000)`
  draw mapped through that case's explicit cumulative probabilities; no re-rolls, no
  hidden weights, no mode-dependent probabilities.
- Winner rules (identical random inputs/rolls for both modes):
  - `highest`: highest sum of outcome `estimated_value_cents` wins; single comparator on
    tie: sorted-descending outcome value vector lexicographically **higher** wins; if
    still equal, draw `tie_rng.below(tied_count)` from the same battle stream in
    ascending seat order (after all outcome rolls; no further rolls follow) — uniform
    tie winner, no split pot.
  - `underdog`: lowest sum of outcome `estimated_value_cents` wins; tie comparator:
    sorted-descending outcome value vector lexicographically **lower** wins; if still
    equal, same `below(tied_count)` draw in ascending seat order. Identical rolls/seats
    produce identical outcome vectors in both modes; the mode changes only the winner
    ordering/comparator, never probabilities or draws. Tests assert symmetry (each seat
    wins 1/N on identical outcomes) and highest/underdog same-roll parity.
- All outcomes from all seats are minted directly to the winner's inventory after the
  winner is known (final ownership = winner), as unlocked items with source
  `"game_battle"`, auto-file, creation provenance describing opener/case/winner/mode,
  MIB supply signals, and big-pull attention. Cost basis: allocate the **winner's own
  entry fee** deterministically across all minted outcomes (proportional to estimated
  value, half-up, remainder rule; sum of bases == winner entry fee) so basis never
  exceeds the winner's actual cost; losing player's entry is a realized loss; separate
  informational net = outcome value − own entry fee. This avoids duplicate mint/transfer
  and keeps ownership/provenance/basis consistent. Response/history returns compact
  per-seat outcome tuples (bounded 4×5=20; names/images resolved client-side) including
  total value and mode.
- Return mode, seat-by-seat compact outcomes, winner, player net (`outcome value -
  entry fee` informational), entry fee, case sequence, rolls, messages, notifications/
  journal, progression events.
- If player loses, their outcomes are still minted to the bot winner (normal bot inventory);
  if the player wins, all outcomes (including bots' opened items) go to the player.

### 6.5 Related surfaces

- **Game history**: per-profile bounded list (50) with kind/id/world_time/case(s)
  (case rarity/pool_type)/input summaries/target/compact outcomes/values/chance/roll/
  won/opponents/winner/mode/net informational; newest first; detail/audit fields in the
  same record (no hidden RNG). Bulk case opens persist compact per-outcome tuples from
  6.3 (≤100 tuples, ≤12 KiB/record) not full display blobs/names/images; history UI
  resolves metadata from catalog/case definitions with SKU fallback; catalog refs
  validated on creation. Store only minimal denormalized fallback keys/values needed to
  render even if artifact/catalog changes; never repeat images/SVGs/big strings.
- **Public live-drop feed**: last 50 real game events (case drops valued above a
  configurable visibility floor, upgrader wins, battle winners; bot battle wins included
  from player-initiated battles). Bounded, persisted, removed on profile retire/purge
  where applicable. No fabricated entries. Public read cannot expose private data.
  Battle feed entries include the battle mode (`highest`/`underdog`).
- **Result actions and batch Sell-below**: because game prizes are unlocked normal
  inventory items, result screens (single or bulk 100 outcomes, upgrader win, battle
  win) offer **Keep**, **Sell to VAULT**, **List on Market**, and **Sell all below $X**.
  - Single Sell/List reuse the existing Vault buyback and Market listing endpoints and
    guards/fees/margins/locks unchanged.
  - **Sell all below $X** is a bounded server convenience batch
    (`POST /api/games/result-actions/sell-to-vault`, max 100 item refs, one idempotency
    key): select returned outcomes with **outcome estimated intrinsic value strictly
    `< threshold_cents`** (strict comparator, threshold in cents) and existing buyback
    available; preview shows each Vault buyback quote and total proceeds before
    confirming. The batch is all-or-nothing atomic: validate every selected item
    (ownership/unlocked/non-promo/buyback available/state) and delegate to the existing
    buyback execution for each; if any fails validation, reject with no mutation and
    per-item reason; success returns per-item proceeds/bookkeeping and sums equal actual
    Vault wallet credits. No bypass of buyback step-downs/margins/suspension. History/
    notifications record the game result separately from the follow-up sale.
  - Auto-sell threshold preference is only the **default threshold for the user-
    triggered batch action** after results (with confirmation), never silent server
    auto-selling inside settlement. "List on Market" for multiple outcomes uses existing
    listing flows per item with clear per-item errors.
- **Fast mode, EV calculator and replay**: server always resolves immediately and
  deterministically; UI has optional **instant resolve / skip animation** preference
  (also skippable/chunked for bulk reveal) plus per-result **Replay**. Read-only
  calculator/odds view uses server public case EV/RTP/odds + Upgrader preview/plan data
  (shows FVM-estimated EV and rough realization after buyback margin/Market fee);
  history stores compact per-outcome rolls/steps/serial so replay is a pure visual re-
  read without RNG or mutation.
- **Favorites and preferences**: per-profile `GamesPreferences` (bounded
  and validated, cleared on retire/purge) store favorite case ids (≤50), favorite target
  SKUs (≤50), instant-resolve flag, default battle mode and optional auto-sell threshold
  (the batch default). Saved filter/sort/pool-type views live in URL/local UI state (not
  persisted server-side). Favorites are merged client-side and must not alter public
  cached responses. APIs read/update preferences with revision/idempotency envelopes.
- **Arcade Pass, season missions, achievements and titles (game-owned cosmetic only)**:
  - Seasons derive from existing `day_index` (`(day_index/30)%4`); pass state stores
    `season_index`, XP, claimed tier/mission bit IDs and current-season counters. **GET
    endpoints are read-only and never mutate/reset state**: they derive the effective
    current-season view when stored season is old; persisted reset/rollover happens only
    on the next mutating game/claim action (a bounded tick). Claims include the expected
    `season_index` and reject stale-season claims (`stale_season_claim`) even with a
    fresh idempotency key; unclaimed tiers/missions forfeit at rollover with a visible
    countdown/warning. Claims are idempotent via the mutation wrapper.
  - Fixed XP rules: 1 XP per opened game case counting bulk qty; 5 XP per terminal
    Upgrader single/plan win; 10 XP per Case Battle win; 10 deterministic tiers with fixed
    thresholds in `games.json`/constants. Rewards are **game-owned cosmetic titles/badges**
    defined in the games artifact (`game_titles`/badges), never cash, items, free cases,
    credit or EV-bearing bonuses.
  - Five deterministic season missions per season from a fixed mission bank in
    `games.json`, tracked from per-season counters (e.g. cases opened, knife-only case
    opened, upgrade wins, battle wins, underdog battle wins); claim grants XP/cosmetic
    title; cosmetic only, no cash/items.
  - Lifetime achievements/game titles (game-owned, granted once idempotently, bounded
    set ~12) derived from lifetime stats: e.g. first case, first upgrade win, knife-only
    pull, underdog win, 100 cases, battle/upgrade milestones. No changes to existing
    `events.json` titles or `quests.json`/`ObjectiveKind` in v1; optional later
    integration is out of scope.
  - Public leaderboards are **derived on read** from bounded profile stats and bounded
    bot battle stats (no duplicated persisted top-20 structures): top 20 sorted
    deterministically with tie-break earliest achievement timestamp (`world_time_ms`)
    then actor id. Boards: largest single game pull value (actual intrinsic outcome
    value; players only), highest Upgrader win value/multiplier (delivered intrinsic
    value / initial intrinsic stake value in bps, players only, stake>0), most Case
    Battle wins and most Underdog wins (players + bots from player-initiated battles),
    season XP (players only); all-time + current-season scopes where meaningful. Retired
    profiles/retired bots are excluded/cleaned; no fabricated entries.
- **Watchlist / Wanted integration**: existing profile watchlist is a SKU-id set;
  emit private `game_watchlist_match` when a winning/dropped SKU is in
  `profile.watchlist` (or base matched explicitly? only exact SKU semantics), and
  `game_wanted_match` when a fresh item matches an active, unexpired Wanted ad via
  existing `instance_matches_criteria` / `sku_matches_criteria` semantics. Aggregate
  at most one watchlist notification and one wanted notification per mutation (bulk 100
  produces one summary notification listing bounded matched outcomes, deduped per
  outcome/ad) so notification caps (100/profile) are respected; links point to dropped
  inventory items/Market. No auto-buy, no auto-list, no watchlist/Wanted/order mutation,
  no alert for bot-owned/traded items, no alert spam per single outcome.
- **Event cases and Case of the Day**: see 6.3 (event-tagged seasonal-only availability
  for long-lived events/booms; deterministic daily spotlight from non-event-gated
  season-available cases with unchanged odds/price); API/UI cards/banners expose
  availability/locking reasons.
- **Personal stats**: persisted lifetime counters per profile (fixed-size struct, updated
  atomically with records, never truncated when the 50-record history window trims,
  removed on retire/purge): case opens/bulk opens, case spend, actual intrinsic prize
  value, upgrader attempts/wins/staked/target expected/delivered intrinsic value, battle
  played/won split by mode, per-family/per-pool-type counts, plus fixed-size current-
  season counters/XP/mission/claim state (GET read-only derived/reset-on-write). Estimated
  values are labelled estimated. `/api/games/stats` reads lifetime totals;
  `/api/games/progression` reads pass/missions/game titles.
- **Progression cross-system integration deferred**: no new `ObjectiveKind` variants or
  Arcade quest chain in v1 (avoids domain enum/quest content/golden churn and unintended
  cash/item rewards); games use game-owned stats/titles/pass/missions only. Revisit later
  after core verification if desired.
- **Notifications/journal/SSE**: push profile notifications and journal entries for
  outcomes/battle results; mutations bump world revision and existing tick/revision SSE
  invalidation refreshes game queries. No new SSE frame types are required.
- **Audit honesty**: the engine is deterministic and replayable; history exposes roll/
  chance/serial/stream metadata as an audit trail. This is simulation determinism, not a
  cryptographic provably-fair product claim; docs must say so.

## 7. Architecture and data flow

### 7.1 Domain and artifact

- `crates/domain/src/games.rs` (or `games/`): serde models for `GamesArtifact`
  (schema_version, games_version, generated_at, seasons, game_titles/badges, cases),
  `GameCaseDef`, `GameDropEntry`, `SeasonDef`, family/rarity/pool enums/validators, max
  constants for artifact shape, and pure validation helpers (probability sums, family
  rules, top-tier metadata, rarity/pool mix, id/name/theme bounds, event-tag refs,
  season references, price/RTP bounds). No I/O.
- `data/games.json` is generated by a new importer CLI (e.g. `gen-games`) from
  `data/catalog.json`, `data/pricebook.json`, config caps and the committed deterministic
  capsule blueprint in `crates/importer/src/games/`; `validate-games` validates all
  schema/catalog/PriceBook-reference/counts/odds/EV/RTP/season/event rules and fails
  loudly. Add docs generator output (e.g. `docs/GAMES.md`) and wire validation into gates.
- Existing catalog/content/pricebook files are **not modified** by the games feature
  (no Arcade quest/ObjectiveKind/title content changes in v1; cosmetic titles/badges live
  in `games.json` game definitions). Golden snapshot compatibility only touched if
  future games state is non-empty; empty-state snapshot shape stays identical.
- Bootstrap loads `data/games.json` if present, validates fail-closed (malformed/invalid
  artifact aborts startup like PriceBook), attaches immutable `Arc<GamesCatalog>` to
  `World` (`#[serde(skip)]`, rebuilt on hydration). Absent => games unavailable
  (`games_unavailable` on mutations; public endpoints report unavailable; persisted
  history remains readable). Curated tests run without games artifact or with a small
  curated-compatible fixture; full-catalog tests use full artifact; Docker/compose data
  packaging includes `data/games.json`. `/api/bootstrap` exposes games
  version/counts/availability.

### 7.2 Engine state and operations

- `crates/engine/src/games/`: `catalog.rs` (resolved runtime catalog with SKU metadata/
  lookup), `state.rs` (`GamesState`: serial, per-profile history/stats, global feed,
  bounded maps; `is_empty` + serde defaults/skip), `cases.rs`, `upgrader.rs`, `battles.rs`,
  `unique.rs`/shared prize mint helper (reuse existing float/pattern logic; coordinate
  with any shared unique-attrs helper), `validation.rs`, `tests/`.
- `World` gains:
  - `#[serde(skip, default)] pub games_catalog: Arc<GamesCatalog>` (immutable runtime
    data);
  - `#[serde(default, skip_serializing_if = "GamesState::is_empty")] pub games:
    GamesState`.
  Empty games state must leave serialized snapshots byte-shape identical for old/empty
  worlds.
- Public engine methods:
  - read models: list/detail cases with availability/live EV/RTP, current season info,
    countdown/rotation, Case of the Day, preferences, eligible bot quote, per-profile
    history/stats/progression (read-only derived current-season view), derived
    leaderboards, feed, Upgrader preview/target search/plan preview.
  - mutations: `open_game_cases`, `execute_upgrade` (single or all-or-nothing 1..=5-step
    plan), `execute_case_battle`, `update_game_preferences`, `claim_game_progression`,
    `sell_game_results_to_vault` (bounded batch delegating existing buyback), each
    taking `profile_id`, request, `now_ms` (game-time math uses `world_time_ms`).
  - all mutations prevalidate or run on a trial clone and commit atomically: no `?`
    error after wallet debit/serial advance/partial mint; failures leave world
    byte-identical. Avoid O(inventory) collision scans per reroll on bulk 100 (use
    existing indexes/bounded set), add bulk-100 perf/serialized-size tests.
  - RNG streams are deterministic from `(seed, stream_label, pre-increment serial)` and
    independent of profile/wallet/history/price/mode; preview/failure consumes no RNG or
    serial. Tests assert independence, exact boundary rolls, roll distribution bounds.
- Shared helpers: intrinsic game value (6.1, single engine implementation shared with
  importer), exact-SKU prize minting (unique clamped to SKU bounds∩wear band or stack qty
  1, unlocked, basis/source/auto-file/provenance/MIB; bot-safe mint path without
  profile-only helpers), eligible stake availability/basis consumption for
  instances/stacks, house cash intake, bounded batch buyback delegation. Reuse existing
  inventory/container/trade-up/buyback primitives rather than cloning divergent logic.
- State updates:
  - `GamesState.next_serial` increments once per successful executed mutation; rolls are
    derived from pre-increment serial + stream label. No RNG consumption on
    preview/failure/GET.
  - State includes bounded history (compact per-outcome tuples), lifetime/season stats,
    preferences/favorites, game-owned pass/mission/achievement/claim state, bot battle
    stats (only bots participating), feed; leaderboards derived on read (no duplicate
    stored top-20). History/stats/feed trim bounded; IDs `game_000001` monotonic via
    serial; records never reissued.
  - Emit notifications/journal/MIB signals after successful settlement (aggregated
    watchlist/wanted alerts), no cross-system quest/ProgressEvent in v1; retirement/purge
    removes profile games state/history/stats/preferences/progression and profile feed
    entries; retired/bankrupt bots cleaned from bot stats/leaderboards.
- Validation/hydration: snapshot structural validation checks bounds/invariants (record
  byte budget, preference caps, season/claim indexes, monotonic serial, finite values);
  catalog validation checks stored game SKU refs against catalog where present; artifact
  drift doesn't invalidate denormalized history but operations require still-present
  case/season/mission/title definitions; missing artifact permits history reads but
  rejects mutations `games_unavailable`. Legacy snapshot without games field decodes
  empty and serializes byte-identically; tests cover with/without games state and
  artifact drift.

### 7.3 Server API and DTOs

Contract notes:
- All reads return revision/world_time_ms like existing public reads. Public cached
  endpoints are session-independent: **favorite/preference flags are never embedded in
  cached overview/case payloads** (client merges its preferences query; or optional
  viewer endpoints are non-cached).
- All game mutations require `X-Idempotency-Key` and go through the existing
  idempotency/revision/error envelopes with canonical scope+hash including profile id,
  route/case/item ids, qty/mode/plan steps, outcome refs, threshold/season fields.
  Validation failures are not cached; replay after restart returns identical result
  without re-charge/re-roll/duplicate claims. Interactive preview business-invalid
  answers use HTTP 200 `{valid:false, errors:[...]}`; malformed/auth requests use normal
  4xx structured errors. Execute/mutation errors use structured 4xx/5xx error codes.

Proposed endpoints (names may be finalized in plan; behavior is fixed):

- `GET /api/games/overview` — public: current season/rotation countdown derived from
  `day_index`, `case_of_day`, 100 case cards (availability incl. season/event lock reason,
  family, rarity, pool_type, price, live RTP, top_chance_bps/top-tier disclosure, theme,
  hero image), server-side `sort=rarity|price|family|name|top_chance|season` +
  `order=asc|desc`, optional family/season/availability/rarity/pool_type/event filters
  with stable id tie-break, upgrader rules/presets summary, battle modes/rules, games
  availability/version, season mission summary (session progression fetched separately).
- `GET /api/games/cases/{case_id}` — public: case detail, explicit drop table with
  display metadata/images/values, EV/RTP (reference + live estimate), season/event
  availability, rarity/pool_type, price, top-tier disclosure. No per-profile flags.
- `GET /api/games/cases` (optional dedicated list/cursor alias) — same card/filter/sort
  contract if pagination is warranted.
- `POST /api/games/upgrader/targets` — read-only, public/session-optional searchable
  target list (`q`, value range, category, preset/multiplier/chance filter, favorites
  only via non-cached session request, cursor/limit bounded); accepts advisory stake
  value for preset target suggestions; returns usable-price SKU display data and current
  expected intrinsic value. Presets are suggestions only; authoritative values/chance
  come from preview/execute.
- `POST /api/games/upgrader/preview` — session; request `{instance_ids, stacks:
  [{sku, qty}], target_sku}` for single or `{instance_ids, stacks, steps:
  [{target_sku}, ...]}` (1..=5 steps, no `stop_on_win`) for ladder; returns
  `{valid:false, errors}` on business validation or full preview: intrinsic stake,
  target values, raw/capped chance, cap/floor, per-step/cumulative plan probability and
  EV, expected basis; never mutates.
- `POST /api/games/upgrader/execute` — session + required idempotency; either form;
  returns result compact values/rolls/chances/won/delivered item refs/values/basis.
- `POST /api/games/cases/{case_id}/open` — session + required idempotency;
  `{qty: 1..=100}` (default 1); returns compact outcome DTO (6.3), spend/value/rolls/
  messages.
- `POST /api/games/battles/quote` — session; read-only/non-binding `{case_ids,
  opponents, mode: highest|underdog}`; returns entry fee, current eligible bots preview,
  availability/errors, case rarity/pool_type/cards/rules; explicitly documents roster
  may change at execute and does not mutate week/budget state.
- `POST /api/games/battles` — session + required idempotency; same request; revalidates
  bots/funds/week, executes and returns mode, compact seats/outcomes/winner/rolls/fees,
  case rarity/pool_type metadata, refreshed bot seats.
- `GET /api/games/history?cursor=&limit=` — session; bounded profile history with
  compact per-outcome bulk tuples and mode/plan steps/rolls for replay.
- `GET /api/games/stats` — session; lifetime totals incl. mode splits/per-family/
  per-pool counts and current derived season counters.
- `GET /api/games/preferences` / `PATCH /api/games/preferences` — session (+ required
  idempotency for PATCH); bounded favorites/instant-resolve/default battle mode/
  auto-sell threshold only (no saved server views; client URL/local state for views).
- `GET /api/games/progression` — session, read-only derived current-season pass XP/tiers,
  missions progress, lifetime achievements/game titles; never resets/mutates.
- `POST /api/games/progression/claim` — session + required idempotency; body includes
  expected `season_index` and claim target; stale season rejected
  `stale_season_claim`; cosmetic game title/badge grant only.
- `GET /api/games/leaderboards?scope=lifetime|season&board=<board>&limit=` — public,
  derived on read from bounded profile/bot stats; top 20 per board (largest single pull,
  upgrader win/multiplier, battle wins, underdog wins, season XP) with documented scope
  and stable tie-break.
- `GET /api/games/feed` — public; bounded live-drop feed with case/item/value/rarity/
  pool_type/battle mode/actor display/season info.
- `POST /api/games/result-actions/sell-to-vault` — session + required idempotency;
  bounded ≤100 item refs + optional threshold; atomic all-or-nothing batch delegating
  existing Vault buyback execution after validation; returns per-item quotes/proceeds or
  errors; no game-specific settlement shortcut. Single Sell to VAULT/List on Market reuse
  existing endpoints. EV calculator uses public case/upgrader endpoints (read-only).
- `GET /api/games/cases`/leaderboard/pass etc. read routes remain bounded and documented.

Error handling: reuse existing error codes (`insufficient_funds`, validation/auth/
idempotency codes) where possible; add documented game-specific codes such as
`games_unavailable`, `game_case_not_found`, `game_case_unavailable_season`,
`game_case_unavailable_event`, `invalid_game_request`, `upgrade_target_invalid`,
`upgrade_target_too_cheap`, `upgrade_chance_too_low`, `upgrade_too_many_items`,
`upgrade_item_unavailable`, `invalid_upgrade_plan`, `insufficient_battle_bots`,
`invalid_game_preferences`, `stale_season_claim`; map to appropriate 400/404/409/503
envelopes. Idempotency key required errors reuse existing codes where present. No panics
on bad input.

### 7.4 Web UI

- New primary navigation entry **Games** (`/games`) with route-level code splitting;
  subroutes `/games/cases`, `/games/upgrader`, `/games/battles`, `/games/history`
  (or tabbed hub preserving deep links), using existing `AppShell`, theme, components
  (`SkinCard`, image helpers, formatUsd, SkuLookup/search pickers, query hooks,
  accessible dialogs/drawers).
- **Cases**: grid/list with family/season/price/availability/**rarity/pool_type/event**
  filters **and shared sorting controls including case rarity (`common`…`mythic`,
  asc/desc)**, price, family, name and top chance; filter/sort views persisted in
  URL/local UI state and favorites from preferences; seasonal banner and countdown,
  event-case locked/active badges with reasons, **Case of the Day** spotlight (no odds/
  price change); case cards with rarity badge showing price/family/rarity/pool_type/top
  chance (knife-only/glove-only/sticker-only/agent-only/charm-only/weapon-only badges);
  detail view with explicit odds table, reference + live estimated EV/RTP disclosure
  and read-only EV calculator (FVM EV vs rough buyback/fee realization); quantity picker
  up to **100** (quick presets 1/5/10/25/50/100 plus bounded numeric input, live total
  cost, disabled if funds insufficient), optional **instant resolve / skip animation**,
  and animated reveal of server-returned compact outcomes (client resolves names/images
  from catalog with fallback; `prefers-reduced-motion`, chunked/skippable reveal for
  large bulk opens); outcome cards link to items/inventory/Market detail and show
  **result actions: Keep / Sell to VAULT / List on Market / Sell all below $X**
  (threshold preview, atomic batch with per-item errors).
- **Retry/repeat UX (shared)**: result screens offer quick actions — cases: **Open
  again** (same case+qty) and **Repeat last**; battles: **Rematch** (same case sequence
  + opponent count + mode, fresh quote) and **Replay reveal**; upgrader: **Replay** and
  **New upgrade with same target** (inputs cleared because consumed). Transport/unknown-
  state failures keep the exact request payload + `X-Idempotency-Key` and show **Retry**
  (same-key replay cannot double-charge); after a confirmed result or validation
  failure, any intentional repeat/rematch uses a fresh key. User-corrected inputs use a
  fresh key. Error states preserve user selections where possible.
- **Upgrader**: inventory item picker (unique/stack units, count up to 20, disabled if
  locked/escrowed/promo), selected stake list, searchable target picker with current
  server expected value, **favorite targets**, **presets ×1.5/×2/×5/×10 and 50/50**
  (suggest targets only; exact formula chance remains authoritative), optional 1–5-step
  all-or-nothing **Auto-Upgrade ladder** builder with cumulative probability/EV preview
  and clear no-stop/cash-out semantics (1 step = stop on win), live server-preview
  chance bar/wheel, clear 5% edge / 80% cap / 1% floor / intrinsic-value disclosure,
  disabled states for invalid/too-cheap/too-low/no usable price/funds, execute with
  result animation, replay and history entry; loading/error/empty states (including no
  promo/locked/vanilla stake); accessible labels and keyboard path.
- **Case Battles**: case sequence builder (1–5) using the **same case picker, rarity/
  pool-type badges, favorites and rarity/pool_type/family/price/name sorting and filter
  controls as the Cases browser**; **mode selector Highest vs Underdog** with clear
  explanation/winner rule/badge; opponent count selector (1v1/3-way/4-way), entry
  fee/cases summary, bot roster preview (names/capital status from quote), execute,
  staged client reveal of rounds/seats/totals/winner (mode-aware winner banner), clear
  no-pending-room and math-randomness/no-predetermined-winner copy; on errors show
  structured messages; accessible.
- **Result actions on rewards**: same Keep / Sell to VAULT / List on Market / Sell all
  below $X actions on Upgrader wins and Battle winnings (bounded by outcome count),
  preserving idempotency and showing failures per item.
- **History, replay & calculator**: personal history with deterministic **Replay** of
  stored compact per-outcome tuples/steps/serial and expandable audit details
  (values/chance/roll/won/serial; catalog-resolved names/images with fallback), stats
  cards; public live drop feed with case rarity/pool_type/battle mode.
- **Progression & social**: Arcade Pass season XP/tier track with claim buttons and
  season countdown/forfeit warning, season missions panel, game-owned achievements/
  titles/badges showcase, derived public leaderboards (lifetime/season boards, player vs
  player+bot board scopes documented) with stable ordering and empty/loading states.
- **Preferences/favorites**: favorite cases/targets, default battle mode, instant
  resolve and auto-sell threshold persisted via preferences API (graceful fallback for
  anonymous/public reads); filter/sort views kept in URL/local state.
- **Alerts**: watchlist/wanted-match notifications link to the dropped inventory item;
  shown in notification center/inbox via existing SSE invalidation.
- Responsive 360–1680 px layouts with no horizontal overflow across all game pages
  (tables, filters, bulk result grids, battle seats).
- Queries under a `games` query-key prefix invalidated on mutation success and existing
  tick/revision SSE invalidation. Add Vitest component/lib/API tests; update route chunks,
  nav tests, bundle budgets per documented procedure if the new lazy route chunk needs it;
  E2E flows for cases/upgrader/battle/history (with test stack full fixture).

## 8. Economy safety and invariants

1. **Cash conservation**: every player/bot game cash debit increases house treasury/
   ledger by exactly the same cents; no game flow credits wallets.
2. **Item conservation/accounting**: game case outcomes and upgrader wins mint normal
   catalog items with bounded serial ids and MIB supply signals; consumed stakes vanish
   with MIB negative supply signals (matching Trade-Up consumption semantics). No
   duplicate item ids, no minting on failed/dry-run/preview calls.
3. **No promo arbitrage**: promo_purchase items cannot be upgrader stakes or spec stakes;
   game outcomes are never marked promo_purchase (no discounted basis laundering).
4. **Locks and result actions**: game prizes are minted unlocked so result-screen
   Keep / Sell to VAULT / List on Market / Sell all below $X use the existing buyback/
   listing flows; those flows still enforce their own guards, fees, margins and any
   existing locks. Upgrader inputs still require unlocked, non-escrowed, non-collateral,
   non-promo items; no game path bypasses an existing lock or reservation.
5. **No free bot stakes/loops**: bots only participate if their real Vault balance and
   weekly budget cover entry; their Vault balance is debited and weekly spend recorded;
   no bot subsidy, no replenishment, no fake entries.
6. **Atomic idempotency**: all validation before mutation; roll serial advances only on
   committed mutation; server idempotency includes full request/case ids/mode/plan steps
   and preferences so retries do not double-open/double-buy/double-roll or duplicate
   claims.
7. **Bounded memory/snapshot/idempotency**: history 50/profile, feed 50 global, record
   outcomes bounded (upgrades 20 inputs and ≤5 plan steps, battle 20 compact outcomes,
   case bulk response compact ≤32 KiB serialized for 100 outcomes, persisted history
   compact per-outcome tuples ≤100 and ≤12 KiB/record), preferences ≤50 favorite
   cases/≤50 favorite targets (no saved server views), derived leaderboards no stored
   top-20 duplication, bounded bot stats only for participating bots, fixed-size
   pass/mission/achievement state, strings bounded; retired/purged profiles cleaned and
   idempotency cache stays global 256-entry/2 MB-safe because payloads are compact.
8. **Determinism**: identical seed/world/serial inputs produce identical results across
   restart, hydration, catch-up and replay; preview never mutates.
9. **Transparency**: odds/EV/RTP/family/price always shown from server data; audited
   rolls stored; docs accurately call determinism an audit trail, not real-money fairness.
10. **Mathematically random games**: every case drop, every Upgrader roll and every
    battle seat/case roll is a deterministic RNG draw through the explicit integer
    probabilities in the case/plan data; no predetermined winners, no hidden weights, no
    outcome dependence on actor/seat/leaderboard/bot difficulty. `highest` and `underdog`
    battles use identical independent rolls for every seat and differ only in the winner
    rule and documented tie-breaks; bot selection only fixes the table, never results.
11. **Progression/season economy**: Arcade Pass, season missions, achievements and
    leaderboards award only cosmetic titles/badges (or no reward) — never cash, items,
    free cases, credit or EV-bearing bonuses; claims are idempotent; seasonal resets are
    deterministic; event-linked case availability and Case of the Day are read-derived
    presentation/availability and never alter odds or prices.
12. **Alerts and plans**: watchlist/Wanted matches only create private notifications (no
    auto-buy, no auto-list, no order mutation) aggregated per mutation; auto-upgrade
    plans are bounded 1..=5 consecutive-win ladder steps, atomic, consume initial stake
    once, mint no intermediate items, only terminal win pays, stop on loss.
13. **Valuation/delivery contract**: all game math uses intrinsic value (base reference
    plus float/pattern only; no sticker/provenance); exact-SKU delivery with clamped
    bounds; vanilla/no-float uniques excluded; usable PriceBook references only.
14. **Time base**: bot budget/week rollover and season/day calculations use game time
    `world_time_ms` / existing `progression::time`, never real `now_ms`; quote is
    read-only/non-binding and execute revalidates atomically.
15. **Result-action batch**: Sell-all-below batch is atomic all-or-nothing, bounded ≤100,
    validates every item before delegating existing buyback; no silent server auto-sell;
    auto-sell threshold is only a default batch preference.

## 9. Testing and verification expectations

- Domain: parse/validate valid and invalid games artifacts; family/probability/EV/RTP/
  season/SKU/rarity-tier/order/pool_type/category-restriction/count rules (standard
  4-per-rarity-tier and exact pool_type mix, top_chance/is_top_tier for all families,
  coinflip 2×5000); usable PriceBook reference rule; vanilla/no-float exclusion; event
  tag long-lived seasonal constraints; artifact load absent/present; serialization
  defaults/backward compatibility.
- Importer: deterministic generation byte-identical rerun; exact 100 cases/family counts
  (24/20/14/12/12/8/10, 56 percentage-based), rarity coverage, pool_type mix and
  category restrictions; all SKUs resolve to eligible catalog items with usable
  PriceBook references, no duplicate SKU per table, no vanilla/no-float uniques;
  reference EV with shared intrinsic expected-value helper, price/RTP bounds; empirical
  parity between importer expected value and engine minted sample mean within tolerance;
  `validate-games` failure cases; docs generator; no catalog/content/pricebook edits.
- Engine: intrinsic upgrader values/formula/cap/floor/20-unit limit/target allowlist/
  sticker+provenance stake exploit regression/exact-SKU target delivery/vanilla
  exclusion/atomicity/failed-validation byte-identical state/lock/escrow/promo rejection/
  exact stack-lot eligibility+basis split+remaining lot preservation/unique
  attributes/history/stats/snapshot roundtrip/hydration/replay; 1..=5-step all-or-nothing
  ladder (per-step chances/rolls, cumulative probability/EV, terminal mint only, no
  intermediate mints, consume once, failure validation); case open independent
  probabilities/rolls/bulk 1..=100/serial/exact-SKU delivery/unlocked outcomes/source/
  provenance/house cash conservation/all-or-nothing insufficient funds/season+event
  lock/rolling window/compact wire DTO size ≤32 KiB/compact per-outcome history ≤12 KiB
  and replay parity with live response/Case of Day stability under event changes/season
  time helpers; battle bot eligibility active non-analyst, game-time week/budget,
  read-only quote/no mutation, atomic quote→execute revalidation, bot-safe mint,
  highest/underdog tie-break symmetry + identical rolls across modes + no predetermined
  winner, winner entry-fee basis allocation sum, bot winner, insufficient bots/rematch
  fresh quote/restart; preferences/favorites bounds (no saved views); pass XP/tiers/
  missions/claims idempotence/stale-season rejection/read-only GET/forfeit/season
  reset/game-owned cosmetic titles; derived leaderboard scopes/ties/cleanup; aggregated
  watchlist/Wanted alerts with existing match semantics and no mutation; atomic batch
  sell-below-to-vault (strict threshold, all-or-nothing validation, existing buyback
  delegation, no silent auto-sell); retirement/purge cleanup; legacy snapshot without
  games state byte-identical, golden fixture compatibility, snapshot size budget.
- Server: auth, public reads (server-side rarity/pool_type/family/price/name/top-chance
  sort/filter, event availability, Case of Day, cached responses free of per-profile
  favorite flags), CRUD/open/upgrade single+plan/battle highest+underdog routes,
  validation/error envelopes/codes, required idempotency key for game mutations and
  canonical scope/hash (profile/ids/mode/steps/qty/refs/season/threshold), replay after
  restart of compact 100-outcome bulk, 200 `{valid:false}` preview shape, preferences/
  progression/claim/derived leaderboards/result-action batch endpoints, revision
  envelopes, SSE invalidation, history/stats/feed/unavailable games behavior, docs
  route/error index parity.
- Web: component/API/hook tests for case hub/detail/open (catalog-resolved compact
  outcomes), rarity/pool_type/event badges and filtering/sorting in Cases and Case
  Battle picker, local/URL saved views + server favorites, quantity picker up to
  100/live cost/disabled states, instant-resolve setting, result actions incl. Sell all
  below $X preview/atomic batch errors, retry/repeat/rematch/replay with preserved
  idempotency key, upgrader picker/presets/favorites/preview/validation/result/new-
  upgrade-with-target/all-or-nothing ladder preview, EV calculator with FVM vs buyback/
  fee realization, Underdog/Highest battle selector/quote/execute/reveal, history/replay/
  compact audit/stats/feed, Arcade Pass tiers/missions/claims/forfeit/achievements/titles,
  derived leaderboards, watchlist alert surfacing, Case of the Day/event locks, nav/route
  tests, reduced motion/accessibility; Vitest/lint/typecheck/build/bundle check.
- Integration/full data: curated fixture without games artifact (games unavailable,
  existing tests green); full-catalog smoke with `data/catalog.json` + `data/games.json`
  (100 cases, families/seasonal/rarities/pool types/sorting, event tags + minimum 80
  always available, Case of Day, bulk 100 compact, Underdog/Highest battles, ladder,
  preferences/pass/leaderboards/result batch, retry/rematch), Playwright E2E happy paths
  and error states; existing workspace tests/clippy/fmt/diff check/validators/golden
  fixtures must pass.
- Documentation: `docs/API.md`, `docs/GAMES.md` (odds, rarity tiers/pool types/sorting,
  bulk 100 compact DTO/history, result batch actions, Underdog/Highest mode, mathematical
  randomness/probability rules, intrinsic value/PriceBook eligibility, retry/idempotency
  semantics, pass/leaderboard scopes), `docs/ARCHITECTURE.md`/`docs/TESTING.md` updates
  as needed; `validate-games`/docs generator wired into gates.

## 10. Suggested delivery slices (for the implementation plan)

1. Artifact + domain + importer generation/validation (from committed 100-case
   blueprint) + engine catalog/state + skeleton routes/UI availability. (No mutations
   yet; golden fixture stays valid; curated fixture without games artifact works.)
2. Game cases core: intrinsic expected value/price validation, 100 cases (56 percentage,
   rarities/pool mix/event tags), exact-SKU delivery/exclusions, compact wire DTO +
   compact per-outcome history, bulk 1..=100, sort/filter/Case of Day, preferences
   (favorites/defaults), result batch actions, calculator/replay, feed/stats, UI + tests.
3. Upgrader: intrinsic valuation, target search POST/presets/favorites, preview
   `{valid:false}`/execute single + all-or-nothing 1..=5 step ladder, compact history +
   replay, UI (replay/new-target/retry) + tests/audit/exploit regressions.
4. Case Battles: read-only bot quote/atomic revalidated execute, game-time weeks,
   bot-safe mint/basis allocation, highest + underdog with symmetry/parity tests, compact
   outcomes, UI (same sorting/filter picker, mode selector, rematch/replay/retry) + tests.
5a. Seasons/event cases + Case of Day guardrails, anchored watchlist/Wanted aggregate
    alerts, feed polish, docs; verification.
5b. Arcade Pass + season missions + game-owned achievements/titles + derived leaderboards
    + claims/stale-season/forfeit tests; then full verification and final combined gate.
Deferred/out of scope: cross-system quest chain/`ObjectiveKind` integration, server-
persisted saved filter views, best-of/themed/difficulty/2v2 battle variants, responsible-
play budget controls, quote tokens/locks, silent server auto-sell inside settlement.

## 11. What is explicitly left to the builder

- Exact module/file splits, helper names, DTO field names not specified above, cursor
  encoding, query parameter names beyond the described behavior, CSS/layout details
  within the existing design system, deterministic blueprint case names/themes and exact
  SKU/mix choices from the committed blueprint, exact tie-break stream plumbing inside
  the documented deterministic order, exact UI animation mechanics (server-authoritative,
  reduced-motion safe), and exact numeric internals of the shared intrinsic expected-
  value helper/rounding/collision approximation (as long as engine and importer share
  one implementation, use real engine float/pattern distributions, and empirical parity
  tolerance tests pass). Any such choice must preserve the numeric rules, bounds,
  invariants, transparency and backward compatibility in this document.

## 12. Designer calls from builder check (2026-12-24)

Resolved by designer after builder check (part of approved design):

1. **Attribute premiums in odds/EV**: odds/EV use the single intrinsic value helper
   (reference/base + actual/expected float + pattern premiums from the real engine
   distribution/rules; **stickers and provenance excluded**). Stakes also use intrinsic
   value (preventing sticker/provenance loops); actual delivered item display value may
   still use instance_value_cents outside game math.
2. **Mixed stack lots**: filter existing separate stack records to fully eligible lots
   (unlocked, non-escrowed, non-collateral, non-promo), deterministic sort
   `(acquired_at_ms, id)`, reject duplicate SKU lines/non-stackable/insufficient
   eligible qty, consume across eligible lots with half-up basis split, preserve
   remaining basis, emit negative supply MIB; leave ineligible lots untouched.
3. **Stats**: persisted lifetime counters per profile independent of bounded history
   window, cleaned on retire/purge; season counters/state derive read-only on GET and
   reset only on mutation/claim.
4. **Category allowlist**: 15 eligible catalog categories (`knives`, `gloves`, `rifles`,
   `pistols`, `smgs`, `heavy`, `equipment`, `stickers`, `charms`, `agents`, `music_kits`,
   `pins`, `patches`, `graffiti`, `collectibles`); only `cases_capsules` and `keys` are
   excluded, plus vanilla/no-float unique SKUs excluded from game pools/targets.

## 13. User feedback revisions (2026-12-24)

After reviewing the first design draft, the user requested and this document now
incorporates:

1. **More percentage cases**: family mix rebalanced to 56 percentage-based cases out of
   100 (14×1%, 12×5%, 12×10%, 8×50/50, 10×0.1%) plus 24 standard and 20 seasonal (5 per
   season; 85 purchasable at a time).
2. **Sort by case rarity in UI, including Case Battle**: 6 ordered rarity tiers
   (`common < uncommon < rare < epic < legendary < mythic`) as an explicit validated case
   field; shared sorting/filter controls and rarity badges in the Cases browser and the
   Case Battle case picker (plus server-side `sort`/`order` support).
3. **Bulk opening up to 100 cases at once**: case open qty 1..=100, atomic single debit,
   one serial per request, 100 sequential deterministic rolls, compact wire response
   (≤32 KiB; UI resolves display from catalog) with compact per-outcome history tuples
   (≤12 KiB/record), stats incremented by qty, UI quantity presets up to 100 and
   chunked/skippable reveal.
4. **Retry options**: safe transport/unknown-state retry with the same idempotency key;
   quick actions after results — Open again / Repeat last for cases, Rematch / Replay
   reveal for battles (fresh quote), Replay / New upgrade with same target for Upgrader;
   fresh keys for intentional repeats and corrected inputs.
5. **Standard rarity coverage and focused pool types**: standard cases cover all 6 case
   rarity tiers (exactly 4 each) and include focused pools with validated category
   restrictions — `knife_only`, `glove_only`, `sticker_only`, `agent_only`, `charm_only`,
   `weapon_only`, `mixed` (exact mix 4/3/3/2/1/6/5 across the 24 standard cases); badges,
   filters and shared sorting in Cases and Case Battle pickers.
6. **Accepted additional package (request items 1–7 and 9; 8 and 10 excluded)**:
   result Keep/Sell to VAULT/List on Market/Sell all below $X (atomic batch via existing
   buyback) + auto-sell threshold default, instant/skip animation + EV calculator +
   replay, favorites/filter presets (saved views local/URL; favorites server-side),
   Arcade Pass + season missions + game-owned achievements/titles + derived leaderboards,
   event-linked cases + Case of the Day, Upgrader presets/favorites/all-or-nothing
   auto-upgrade ladder, watchlist/Wanted match alerts. Excluded: request item 8 battle
   variants (best-of/themed/difficulty/2v2) and request item 10 responsible-play budget/
   session limits. Game prizes are minted unlocked so result actions work immediately
   through existing buyback/listing flows (no new settlement bypass).
7. **Mathematical randomness + Underdog mode**: every game roll/drop/battle outcome uses
   explicit integer probabilities and independent deterministic RNG draws with no
   predetermined winner. Case Battles add `mode: highest | underdog`, where underdog
   awards all outcome items to the seat with the **lowest** total value (documented
   tie-breaks); both modes have identical entry cost and identical random outcome
   probabilities. `highest` remains the default.
8. **Cases are mathematically random too**: every case open (single, bulk up to 100, or
   inside a battle) is an independent draw with replacement from the case's explicit
   integer probability table; no pity/guarantee/escalating odds, no history/profile/time/
   seed bias, no hidden weights and no mode/rarity/pool/season changes to probabilities.
   Deterministic streams exist only for persistence/replay; tests verify distribution
   frequencies and exact boundaries.

## 14. Accepted critique corrections (2026-12-24)

Independent critique (`/home/ubuntu/.opencode/plan/2026-12-24-vault730-games-design-critique.md`)
P0/P1 findings accepted and integrated above:

- **P0-1 intrinsic valuation**: single intrinsic value contract (base usable reference +
  float/pattern only; stickers/provenance excluded) for stakes, target EV, pricing and
  reports; exploit regression tests.
- **P0-2 exact SKU/distribution**: exact-SKU delivery with bounds∩wear clamp (never
  re-resolve wear variant); shared expected-value/float/pattern helper using real engine
  distribution; vanilla/no-float unique SKUs excluded; empirical parity tolerance test;
  usable PriceBook reference requirement.
- **P0-3 ladder**: all-or-nothing consecutive-win 1..=5-step plan, no `stop_on_win`;
  per-step + cumulative probability/compounded EV preview; terminal win mint only.
- **P0-4/5 compact bulk**: compact ≤32 KiB wire outcome DTO (catalog-resolved display),
  compact per-outcome history tuples ≤12 KiB/record with live-vs-history replay parity;
  idempotency cache global limits respected.
- **P1 fixes**: game-time bot weeks + read-only quote + atomic revalidation + bot-safe
  mint/winner-fee basis allocation/bot stats; exact stack-lot eligibility/basis
  semantics; usable PriceBook refs; all-family top-tier/top-chance/rarity definitions
  and table validation; cleaned/symmetric tie-breaks + identical rolls across modes;
  batch sell-below comparator (outcome intrinsic value strictly < threshold, Vault
  quote preview, atomic existing-buyback delegation, never silent auto-sell); watchlist
  exact-SKU set + Wanted existing matcher, aggregated capped alerts; read-only
  progression GET/stale-season claims/forfeit/game-owned cosmetic titles/achievements;
  derived leaderboards with documented player/bot board scope and world-time ties;
  long-lived event tags (seasonal ≤4, min 80 always available) + stable non-event Case
  of Day pool; deferred quest chain/ObjectiveKind and server saved views; curated
  fixture/no-artifact path + packaging/hydration/legacy snapshot tests; API contract
  (200 `{valid:false}` preview, POST target search, no favorite flags in cached public
  payloads, required idempotency keys/canonical hash, bounded requests); engine
  atomicity/performance/RNG independence/boundary/frequency tests and existing day_index
  season math; reference-vs-live RTP drift disclosure and calculator realization view.
- **Blueprint**: all 100 cases with explicit items/probabilities are planned in
  `/home/ubuntu/.opencode/plan/2026-12-24-vault730-games-case-blueprint.json` (2026-12-24)
  and feed the committed importer blueprint/generator.
