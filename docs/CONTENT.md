# VAULT730 Content Data Pack (`data/content/`)


> Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/BALANCE.md`](BALANCE.md) · [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md)

The content pack is the data-driven half of the game: global rules and economy
anchors (`config.json`), the twelve contacts (`contacts.json`), the campaign /
quest system (`quests.json`), the world calendar, newsroom, titles, predictions
and rival templates (`events.json`), the cosmetic office catalog (`office.json`)
the named bot ecosystem (`firms.json`), and the procedural generated-agent
identity pools (`agent_identities.json`). Tasks 8–11 adapt the engine to this
data; nothing here is prose to be hardcoded.

All seven files share the envelope `schema_version` (currently `1`),
`content_version` (`1.0.0`) and `generated_at` (UTC RFC 3339). The content is
generated deterministically by the importer and validated in CI.

## Commands

```sh
# Regenerate data/content/*.json (deterministic; validates before writing)
cargo run -p importer -- gen-content --data-dir data
# Validate catalog + content with count summary
cargo run -p importer -- validate-content --data-dir data
```

`gen-content` builds the seven documents, validates them against `data/catalog.json`
and refuses to write anything when an invariant fails. For the fixed committed
timestamp the output is byte-for-byte reproducible (asserted by a test).
`validate-content` also runs the expanded catalog quality lint (container
obtainability/odds, names/images, non-tradable policy allowlist).

Runtime validation is layered: the API image build runs `validate` and
`validate-content` before baking `data/` (and CI runs the same commands plus
the deterministic `gen-content` diff); `domain` parsers enforce shared
envelope versions, runtime section shapes, unique quest ids and catalog
cross-references at startup; `engine::world::validate_runtime_data` checks the
cross-crate runtime subset (`domain::content::parse_content` →
`GameConfig::validate` plus catalog/runtime checks). The server intentionally
does not depend on `importer`; full authoring validation stays in CI/build.
Guard tests keep the layers aligned:
`crates/importer/tests/runtime_schema_completeness.rs` checks the original
envelope/anchor/count/hydration assertions plus recursive field-by-field
parity (importer↔domain config payloads after only documented
envelope/authoring/default-insurance normalization, all seven importer
authoring payloads vs committed raw documents, and domain typed views vs raw
subsets), pins the golden runtime `config_fingerprint`/`content_fingerprint`
and `GameConfig` serialization length, and verifies importer type aliases
resolve to the canonical domain config types;
`crates/importer/tests/config_validator_parity.rs` differentially
checks the importer and domain config validators (shared hard invariants,
documented authoring-only divergences, safety property); and
`crates/importer/tests/content_docs_drift.rs` keeps this document in sync with
committed config sections and vocabulary constants. See
`docs/ARCHITECTURE.md` ("Runtime data validation").

### Canonical config schema

`domain::content::config` is the single canonical config schema with two views
over the same shared section types:

- authoring `Config` (payload without the shared envelope; exact committed
  field order, `#[serde(deny_unknown_fields)]`, every top-level field required)
  plus `Units`; the importer's `content::config` re-exports it and its old type
  names as aliases, and keeps only authoring policy (generator literals and
  validation, including the `units`/`comments` contract);
- runtime `GameConfig` (snapshot/config-fingerprint contract; no
  `units`/`comments`, unknown future top-level sections ignored).

Canonical shared section structs reject unknown fields
(`#[serde(deny_unknown_fields)]`) while keeping their documented serde defaults
for legacy/partial runtime documents: authoring `Config` requires every
top-level section, and nested fields with documented serde defaults fall back
to those defaults when missing (previously the importer rejected all missing
nested fields); required nested fields without a default still reject missing
values. The importer still enforces all authoring semantic anchors, ranges,
cross-section checks, and the historical narrow authoring bounds that widened
domain types now accept (quiet-desk non-negative/u8 ranges, locker limits and
string auto-file rules, league cohort/threshold/division order <= 255).
`credit.insurance` is always emitted by authoring `Config` (matching committed
`config.json` and byte-identical `gen-content`) while runtime `CreditConfig`
omits default insurance from snapshots/fingerprints.

Other content documents (`contacts.json`, `quests.json`, `events.json`,
`office.json`, `firms.json`, `agent_identities.json`) still use importer
authoring models vs domain typed views behind the parity guards above; their
schema unification is incremental follow-up only while those guards stay green.

## Units and conventions

| Unit | Meaning | Where |
| --- | --- | --- |
| `usd_cents` | integer USD cents (never floats) | all money |
| `bps` | basis points, 1% = 100 | rates, fees, weights |
| `micro` | micro-units, 1.0 = 1 000 000 | float bounds, multipliers |
| `game_ms` | game-time milliseconds | durations, locks, cadences |

- Every numeric config value is an integer. Sections carry a human-readable
  entry in the top-level `comments` map of `config.json`.
- Percent fields (quest objectives like `hold_float_percent`) use the `count`
  field as an integer percent.
- Text is plain English. Validator-enforced rules: no HTML (no `<`/`>`), no
  `TODO`/`lorem`/`fixme` markers, bounded lengths (titles ≤120, descriptions
  ≤400, bios ≤400, journals ≤400, taglines ≤80, headlines ≤200, templates ≤300
  chars). Amounts are engine-formatted on the frontend; templates use
  `{placeholders}` rendered from real numbers (vocabulary below).

## `config.json` — global rules and anchors

Top-level sections: `game`, `currency`, `units`, `clock`, `session`, `locks`,
`market`, `difficulty`, `vault`, `promos`, `booms`, `quiet_desk`, `lot_house`,
`armory`, `credit`, `predictions`, `leagues`, `provenance`, `lockers`, `bots`,
`fees`, `risk_caps`, `valuation`, `market_maker`, `crafting`, `simulation`,
`comments`. Within `simulation`, optional `instruments` (T45), `realism`
(T56) and `market_events` (T57) sections default to disabled and are omitted
from serialized defaults; `simulation.realism` and
`simulation.market_events` fields/bounds are documented in
[`docs/ECONOMY_SIMULATION.md`](ECONOMY_SIMULATION.md).

### `market` / `valuation` (Task 5)

- `market`: `big_print_threshold_cents` 50000 ($500 notional threshold for
  `BIG PRINT`), `tick_candle_history_ticks` 500 (bounded 5-minute candles per
  active SKU), `ladder_min_steps` 2, `ladder_max_steps` 10,
  `recent_trades_limit` 100, `tape_history_entries` 5000 (bounded Global Tape
  retention), `iceberg_default_tip_bps` 2000 (20% default visible tip),
  `iceberg_min_tip_qty` 1. `promos` (Batch P CS.MONEY-style promotions)
  carries `max_concurrent` 32 (global cap across live active and scheduled
  campaign/clearance promo records), `max_clearance_concurrent` 8 (live
  clearance cap), clearance `duration_range_ms`
  [3600000, 172800000] (1h–48h), `stock_limit_range` [5, 250],
  `min_discount_bps` 1500, `max_discount_bps` 6500,
  `clearance_discount_bps` 5000, hero campaign controls
  `hero_min_active` 4, `hero_target_active` 5, `max_hero_campaigns` 6,
  `featured_skus_range` [4, 5], `campaign_duration_range_ms`
  [21600000, 129600000] (6h–36h), `campaign_restock_unique_target` 3,
  `campaign_restock_stackable_target` 14 (top-ups stay below the soft cap),
  `upcoming_campaigns` 1, and `promo_overhang_ms` 172800000 (2-day post-promo
  bot buy-price cooling window). `booms` controls the deterministic
  category/collection boom scheduler: `enabled` true, `cadence_ms` 21600000
  (6 game hours), `duration_range_ms` [43200000, 129600000] (12h–36h),
  `max_active` 2, `cooldown_ms` 172800000 (2 days; effective per-template
  cooldown is `max(template.cooldown_ms, booms.cooldown_ms)`),
  `bust_chance_bps` 5000 and `first_boom_delay_ms` 0 (bootstrap immediately).
  `vault.pricing` summarizes Vault quote
  pressure terms: `supply_pressure_max_bps` 3000,
  `demand_pressure_max_bps` 4000, `volatility_premium_max_bps` 2500,
  `buyback_pressure_per_unit_bps` 300, `buyback_pressure_max_bps` 3000,
  `min_sale_cents` 1 and `min_buyback_cents` 1.
- `valuation.reference`: `min_price_cents` 1; `daily_drift_max_bps` 150,
  `daily_mean_reversion_bps` 100 (anchor pulled toward catalog seed per game
  day), `tick_mean_reversion_bps` 5 (reference pulled toward anchor per tick),
  `shock_max_bps` 5000 (cap for event shocks).
- `valuation.tape_impact`: `base_impact_bps` 2500 (fraction of the trade-price
  distance to reference), `min_impact_cents` 1 (every public print has a
  non-zero effect unless clamped at the minimum price), `max_print_impact_bps`
  250 (per-print cap relative to reference), `max_size_ratio_bps` 50000
  (notional/liquidity-proxy ratio cap), `size_reference_units` by liquidity
  tier (high 200, medium 80, low 25), `vault_buyback_size_reference_units` by
  liquidity tier (high 8, medium 4, low 2; replaces `size_reference_units` for
  `vault_buyback` prints), `venue_weights_bps` for all ten venues (Market
  10000, Vault Retail 8000, Vault Buyback 10000, Exchange/Wanted/Auction
  5000, OTC/Bundle 4000, Liquidation 6000, Quiet 0 — Quiet never prints).
- `valuation.fvm`: `min_cents` 1; `liquidity_weights_bps` max market weight by
  tier (high 4000, medium 2500, low 1000), `liquidity_confidence_bps` base
  confidence (8000/5000/2500), `one_sided_quote_weight_bps` 2500,
  `max_quote_deviation_bps` 1500 (quotes clamped around reference),
  `max_tick_move_bps` 300 (per-tick FVM bound), `vault_weight_bps` 2000
  (used only when a Vault quote hook is set; absent by default),
  `attribute_premium_cap_bps` 1500 (hard cap for provenance/attribute premium
  hooks).
- `market_maker` (Phase MM-0/1, display-only indicative depth): `enabled`
  true, `indicative_levels` 3 (validated 1–5), `base_spread_bps` by catalog
  liquidity tier (`high` 80, `medium` 150, `low` 300),
  `supply_tier_spread_bps` `[600, 350, 200, 100, 40, 0]` for PriceBook tiers
  0..5 (unmapped fallback maps high/medium/low to tier index 4/3/2),
  `confidence_penalty_bps` `{live: 0, heuristic: 40, stale: 80}`,
  `volatility_spread_bps` 250 (cap on bounded candle-window or regime
  volatility), `inventory_skew_max_bps` 30 (tier-0 positive through tier-5
  negative), `level_step_bps` 60, `level_qty_weights_bps` `[10000, 6000, 3500]`
  (bps of the tier/liquidity baseline; length must equal `indicative_levels`),
  `min_spread_bps` 20 and `max_spread_bps` 1200. Validated rules: levels
  1–5, all three liquidity base spreads present in 1–5000, exactly six supply
  tier penalties each <= 5000, confidence penalties <= 5000,
  `level_step_bps` 1–5000, weights 1–10000 matching the level count, and
  `1 <= min_spread_bps <= max_spread_bps <= 10000`. The engine derives pure
  on-demand `IndicativeBook` depth (`executable: false`, source
  `indicative_market_maker`) without persisting quotes, touching orders,
  matching, escrow or cash; see `docs/API.md` Market detail/book.
  The former Phase MM-2 backed venue fields are retained for config/snapshot
  schema compatibility but are retired: `backed_enabled` defaults to `false`
  (the engine helper `market_maker_backed_enabled()` is unconditionally
  `false`), and the legacy anchors `capital_cents` 50000000,
  `max_active_skus` 32 (validated 1–128), `levels_per_side` 2 (1–5),
  `unique_units_per_side` 2 (1–100), `stack_units` 12 (1–1000),
  `requote_interval_ticks` 1, `quote_ttl_ticks` 5 (must be >= requote interval
  and <= 10000), `max_inventory_value_cents` 25000000,
  `category_exposure_cents` 10000000 (both positive), `max_drawdown_bps` 2500
  (1–10000) and `min_reserve_cents` 5000000 (0 <= reserve < capital) are still
  validated but fund/seed nothing. `market_maker_core` never seeds or quotes;
  executable liquidity comes from account-backed sharded Market Maker desks.
- `risk_caps` also bounds market engine inputs: `max_order_units` (1000 per
  order/ladder step), `max_basket_legs` (10), `max_pending_orders` (200 per
  owner); `locks.purchase_lock_ms` (1800000) is multiplied by the active macro
  trade-lock multiplier (default 10000 bps = 1.0x).

### `clock` / `session`

- `tick_ms` = 300000 (5 game minutes); `speed_presets` exactly
  `[1, 5, 10, 25, 100, 250, 1000]`; offline catch-up always x1.
- Heartbeat every 10 s; a session ends after 30 s without one.

### `difficulty` (per profile: `casual`, `standard`, `hardcore`)

| Field | Casual | Standard | Hardcore |
| --- | --- | --- | --- |
| `starting_market_cents` / `starting_vault_cents` | 100000 / 100000 | 35000 / 35000 | 10000 / 10000 |
| `seller_fee_tiers[]` (ordered, `below_gross_cents` bound + `rate_bps`) | 300 (flat) | 500 below 100000, 300 above | 700 below 100000, 400 above |
| `vault_base_markup_bps` | 1000 | 1600 | 2200 |
| `vault_base_buyback_margin_bps` | 1200 | 1800 | 2500 |
| `bot_activity_multiplier_micro` | 750000 | 1000000 | 1250000 |
| `volatility_multiplier_micro` / `event_frequency_multiplier_micro` | 750000 | 1000000 | 1350000 |
| `promo_discount_range_bps` | [3000, 5000] | [1500, 4500] | [1000, 3500] |
| `promo_stock_multiplier_micro` | 1500000 | 1000000 | 800000 |
| `quest_cash_reward_multiplier_micro` | 1250000 | 1000000 | 800000 |
| `trust_threshold_multiplier_micro` | 800000 | 1000000 | 1200000 |
| `intake_capacity_multiplier_micro` | 1250000 | 1000000 | 800000 |

Seller fee tiers are ordered and the first tier whose `below_gross_cents`
exceeds the gross sale wins. Quest cash rewards multiply the base
`amount_cents` by `quest_cash_reward_multiplier_micro`; objective targets scale
per-objective via `difficulty_scale_micro` (default 1.0).

### `locks`

`purchase_lock_ms` 1800000 (30 game minutes), `reward_lock_ms` 21600000 (6 game
hours), `offer_expiry_ms` 43200000 (12 h), plus the trade-lock multiplier
default 10000 bps that macro events temporarily change.

### `vault` (design §7.6–7.7)

- `min_buyback_margin_bps` 300 hard guard: `buyback ≤ sale × (1 − 300 bps)`.
- `pricing`: pressure-term caps and $0.01 floors.
- `intake`: `k_soft_bps` 13000 / `k_hard_bps` 20000 (soft/hard cap multipliers
  of the target stock), `base_target_units` per liquidity tier, per-category
  `category_caps` (`max_units`, `max_fvm_cents`, `max_share_house_bps`; the
  committed unit caps are calibrated to the curated catalog variant counts (scaled proportionally in virtual/full-catalog mode, with FVM caps also tracking the category reference price level) so
  seeded initial stock starts open rather than immediately FULL: knives 800,
  gloves 400, rifles 6200, pistols 5100, smgs 3700, heavy 2600, stickers 5000
  (with an 800,000-cent FVM cap and a 4000-bps house-share cap calibrated to
  the price/rarity-aware sticker stock scale; virtual scaling yields ~727k
  units, ~$2.24M reference FVM and the 80% share ceiling),
  cases_capsules 1400, keys 950, collectibles 400, charms 1000, agents 800,
  music_kits 1000, pins 1100, patches 900, graffiti 850),
  per-profile rolling 24 h `quota` (units, value, per-SKU, Mina Park bonus
  bps), intake `states` (`limited_tier_multipliers_bps` [9500, 8800, 8000],
  `resume_threshold_bps` 8000 hysteresis, `state_min_duration_ms`,
  `reopen_quota_bps` 3500), buyback `step_down` multipliers when the house
  reserve depletes, and `initial` stock/stamp/flood anchors.
- `house`: reserve target/minimum, per-difficulty recapitalization cadence.

### `quiet_desk` (design §8.4)

- `cut_tiers_bps` [400, 350, 300, 250, 200] by trust level 1–5.
- `buy_premium_range_bps` [10200, 12500] / `sell_discount_range_bps`
  [8000, 9800] — quiet prices are percentages of FVM. Indication prices use
  these bounded ranges; general builder deals derive one leg percentage from
  the counterparty archetype's bounded defaults (give 8600..9800, receive
  10400..12000) server-side. Client-supplied `give_pct_bps`/`receive_pct_bps`
  request fields are not part of the contract and are ignored; preview/deal
  responses expose the effective values read-only.
- `depth`: per-day unit limits and max ticket float share by trust.
- `exposure`: max 100, cooling-off 85, resume 70, decay 4/day, base increment
  6/trade, counterparty risk +2, trust reductions.
- `leak`: base 500 bps per trade + 100 bps per exposure point over 50, trust
  reductions.

### `lot_house` (design §8.5)

Bundle commission 300 bps; collector auction listing fee 200¢ + 500 bps seller
commission; anti-snipe 5 game minutes with max 6 extensions; 20 active lots per
profile; bundle duration 1–14 days; suggested discount 8500–9500 bps; auction
durations 6 h / 24 h / 3 d / 7 d; min bid increment `max($0.50, 2%)`.

### `armory` / `credit` / `predictions` / `leagues`

- Armory: pass 999¢, max 5 active passes, 40 credits per pass, 1 credit per
  100 XP, 4-week rotation, configured offer credit range 5–40, per-profile
  limits 5–20, 6 h redemption lock, and `xp_event_caps_per_day` (Task 8
  extension: daily XP caps per event type `trade` 1000, `quest` 5000,
  `contract` 3000, `opening` 1000, `trade_up` 1000, `craft` 1000). Offers are
  priced from live/reference FVM, not stale catalog seed prices: candidate
  SKUs must be retail-sellable with live FVM in `offer_min_fvm_cents` ($1)
  ..=`offer_max_fvm_cents` ($8); cost credits =
  `clamp(ceil(FVM / offer_target_value_per_credit_cents), credit min, credit max)`
  with `offer_target_value_per_credit_cents` $0.20; profile limits are
  additionally clamped so `FVM × profile_limit ≤
  offer_max_profile_redeemable_fvm_cents` ($100); total gross offer EV per pass
  is bounded by `offer_max_ev_bps_per_pass` (9000 bps = 90% of the $9.99 pass,
  $8.99). Redemption re-checks current FVM and all caps (`can_redeem`,
  `value_limit_reached`, `409 armory_offer_value_limit`). XP earned after pass
  activation progresses every active pass in parallel and is capped per game
  day by event type. It also carries `bot_redemption_limit_per_offer` (10)
  and `bot_redemption_limit_per_rotation` (40 units) quotas for non-profile
  actor/bot participation in the Armory (same pass/XP/credit rules, separate
  actor wallet/state).
- Credit: LTV ladder 50% / 65% (margin call) / 80% (liquidation), 6 h grace,
  100 bps origination fee, per-difficulty daily interest (50/80/120 bps),
  per-category collateral haircuts, 1500 bps liquidation discount. Nested
  `credit.interbank` (default `enabled: false`) configures the T13
  agent-to-agent deposit/lending market: rate bounds 10–1000 bps/day, max risk
  premium 300 bps, max LTV 6000 bps, liquidation LTV 8000, tenor cap 30 days,
  principal bounds 1000–5,000,000¢, optional house fee and bounded offers/open
  loans; config validation rejects inverted/out-of-range bounds. Nested
  `credit.insurance` (default `enabled: false`) configures the T15 guarantee
  pool: coverage bounds 1000–5,000,000¢, 500 bps premium per 30-day term
  (rounded half-up) with 100¢ minimum, 30-day default / 90-day max term,
  per-actor/global/default-auction retention caps, 6 h default-auction duration
  and 1500 bps start-price discount; disabled by default and omitted from
  serialized default rules.
- Simulation `agent_business` (default `enabled: false`): T14 operating cost
  bounds/intervals (flat 100¢, 0 bps, cap 10,000¢ per period, every 288 ticks),
  payroll caps (0¢ scheduled by default, max 10,000¢), dividend interval 2016
  ticks / 20% of positive realized PnL capped at 50,000¢, max 8 shareholders
  and 1,000,000¢ explicit external-investor contribution/buyback caps.
- Predictions: 100 bps fee, 3–6 active markets, 1–7 day durations, prices
  1–99¢, 50¢ void payout, per-profile position and self-market caps. Market
  creation escrows the funded `house_bankroll_cents` out of the liquid
  Treasury reserve above its operating floor; settlement pays winners from the
  full escrow and returns unused bankroll/residual pool cash to Treasury (no
  new persisted config/World field; legacy pre-escrow active markets are kept
  as-is and the fresh seed-730 reset is the approved rollout).
- Leagues: 8-week seasons, 20–30 cohorts, promote top 25%, demote bottom 20%,
  tiebreak order `liquidation_value` → `lower_drawdown` → `achieved_earlier`,
  six divisions (`bronze` … `vault_elite`; display metadata in firms.json).

### `provenance` / `lockers` / `bots` / `fees` / `risk_caps`

- Provenance eligibility: rarities `rarity_legendary_weapon`,
  `rarity_ancient_weapon`, `rarity_contraband_weapon` plus an FVM threshold of
  $50 (`min_fvm_cents` 5000); premium caps (Curator Choice +800, Masterwork
  +1200, Featured +500, Craft Seal +800, total cap +1500 bps); certification
  fee is `max($5 flat, 1.5% FVM min $2, premium_bps × max(FVM, market reference))`
  (3/day), so the fee always covers the full tier premium uplift granted on
  the item's reference/FVM basis
  and certification cannot create net positive value beyond fee/realization
  (Vault buyback uplift ≈ 82% of the premium before state multipliers).
- Lockers: 4 defaults, max 12, max 20 auto-file rules.
- Bots: per-difficulty active counts per archetype; capital tiers 1–4 with
  difficulty multipliers (×0.75 / ×1.0 / ×1.35).
- Fees: Exchange 300 bps on total partner-given value (received items +
  `partner_topup_cents`), Wanted 0, OTC 100–500 bps.
- Risk caps: 90% max position share of float, 1000 max order units, 10 basket
  legs, 200 pending orders, bankruptcy hysteresis.


### `crafting` / `vault` Task 6 extensions

- `crafting.containers`: `max_bulk_open` 500 (maximum containers per open
  request; `all_possible` is capped by it), `big_pull_threshold_cents`
  50000 ($500 estimated outcome value flags BIG PULL and emits Attention) and
  `ev_house_edge_bps` 1000 (10% house edge, validated 1000..=5000): container
  opening EV (preview-consistent, including unique wear resolution and
  conservative float/pattern premium) must stay at or below acquisition
  reference × `(1 − edge/10000)`, with acquisition = container reference +
  matching key reference when `requires_key`. The floor is enforced across
  Vault sale/quote/promo/campaign paths and promo creation clamps discounts to
  stay above it.
- `crafting.trade_up`: `standard_inputs` 10 (Consumer..Classified) and
  `covert_inputs` 5 (Covert knife/glove contracts).
- `crafting.stickers`: `max_slots` 5, `apply_rate_bps` 3000 (fraction of
  current sticker reference value added as collector uplift), `combo_bonus_bps`
  1000 (five identical stickers filling all slots bonus), `uplift_cap_bps` 5000 (legacy cap; the
  current formula caps display uplift at 90% of sticker reference/cost and
  cash-out uplift at 90% of sticker cost basis
  relative to base skin reference).
- `crafting.unique_pricing`: `float_premium_max_bps` 1000,
  `pattern_premium_max_bps` 2000, `total_premium_cap_bps` 8000; provenance
  premiums add on top using the `provenance` caps (total 1500 bps and
  valuation attribute premium cap).
- `vault`: `min_buyback_margin_bps` 300 hard guard, pricing pressure caps
  (including per-buyback decaying `buyback_pressure_per_unit_bps` 300 /
  `buyback_pressure_max_bps` 3000), intake target/caps/quota/states/step-down/
  initial stock anchors and house reserve/recap cadence are consumed by the
  Task 6 engine. The category cap unit values above are the committed
  calibrated values.
- `provenance`: eligibility rarities/classes + `min_fvm_cents` 5000, premium
  caps, certification flat/percent/min fee and 3/day cap. Curator certificate
  fee is `max(flat, max(round(FVM × percent), min),
  round(max(FVM, market_reference) × premium_bps))` so the fee covers the full
  tier premium uplift on the item's reference/FVM basis (legacy FVM-only
  helpers are deprecated).
- `lockers`: four default lockers (Main Shelf first), `max_lockers` 12,
  `max_auto_file_rules` 20; auto-file rules are profile state, not content.

### `simulation` (full-simulation contract)

One coherent additive section on `GameConfig` (domain) and importer `Config`,
generated by `config_build` and validated identically by domain and importer.
Every nested struct carries `#[serde(default)]`, so partial/legacy config JSON
decodes with complete defaults, while unknown fields are rejected (importer
`deny_unknown_fields`). All values are integers (`bps`, `micro`, `cents`,
`game_ms`/game ticks). The committed generated release config enables
`population.enabled=true` (1,000 active agents at fresh seed 730); the domain
serde fallback keeps `false` for partial/legacy documents, which preserves the
legacy 28-bot roster when simulation is not configured. Game demand and
optional P1/P2 surfaces stay disabled.

- `population`: `enabled` true in the committed generated config (domain serde fallback false), `include_founders` true, `bands` keyed by
  canonical archetype ids with exact defaults `market_maker` 100, `flipper`
  220, `sniper` 120, `collector_fund` 90, `whale` 50, `unboxer_alchemist` 120,
  `casual_cohort` 250, `analyst` 50 (sum 1,000; `market_maker` is the liquidity
  desk, `analyst` the research/analyst band), `stress_multiplier_bps` 20000
  (2x = 2,000 active), `max_active` 2000, `max_archived` 4000,
  `birth_cadence_ticks` 12, `retire_cadence_ticks` 288,
  `replenish_delay_ticks` 72, `max_births_per_tick` 4,
  `max_retirements_per_tick` 4. Unknown archetype keys and oversized
  total/stress totals are rejected; when enabled, all eight bands must be
  present and positive.
- `scheduler`: `agent_actions_per_tick` 500, `fairness_window_ticks` 20,
  `max_actions_per_agent_per_tick` 4, `max_actions_per_archetype_per_tick`
  120, `max_actions_per_venue_per_tick` 160, `tick_deadline_ms` 250,
  `catchup_deadline_ms` 5000, `max_catchup_ticks_per_batch` 64 (bounded,
  positive budgets; T48 validates that `agent_actions_per_tick ×
  fairness_window_ticks` covers all enabled population bands and each
  archetype cap × window covers that band, and caps catch-up batches at
  `max_catchup_ticks_per_batch`). T48 extends T30 with a deterministic
  archetype-interleaved weighted round-robin agent cursor, overdue-first
  window safety net, speed-scaled action-budget share (x1 full, x1000 3 076
  bps, floored to preserve the fairness window), persistent starvation/
  late-skip/fairness counters and the fixed-order deterministic deadline
  pipeline (`engine::sim::deadlines`). The scheduler persists an incremental
  active-agent index/queues updated on births/retire hooks and inspects only
  action-budget-bounded slots per tick (no all-agent per-tick rebuild;
  `scheduler_agents_visited`, `active_agents_scanned`). The committed generated
  config sets `population.enabled=true` (1,000 active agents including
  founders; 2,000 with the stress multiplier); the curated test fixture keeps
  `population.enabled=false` to exercise the legacy 28-bot roster path.
- `liquidity`: `desk_shards` 32, `min_desks_per_sku` 2 (at least two
  independent desks per tradable SKU), `levels_per_side` 3, `quote_ttl_ticks`
  5, `requote_interval_ticks` 1, `max_quote_units` 100,
  `max_quote_notional_cents` 5000000, `max_desk_inventory_units` 250000,
  `max_quotes_per_desk` 8192, `allow_legacy_anonymous_quotes` false,
  `allow_indicative_fallback` false. Both legacy/fallback flags are rejected
  when `population.enabled` is true (no executable anonymous quotes or
  display-only fallback panels in enabled simulation).
- `volatility` (T40 all-SKU speed-aware dynamics): `daily_drift_max_bps`
  1200, `daily_mean_reversion_bps` 800, `tick_mean_reversion_bps` 25,
  `max_tick_move_bps` 500, `collar_min_bps` 3500 (0.35x anchor),
  `collar_max_bps` 25000 (2.5x anchor), `momentum_weight_bps` 1500,
  `volatility_clustering_weight_bps` 2000, `event_shock_max_bps` 5000,
  `target_daily_range_low_liquidity_bps` `[500, 1500]` (5–15%),
  `target_daily_range_high_liquidity_bps` `[200, 600]` (2–6%),
  `speed_amplification_max_bps` 35000 (3.5x cap; validated 1.0x–4.0x).
  Runtime `engine::valuation::dynamics::derived_market_state` consumes these
  anchors for pure O(1) derived mid/vol/spread on all untouched SKUs; the
  integrated speed-time phase keeps `set_speed` continuous and catch-up chunk
  invariant (`engine::sim::SpeedSemantics`); pure waveform amplitude scales to
  the analytic per-tick slope bound so `max_tick_move_bps` holds at x1/x1000,
  and explicit multi-tick skipped-boundary jumps use `sqrt(delta_ticks)`
  diffusion rather than linear phase amplification.
- `agent_models` (T43): `enabled` true, `max_traits_per_agent` 6,
  `max_focus_skus_per_agent` 8, `attention_budget_per_tick` 16,
  `max_attention_candidates` 64, `memory_horizon_ticks` 2880,
  `max_signal_memory_entries` 64, `learning_rate_bps` 500,
  `max_model_weight_bps` 10000, `max_belief_deviation_bps` 2500,
  `signal_decay_ticks` 288. `engine::sim::bots::models` derives a bounded
  `AgentBehaviorProfile` deterministically from T28 traits/archetype/identity
  (value/momentum/inventory-skew/risk/horizon/attention/private-bias/learning
  fields) and combines T40 derived mid/vol/momentum, T42 fundamentals, T41
  supply pressure, regime, and bounded public/private signals into reservation
  quotes/order intentions across market-maker, flipper, sniper,
  collector/unboxer, whale, casual and analyst paths. Per-agent persisted
  `AgentModelState` stores only bounded learned belief/value deltas, learning
  counters (capped at 1,000,000), last decision tick (clamped to the current
  tick on hydration), and a compact signal queue (hard caps: 6 signal entries,
  64-byte UTF-8-safe SKU truncation, and a deterministically enforced 1,024
  serialized-byte budget per agent, plus config caps), omitted when empty and
  clamped/pruned deterministically on writes and snapshot hydration. When `agent_models.enabled=false`
  legacy one-size behavior applies: model quotes/inputs, profile/attention
  candidate caps, signal/learning recursion and persisted model state are
  disabled, and hydration clears any persisted model state. Read hooks
  (`agent_behavior_profile`, `agent_reservation_price`, `agent_forecast_inputs`,
  `agent_model_read_view`/`agent_model_metrics`/`agent_model_state_bytes`) are
  exposed for T44/T50/T53/T58 (`agent_reservation_price`/`agent_forecast_inputs`
  return `None` while disabled); `record_agent_signal` and
  `record_agent_realized_outcome` reject future ticks/disabled mode and enforce
  caps; empty-SKU outcomes are aggregate-belief-only observations.
- `fundamentals` (T42/T44): `enabled` true (when false T42 anchors are
  market-only, sparse flows/pressure and agent fundamental overrides are
  disabled), `demand_cycle_ticks` 288,
  `demand_amplitude_bps` 1500, `forecast_horizon_ticks` 576,
  `forecast_error_bps` 2000, `hedging_enabled` true, `max_hedge_ratio_bps`
  5000, `hedge_rebalance_interval_ticks` 12, `case_ev_weight_bps` 4000,
  `trade_up_weight_bps` 2000, `scarcity_weight_bps` 2000,
  `demand_sensitivity_bps` 2500, `supply_pressure_weight_bps` 2000, plus
  optional T44 flags `demand_cycles_enabled` false and
  `forecast_tracking_enabled` false (omitted from serialized defaults; when
  enabled, deterministic demand/supply shocks, bounded forecast tracking and
  manual-only portfolio hedging expose `ForecastState`/demand state omitted
  while empty; `demand_cycle_ticks` minimum is 4).
- `instruments` (T45, optional config-gated): `enabled` false,
  `max_instruments` 16, `max_basket_legs` 8, `max_position_cents` 1000000,
  `max_pool_cents` 10000000, `max_payout_cents` 10000000, `fee_bps` 100,
  `price_min_cents` 1, `price_max_cents` 99. The whole section is omitted
  from serialized defaults (`skip_serializing_if` default) and disabled by
  default; domain/importer validate all bounds. When enabled, index-basket and
  event-linked binary contracts use real collateral escrow and deterministic
  settlement; `InstrumentsState` is omitted while empty. Engine-only in this
  release (no HTTP/web surface).
- `news_diffusion` (T53/T56): `enabled` true, `min_delay_ticks` 0,
  `max_delay_ticks` 6, `noise_bps` 1500, `attention_budget_per_agent` 8,
  `max_signals_per_tick` 500, `max_deliveries_per_tick` 2000,
  `max_signals_per_agent_per_tick` 4, `signal_ttl_ticks` 144,
  `max_pending_signals` 4000, `max_recipients_per_signal` 250.
- `rivalry` (T53/T56): `enabled` true, `max_tracked_rivals_per_agent` 12,
  `max_open_challenges_per_agent` 2, `max_challenges_per_day` 4,
  `score_window_ticks` 2016, `score_decay_per_day_bps` 500,
  `max_score_delta_per_tick_bps` 2000.
- `game_demand` (T54): `enabled` false, `cases_enabled` false,
  `battles_enabled` false, `upgrader_enabled` false,
  `max_npc_actions_per_tick` 200, `max_actions_per_agent_per_day` 8,
  `max_spend_per_action_cents` 100000, `max_daily_spend_cents` 1000000,
  `ev_calibration_micro` 1000000 (NPC demand scoring only; player game
  EV/RTP is never modified), `min_ev_edge_bps` 500. When `enabled=false`
  legacy unboxer/craft/armory/games bot behavior runs unchanged with no
  `BotsState.game_demand` budgets/metrics serialized. When enabled, the
  shared deterministic demand planner (`sim/bots/venues/games/`) routes
  containers/trade-ups/stickers/Armory/Games through the real engine paths
  with per-archetype propensities (unboxer/alchemist, casual, collector, whale,
  flipper, sniper, market-maker, analyst) multiplied by EV/price edge
  (`ev_ratio_bps - 8500` vs `min_ev_edge_bps`), `ev_calibration_micro`, regime,
  agent-model attention/risk, promo/event attention and supply pressure; it
  enforces per-tick action, per-actor/day action and combined cash +
  inventory/credit value spend caps and records bounded aggregate metrics in
  `BotsState.game_demand.metrics` (including `inventory_spend_cents`,
  container opened qty and outcome `prizes_minted`) for T50/T58. Demand
  planning uses a cached, deterministically stratified 512-entry Upgrader
  target pool (one catalog scan per attached catalog, bounded candidate checks;
  scoring itself does not scan the catalog). `cases_enabled`/`battles_enabled`/
  `upgrader_enabled` gate only those Games actions; container/craft/sticker/
  armory demand share `enabled` (primarily driven by the unboxer/alchemist
  primary craft cycle; analyst agents are excluded from the Games venue).
  NPC actors use isolated `GamesState.npc_actors` records (bounded 4096 actors,
  10 history records per actor, inactive pruning on every write/retire/lifecycle
  sweep and deterministic least-recently-active eviction if still full) with
  no player profile/quest/leaderboard/feed pollution and no player budget use.
  `actor_days` daily budgets are bounded to 2048 deterministic entries.
- `calendar` (T55): `enabled` true, `buckets_per_day` 24, `season_days` 56,
  `season_amplitude_bps` 2000, `weekday_activity_multiplier_bps` 9500,
  `weekend_activity_multiplier_bps` 11000, `offpeak_activity_multiplier_bps`
  8000, `peak_activity_multiplier_bps` 12000, `max_bursts_per_day` 6,
  `max_burst_actions_per_tick` 250, `burst_window_ticks` 12, plus optional
  `archetype_activity_multipliers_bps` / `venue_activity_multipliers_bps`
  override maps (empty default; keys must be canonical archetype/venue ids,
  values 1..=50000 bps). Buckets derive from the fixed game epoch (Unix/day
  boundaries; weekday Monday=0, deterministic 18:00–22:59 peak window), never
  host wall-clock or timezone reads. Season wave `±season_amplitude_bps`
  applies over `season_days`; weekday/weekend and offpeak/peak factors combine
  with bounded archetype/venue sensitivity profiles (casuals/collectors react
  more to evenings/weekends/campaigns), active event/promo-campaign windows
  add campaign attention, and up to `max_bursts_per_day` deterministic daily
  burst windows add peak-scaled bonus capped by `burst_window_ticks` and
  `max_burst_actions_per_tick`. Multipliers clamp to 1..=50000 bps. T48/T55
  scheduler integration shortens due cadences only on high-activity windows,
  adds burst budget only up to `agent_actions_per_tick`/configured caps and
  never reduces fairness floor/budgets; T54 demand scores (craft and Games
  paths, public scoring hooks at tick boundary `(tick_index + 1) * tick_ms`)
  and read hooks use the same pure per-tick multiplier. Disabled
  `enabled=false` returns neutral
  10000 bps, no bursts and leaves scheduler behavior at T48 baseline. Seasons
  expose deterministic rotation/title/theme/campaign metadata (56 days =
  8 league weeks alignment); league views carry `current_season` and bounded
  `season_narratives` archive (max 16), with `season_title` on trophies.
  Calendar/burst state is derived per tick from config, seed and game time
  (not persisted), so x1/x1000/chunked catch-up schedules and fingerprints
  match for the same game time. `GameConfig::validate` enforces
  `calendar.season_days == leagues.season_weeks * 7` (default 56 = 8*7) so
  league season narrative bounds and calendar season metadata stay aligned.
- `narratives_enabled`: true (tests/configs can disable). Gates T33
  faction/syndicate metadata (bounded 8 factions, 64 active/128 archived
  members each, no shared/pooled wallet), real cross-faction tape flow
  aggregates (max 64), seasonal narrative arcs (max 32) and legacy hall
  entries (max 128). Disabled config leaves the persisted `LeaguesState`
  narrative field omitted/empty and routes return `enabled:false` with empty
  arrays without bumping revision or mutating snapshots. ASCII-safe generated
  firm metadata/career/rebrand/reputation fields added by T32 are documented in
  `docs/ARCHITECTURE.md` and stored with serde defaults/bounds.
- `order_profile` (T38): `advanced_orders_enabled`, `pegged_orders_enabled`,
  `stop_orders_enabled`, `trailing_stop_enabled` all false default;
  `maker_fee_bps` 0, `taker_fee_bps` 300, `maker_rebate_bps` 0,
  `latency_ticks` 0, `max_latency_ticks` 2, `max_working_orders_per_agent`
  64, `max_queue_depth_per_level` 64, `queue_ttl_ticks` 4,
  `trade_hold_profile` `game_30m` (default; optional `realism_7d`),
  `trade_hold_ms` 1800000 (30m game profile), `realism_trade_hold_ms`
  604800000 (7d optional), `max_pegged_offset_bps` 500,
  `max_stop_slippage_bps` 1000, `trigger_check_interval_ticks` 1. Validation
  cross-checks the selected profile: `game_30m` requires `trade_hold_ms ==
  locks.purchase_lock_ms`; `realism_trade_hold_ms` must exceed both
  `trade_hold_ms` and `locks.purchase_lock_ms` when `realism_7d` is selected.
  Consumers select the active duration via `active_trade_hold_ms()` (preview,
  fills, item locks); default-off keeps legacy order semantics, seller fee
  tiers and 30-minute locks unchanged.
- `rfq`, `stream`, `telemetry`, `scenario` (T39/T52): `enabled` false
  defaults with bounded positive caps. T39 consumes `rfq` (request/quote
  escrow, dark-quote visibility, caps/TTL/idempotency, OTC-attributed tape
  receipts) and `stream` (bounded SSE book snapshots/deltas/caps); disabled
  flags leave RFQ state absent from snapshots and the stream route returns
  `404 stream_disabled`:
  - `rfq`: `max_open_requests_per_agent` 5, `request_ttl_ticks` 12,
    `min_quote_size_units` 1, `max_quote_size_units` 1000,
    `max_quotes_per_request` 5, `price_improvement_cap_bps` 500,
    `exposure_cap_cents` 5000000.
  - `stream`: `max_subscriptions_per_agent` 32, `max_queue_events` 512,
    `event_ttl_ticks` 12, `max_events_per_tick` 1000, `heartbeat_ticks` 1.
  - `telemetry`: `sample_interval_ticks` 12, `max_events_per_tick` 500,
    `retention_ticks` 12000, `max_series` 256.
  - `scenario`: `max_scenarios` 16, `max_concurrent_runs` 1, `max_days` 30,
    `max_events_per_run` 1000.

## `contacts.json`

12 contacts (ids fixed: `mara_voss`, `snipe_hale`, `mina_park`, `boris_volkov`,
`iris_chen`, `nadia_reyes`, `theo_ghost`, `viktor_orlov`, `cipher_nowak`,
`elias_ward`, `hana_sato`, `mira_okafor`). Each contact carries:

- identity (`name`, `nickname`, `role`, `firm`, `bio`, `avatar`
  initials/color/accent, `voice` tone/greeting),
- `services[]` (desk/partner surface vocabulary, see validator),
- `patron_of[]` / `ally_of[]` path links,
- `unlock` — conditions with `any_of` semantics; kinds:
  `profile_start`, `campaign_chapter` (chapter 1–16), or stat conditions
  (`realized_profit_cents`, `vault_purchase_count`, `trade_up_count`,
  `wanted_fulfill_count`, `major_witnessed`, `rumor_articles_read`,
  `exchange_volume_cents`, `net_worth_cents`, `float_share_bps`,
  `armory_pass_completed`, `sticker_craft_4x`, `capsule_open_count`,
  `bankruptcy_witnessed`). Every contact keeps at least one reachable
  condition (chapter ≤16 or a non-chapter alternative) — enforced.
- `trust_levels[]` — five levels with cumulative Trust XP (0 / 1000 / 3000 /
  7000 / 15000 base, scaled by difficulty `trust_threshold_multiplier_micro`),
- `perks[]` — one per level: `{ level, id, name, description, feature_tags[],
  params{} }`. Perks are data flags; `feature_tags` name the engine features
  Tasks 8–10 must implement (full vocabulary below in "Engine requirements").

Path links: Architect patrons `mara_voss`/`mina_park`/`elias_ward` (+ ally
`snipe_hale`); Curator `iris_chen`/`mira_okafor`/`boris_volkov`; Syndicate
`viktor_orlov`/`cipher_nowak` (+ ally `nadia_reyes`); Signal
`theo_ghost`/`nadia_reyes`/`hana_sato`.

## `quests.json`

Top level: `campaign` metadata (4 acts, 16 chapters with per-path titles for
13–16), `paths` (4 path definitions with `title_reward`, `patrons`, `allies`,
`capstone_quest`), `flags` (world-flag vocabulary with descriptions), and
`quests[]`.

### Quest fields

| Field | Meaning |
| --- | --- |
| `id`, `category` | unique id; category ∈ `campaign`, `contact`, `weekly`, `daily`, `job`, `armory`, `legacy` |
| `path` | `architect`/`curator`/`syndicate`/`signal` or null |
| `title`, `description`, `giver`, `journal` | English text; giver is a contact id or a board (`campaign`, `newsroom`, `weekly_board`, `daily_board`, `job_board`, `armory_board`, `legacy_board`, `trade_desk`, `house`) |
| `chapter`, `act` | campaign only (1–16, 1–4) |
| `prerequisites` | `quests[]`, `flags[]`, `trust[]` (`contact` + `min_level` 1–5) |
| `objectives[]`, `optional_objectives[]` | see objective vocabulary |
| `choices[]` | `{ id, prompt, effects[], journal }`; effects: `trust` (contact, delta), `set_flag` (flag), `reward` |
| `rewards[]` | see reward vocabulary |
| `time_limit_ms`, `repeatable`, `reset_group`, `weight_bps`, `visibility`, `precomplete_on_activate`, `requires_active_path`, `contact_questline`, `milestone`, `tags` | pool/lifecycle controls |

Lifecycle semantics: `reset_group` (∈ `weekly`, `daily`, `armory_rotation`)
binds a quest to a recurring reset cycle; the quest is available once per
cycle and re-arms when its group resets, while `repeatable: false` keeps it
to a single completion per cycle. Weekly missions and path jobs reset
`weekly`; daily contracts reset `daily`; Armory challenges reset
`armory_rotation` (the 4-week rotation, same cadence as the
`armory_rotation` world event). `repeatable: true` (Legacy contracts only)
means the quest can be completed again without waiting for a reset cycle.
Repeatable quests must use only event-accumulated objectives
(`realized_profit`, `quiet_trade`, `witness_event`, …); live-state kinds
(`net_worth`, `hold_float_percent`, `contact_trust`, `acquire_item`,
`league_join`) re-evaluate current state and are rejected by content validation
on repeatable quests, so live-state Legacy contracts are one-time
(`repeatable: false`). `legacy_4` Armory profit threshold is `$50` (5,000¢),
achievable within the `$100` per-profile Armory redeemable value cap.

### Objective vocabulary (plan §0.2 + five documented extensions)

Kinds: `trade_count`, `trade_volume`, `realized_profit`, `vault_buyback`,
`vault_purchase`, `open_containers`, `trade_up`, `apply_sticker`, `quiet_trade`,
`lot_buy`, `auction_win`, `wanted_fulfill`, `wanted_post`, `exchange_trade`,
`armory_pass`, `armory_redeem`, `armory_credits`, `prediction_trade`,
`credit_repay`, `place_locker`, `net_worth`, `hold_float_percent`,
`contact_trust`, `league_join`, plus the **five extensions** `place_orders`,
`read_article`, `witness_event`, `complete_quests`, `acquire_item`
(documentation-only additions to the plan vocabulary; Tasks 8–10 must
implement them — see "Engine requirements").

- `count` is the integer target; for `hold_float_percent` an integer percent;
  for threshold kinds (`net_worth`, `contact_trust`, `league_join`) the level
  or 1 with `min_value_cents` where applicable.
- `min_value_cents` adds a per-unit/total threshold (profit, volume, net worth).
- `filters`: `venue[]` (`market`, `vault_retail`, `vault_buyback`, `exchange`,
  `wanted`, `otc`, `quiet`, `bundle`, `auction`, `liquidation`), `category`,
  `rarity`, `base_id`,
  `sku`, `wear`, `edition`, `promo`, `contact` (contact id or `trade_desk`),
  `event_kinds[]` (active world event kinds snapshot at action time, or the
  witnessed kind for `witness_event`), `source` (quiet, container, armory,
  liquidation, trade_up, craft, wanted, lot, exchange, market; matches event
  source or preserved item provenance origin), `quest_category`,
  `min_sticker_count` (≤5), `container_kind`, `article_channel`,
  `min_float_micro`/`max_float_micro`.
- `difficulty_scale_micro` optionally scales `count`/`min_value_cents` per
  difficulty (default 1.0).

### Reward vocabulary

`cash` (wallet `market`/`vault`, `amount_cents` — scaled by difficulty),
`loot` (`{ category, rarity }` / `base_id` generic pool or explicit `sku` +
`quantity`; engine mints deterministically), `xp`, `trust` (contact +
`trust_amount`), `armory_credits`, `title` (`title_id` from events.json),
`unlock_contact` (contact id). Explicit `sku` loot is fixed; generic loot
pools are filtered to unit value in `10..=500¢` and sampled deterministically
from the sorted eligible pool. Non-stackable uniques include the maximum
configurable float/pattern attribute premium in that bound and are re-checked
against the total cost-basis cap at mint time. Content validation checks
generic loot bounds: expected total ≤ 500¢ and `quantity × max unit value` ≤
1,000¢.

### Content families and counts

| Family | Count (committed) | Minimum | Notes |
| --- | ---: | ---: | --- |
| Campaign "The Vault Files" | 80 | 60 | acts 1–4; chapters 1–12 shared (4 quests each, path-free), 13–15 with 4 path variants (2 quests × 4 paths each), finale 16 with 4 variants; 14 quests carry choices (10 branching with ≥2 options, 4 single-option epilogues; minimum 8 branching) |
| Contact questlines | 84 | 72 | per contact: intro (milestone 0) + milestones 1–5 + one side quest |
| Weekly missions | 21 | 18 | families Trading / Market Work / Wildcard, `reset_group` weekly |
| Daily contracts | 30 | 24 | `reset_group` daily, 24 h `time_limit_ms` |
| Path jobs | 32 | 24 (6/path) | 8 per path, `requires_active_path` |
| Armory challenges | 14 | 12 | `reset_group` `armory_rotation`, one set per 4-week rotation |
| Legacy contracts | 10 | 8 | mixed repeatable/one-time, endgame |
| **Total** | **271** | **200** | |

System coverage: quiet trades (chapter 7, Syndicate path, Cipher questline,
weekly/daily/legacy), lots and auctions (chapter 11, Architect/Curator paths,
Elias questline), Armory (chapter 9, Signal path, Hana questline, armory
family), predictions (chapter 6/12, Signal path, Theo questline, dailies),
credit (Syndicate path, job, daily), lockers (chapter 1 optional, daily),
Exchange/Wanted/OTC/trade-ups/stickers across campaign and contact lines.

## `events.json`

### World events (scheduled calendar)

`weekly_reset` (7 d), `armory_rotation` (28 d), `content_update` (56 d),
`major` (56 d offset 28), `day_cycle` (24 h). Each carries `period_days`,
`offset_days`, `duration_ms`, influence `channels` (supply, demand, attention,
capital, volatility, info) and typed `params`. `duration_ms` is the active
window length and must be positive.

### Flash events (19 kinds, weighted, cooldowns, favored regimes)

`streamer_hype`, `vault_clearance_sale`, `case_discontinued`,
`weapon_balance_patch`, `capsule_flood`, `rumor_confirmed`, `rumor_denied`,
`whale_liquidation`, `trade_up_craze`, `market_panic`, `relief_rally`,
`bankruptcy_wave`, `wholesale_shock`, `quiet_desk_expose`, `armory_reveal`,
`vault_awards`, `vault_anniversary`, `armory_drop`, `vault_flash_sale`.
`armory_drop` spotlights the live Armory rotation: it lifts attention and
demand for the categories of currently offered rotation SKUs (it does not mint
new offers); `vault_flash_sale` creates bounded short storefront promos on
selected stocked SKUs (respecting global/clearance promo caps) and links them
into the event's `promo_ids`.

Duration semantics: every flash template carries `duration_range_ms`
`[min_ms, max_ms]` with `0 < min_ms < max_ms`; the director rolls a concrete
duration inside that inclusive range each time the event fires. There is no
zero-length flash event: `case_discontinued` is a permanent removal of a case
or capsule from the drop pool, so its event window is the announcement and
initial repricing period (30 minutes to 6 hours) during which the removal
takes effect, and the supply stop itself persists afterwards. On apply it
selects one active, non-finite/non-scarce stackable `cases_capsules` SKU with
positive Vault stock, records it in `discontinued_containers`, and withdraws
its remaining Vault retail stock to zero. The SKU is then treated as
discontinued/finite: no restock, event/boom supply, campaign restock or promos,
and Vault buyback rejects it; existing held copies remain tradable and
openable (their drop tables are unchanged). `weapon_balance_patch` applies
signed channels: the buff category/targets receive positive demand/popularity
and reference shocks while the distinct nerf category/targets receive matching
negative deltas, with signed `buff_*`/`nerf_*` metadata in
`effects.extra_ints`. Flash/macro target SKUs are sampled deterministically
from the full filtered category pool (no first-64 lexicographic prefix). Each flash template carries a positive
`cooldown_ms` (minimum per-kind reuse cadence in game ms); the director never
re-fires the same flash event kind inside that window.

### Macro events (6 kinds)

`seasonal_demand_surge`, `sale_influx`, `trade_hold_reform_fast`,
`trade_hold_reform_protection`, `fee_holiday`, `liquidity_squeeze`.

Each macro template carries `duration_range_ms` `[min_ms, max_ms]` with
`0 < min_ms < max_ms` (same inclusive-roll semantics as flash events).

Market regimes (used by event gating and prediction resolvers): `calm`, `bull`,
`euphoria`, `fear`, `crash`, `recovery`.

These are the **fixed event kinds Task 9 consumes**; news templates,
prediction resolvers and quest `event_kinds` filters reference exactly this
vocabulary (validator-enforced).

### Promo campaigns (Faza 4: 13 hero templates)

`promo_campaigns` is a list of storefront hero campaign templates:
`{ id, kind, title, subtitle, eyebrow, badge, cta_label, categories,
collections, min_price_cents, max_price_cents, discount_range_bps,
duration_range_ms, featured_skus_range, weight_bps, theme, accent, gradient,
banner_art, boom_kinds, sort }`. Kinds: `sticker_boom`, `capsule_case_sale`,
`knife_glove_deals`, `flash_sale`, `daily_deals`, `category_clearance`,
`collection_spotlight`, `under_price`, `boomer`, `seasonal_cheer`,
`case_opening`, `collector_carousel`, `anniversary_sale`. Ranges are inclusive
`[min, max]`; discounts are bps vs Steam reference (up to 65% headline /
50–60% category campaigns); `accent` is `#rrggbb`; `gradient` is a
`linear-gradient(...)` token; categories/collections must exist in the
catalog; `min_price_cents`/`max_price_cents` (when both present) must satisfy
`min <= max`; template duration/discount/featured ranges must intersect the
corresponding `promos` config ranges; `boom_kinds` reference boom event kinds
and force that campaign live while the boom is active. `max_price_cents`
powers budget rows (Starter Steals under $5). `sort` is one of `discount`,
`price_asc`, `price_desc`, `demand`, `name`. The engine maps every template to
real per-SKU promo records/stock (IDs use 8-digit serials:
`camp_00000001`/`promo_00000001`). `promos.max_concurrent` is enforced across
all live active+scheduled campaign/clearance records (campaigns never
truncate below `featured_skus_range` minimum; config validation requires
`max_concurrent >= hero_min_active × featured min`), rotation retries the next
template when generation fails, natural upcoming→active activation sets
`last_promo_at_ms` and emits MIB signals, and one shared promo-aware helper caps
all bot/venue buy prices paid to users (Market, Wanted, Lot House bundle/
auction/liquidation component-wise, OTC desk, Quiet Bid/general valuations and
Exchange partner receipts) at the active promo sale or the conservative
minimum configured-difficulty Vault retail ask, and then linearly back to
normal over `promo_overhang_ms` after expiry/early exhaustion (persisted
`vault.promo_overhangs` with serde default; over-cap bot wanted ads/orders are
cancelled on activation and each tick).

### Boom / bust events (Faza 4: 9 templates)

`boom_events` is a list of deterministic category/collection boom templates:
`{ id, kind, name, description, target_mode, categories, collections,
duration_range_ms, cooldown_ms, weight_bps, favored_regimes, channels,
reference_rise_bps, demand_rise_bps, attention_bps, supply_wave_qty,
promo_campaign_kinds, is_bust }`. `target_mode` is `category` or `collection`
(collection booms roll a deterministic collection from the listed
`collections` or the collections belonging to their listed `categories`; the
shipped `collection_rally` template lists no `categories` and rolls from
catalog collections). Collection booms strictly scope FOMO, meta popularity,
demand, opening frenzy, bot activity and the unwind supply wave to SKUs of
the rolled collection; meta bumps touch only collection/family keys (never
category popularity) and attention/demand signals avoid category keys.
`reference_rise_bps` and `demand_rise_bps` are signed total moves applied
gradually during the 60% growth phase and are suppressed during the final 40%
unwind: non-bust booms only apply bounded downward reference cooling toward
the entry reference (never upward shocks), busts apply no unwind reference
shocks and keep their negative correction, and meta/demand stop growing and
mean-revert through the normal path. `supply_wave_qty` units of House supply
are injected during unwind, hard-capped strictly below each SKU hard cap (at
least one unit of room), at the current target stock, and within category
unit/FVM/house-share caps so the wave never creates a new `FULL` state;
`promo_campaign_kinds` reference promo campaign template ids forced live;
`is_bust` marks correction templates. Kinds: `sticker_boom`, `capsule_boom`,
`case_opening_frenzy`, `knife_glove_fever`, `collection_rally`,
`sticker_bust`, `container_correction`, `charm_agent_boom`, `rifle_meta_boom`.
Validation requires unique ids/kinds,
catalog-valid categories/collections (including at least one catalog
collection for collection-mode booms), positive ordered ranges, positive
weights/cooldowns, boom template duration ranges intersecting the `booms`
config duration range (reference/demand moves are template fields with no config
range to intersect), known promo campaign references, and at least one boom and
one bust template.

### News

- `news.channels`: `unboxing_wire`, `armory_wire`, `liquidation_wire`,
  `market_wire`, `gazette`, `newsroom_headlines`; each needs non-empty
  plain-text `name` (≤60), `cadence` and `tone` (≤24, no HTML).
- `news.wire_templates`: `{ id, channel, trigger, template }` — triggers are
  action kinds (`container_open`, `container_open_batch`, `armory_pass`,
  `armory_redeem`, `armory_rotation`, `lot_sold`, `big_print`,
  `market_comment`, `firm_bankrupt`, `record_break`) or event kinds. Event
  kinds in this list publish a wire when that event starts; currently the
  committed `market_wire` event templates are `armory_drop` and
  `vault_flash_sale` (13 templates total). `head_boom`, `head_rumor_verdict`
  and `head_vault_today` are rendered by boom articles, rumor verdict
  articles and daily recap cards respectively.
- `news.headline_templates`: sections `movers`, `whale_watch`, `calendar`,
  `rumor_mill`, `in_the_vault`, `market_pulse`.
- `news.gazette_sections`: Cover Story, Biggest Prints, Firm Reports,
  Obituaries, Armory Review, Rumour Verdict, League Tables, Rival Watch.
- `news.placeholder_vocabulary`: map of every `{placeholder}` token used by
  any template to its rendering rule (what value Task 9 substitutes). The
  contract is bidirectional and validator-enforced: every token found in
  wire templates, headline templates, rumor headline templates, prediction
  question templates, rival challenge descriptions, firm voice lines and
  office guestbook templates must be declared here with a note, and every
  declared token must be used by at least one of those templates (no dead
  vocabulary entries). Tokens use `{lower_snake_case}` syntax; mixed-case or
  malformed braces are not placeholders.

### Rumors, titles, predictions, rival challenges

- `rumors`: topics `new_collection`, `case_discontinued`, `balance_change`,
  `armory_rotation`, `price_target`, `whale_move`; credibility tiers
  `unverified`/`low`/`medium`/`high` with weights; `confirm_event` /
  `deny_event` resolve to the flash event kinds.
- `titles`: 28 definitions across kinds `achievement`, `path_title`,
  `campaign`, `league`, `legacy`, `award`, `certificate` (including the
  cosmetic 7-day / 30-day check-in streak achievements `title_streak_week` and
  `title_streak_month`). Quest `title`
  rewards, path `title_reward`s and office unlock rules reference these ids.
- `predictions`: 12 market templates with `resolve_kind` ∈
  `category_intake_state`, `reference_price_above`, `market_mid_above`,
  `event_resolved`, `league_rank_top`, `armory_rotation_contains`,
  `intake_reopen_before`, `profile_upper_half`, `regime_equals`,
  `market_event_outcome`; each has a plain-English `rules` text,
  `duration_range_days` `[min, max]` with `1 ≤ min ≤ max ≤ 7`, and
  `close_before_resolve_ms` (the market closes that long before resolve; it
  must be positive and strictly shorter than the minimum window, i.e.
  `< min days × 86,400,000`). The three `market_event_outcome` templates
  (`pred_tournament_outcome`, `pred_regulatory_outcome`,
  `pred_narrative_outcome`) resolve from persisted T57 event-market outcomes
  and are filtered out at runtime while `simulation.market_events.enabled` is
  false so disabled worlds keep their legacy template sequence.
- T57 event-market templates (`tournament_events`, `regulatory_events`,
  `narrative_events`): two templates per family with
  `{ id, name, description, duration_days, weight_bps, channels,
  outcome_event_kind, linked_prediction_template, target_categories,
  demand_shock_bps, supply_shock_bps, attention_bps, outcome_yes_weight_bps,
  params }`. Each template links to an existing `market_event_outcome`
  prediction template whose `resolve_params.event_kind` matches its family
  (`tournament`/`regulatory`/`narrative`), carries a unique safe
  `outcome_event_kind` used by T45 event-linked instruments, targets valid
  catalog categories, and keeps shocks within the `simulation.market_events`
  config caps. Automatic scheduling selects templates deterministically by
  relative `weight_bps`. `channels` are validated descriptive influence tags
  surfaced in runtime/public views and audit rows (runtime effects are driven
  by the bounded shock fields, not channel branches); `params` are validated
  content metadata reserved for content tuning and are not interpreted by the
  runtime. They are committed content data; the runtime flag controls
  scheduling/effects/state only.
- `rival_challenges`: 8 seven-day challenge templates with objectives, sponsor
  (`house` or contact id) and cash/title rewards (cash amounts must be
  positive; optional reward notes are plain text). `objective.category` is
  either the literal sentinel `any` (no category filter — any catalog
  category counts) or an existing catalog category id; other values are
  rejected.

## `office.json`

Cosmetic only — `economic_effect` is literally `none` (validator-enforced;
the office emits zero economic signals by contract, design §22.3).

- `slots`: 12 display + 4 wall + 4 desk/floor.
- `themes`: 7 (wall/floor styles with palettes).
- `furniture` (slots desk/chair/shelf/rug/window/lighting) and `decor`
  (wall/floor/display), each with an `unlocked_by` rule.
- `unlocked_by` kinds: `default`, `path`, `achievement`, `division`, `award`,
  `campaign_chapter`, `contact_trust` (reference format `contact:level`).
  References are cross-validated against paths, events titles, config league
  divisions, campaign chapters and contacts.
- `default_office` references an existing theme and items; `guestbook`
  comment templates use the same placeholder vocabulary.

## `firms.json`

- `archetypes`: the seven fixed archetypes (`market_maker`, `flipper`,
  `sniper`, `collector_fund`, `whale`, `casual_cohort`, `unboxer_alchemist`)
  with behavior descriptions.
- `firms`: 28 named personas (`id`, `name`, `archetype`, `initials`,
  `avatar_color`, `tagline`, `bio`, `home_categories`, `risk_profile`,
  `capital_tier` 1–4, `voice_tone`). Active counts per difficulty live in
  `config.json` `bots.counts`; the engine draws named firms from these pools
  by capital tier.
- `rival_pools`: 4 paths × 3 tiers with candidate firm ids.
- `analysts`: 6 personas (styles bullish/bearish/neutral/value/momentum) for
  the Analyst Desk consensus.
- `league_divisions`: display metadata (name/color/order/cohort/reward table)
  mirroring the config ids `bronze`…`vault_elite`.
- `newsroom_authors`: 6 desks for Gazette and wire bylines.
- `voices`: Unboxing/Armory/Liquidation/Market Wire snippets (≥3 each).
- `external_flows`: per-difficulty schedules (wholesale supply, bot income,
  casual drops, house recapitalization, external demand) with cadence and
  amount ranges; all are external inflows tracked by the house ledger.

## `agent_identities.json`

Deterministic pools consumed by the procedural firm identity generator (T28 and
later agent-realism tasks):

- `first_name_parts` (≥16) and `second_name_parts` (≥16): given/surname parts
  composed into unique founder names.
- `name_prefixes` (≥4) and `name_suffixes` (≥4): brand name parts.
- `archetype_labels`: map keyed by safe archetype id with ≥3 human-readable
  labels for each of the eight agent archetypes (the seven firm archetypes
  plus `analyst`; `market_maker` is the liquidity desk). All eight pools are
  required by validation.
- `bio_templates` (≥4) and `tagline_templates` (≥4): ASCII templates using
  the canonical placeholders `{name}`, `{archetype}`, `{label}`, `{category}`,
  `{trait}`, `{prefix}` and `{suffix}`. `{label}` is accepted; `{home}` is
  rejected as an unknown placeholder.
- `trait_vocabulary` (≥8): lowercase `snake_case` strategy trait identifiers.

Validation rejects undersized pools, empty/untrimmed or non-ASCII tokens,
HTML/placeholder-marker text, case-insensitive duplicates, malformed braces,
template placeholders outside `AGENT_TEMPLATE_PLACEHOLDERS` (`name`,
`archetype`, `label`, `category`, `trait`, `prefix`, `suffix`; required pools
cover all eight archetypes including `analyst`) and the documented banned
substring list (`BANNED_IDENTITY_TOKENS`) across tokens, labels and templates.
Every field is serde-defaulted so older/partial configs still deserialize
before validation reports the missing pool.

## Validation and CI

`validate-content` (and the Rust tests) enforce:

- JSON shape (unknown fields rejected), shared envelope, safe lowercase ids,
  uniqueness everywhere;
- text hygiene (non-empty, length caps, no HTML, no placeholder markers) on
  every user-facing string including notes, journals (non-empty for
  campaign/contact quests, optional elsewhere), templates, names, tags and
  comments;
- vocabulary membership for every enum-like field (objective/reward/effect
  kinds, venues, event kinds, news channels/triggers/sections, resolver
  kinds, unlock kinds, perk feature tags, firm archetypes, risk profiles,
  flow kinds…);
- generated-agent identity pools (`agent_identities.json`): minimum pool
  sizes, safe archetype-label keys covering all eight archetypes including
  `analyst`, ASCII-safe trimmed display text, no banned substrings,
  case-insensitive duplicate rejection and the declared template placeholder
  vocabulary;
- catalog references: categories, rarities, base items and SKUs used in
  quest loot/filters, config caps/haircuts/provenance and firm home
  categories must exist in `data/catalog.json`;
- cross-file references: quest givers/prerequisites/rewards/choice effects →
  contacts/flags/quests/titles; path capstones and title rewards → events
  titles; office unlock rules → paths/titles/divisions/contacts; rival
  sponsors → contacts; league divisions ↔ config;
- timing anchors: world `duration_ms` > 0, flash `cooldown_ms` > 0, flash and
  macro `duration_range_ms` `[min, max]` with `0 < min < max`, promo campaign
  and boom duration ranges, discount ranges and featured SKU ranges with
  positive ordered bounds; template duration/discount/featured ranges must
  intersect the corresponding `promos`/`booms` config ranges, promo campaign
  `min_price_cents <= max_price_cents` when both are present,
  `promo_overhang_ms > 0`, `max_concurrent >= hero_min_active × featured min`,
  boom reference/demand moves non-zero, prediction
  `duration_range_days` in `1..=7`, `close_before_resolve_ms` positive and
  shorter than the minimum window;
- uniqueness/range anchors: contacts define trust levels exactly 1..=5 in
  order and perk levels covering exactly 1..=5 with unique ids; firm
  league-division, analyst, newsroom-author and external-flow ids are unique
  (and safe); objective `min_float_micro`/`max_float_micro` are within
  `0..=1_000_000` micro with `min <= max`, and the `promo` filter is only
  valid on `vault_purchase` objectives; shared campaign chapters 1–12 are
  path-free; rival challenge cash rewards are positive;
- quest lifecycle: category ↔ `reset_group` contract (weekly/job → `weekly`,
  daily → `daily`, armory → `armory_rotation`, everything else none);
- template placeholder contract: every `{token}` used in the covered
  templates is declared in `news.placeholder_vocabulary` with a rendering
  rule, and every declared token is used somewhere;
- rival challenge `objective.category` is `any` or an existing catalog
  category id; news channel `name`/`cadence`/`tone` are non-empty plain
  text;
- count minimums (table above) and structural coverage (16 chapters, 4 path
  variants for 13–16, contact milestone coverage, ≥8 campaign quests with
  branching choices of ≥2 options);
- config anchors: tick, speed presets, heartbeat/inactivity, starting
  balances, seller fee tiers per difficulty, locks, Quiet Desk cut tiers,
  Armory pass price/credits/XP, credit LTV ladder/grace, prediction fees,
  league divisions, lot house fees, anti-snipe.

Negative tests (`crates/importer/tests/content_validation.rs` and
`crates/domain/tests/agent_content.rs`) mutate a valid bundle and assert each
corruption is rejected; a determinism test regenerates the seven files and
compares them byte-for-byte with the committed JSON.

## Engine requirements (Tasks 8–10)

1. **Objective kinds to implement beyond plan §0.2's list** (documented
   extensions): `place_orders` (rest N orders), `read_article` (read N
   newsroom/Gazette articles — soft onboarding goals), `witness_event` (be
   present while an event of the given kinds is active), `complete_quests`
   (complete N quests of a category), `acquire_item` (own N distinct
   items matching the filters: rarity, category, float range, sticker count).
2. **Perk feature tags** (each must map to a real engine feature): valuation,
   market_book, otc_market, otc_vault, deal_feed, watchlist, promo_preview,
   lot_reserve, intake_overview, intake_priority, buyback_boost,
   clearance_intel, promo_reservation, tradeup_calculator, odds_overlay,
   bulk_lots, bulk_lot_alerts, contract_watchlist, pattern_guide,
   collector_circle, certification, curator_offers, wanted_ads, trend_radar,
   hype_alerts, trend_contracts, collab_quests, featured_drops,
   rumor_credibility, calendar_leaks, tomorrow_paper, whispers, deep_throat,
   whale_watch, float_map, whale_desk, syndicate_seat, quiet_desk,
   quiet_sourcing, ghost_protocol, liquidation_wire, lot_previews,
   liquidation_auctions, receivers_circle, armory_ev, rotation_preview,
   bulk_pass_desk, terminal_overflow, armory_futures, craft_studio,
   craft_commissions, capsule_circle, showcase_brokerage, masterpiece.
   Perks never change container/trade-up probabilities (design §12.4).
3. **Generic loot rewards**: `loot` with a category/rarity or `base_id` pool
   mints a deterministic eligible item at claim time, filtered to unit value
   `10..=500¢` (including maximum unique float/pattern premium for non-stackable
   candidates) with validated expected/worst-case total bounds (≤ 500¢ expected,
   ≤ 1,000¢ worst case); explicit `sku` references are fixed.
4. **Event kind mapping**: Task 9's director consumes the fixed world/flash/
   macro kind vocabulary above; wire-template triggers and prediction
   resolvers reference it directly.
5. **Difficulty scaling**: cash rewards × `quest_cash_reward_multiplier_micro`;
   objectives with `difficulty_scale_micro` scale `count`/`min_value_cents`;
   trust thresholds × `trust_threshold_multiplier_micro`.
6. **Event timing and resets**: flash and macro events roll their duration
   uniformly inside `duration_range_ms` (`[min, max]` inclusive);
   `case_discontinued` permanently removes the case/capsule from drop supply
   while the window only covers the announcement and initial repricing.
   Armory challenges are re-armed by the `armory_rotation` reset group, one
   set per 4-week rotation.

### Task 7 consumption note

Tasks 7 secondary venues read service gates and OTC fee/minimum parameters
directly from `contacts.json` perks (`Liquidity Desk`, `Whale Desk`, `Quiet
Desk`, `Lot Previews`, `Liquidation Auctions`, `Collector Circle`, `Showcase
Brokerage` names and their numeric `params` such as `commission_bps` and
`min_volume_cents`), and use the existing `fees`, `quiet_desk`, `lot_house`
and `locks.offer_expiry_ms` sections of `config.json`. No Task 3 data schema
changes were required. Unknown non-profile actors credited by venue
settlement start with a zero finite account (no implicit starting balance).

## Deviations

- Five objective kinds extend the plan §0.2 vocabulary (listed above). The
  plan file itself is not modified; this document is the authoritative
  vocabulary for Tasks 8–10.
- Armory challenges carry `reset_group: "armory_rotation"` so one set is
  available per 4-week rotation; they keep `repeatable: false` (once per
  rotation, re-armed at each rotation reset). Jobs reset weekly like weekly
  missions.
- League division display metadata lives in firms.json while the numeric
  rules (cohort sizes, ratios, tiebreaks) live in config.json; the validator
  cross-checks ids and orders.

## Attribution

All contact, firm, quest and event prose is original VAULT730 fiction written
for this private, non-commercial fan project. Catalog item names referenced by
the content are © Valve Corporation (see `docs/CATALOG.md`). All prices, odds
and balances are simulated integers.

### Task 8 consumption note

- `config.json` `armory` carries Task 8 extensions:
  `xp_event_caps_per_day` (`trade` 1000, `quest` 5000, `contract` 3000,
  `opening` 1000, `trade_up` 1000, `craft` 1000),
  `bot_redemption_limit_per_offer` (10) and
  `bot_redemption_limit_per_rotation` (40 units) for non-profile bot/venue
  actors. The importer generator, validator, domain config and `gen-content`
  output were updated together; the committed files were regenerated
  deterministically. Quest XP maps `daily`/`job`/`legacy` categories (and
  `reset_group: daily`) to the `contract` cap bucket and all other categories
  to `quest`.
- Quest objective evaluators implement all 29 kinds; live kinds (`net_worth`,
  `hold_float_percent`, `contact_trust`, `acquire_item`, `league_join`) are
  evaluated from current world state and event kinds accumulate typed
  progression events emitted by the engine settlement paths (see
  `docs/API.md` Task 8 section). `apply_sticker` objectives with a
  `min_sticker_count` filter match sticker-craft events once the item's
  resulting sticker count meets the threshold and increment by that event's
  applied sticker quantity (never the cumulative item count). Item provenance
  origins are preserved across transfers (`origin_source`) so `source`
  filters distinguish Armory or liquidation-sourced realized profit.
- Contact unlock conditions and perks are consumed through
  `engine::progression::contacts` and `engine::progression::perks`; perk
  numeric parameters are read from `contacts.json` (Mina intake/buyback,
  Cipher quiet cut, OTC commissions/minimums, Iris/Mira/Elias service gates),
  with config anchors only as fallbacks. Perks never change container or
  trade-up probabilities.
- Armory offers are generated deterministically from the catalog per 4-week
  rotation using config cost/limit ranges (12 offers: themed categories,
  stackables and unique variants); challenge sets use 6 deterministic
  Armory templates per rotation from the 14 authored challenges.


### Task 9 consumption note

No Task 3 content schema or generated file changes were required for Task 9.
The engine event director and newsroom consume `events.json`
(`world_events`, `flash_events`, `macro_events`, `news`, `rumors`,
`rival_challenges`) and `firms.json` (`firms`, `rival_pools`, `analysts`,
`league_divisions`, `newsroom_authors`, `voices`) from the parsed content
bundle; `domain::content::config::GameConfig` now types the existing
`leagues` and `bots` sections for league rules/capital tiers. Event channels
map to real engine hooks (Vault stock/intake, meta popularity, reference
shocks, fee and trade-lock multipliers, Quiet Desk leak modifiers, promos,
bot trigger outbox); active event kinds are synchronized through the Task 8
hook (R10) and QuietLeak records feed newsroom rumors/Whale Watch/Exposé via
the Task 7 leak hook (R9). See `docs/API.md` Task 9 section for the endpoint,
tick-ordering and hook contracts. `gen-content`/`validate-content` remain
unchanged and deterministic.


### Task 10 + Task 11 consumption note

No Task 3 content schema, generated JSON or catalog changes were required for
Tasks 10–11. `domain::content::config::GameConfig` now types the already
committed `credit` and `predictions` config sections (with serde defaults
matching the JSON) so the engine reads Lombard LTV/interest/haircuts/budget
and prediction fee/ranges/caps without code constants. Prediction market
templates (`events.json` `predictions`, 12 templates after T57, orders 1–7) are parsed at
runtime into `PredictionsState::templates` and instantiated deterministically
by the tick hook; `office.json` (themes/furniture/decor/unlock rules/guestbook
templates/default office) is parsed into `OfficeState::catalog`; `firms.json`
firms/analysts drive the finite-capital bot ecosystem and archetype focus
lists. All existing `validate-content` / deterministic `gen-content` checks
remain unchanged and passing. The live simulation `RegimeState` also feeds
event-director macro/flash weights, Vault clearance promo selection/discounts
and newsroom tone without adding content fields; Armory redemption supply
signals feed existing meta popularity/demand and market reference/FVM hooks
without adding content fields; prediction markets snapshot resolver targets at
creation and escrow their funded House bankroll out of the liquid Treasury
reserve (counted as prediction escrow in money-supply metrics; unused bankroll
and residual pool cash return to Treasury at settlement).


### Task 12 consumption note

No Task 3 content schema, generated JSON or catalog changes were required for
Task 12. The balance harness consumes the committed `config.json`,
`contacts.json`, `quests.json`, `events.json`, `office.json` and `firms.json`
through the same domain parsers as the server and found no egregious default
imbalance requiring a config edit. One engine-side no-arbitrage guard was added
(R14 in the SDD ledger, documented in `docs/API.md` under VAULT730 buyback):
items bought from VAULT730 during an active promo carry a `promo_purchase`
marker preserved through lockers/splits/escrow/collateral/returns and cleared
on ownership transfer to another venue buyer; their Vault buyback quote is
capped at `floor(purchase_basis × (1 − min_buyback_margin))` for life (or
suspended below the minimum buyback price). This closes a riskless
promo-buy-now/wait-out-stock/buyback-later loop discovered by the Task 12
harness/tests without adding config fields. Existing `validate-content` and
deterministic `gen-content` checks remain unchanged and passing; harness and
performance results are documented in `docs/BALANCE.md`.


### Faza 4 consumption note (immersion & autonomous cadence)

Faza 4 extends `events.json` to 19 flash event kinds, 13 hero
`promo_campaigns`, 9 `boom_events` (adding `charm_agent_boom` and
`rifle_meta_boom`), 13 wire templates, 11 headline templates, 28 titles and 8
rival challenge templates. The deterministic director now runs a guaranteed
daily market beat (one flash or macro policy per game day when none started
yet, respecting cooldowns and active caps) on top of the 12-hour weighted
slots; booms keep their 6-hour cadence and 4–6 active hero campaigns rotate
automatically. Legacy hydration refreshes stale event templates, backfills
4–6 active campaigns plus the bootstrap boom and never bumps the revision or
bursts notifications. New profile fields (`price_alerts`, streak fields),
world fields (`daily_recaps`, `last_daily_beat_day`,
`event_start_notified`, `boom_start_notified`, `campaign_start_notified`) and
lot `ending_notified` are serde-defaulted.

### Batch P consumption note (promotions & booms)

Batch P adds the `promos`/`booms` config fields above and `events.json`
`promo_campaigns` (9 templates originally, 13 after Faza 4) /
`boom_events` (7 templates originally, 9 after Faza 4). The engine
generates hero campaigns deterministically from `promo_campaigns` with real
featured stock and per-SKU promo records, enforces the global
`max_concurrent` promo cap and effective template/config cooldowns, and
schedules booms/busts from `boom_events` with gradual
meta/demand/reference/FVM moves, collection-scoped channels, bot FOMO,
promo tie-ins, capped unwind supply waves and natural
(downward-only/mean-reverting) unwind. Existing production snapshots hydrate
the new templates/state via serde defaults and a revision-free hydration pass
that preserves existing state/MIB/rules without resetting the world or
changing the stored revision, deferring bot quote cancellations/wallet refunds
to the first tick; fresh bootstrap exposes the initial Sticker Boom in active
event kinds and pending MIB signals. Persisted `vault.promo_overhangs`
(serde default) drive post-promo cooling. `validate-content` checks template
schema, catalog references, ordered ranges and config intersections,
`min <= max` prices, collection-mode catalog collections, boom/promo cross
references and minimum counts; `gen-content` remains byte-for-byte
deterministic.

### Phase MM-0/1 and MM-2 consumption notes (indicative + backed Market Maker)

Phase MM-0/1 adds the `market_maker` config section above and regenerates
`data/content/config.json` (changing the content/config fingerprints in the
golden snapshot metadata). `GameConfig.market_maker` is stored in the world
rules with serde defaults for legacy snapshots; `domain` and the importer
validator enforce identical bounds. `engine::market::indicative` computes
`World::indicative_book(sku)` on demand for any catalog SKU from the effective
FVM anchor (persisted `SkuMarketState::fvm_cents` when materialized, else the
effective seeded catalog/PriceBook price; no order-book rescan), persisted
supply tier (or liquidity fallback), PriceBook confidence/staleness (shared
7-game-day helper against deterministic stored world time), bounded
candles/regime volatility and inventory skew; there is no persisted per-SKU
quote state and no execution path. The Market detail and `/book` APIs add
optional `indicative_book` (omitted when disabled) and
`/api/market-data/status` adds a display-only `market_maker` summary plus the
same deterministic game-time age/staleness clock.

The legacy Phase MM-2 backed venue (`engine::market::backed`) is retired: the
single-actor `market_maker_core` venue never seeds, funds or quotes again
regardless of `backed_enabled` (default `false`). Hydration disables/cleans
persisted legacy state and cancels any stray open orders; `World.market_maker`
retains only that migration/status bookkeeping for compatibility. Executable
liquidity is provided exclusively by account-backed sharded Market Maker desks
and the display-only indicative ladder above.

### T13/T14 config consumption note

Tasks T13/T14 add `credit.interbank` and `simulation.agent_business` to the
generated `config.json` (both `enabled: false` by default so tiny fixtures and
legacy snapshots remain unchanged; serde defaults fill missing fields).
`gen-content` remains byte-for-byte deterministic and `validate-content`
validates both sections' bounds. The golden snapshot fixtures carry the new
default sections and updated content/config fingerprints; runtime state
(`CreditState.interbank` and `EconomyState.business`) is serde-defaulted and
omitted while empty.

### T44/T45 config consumption note

T44 adds two optional boolean keys under `simulation.fundamentals`
(`demand_cycles_enabled`, `forecast_tracking_enabled`) and T45 adds the optional
`simulation.instruments` section; all default off/false and are omitted from
serialized defaults, so T44/T45 themselves add no committed `config.json`,
fingerprint or golden-snapshot change (the separate T57 event-content addition
refreshes `content_fingerprint` and the golden snapshot fixture as noted under
T28a). Domain/importer validation covers both (including instrument
cap/fee/price bounds); `data/content/config.json` accepts the explicit
sections when an operator opts in. Runtime state
(`ForecastState`, `InstrumentsState`, demand shocks/hedge cadence) is
serde-defaulted and omitted while empty; T44/T45 are engine-only (no HTTP/web
routes in this release).

### T15 config consumption note

`credit.insurance` is generated into `config.json` (default `enabled: false`)
and validated by `validate-content`; serde defaults keep tiny fixtures and
legacy snapshots working. Runtime state `CreditState.insurance` is omitted while
empty. Disabled config produces no pool account, ledger entries, tick state or
snapshot delta. The golden snapshot fixture content fingerprint was refreshed
for the new committed config document; default serialized rules omit the
disabled insurance section.

### T28a consumption note (simulation config + identity contract)

`data/content/config.json` carries the `simulation` section above (generated
deterministically by `config_build`; domain `SimulationConfig` defaults and
importer `Config` share the exact typed schema). The committed generated
release config sets `population.enabled=true` (1,000 active agents at fresh
seed 730, 2,000 stress); the domain serde fallback remains
`population.enabled=false` for partial/legacy documents and the curated test
fixture explicitly keeps it false to exercise the legacy 28-bot roster.
`game_demand.enabled=false` and disabled `rfq`/`stream`/`telemetry`/`scenario`
keep those optional surfaces off by default; T38 `order_profile` and T39
`rfq`/`stream`, T44/T45 fundamentals/instruments, T51 event-log/replay debugger,
T52 scenario runner/telemetry export, T56 realism systems and T57 tournament/
narrative event markets and T62/T63 soak/fuzz/analytics tooling are shipped
config-gated/default-disabled surfaces (T45 is engine-only). Remaining backlog
items T52 production multi-world sharding/web editor and T59 deferred E2E
matrix stay out of this release's committed defaults. `analyst` is a
required eighth `AGENT_ARCHETYPES` label pool (committed
`agent_identities.json` ships it) and template placeholders use the canonical
`{name}`, `{archetype}`, `{label}`, `{category}`, `{trait}`, `{prefix}`,
`{suffix}` vocabulary (`{home}` rejected). Config/content fingerprints in the
golden snapshot fixture were refreshed for this content change.
