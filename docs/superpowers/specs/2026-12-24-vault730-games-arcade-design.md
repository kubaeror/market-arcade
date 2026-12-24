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
- Related surfaces: seasonal case rotation, public live-drop feed, personal history and
  deterministic audit details, game stats, and a small quest/objective integration.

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
  journal, ledger/treasury helpers, and quest `ProgressEvent`s.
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
- Stake/input valuation (what the player gives up) uses actual server fair values:
  - unique instance: `vault::pricing::instance_value_cents` (attribute-aware FVM value);
  - stack unit: `vault::pricing::stack_unit_value_cents` (= SKU FVM).
- Prize/target valuation used for odds, pricing and EV disclosure (what a game
  expects to deliver) uses a shared deterministic **expected prize value**:
  - stackable SKU: `sku_fvm_cents(sku)`;
  - unique SKU: `sku_fvm_cents(sku) * (10_000 + expected_float_premium_bps +
    expected_pattern_premium_bps) / 10_000`, rounded with the existing half-up
    money helper. The expected float premium integrates the authored weighted float
    distribution over the SKU/variant bounds (and the variant's wear band when
    fixed); the expected pattern premium uses the same `pattern_for` rules
    (including source-authored phased skins and the deterministic Doppler/Fade/
    Case Hardened/Crimson Web probabilities) and `crafting.unique_pricing` caps.
  - This expectation is a pure function shared by engine and importer (live in a
    pure domain/games helper taking catalog/config bounds), so generator EV/RTP,
    runtime Upgrader chance, runtime case live EV, history stats and tests agree.
  - Stickers and conditional provenance activation are excluded from expected value
    (fresh game prizes have no stickers and provenance starts conditional/inactive);
    any such later premium is disclosed player-side upside and covered by the
    85–92% case RTP headroom. Actual delivered items remain valued with
    `instance_value_cents` for inventory/Market/history payout reporting.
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
- Stack requests `{sku, qty}` resolve against the profile's stack lots using the
  deterministic sell-lot ordering (oldest then id) over **eligible** lots only: unlocked,
  not escrowed, not collateral, not promo-purchased. Locked/promo lots are skipped and
  left untouched; if eligible lots hold fewer units than requested, reject the whole
  request (`upgrade_item_unavailable`) rather than partially consuming. Carried cost
  basis is the sum of the exact consumed lot allocations (same proration as existing
  stack consumption). Preview reports total eligible/requested units and the basis that
  would be carried.
- Preview is read-only and returns all input display data, total stake value, target
  candidate data, raw/capped chance, cap/floor flags, and validation errors.

**Target**
- Exactly one target SKU from the explicit catalog category allowlist (15 categories:
  `knives`, `gloves`, `rifles`, `pistols`, `smgs`, `heavy`, `equipment` (Zeus skins),
  `stickers`, `charms`, `agents`, `music_kits`, `pins`, `patches`, `graffiti`,
  `collectibles`). Only `cases_capsules` and `keys` are excluded. The SKU must resolve
  in the catalog and have a positive FVM value.
- Target value is the expected prize value for `target_sku` (see 6.1, expected
  float/pattern premium included). Target must be strictly more valuable than the stake
  value.
- On a win, one target unit is delivered: unique SKUs mint a unique instance with the
  shared deterministic unique attribute roller (float/wear/pattern), stackable SKUs mint
  a stack of qty 1. The instance is delivered unlocked with `source = "upgrader"`, and
  cost basis = sum of the consumed inputs' cost bases (allocated across stack lots).
  `auto_file_*` runs and provenance creation is recorded. If the target is a stackable
  SKU, one stack lot of qty 1 is minted. The actual delivered item's estimated value
  is `instance_value_cents` and may differ from expected target value due to rolled
  float/pattern; history reports both expected target value and actual delivered value.

**Chance formula**
- Let `S = stake_value_cents` (actual attribute-aware input value), `T = expected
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
- An optional atomic **Upgrade Plan** chains 1..=5 target steps (`steps[i].target_sku`,
  `stop_on_win` boolean) from the same initial 1..=20-unit stake. First-step chance uses
  actual stake value as usual; each subsequent step uses the previous target's expected
  prize value as its stake value (single-target formulas unchanged, 5% edge and 80% cap /
  1% floor applied per step; a step whose raw chance < 1% fails validation before any
  mutation). `stop_on_win=true` ends after the first winning step; otherwise steps
  continue until loss or the final step.
- All steps roll sequentially from the single `games_upgrade` stream for the request's
  serial; inputs are consumed once and increment the serial once. Intermediate targets
  are never minted; on the terminal winning step, only that step's target item is minted
  with the initial inputs' carried basis (using the same target minting rules). On any
  loss, no item is minted and the plan ends. History stores one record with per-step
  target, chance, roll, win/loss and terminal result; preview shows each step's
  chance/EV and never mutates. No unbounded loops, no retry inside the engine, no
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
`rarity` (one of the 6 ordered tiers; deterministic generator assignment validated
against blueprint), `pool_type` (category focus from 6.1, validated against drop-table
categories and standard exact mix/rarity coverage), price_cents, season_id (seasonal
only), theme palette/icon key, hero SKU id(s) for cover art (catalog item images; no new
binary assets required), drop_table entries `{sku, probability_bps, is_top_tier}`
(1..=24 entries), `target_rtp_bps`, `reference_ev_cents`, optional tags. Prices are fixed
integers; drop entries sum to 10,000 bps. Entry SKUs must resolve to catalog items in the
15-category prize allowlist from 6.2 (`cases_capsules` and `keys` excluded) and obey the
case's `pool_type` category restriction.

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
- Deliver each outcome as a normal unlocked inventory item: stackable → stack qty 1;
  unique → unique instance via the shared unique roller with pattern metadata. Cost
  basis = that single case's price for the corresponding open (so bulk opens allocate
  price per outcome). Source `"game_case"`, auto-file, provenance creation, MIB supply
  signal, big-pull detection as per existing thresholds (emit AttentionSignal if large).
  Outcome items are immediately tradable/sellable via existing Vault buyback and Market
  listing flows (result actions, 6.5).
- On insufficient funds/unknown/unavailable case (off-season, games unavailable), reject
  before any mutation.
- Return all outcomes (up to 100) with display summary/value/rarity/float/pattern/edition/
  item ids, total spent, total estimated value, per-open rolls, and messages. The HTTP
  response/cached idempotent result must stay within the existing idempotency byte cap
  (bounded outcome fields; verify with 100-outcome test).
- Persisted history keeps one compact record per bulk request (not one per open) to bound
  snapshots: `qty`, spend/total estimated value, `rolls_bps` array (≤100 `u16` values),
  `outcome_counts` per distinct SKU (≤24 entries: count + value sum), and
  `top_outcomes` (≤10 full outcome summaries with item ids/display data). Small bulk
  opens (≤10) therefore retain every outcome inline; larger opens retain aggregate
  counts, audit rolls and the 10 best outcomes. The response to the opening request is
  always full (all up to 100 outcomes). History/stats counters increment by qty.

**Seasons**
- Deterministic calendar: seasons are 30 game days long, anchored at game day 0
  (world creation day index 0). Season cycle order is defined in `games.json` (4 seasons,
  e.g. Spring/Summer/Autumn/Winter with display names/theme). `season_index =
  game_day / 30`, `season_id = seasons[season_index % 4]`; day length follows existing
  game-day conventions.
- Seasonal case is available only when `case.season_id == current_season_id`. Off-season
  cases are still returned by catalog/detail as `available: false` with rotation info, but
  cannot be opened. No mutation is required at season boundaries (derived on read).
- Event-linked cases: optional `event_tag` on a case references existing world-event
  kind/boom-template identifiers. A tagged case is available only when its season window
  matches (if seasonal) and a matching active world event/boom exists in world state;
  otherwise it is shown locked with an explicit reason. Availability is derived read-only
  from `world_events` state; no events are mutated by games.
- Case of the Day: the current game day deterministically spotlights one currently
  purchasable case (stable rotation from `(game_day, sorted available case ids)`),
  shown via banner/card/API. It changes presentation only — price, odds, EV and RTP are
  identical to the normal case; no discount/free case.

**Economic transparency and generation**
- Game cases are generated offline by an importer command from the committed catalog and
  PriceBook/reference seeds plus a deterministic blueprint table of 100 case themes
  (name/theme/family/season/price band/category mix). The generator writes explicit
  sorted drop tables and deterministic ids. Rerunning with the same inputs is
  byte-identical.
- At generation, each case's reference EV is computed from reference prices and the
  shared expected prize value helper (6.1): unique entries use the expected float/
  pattern premium over the authored distribution/rules, stackables their reference
  price; no speculative provenance/sticker premium. The price is set so target RTP is
  in **8,500–9,200 bps (85–92%)** (house edge 8–15%; ensure
  `price >= reference_ev`). The artifact stores `price_cents`, `reference_ev_cents`,
  `target_rtp_bps`. Validation enforces these and all probability/SKU/family rules.
- At runtime, case API compute live estimated EV and live RTP from current FVM values
  using the same expected prize value helper (current SKU FVM × expected float/pattern
  premium) so the player sees transparent expected odds. Live RTP is informational and
  may drift with the Market after generation; the fixed price never changes mid-run.
  Actual opened outcomes remain valued attribute-aware via `instance_value_cents` in
  results/history.
- No game case is itself an inventory item or Market-listed; only its prizes are items.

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
- Eligible bots are existing active `BotFirm`s (`is_active()`, not retired/bankrupt) with
  actor venue account, `venue_balance(actor_id, Wallet::Vault) >= entry_fee`, and
  `firm.weekly_budget_remaining() >= entry_fee`. (Bots' real economy accounts are used;
  no house subsidy or synthetic bot cash.)
- Selection is deterministic: rank eligible bots by hash of
  `(world.seed, battle_serial, actor_id)` (tiebreak actor_id), take the first N. If fewer
  than `opponents` eligible, reject with `insufficient_battle_bots` before mutation and
  do not partially fill the table.
- Bot debit: Vault venue balance decreases by entry fee; `weekly_spent_cents` increases
  by entry fee; booking matches player/house accounting. Bot statistics/history are not
  added to player history, but their winnings are minted into their inventory (normal bot
  owned items) and supply signals are emitted.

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
- Winner rules (identical random inputs for both modes):
  - `highest`: seat with highest sum of outcome `estimated_value_cents`; tie-break in
    order (1) highest single outcome value, (2) sorted descending outcome value vectors
    lexicographically higher wins, (3) deterministic draw from the battle stream
    (documented, bounded).
  - `underdog`: seat with lowest sum of outcome `estimated_value_cents`; tie-break in
    order (1) sorted descending outcome value vectors lexicographically lower wins,
    (2) lowest highest-single-outcome, (3) deterministic draw from the battle stream
    (documented, bounded). No split pots.
- All outcomes from all seats are minted directly to the winner's inventory after the
  winner is known (final ownership = winner), as unlocked items with source
  `"game_battle"`, basis = the case price of the open that produced each outcome,
  auto-file, creation provenance describing opener/case/winner/mode, MIB supply signals,
  and big-pull attention. This avoids duplicate minting/transfer and keeps
  ownership/provenance consistent. The response/history still shows each seat's outcomes
  and total for the battle animation, including total value, mode and item display data
  (bounded to 4×5=20 outcomes).
- Return mode, seat-by-seat results, winner, player net (`outcome value - entry fee`
  informational), entry fee, case sequence, rolls, messages, notifications/journal,
  progression events.
- If player loses, their outcomes are still minted to the bot winner (normal bot inventory);
  if the player wins, all outcomes (including bots' opened items) go to the player.

### 6.5 Related surfaces

- **Game history**: per-profile bounded list (50) with kind/id/time/case(s) (including
  case rarity)/input summaries/target/outcomes/values/chance/roll/won/opponents/winner/net
  informational; newest first; detail/audit fields included in the same record (no hidden
  RNG). Bulk case opens persist the compact representation from 6.3 (`qty`, aggregate
  counts/top outcomes/rolls) rather than up to 100 full rows. Store denormalized display
  fields needed to render history even if catalog/artifact later changes, while validating
  catalog refs during creation.
- **Public live-drop feed**: last 50 real game events (case drops valued above a
  configurable visibility floor, upgrader wins, battle winners; bot battle wins included
  from player-initiated battles). Bounded, persisted, removed on profile retire/purge
  where applicable. No fabricated entries. Public read cannot expose private data.
  Battle feed entries include the battle mode (`highest`/`underdog`).
- **Result actions and auto-sell**: because game prizes are unlocked normal inventory
  items, the result screen (single or bulk 100 outcomes, upgrader win, battle win) offers
  **Keep**, **Sell to VAULT** (existing buyback quote/execute), **List on Market**
  (existing listing flow), and **Sell all below $X** (threshold selected by user or
  saved preference; batch applies the existing Vault buyback per eligible outcome,
  bounded to returned outcomes ≤100, with per-item success/errors and no bypass of
  buyback guards/margins or Market fees/locks). The server settlement never auto-sells
  inside the roll; batch actions are follow-up mutations through existing endpoints
  using the normal idempotency/lock/promo checks. History/notifications record the
  original game result distinct from any subsequent sale.
- **Fast mode, EV calculator and replay**: server always resolves immediately and
  deterministically; UI has an optional **instant resolve / skip animation**
  preference (also skippable/chunked for bulk reveal) plus per-result **Replay**.
  The read-only calculator/odds view uses public case EV/RTP/odds and Upgrader
  preview/plan data; history records rolls/serial/steps so a result can be replayed
  visually. No extra RNG or implicit mutation on replay.
- **Favorites, preferences and saved views**: per-profile `GamesPreferences` (bounded
  and validated, cleared on retire/purge) store favorite case ids (≤50), favorite target
  SKUs (≤50), saved filter/sort/pool-type views (≤10), instant-resolve flag, default
  battle mode and optional auto-sell threshold. APIs expose read/update with existing
  revision/idempotency envelopes; UI uses them in Cases, upgrader target picker and
  Battle picker.
- **Arcade Pass, season missions, achievements and titles**:
  - Per-profile per-season Arcade Pass state (season index, XP, claimed tiers/missions;
    resets lazily when the 30-day season changes) with fixed XP rules (1 XP per opened
    game case counting bulk qty, 5 XP per terminal Upgrader win, 10 XP per Case Battle
    win) and 10 deterministic tiers. Rewards are cosmetic only — existing title/profile
    badge grants — never cash, items, free cases or credit, so the pass cannot create
    EV. Claims are idempotent and recorded.
  - Five deterministic season missions per season (drawn from a fixed mission bank in
    `games.json`, tracked from per-season counters: e.g. open cases, open a knife-only
    case, win an upgrade, win a battle, win an underdog battle) grant XP/cosmetic
    titles on claim; progress is derived from per-season counters, resets by season,
    and has no cash/item rewards.
  - Lifetime achievements/titles (existing title mechanism, granted once, bounded): e.g.
    first case, first upgrade win, knife-only pull, underdog battle win, 100 cases, streak
    milestones; shown on profile/hub.
  - Public leaderboards: bounded top 20 entries (persisted compactly, stable tie-break
    by earliest achievement time then actor id, retired profiles removed) for largest
    single game pull value, highest Upgrader win value/multiplier, most Case Battle wins,
    most underdog wins and season XP; include player profiles and bots (bots accumulate
    battle stats only from player-initiated battles), with all-time and current-season
    boards. No fabricated entries.
- **Watchlist / Wanted integration**: when a game item is minted to the player (case
  drop, upgrader target, battle winning outcome), evaluate the player's existing
  watchlist predicates and active Wanted criteria against the SKU/base/attributes and
  emit private profile notification(s) (`game_watchlist_match` / `game_wanted_match`,
  bounded, deduplicated per outcome) linking to the inventory item/Market. No auto-buy,
  no auto-listing, no mutation of watchlist/Wanted/orders, no alert for bot-owned drops.
- **Event cases and Case of the Day**: see 6.3 (event-tagged availability derived from
  active world events/booms; deterministic daily spotlight with unchanged odds/price);
  exposed in API/UI cards/banners with locking reasons.
- **Personal stats**: persisted lifetime counters per profile (fixed-size struct, updated
  atomically with records, never truncated when the 50-record history window trims,
  removed on retire/purge): case opens/bulk opens, case spend, actual estimated prize
  value, upgrader attempts/wins/staked/target expected value/delivered value, battle
  played/won split by mode (highest/underdog), per-family/per-pool-type counts, plus
  fixed-size per-season counters/XP/mission/claim state for the current season (reset
  lazily on season change, bounded tick). Estimated values are labelled estimated.
  `/api/games/stats` reads these lifetime totals; history rows remain the retained last
  50 events, and `/api/games/progression` reads pass/missions/titles.
- **Progression**: add three `ObjectiveKind` variants (`OpenGameCase`, `WinUpgrade`,
  `WinCaseBattle`) to the domain vocabulary and ALL lists, emit `ProgressEvent`s from
  successful operations (quantity = opened case count for a bulk case request, 1 per
  upgrade win / battle win, value_cents where sensible), and add a small deterministic
  Arcade quest chain to generated `quests.json` content (no new contacts/trust required)
  using existing quest reward primitives. Regenerate content fixture/golden metadata as
  required.
- **Notifications/journal/SSE**: push profile notifications and journal entries for
  outcomes/battle results; mutations bump world revision and existing tick/revision SSE
  invalidation refreshes game queries. No new SSE frame types are required.
- **Audit honesty**: the engine is deterministic and replayable; history exposes roll/
  chance/serial/stream metadata as an audit trail. This is simulation determinism, not a
  cryptographic provably-fair product claim; docs must say so.

## 7. Architecture and data flow

### 7.1 Domain and artifact

- `crates/domain/src/games.rs` (or `games/`): serde models for `GamesArtifact`
  (schema_version, games_version, generated_at, seasons, cases), `GameCaseDef`,
  `GameDropEntry`, `SeasonDef`, family enums/validators, max constants for artifact
  shape, and pure validation helpers (probability sums, family rules, id/name format,
  season references, price/RTP bounds). No I/O.
- `data/games.json` is generated by a new importer CLI (e.g. `gen-games`) from
  `data/catalog.json`, `data/pricebook.json`/seeds and the deterministic blueprint table
  in `crates/importer/src/games/`; `validate-games` validates schema/catalog references/
  counts/odds/EV/RTP/season rules and fails loudly. Add docs generator output (e.g.
  `docs/GAMES.md`) and wire validation into the project gates/tests.
- Existing catalog/content/pricebook files are not regenerated except the quest content
  needed for the new Arcade quest chain (if this changes golden fingerprints, update them
  deterministically as previous batches did).
- Bootstrap loads `data/games.json` if present, validates fail-closed (malformed/invalid
  artifact aborts startup like PriceBook), attaches an immutable `Arc<GamesCatalog>` to
  `World` (`#[serde(skip)]`, rebuilt on hydration). Absent artifact => games unavailable
  (existing tests/fixtures without games keep working; full data includes it and full
  tests assert availability). `/api/bootstrap` exposes games version/counts/availability.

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
    season countdown/rotation, eligible bot quote, per-profile history/stats/feed,
    upgrader preview/target search.
  - mutations: `open_game_cases`, `execute_upgrade`, `execute_case_battle`, each taking
    `profile_id`, request, `now_ms`; all validate preconditions before mutation and return
    typed results/errors. Idempotency is handled at server middleware using the canonical
    request scope + hash (include all path ids and fields).
- Shared helpers: prize minting (stack vs unique, unlocked, basis/source/auto-file/
  provenance/MIB), stake availability/basis consumption for instances/stacks, house
  cash intake helper. Reuse existing inventory/container/trade-up primitives rather than
  cloning divergent logic.
- State updates:
  - `GamesState.next_serial` increments once per successful executed mutation; rolls are
    derived from pre-increment serial + stream label. No RNG consumption on preview/failure.
  - History/stats/feed updates are bounded (trim oldest across the 50-record cap and feed
    cap). IDs like `game_000001` monotonic via serial; records never reissued.
  - Emit notifications/journal/MIB/progression events after successful settlement; failure
    leaves the world byte-identical.
  - Retirement/purge removes profile game state/history/stats and profile feed entries;
    bot winner items follow normal bot lifecycle.
- Validation/hydration: snapshot structural validation checks bounds/invariants;
  catalog validation checks stored game SKUs/records against catalog where present;
  artifact drift does not invalidate history (records are denormalized), but new
  operations require the loaded artifact to contain the requested case/season config.
  Missing artifact may read existing history (if any) but reject mutations with
  `games_unavailable`.

### 7.3 Server API and DTOs

All reads return revision/world_time_ms as existing public/read endpoints do. Session
mutations accept `X-Idempotency-Key` and use existing idempotency/revision/error
envelopes. Add DTO modules/routes and document every route/error in `docs/API.md`.

Proposed endpoints (names may be finalized in the plan; behavior is fixed):

- `GET /api/games/overview` — public: current season/rotation countdown, `case_of_day`,
  100 case cards (availability incl. event-lock reason/family/rarity/pool_type/price/
  live RTP/top probability/theme/hero image/favorite flag when session), sorted
  server-side via `sort=rarity|price|family|name|top_chance|season` and `order=asc|desc`
  plus optional family/season/availability/rarity/pool_type/event filters (stable id
  tie-break), upgrader rules summary (edge/caps/limits/presets), battle formats/modes/
  rules, games availability/version, active season mission summary.
- `GET /api/games/cases/{case_id}` — public: case detail, full explicit drop table with
  display metadata/images and live values, EV/RTP, season/event availability, rarity,
  pool_type, open price, top-tier disclosure, favorite flag.
- `GET /api/games/cases` (optional dedicated list/cursor alias) — same cards/filter/sort
  contract if list scale warrants pagination.
- `GET /api/games/upgrader/targets` — public/session-optional searchable target list
  (`q`, `min_value_cents`, `max_value_cents`, `category`, preset/multiplier/chance
  filter, favorites filter, cursor/limit bounded) returning SKU display data and current
  server expected value; supports existing catalog image metadata.
- `POST /api/games/upgrader/preview` — session; request `{instance_ids, stacks:
  [{sku, qty}], target_sku}` for single upgrade or `{instance_ids, stacks, steps:
  [{target_sku}, ...], stop_on_win}` for a 1..=5-step plan (mutually exclusive forms);
  validates and returns stake/target values, raw/chance bps, capped flag, per-step plan
  chances/EV, validation errors as structured errors or preview validity.
- `POST /api/games/upgrader/execute` — session + idempotency; executes either form;
  returns result including step rolls/chances/won/delivered item data.
- `POST /api/games/cases/{case_id}/open` — session + idempotency; `{qty: 1..=100}`
  (default 1); returns all outcomes, spend, rolls, messages (compact persisted history as
  6.3).
- `POST /api/games/battles/quote` — session; `{case_ids, opponents, mode}`; returns entry
  fee, selected/eligible bots preview, availability/errors, case rarity/pool_type/cards,
  mode rules (no mutation).
- `POST /api/games/battles` — session + idempotency; same request; executes and returns
  mode, seats/outcomes/winner/rolls/entry fee, case rarity/pool_type metadata.
- `GET /api/games/history?cursor=&limit=` — session; bounded profile history (compact
  bulk records as 6.3; includes mode/steps/rolls for replay).
- `GET /api/games/stats` — session; personal lifetime game stats (incl. mode splits/
  per-family/per-pool counts).
- `GET /api/games/preferences` / `PATCH /api/games/preferences` — session (+
  idempotency for mutation); bounded favorites, saved views, instant-resolve, default
  battle mode, auto-sell threshold.
- `GET /api/games/progression` — session; current season Arcade Pass XP/tiers,
  missions progress, lifetime achievements/titles status.
- `POST /api/games/progression/claim` — session + idempotency; claims eligible pass tier
  or mission reward idempotently (cosmetic title/badge only).
- `GET /api/games/leaderboards?scope=lifetime|season&board=<board>&limit=` — public;
  bounded top-20 entries per board (pull value, upgrader win, battle wins, underdog wins,
  season XP) with stable tie-break.
- `GET /api/games/feed` — public; bounded live-drop feed with case/item/value/rarity/
  pool_type/battle mode/actor display/season info.
- Result actions (Keep / Sell to VAULT / List on Market / Sell all below $X) reuse the
  existing Vault buyback and Market listing endpoints; no game-specific settlement
  bypass is added. EV calculator uses public case/upgrader endpoints (read-only).

Error handling: reuse existing error codes (`insufficient_funds`, validation/auth/
idempotency codes) where possible; add documented game-specific codes such as
`games_unavailable`, `game_case_not_found`, `game_case_unavailable_season`,
`game_case_unavailable_event`, `invalid_game_request`, `upgrade_target_invalid`,
`upgrade_target_too_cheap`, `upgrade_chance_too_low`, `upgrade_too_many_items`,
`upgrade_item_unavailable`, `invalid_upgrade_plan`, `insufficient_battle_bots`,
`invalid_game_preferences`; map to appropriate 400/404/409/503 envelopes. No panics on
bad input.

### 7.4 Web UI

- New primary navigation entry **Games** (`/games`) with route-level code splitting;
  subroutes `/games/cases`, `/games/upgrader`, `/games/battles`, `/games/history`
  (or tabbed hub preserving deep links), using existing `AppShell`, theme, components
  (`SkinCard`, image helpers, formatUsd, SkuLookup/search pickers, query hooks,
  accessible dialogs/drawers).
- **Cases**: grid/list with family/season/price/availability/**rarity/pool_type/event**
  filters **and shared sorting controls including case rarity (`common`…`mythic`,
  asc/desc)**, price, family, name and top chance; saved views/favorites; seasonal banner
  and countdown, event-case locked/active badges with reasons, **Case of the Day**
  spotlight (no odds/price change); case cards with rarity badge showing price/family/
  rarity/pool_type/top chance (knife-only/glove-only/sticker-only/agent-only/charm-only/
  weapon-only badges); detail view with explicit odds table, estimated EV/RTP
  disclosure and read-only EV calculator; quantity picker up to **100** (quick presets
  1/5/10/25/50/100 plus bounded numeric input, live total cost, disabled if funds
  insufficient), optional **instant resolve / skip animation**, and animated reveal of
  server-returned outcomes (respecting `prefers-reduced-motion`, chunked/skippable
  reveal for large bulk opens); outcome cards link to items/inventory/Market detail and
  show **result actions: Keep / Sell to VAULT / List on Market / Sell all below $X**
  using existing flows with per-item results/errors.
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
  **Auto-Upgrade ladder** builder with `stop_on_win` and preview of per-step chances/EV,
  live server-preview chance bar/wheel, clear 5% edge / 80% cap / 1% floor disclosure,
  disabled states for invalid/too-cheap/too-low/funds, execute with result animation,
  replay and history entry; loading/error/empty states (including no promo/locked stake);
  accessible labels and keyboard path.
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
  stored rolls/steps/serial and expandable audit details (values/chance/roll/won/serial;
  compact bulk aggregate/top outcomes/rolls), stats cards; public live drop feed with
  case rarity/pool_type/battle mode.
- **Progression & social**: Arcade Pass season XP/tier track with claim buttons,
  season missions panel, achievements/titles showcase, public leaderboards
  (lifetime/season boards) with stable ordering and empty/loading states.
- **Preferences/favorites**: favorite cases/targets, saved filter/sort views, default
  battle mode, instant resolve and auto-sell threshold persisted via preferences API
  (graceful fallback for anonymous/public reads).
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
7. **Bounded memory/snapshot**: history 50/profile, feed 50 global, record outcomes
   bounded (upgrades 20 inputs and ≤5 plan steps, battle 20 outcomes, case bulk response
   max 100 outcomes with compact persisted history: ≤100 rolls, ≤24 SKU counts, ≤10 full
   top outcomes), preferences ≤50 favorite cases/≤50 favorite targets/≤10 saved views,
   leaderboards ≤20 entries per board, fixed-size pass/mission/achievement state, strings
   bounded; retired/purged profiles cleaned.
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
    auto-buy, no auto-list, no order mutation); auto-upgrade plans are bounded to 1..=5
    steps, atomic, consume the initial stake once, mint no intermediate items, and stop
    on loss as specified.

## 9. Testing and verification expectations

- Domain: parse/validate valid and invalid games artifacts; family/probability/EV/RTP/
  season/SKU/rarity-tier/order/pool_type/category-restriction/count rules (including
  standard 4-per-rarity-tier and exact pool_type mix); case sort/filter parameter contract;
  serialization defaults/backward compatibility.
- Importer: deterministic generation byte-identical rerun; 100 cases and exact family
  counts (24/20/14/12/12/8/10, 56 percentage-based), rarity coverage (standard 4 per tier),
  pool_type mix and every focused case's drop categories restricted correctly (knife-only
  drops only knives, etc.); all SKUs resolve against full catalog; generated blueprint
  prices/EV/RTP bounds; `validate-games` failure cases; content/quest generation updates
  and docs.
- Engine: upgrader values/formula/cap/floor/20-unit limit/target allowlist/atomicity/
  failed-validation byte-identical state/lock/promo/escrow rejection/basis carry/unique
  attribute generation/history/stats/progression/snapshot roundtrip/hydration/replay;
  1..=5-step auto-upgrade plan (per-step chances/rolls/stop_on_win/stop-on-loss/terminal
  mint/no intermediate mints/atomic consume once/validation failure); case open
  probabilities/rolls/bulk 1..=100/serial/delivery/unlocked outcomes/source/provenance/
  house cash conservation/all-or-nothing insufficient funds/off-season/event-lock/compact
  history bounds/top-outcome/outcome-count/roll-array encoding/Case of Day deterministic
  rotation; battle bot eligibility/selection/funds/weekly budget/debits/highest mode/
  underdog mode/tie-breaks/independent random rolls with no predetermined winner/
  outcomes to winner/bot winner/insufficient bots/rematch quote/replay/restart/history
  bounds; preferences/favorites validation & bounds; pass XP tiers/missions/claims
  idempotence/cosmetic-only rewards/season reset/achievements/title grants; leaderboards
  bounds/ties/retirement cleanup; watchlist/wanted match notifications without mutation;
  result actions via existing buyback/listing flows; retirement/purge cleanup; empty
  snapshot shape unchanged and golden fixture compatibility.
- Server: auth, public reads (including server-side sort/filter by rarity/pool_type/
  family/price/name/top-chance and event availability/Case of Day/filter params), CRUD/
  open/upgrade/single & plan/battle routes, validation/error envelopes/codes,
  idempotency per route/path including replay of a 100-outcome bulk open, mode-specific
  battle requests and preference updates, retry-after-failure semantics, preferences/
  progression/claims/leaderboards endpoints, revision envelopes, SSE invalidation,
  history/stats/feed/unavailable games behavior, docs route/error index parity.
- Web: component/API/hook tests for case hub/detail/open, rarity/pool_type/event badges
  and filtering/sorting in both Cases browser and Case Battle case picker, quantity
  picker up to 100/live cost/disabled states, instant-resolve setting, result actions
  (Keep/Sell to VAULT/List on Market/Sell all below $X) with partial error handling,
  retry/repeat/rematch/replay actions and preserved idempotency key on transport retry,
  upgrader picker/presets/favorites/preview/validation/result/new-upgrade-with-target/
  auto-upgrade ladder builder/preview, EV calculator, battle mode selector
  Highest vs Underdog/quote/execute/reveal, history/replay/compact bulk audit/stats/feed,
  Arcade Pass tier/missions/claims/achievements/titles/leaderboards, preferences &
  favorites persistence, watchlist-alert surfacing, Case of the Day/event case UI,
  nav/route tests, reduced motion/accessibility; Vitest/lint/typecheck/build/bundle check.
- Integration/full data: full-catalog smoke with `data/catalog.json` + `data/games.json`
  (100 cases, all available families/seasonal rotation/rarities/pool types/sorting,
  event tags, bulk 100, underdog and highest battles, auto-upgrade plan, preferences/
  pass/leaderboards, retry/rematch), Playwright E2E happy paths and error states;
  existing workspace tests/clippy/fmt/diff check/validators/golden fixtures must pass.
- Documentation: `docs/API.md`, `docs/GAMES.md` (odds, rarity tiers/pool types/sorting,
  bulk 100, result actions, underdog mode, mathematical randomness/probability rules,
  retry/idempotency semantics), `docs/ARCHITECTURE.md`/`docs/TESTING.md` updates as
  needed; `validate-games`/docs generator wired into gates.

## 10. Suggested delivery slices (for the implementation plan)

1. Artifact + domain + importer generation/validation + engine catalog/state + skeleton
   routes/UI availability. (No mutations yet; golden fixture stays valid.)
2. Game cases: generation of all 100 cases (including 56 percentage-based cases,
   rarities, standard pool-type mix, event tags), opening engine + API (bulk up to 100,
   sorting/filtering, preferences/favorites, Case of the Day, calculator) + UI (rarity/
   pool_type sorting, bulk qty, instant mode, result actions, retry/repeat) + tests/feed/
   history.
3. Upgrader: preview/execute + presets/favorites + 1–5-step auto-upgrade plan + API + UI
   (replay/new-with-target/retry) + tests/audit.
4. Case Battles: bot selection/atomic resolution + `highest`/`underdog` modes + API + UI
   (same rarity/pool_type sorting picker, mode selector, rematch/replay/retry) + tests.
5. Seasons, preferences/progression (Arcade Pass, season missions, achievements/titles,
   leaderboards), watchlist/Wanted alerts, event cases/feed polish, docs; full
   verification and final combined gate.

## 11. What is explicitly left to the builder

- Exact module/file splits, helper names, DTO field names not specified above, cursor
  encoding, query parameter names beyond the described behavior, CSS/layout details
  within the existing design system, deterministic blueprint case names/themes/category
  mixes, exact tie-break stream details inside the documented deterministic order,
  exact UI animation mechanics (as long as result is server-authoritative and reduced-
  motion safe), and exact numeric integration/rounding internals of the expected
  prize-value helper (as long as odds/pricing/EV all use the shared expected-value
  function and match the documented float/pattern distributions). Any such choice must
  preserve the numeric rules, bounds, invariants, transparency and backward
  compatibility in this document.

## 12. Designer calls from builder check (2026-12-24)

These four questions were resolved by the designer after the builder check; they are
part of the approved design, not open items:

1. **Attribute premiums in odds/EV**: included via the shared expected prize value
   helper for unique targets/outcomes (expected float + expected pattern premiums under
   the authored distributions/rules); stake values remain actual attribute-aware values.
   Stickers/conditional provenance are excluded, disclosed upside covered by RTP
   headroom.
2. **Mixed stack lots**: use deterministic sell-lot ordering over eligible (unlocked,
   non-escrowed, non-collateral, non-promo) lots only; reject if eligible quantity is
   insufficient; carry exact consumed basis; leave locked/promo lots untouched.
3. **Stats**: persisted lifetime counters per profile, independent of the bounded
   50-record history window; cleaned on retire/purge.
4. **Category allowlist**: 15 eligible catalog categories (`knives`, `gloves`, `rifles`,
   `pistols`, `smgs`, `heavy`, `equipment`, `stickers`, `charms`, `agents`, `music_kits`,
   `pins`, `patches`, `graffiti`, `collectibles`); only `cases_capsules` and `keys` are
   excluded from Upgrader targets and case drop tables.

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
   one serial per request, 100 sequential deterministic rolls, full response up to 100
   outcomes, compact bounded persisted history, stats incremented by qty, UI quantity
   presets up to 100 and chunked/skippable reveal.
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
   result Keep/Sell to VAULT/List on Market/Sell all below $X + auto-sell threshold,
   instant/skip animation + EV calculator + replay, favorites/filter presets, Arcade
   Pass + season missions + achievements/titles + leaderboards, event-linked cases +
   Case of the Day, Upgrader presets/favorites/auto-upgrade ladder, watchlist/Wanted
   match alerts. Excluded: request item 8 battle variants (best-of/themed/difficulty/
   2v2) and request item 10 responsible-play budget/session limits. Game prizes are
   minted unlocked so result actions work immediately through existing buyback/listing
   flows (no new settlement bypass).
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
