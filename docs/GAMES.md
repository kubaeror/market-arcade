# VAULT730 Games Arcade (`data/games.json`)

> Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md) · [`docs/PRICEBOOK.md`](PRICEBOOK.md)

This document is generated deterministically from the committed game-case blueprint,
catalog, PriceBook live-listing medians, content config/events and fixed progression
definitions. It documents every odds, valuation, delivery, season, progression and
idempotency rule enforced by `validate-games` and the runtime engine.

## Snapshot

| Field | Value |
| --- | --- |
| Schema version | `1` |
| Games version | `1.0.0` |
| Generated at (UTC) | `2026-12-24T00:00:00Z` |
| Seasons | 4 |
| Game cases | 100 (56 percentage-based, 44 standard/seasonal) |
| Game-owned titles/badges | 42 (10 tier titles, 20 mission badges, 12 achievement badges) |
| Arcade Pass tiers | 10 |
| Season missions | 20 (5 per season) |
| Achievements | 12 |
| Distinct drop SKUs | 890 |
| Price range (cents) | 28..=17996 |
| Computed RTP range (bps) | 8846..=9200 |


## Case families, rarities and pool types

- Families (100 cases): `chance_1`: 14, `chance_10`: 12, `chance_5`: 12, `coinflip_50_50`: 8, `seasonal`: 20, `standard`: 24, `ultra_0_1`: 10
- Case rarity tiers overall (`common < uncommon < rare < epic < legendary < mythic`): `common`: 19, `epic`: 16, `legendary`: 15, `mythic`: 15, `rare`: 16, `uncommon`: 19
- Pool types overall: `agent_only`: 4, `charm_only`: 2, `glove_only`: 8, `knife_only`: 13, `mixed`: 39, `sticker_only`: 10, `weapon_only`: 24

Standard cases have exactly 4 cases per rarity tier (24 total) and use the exact
pool-type mix below:

| Standard pool type | Cases | Category restriction |
| --- | ---: | --- |
| `knife_only` | 4 | knives only |
| `glove_only` | 3 | gloves only |
| `sticker_only` | 3 | stickers only |
| `agent_only` | 2 | agents only |
| `charm_only` | 1 | charms only |
| `weapon_only` | 6 | rifles/pistols/smgs/heavy/equipment only |
| `mixed` | 5 | any of the 15 eligible categories |

Case rarity is case tier/collection difficulty metadata, never item rarity or odds.
Seasonal cases are 5 per season (20 total); every family other than standard covers
all six case rarity tiers. Case ids are stable `gcase_0001..gcase_0100` with unique names.

## Odds rules

- Every open is an independent draw with replacement from that case's explicit
  `drop_table`; the same SKU may repeat freely.
- There is no pity, guarantee, forced drop, history/profile/time/seed bias, hidden
  weight, dedup/anti-repeat rule, or probability dependence on mode, case rarity,
  pool type, season or event state.
- Each roll is one `below(10_000)`; the engine chooses the first entry whose
  cumulative `probability_bps` strictly exceeds the roll.
- Every drop table has 2..=24 entries, unique SKUs per case, positive integer
  `probability_bps` summing exactly 10,000, and canonical sort: `probability_bps`
  descending, then `sku` ascending.
- Each case has at least one `is_top_tier` entry; `top_chance_bps` is the exact
  top-tier probability sum. Family top-tier sums: `chance_1` = 100 bps,
  `chance_5` = 500 bps, `chance_10` = 1,000 bps, `coinflip_50_50` = 2 × 5,000 bps
  (exactly 2 entries; higher-value entry flagged top-tier, `top_chance_bps` 5,000),
  `ultra_0_1` = 10 bps.
- Standard and seasonal cases must match the exact rarity→top-chance mapping below;
  non-coinflip top entries must have strictly higher expected intrinsic value than
  every non-top entry.
- Determinism exists only for persistence/replay via `(seed, "games_case_open", serial)`.

## Intrinsic valuation and PriceBook eligibility

Intrinsic game value is the single valuation contract for stakes, target/prize EV,
case EV/RTP and result reporting:

```text
intrinsic_value_cents = base_usable_reference_cents
  * (10_000 + float_premium_bps + pattern_premium_bps) / 10_000
```

The scaling is integer half-up with `i128` intermediates, using the engine's real
`FloatTailWeights::DEFAULT` float distribution and `pattern_for` rules/caps configured
by `config.crafting.unique_pricing`. Stickers and provenance are excluded everywhere
from game math; `instance_value_cents` remains display-only in inventory/Market.

- Usable PriceBook reference rule: only `availability == live_listing` entries with
  `quantity > 0` and `median_price_cents > 0` are accepted. The composite key is
  `(market_hash_name, version)` where `version = phase` only when `phase` is one of
  `Phase 1..4`, `Ruby`, `Sapphire`, `Black Pearl`, `Emerald`, otherwise `None`.
- Suggested-only prices, unavailable entries, fallback `1` seed prices and
  `seed_price_cents` are never used for game valuation. If usable pricing is
  unavailable, game mutations fail closed (`games_unavailable`).
- Vanilla/no-float unique SKUs (non-stackable with `min_float_micro == null` and
  `max_float_micro == null`, the vanilla knives) are excluded from case drop tables,
  Upgrader targets and all game prize rolls; the unique roller never mints them.
- Every drop and hero SKU must resolve in the catalog to one of the 15 eligible
  categories (`knives`, `gloves`, `rifles`, `pistols`, `smgs`, `heavy`, `equipment`,
  `stickers`, `charms`, `agents`, `music_kits`, `pins`, `patches`, `graffiti`,
  `collectibles`) and respect the case's `pool_type`. `cases_capsules` and `keys`
  are excluded.
- `reference_ev_cents = floor(sum(probability_bps * expected_value_cents) / 10_000)`;
  `price_cents = ceil(reference_ev_cents * 10_000 / target_rtp_bps)` with
  `target_rtp_bps` in `{8950, 9000, 9050, 9100, 9150, 9200}`;
  `computed_rtp_bps = floor(reference_ev_cents * 10_000 / price_cents)` in
  `8,500..=9,200` bps. Every case records
  `price_basis = "pricebook_live_listing_median_price_cents"`.
- Exact-SKU delivery: outcomes deliver the exact chosen SKU as an unlocked normal
  item (stackable → stack qty 1; unique → unique instance with float clamped to the
  SKU's authored bounds ∩ wear band and pattern via `pattern_for`), never re-resolving
  to another wear variant. Prizes have `promo_purchase = false`, no stickers, inactive
  provenance, `source` in `{"game_case","upgrader","game_battle"}`, creation
  provenance, auto-file for profiles, MIB supply/attention signals and big-pull
  detection using `config.crafting.containers.big_pull_threshold_cents`.

## Bulk open, compact DTO and history budgets

- Bulk open `qty` is `1..=100` (default 1) and atomic: all funds are
  validated upfront (`qty * price_cents` checked/`i128`), the total is debited once,
  outcomes roll sequentially from one stream, and the serial increments **once per
  request** (not per open). Each outcome basis equals that case's open price.
- The compact wire DTO is at most **32 KiB serialized** for `qty=100`
  (`GAME_WIRE_MAX_BYTES = 32768` bytes) and fits the global
  idempotency cache. It carries no display names or images.
- Per-outcome persisted history tuples retain item ref/kind, SKU, estimated intrinsic
  value, roll and compact unique float/pattern keys, capped at
  `100` tuples and at most **12 KiB serialized per record**
  (`GAME_HISTORY_RECORD_MAX_BYTES = 12288` bytes). History
  has no display names/images/repeated blobs; the UI resolves metadata from the
  catalog with SKU fallback. History is bounded to `50` records per
  profile, newest first, and remains readable without the artifact via denormalized
  fallback keys/values. The persisted `World.games` state is omitted while empty so
  legacy snapshots without game usage serialize unchanged at the JSON
  layer (`WORLD_SCHEMA_VERSION` is `2`).

## Result actions and sell-below batch

Outcomes and result actions are grouped by SKU: `GameOutcomeGrid` renders
`Name ×N` cards with image, count, unique float range and total estimated value,
expandable to individual outcome details (single outcomes keep the old card);
`GameResultActions` shows the grouped summary before actions with per-group
`Sell all ×N`, batch **Sell all**, **Sell all below $X** and explicit
**Auto-sell groups below $X**, plus **Keep**, **Sell to VAULT** (single) and
**List on Market**. Single Sell/List reuse the existing Vault buyback/Market
listing endpoints, guards, fees, margins and locks. Grouped names always come
from catalog display names, never raw SKUs.

The batch sell-to-vault endpoints (`POST /api/games/result-actions/sell-to-vault/preview`
and `POST /api/games/result-actions/sell-to-vault`) accept at most
`100` item refs and one required idempotency key. They select
returned outcomes whose estimated intrinsic value is **strictly `< threshold_cents`**
(strict comparator) and whose Vault buyback is available. Preview shows each grouped
buyback quote and total; the grouped confirmation preview lists `Name ×N` rows and
totals. Execution is **all-or-nothing atomic**: every selected item is
validated (game-origin ref, ownership, unlocked, non-promo, tradable, buyback
available/state) before delegating to existing buyback execution; non-tradable
items report line error `item_not_tradable` in preview and execute
`400 game_result_action_failed` with `item_code: "item_not_tradable"`; any failure
returns exact `item_id`/`item_code` extras (plus `message`) and no mutation. Exact stack-lot semantics are preserved by
consuming the referenced stack lots through internal buyback `stack_id` with existing
half-up basis handling; missing usable price refs fail closed (`games_unavailable`,
never zero). No buyback step-downs, margins or suspension are bypassed. Execute
responses include grouped `sold_groups` (`sku`, `display_name`, `qty`,
`proceeds_cents`) and `skipped_groups` (`sku`, `display_name`, `qty`, `reason`)
summaries in addition to per-item exact refs.

The saved profile preference `auto_sell_threshold_cents` is an explicit **opt-in**
(default off / null). Only when set, result creation (`POST /api/games/cases/{case_id}/open`,
Upgrader execute and player-won Case Battle execute) runs server-authoritative
atomic batch auto-sell after the result is created for eligible outcome groups
strictly below the threshold and returns an `auto_sell` summary
(`threshold_cents`, `sold_groups`, `skipped_groups`, `total_proceeds_cents`,
`wallet_vault_after_cents`). Promo-purchased, locked, collateral/escrowed,
non-tradable or otherwise protected groups are skipped with explicit reasons
(never sold), proceeds credit the recipient Vault balance immediately, and
idempotency-key replay replays the identical response without re-selling or
double-crediting. Clearing the preference disables auto-sell; explicit
result-action sales remain user-triggered and follow-up sales do not pollute
game-result history.

## Upgrader

- Upgrader fixed house edge is **500 bps (5%)**; maximum chance is
  **8,000 bps (80%)** (`GAME_UPGRADER_MAX_CHANCE_BPS = 8000`); minimum eligible raw chance is
  **100 bps (1%)**; max stake is
  `20` item units; plan steps are `1..=5`;
  there is no plan-level `stop_on_win` field.
- Formula: with `S = actual intrinsic input value`, `T = expected intrinsic prize value`
  of the target SKU, `raw_bps = floor(S * (10_000 - 500) / T)` in `i128`. Require
  `T > S` (`upgrade_target_too_cheap`) and `raw_bps >= 100` (`upgrade_chance_too_low`,
  never clamp low chances up); then `chance_bps = min(raw_bps, 8000)`. Roll
  `rng.below(10_000)` from `StreamRng::derive(seed, "games_upgrade", serial)` and win
  iff `roll_bps < chance_bps`.
- Targets allow the 15 catalog categories above; only `cases_capsules` and `keys` are
  excluded, along with usable-price and non-vanilla requirements. Non-tradable SKUs
  (keys, collectibles and souvenir-only stickers) are excluded from target search
  and rejected as targets/stakes with `item_not_tradable`. Target expected value
  must be strictly greater than stake.
- Stakes must be owned, unlocked, non-escrowed/non-collateral/non-reserved, tradable
  and not `promo_purchase`. Stack inputs `{sku, qty}` operate on separate `ItemStack` lots:
  duplicate SKU lines, non-stackables and zero qty are rejected; fully available lots
  are sorted by `(acquired_at_ms, id)`; requested qty is allocated across lots and
  consumed with half-up basis split preserving remaining lot basis; consumed units emit
  negative MIB `SupplyChange` signals. Consumed stakes are permanently removed and
  their exact basis is carried to the delivered target. Insufficient eligible units
  rejects the whole request (`upgrade_item_unavailable`).
- Auto-upgrade ladder is **all-or-nothing** consecutive-win steps `1..=5`: the first
  step stake is the actual intrinsic input sum, each later step uses the previous
  target's expected intrinsic prize value, rolls run sequentially from the single
  `games_upgrade` stream for the request serial, inputs are consumed once, serial
  increments once, intermediate targets are never minted, only a terminal winning step
  mints that step's target with initial consumed basis, and any loss ends the plan and
  forfeits the stake. Preview returns per-step and cumulative success probability plus
  compounded EV and is read-only; business-invalid preview returns HTTP 200
  `{valid:false, errors:[...]}`. No internal retry/loops/balance top-up.

## Standard and seasonal rarity top-chance mapping

Standard and seasonal cases derive `top_chance_bps` exactly from case rarity:

| Case rarity | Top chance (bps) |
| --- | ---: |
| `common` | 250 |
| `uncommon` | 300 |
| `rare` | 400 |
| `epic` | 500 |
| `legendary` | 650 |
| `mythic` | 800 |

Exact mapping sequence: **250 / 300 / 400 / 500 / 650 / 800** bps for
`common / uncommon / rare / epic / legendary / mythic`. Lower-tier odds families use
their explicit family top sums (100 / 500 / 1,000 / 5,000 / 10 bps).

## Case battles: Highest and Underdog

- `case_ids` sequence length is `1..=5` (repetition allowed) and
  `opponents` is `1..=3` (seats 1..=4: seat 0 player + 1–3
  bots). Free-for-all only: 1v1, 3-player and 4-player; no best-of-3/5, themed/restricted
  modes, bot difficulty tiers or 2v2/team battles in v1. There are no responsible-play
  budget/session/self-exclusion controls in v1.
- Every seat opens every case in the sequence once (rounds in sequence order). Entry fee
  per seat equals the sum of `case.price_cents` for the sequence; all seats pay the same
  fee and both modes have identical fees and identical drop probabilities.
- Mathematical randomness: each seat/case opening is an independent draw from explicit
  case probabilities — no predetermined winner, no seat/actor/ranking bias, no forced
  bot outcome, no mode-dependent probabilities. Player and bot outcomes come from the
  same `StreamRng::derive(seed, "games_battle", serial)` stream with deterministic order
  (seat 0..N ascending; case sequence order 0..len; one `below(10_000)` per opening plus
  unique-attribute draws where needed). Roll order is independent of mode.
- Bot opponents are active, non-analyst `BotFirm`s with actor venue account, sufficient
  `venue_balance(actor_id, Wallet::Vault)` and effective current-week weekly budget
  remaining for the entry fee using game time `world_time_ms` and
  `progression::time::week_index` (never real `now_ms`). Selection is deterministic by
  hash of `(world.seed, planned_battle_serial = world.games.next_serial, actor_id)` with
  tie-break `actor_id`; quote is read-only/non-binding and execute atomically
  re-evaluates eligibility; fewer eligible bots than `opponents` fails
  `insufficient_battle_bots` before mutation with no partial table/subsidy/replenishment.
- Winner rules use the same rolls/seat vectors in both modes:
  - **Highest**: highest sum of outcome `estimated_value_cents` wins. Tie comparator:
    sorted-descending outcome value vector lexicographically **higher** wins; if still
    equal, uniform tie draw `tie_rng.below(tied_count)` from the same battle stream in
    ascending tied-seat order after all outcome rolls; no further rolls follow; no split
    pot.
  - **Underdog**: **lowest** sum wins. Tie comparator: sorted-descending outcome value
    vector lexicographically **lower** wins; if still equal, the same uniform
    `below(tied_count)` draw in ascending tied-seat order. Mode changes only winner
    ordering/comparator, never probabilities or draws; identical outcomes give each seat
    a 1/N win chance, including all-equal 3/4-seat ties.
- Execution is atomic: validate player funds/cases/availability/bots; debit all entry
  fees into house revenue; increment serial once; roll all seats/cases; determine the
  winner; then mint all outcomes from all seats directly to the winner's inventory
  (no duplicate mint/transfer) as unlocked items source `"game_battle"`, auto-file for
  the player, creation provenance, MIB supply/big-pull attention. Cost basis equals the
  winner's own entry fee allocated deterministically across minted outcomes proportional
  to estimated intrinsic value (half-up with deterministic remainder rule) summing
  exactly to the winner entry fee; losing player entry is realized loss. Response/history
  is bounded to 4×5=20 compact per-seat outcomes with totals, mode, winner, tie-break,
  fees, player net and rolls.

## Seasons, event tags and Case of the Day

- Seasons: 4 seasons of 30 game days using `progression::time::day_index`
  and `day_start_ms`; `season_number = day_index / 30`,
  `season_index = season_number % 4`. Cycle order from the artifact: `spring`, `summer`,
  `autumn`, `winter`.
- Seasonal cases are available only when `case.season_id == current_season.id`;
  off-season cases are returned with `available:false` plus explicit rotation reason and
  there is no mutation at season boundaries. Exactly 5 seasonal cases exist per season
  (20 total).
- Event tags exist only on seasonal cases: at most 4 event-tagged cases total and at
  most 1 per season, referencing long-lived `world_event:<kind>` (world event
  `duration_ms >= 43200000` = 12 game hours) or `boom:<kind>` (boom
  template minimum `duration_range_ms >= 43200000`). No flash/short
  events qualify. Availability requires matching season window AND an active matching
  world/boom event from `world.world_events` at game `world_time_ms`; locked reason is
  explicit and execute revalidates (`game_case_unavailable_event`).
- At least 80 cases must remain always purchasable in every
  season/day/event state; the committed blueprint has 84 (24 standard + 56
  percentage-based + 5 in-season seasonal − 1 event-gated max = 84).
- **Case of the Day** is a deterministic presentation-only spotlight from
  `(game_day_index, sorted ids of currently season-available non-event-gated cases)`
  using index `(day_index % candidate_len)` over sorted candidate ids (documented so
  event state cannot alter it). Event start/end cannot change or relock the spotlight
  mid-day; price, odds, EV and RTP are unchanged; there is no discount or free case.

## Progression and leaderboards

Arcade Pass XP rules: **1 XP per opened case** (counting bulk qty), **5 XP per terminal
Upgrader single/plan win**, and **10 XP per Case Battle win**. Progression is
game-owned cosmetic only — never cash, items, free cases, credit or EV rewards — and
cosmetic titles/badges are defined only in this artifact's `game_titles` (never in
content `events.json` or `quests.json`; no `ObjectiveKind` change in v1).

- 10 deterministic Arcade Pass tiers with fixed cumulative XP thresholds
  `[100, 250, 450, 700, 1,000, 1,400, 1,900, 2,500, 3,200, 4,000]`; tier titles are
  `game_tier_1..game_tier_10` (`kind = title`).
- 5 deterministic season missions per season from fixed bank
  `cases_opened` (target 25, 200 XP), `knife_only_cases_opened` (3, 300 XP),
  `upgrade_wins` (3, 300 XP), `battle_wins` (3, 400 XP), `underdog_wins` (1, 500 XP),
  tracked from current-season counters; ids `game_mission_{season}_{counter}` with badges
  `game_mission_title_{season}_{counter}` (`kind = badge`, seasonal).
- 12 lifetime achievements (first case, 100 cases, 1,000 cases,
  knife-only pull, first upgrade win, 10 upgrade wins, first plan win, first battle win,
  10 battle wins, 25 battle wins, first underdog win, largest pull ≥ 100,000 cents),
  granting game-owned cosmetic badge titles once idempotently.
- Claims are idempotent via a required idempotency key and include expected
  `season_index`; a stale season claim rejects `stale_season_claim` even with a fresh
  key. Unclaimed tiers/missions forfeit at rollover with visible countdown/warning.
  `GET progression` is strictly read-only and never mutates/resets (it derives the
  effective current-season view when stored season is old); persisted reset/rollover
  happens only on the next mutating game/claim action. Retire/purge removes profile
  games state/history/stats/preferences/progression and profile-authored feed entries;
  inactive/retired/bankrupt bots are pruned from bot stats and leaderboards.
- Leaderboards are derived on read from bounded profile stats and bounded bot battle
  stats (no stored top-20 structures), top **20** (`limit` 1..=20), sorted value desc
  then earliest achievement `world_time_ms` asc then `actor_id` asc. Boards:
  `largest_pull` (actual intrinsic outcome value, players only), `upgrader_value`
  (delivered intrinsic value, players only), `upgrader_multiplier` (delivered intrinsic /
  initial intrinsic stake bps, players only, stake > 0), `battle_wins` (players + bots
  from player-initiated battles), `underdog_wins` (players + bots), `season_xp` (players
  only). Scopes are `lifetime` and `season` where meaningful (current season). Retired
  profiles and inactive/retired/bankrupt bots are excluded and cleaned; no fabricated
  entries.
- Preferences/favorites: per-profile `GamesPreferences` with favorite case ids and
  target SKUs each at most `50`, instant-resolve bool,
  default battle mode and optional opt-in `auto_sell_threshold_cents` (default off,
  explicit null clears; bounds validated and cleared on retire/purge). Saved
  filter/sort/pool views live in URL/local UI state only. Public cached endpoints
  never embed per-profile favorite/preference flags; the client merges preferences.

## Idempotency and retry

Every game mutation requires `X-Idempotency-Key` and goes through existing
`commit_idempotent_mutation` with a canonical scope plus request hash covering profile,
route, case/item ids, qty, mode, plan steps, refs, season and threshold (preference
patch canonical JSON distinguishes absent field from explicit `null`). Scopes are
`games.cases.open`, `games.preferences.patch`, `games.progression.claim`,
`games.upgrader.execute`, `games.battles.execute` and
`games.result_actions.sell_to_vault`. Replaying a key
after restart returns the identical compact response without recharging, rerolling or
duplicate claiming. Key reuse with a different body returns `409
idempotency_key_reused`; missing/invalid key returns `400 invalid_request` (reusing
existing codes); validation failures are not cached. Malformed/auth requests use
normal 4xx; preview business-invalid returns HTTP 200 `{valid:false, errors:[...]}`.
Request bounds (array lengths, qty, strings, enums, `i128` checked arithmetic) are
enforced server and engine; request DTOs/engine structs use `#[serde(deny_unknown_fields)]`
so unknown fields reject as 422 `invalid_request` (never `invalid_upgrade_plan`).
Retry/repeat/rematch with the preserved idempotency key returns the original result;
a deliberately fresh key performs a new mutation.

## Live feed floor

The public live feed is bounded to `50` global real entries, newest
first, with no fabricated entries and no private balances/fields. Case drops enter only
at or above the explicit v1 visibility floor **`GAME_FEED_MIN_VALUE_CENTS = 500`**
cents — documented as the v1 visibility floor, not per-world configurable. Upgrader
wins and battle winners (including bot battle wins from player-initiated battles, with
mode for battles) are always included. Entries are removed on profile retire/purge
where applicable.

## Alert and notification rules

Watchlist and Wanted matches emit private `game_watchlist_match` / `game_wanted_match`
notifications when a winning/dropped SKU matches exact SKU-id watchlist entries or an
active unexpired Wanted ad via existing criteria semantics. At most one watchlist and
one wanted notification are emitted per mutation (bulk 100 produces one summary with
bounded matched outcomes, deduped per outcome/ad) to respect `MAX_NOTIFICATIONS=100`.
There is no auto-buy, auto-list, watchlist/Wanted/order mutation and no alert for
bot-owned/traded items. Time bases: bot week/budget and seasons use `world_time_ms` and
`progression::time`, never real `now_ms`; preview/quote/GET never consume RNG or serial
or mutate world.

## Audit honesty

Game outcomes are mathematically random draws from the explicit probability tables,
and seeds/serials make outcomes reproducible for persistence, replay and audit. This
determinism is an **audit trail for simulation reproducibility, not a provably-fair
real-money fairness guarantee**. VAULT730 is a simulated game with no real money,
deposits, withdrawals, external asset APIs or provably-fair real-money claims.

## EV, buyback and fee realization

Reference EV/RTP in this artifact are computed from **FVM-estimated intrinsic value**
(usable PriceBook live-listing median × float/pattern premium). Live EV/RTP uses the
current server price source and intrinsic helper and is always labelled alongside the
reference values; neither is a promise of cash. Actual realization differs:

- Selling to Vault buyback applies existing buyback step-downs, margins and intake
  rules, so proceeds can be below FVM EV.
- Listing on Market incurs existing market fees/margins and price movement, so net
  proceeds can be below FVM EV and are not guaranteed to sell.
- Stickers and provenance never contribute to game math EV, and game outcomes award
  items only — never wallet credit, free cases or cash.

The EV calculator and UI disclose both the FVM-estimated EV and the rough buyback / fee
realization so players can compare odds against realistic proceeds.
