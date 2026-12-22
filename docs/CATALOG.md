# VAULT730 Catalog (`data/catalog.json`)

> Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/BALANCE.md`](BALANCE.md) · [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md)

Real Counter-Strike 2 item names, rarities, images, container odds and deterministic seed prices
for the curated VAULT730 catalog (skins, stickers, cases, keys, collectibles, charms, agents,
music kits, pins, patches and sealed graffiti). Everything here is simulated game data for a
private, non-commercial fan project with no affiliation to Valve or CS.MONEY.

## Snapshot and source

| Field | Value |
| --- | --- |
| Catalog version | `1.0.0` |
| Schema version | `1` |
| Generated at (UTC) | `2026-12-21T18:50:00Z` |
| Source | [ByMykel/CSGO-API](https://github.com/ByMykel/CSGO-API) (MIT) |
| Data base URL | `https://raw.githubusercontent.com/ByMykel/CSGO-API/main/public/api/en/` |
| Source files | `agents.json`, `collectibles.json`, `collections.json`, `crates.json`, `graffiti.json`, `keychains.json`, `keys.json`, `music_kits.json`, `patches.json`, `skins.json`, `skins_not_grouped.json`, `stickers.json` |
| Source snapshot SHA-256 | `0077f91ccddd09d845b08ce98e76319521f4df305114ee339e22a4c53ad6d7b2` |
| Committed `catalog.json` | 3869743 bytes |
| Committed `data/images/` | 551 files, 5944488 bytes |

Attribution: CS2 item names, rarities, categories and images are the property of Valve Corporation. Catalog data by ByMykel/CSGO-API (MIT license). Private, non-commercial fan project; not affiliated with Valve or CS.MONEY. All prices, odds and balances are simulated.

## Counts

- Base items: **550** (target 350–550)
- SKUs: **4108** (stackable: 251, unique_skin_variant: 3857)
- Containers: **29** (case: 18, pins_capsule: 3, souvenir_package: 2, sticker_capsule: 6)
- Keyless containers: **9**
- Key-required weapon cases: **18**
- Distinct image filenames referenced: **550**

### Base items by category

| Category id | Name | Count | Minimum |
| --- | --- | ---: | ---: |
| `knives` | Knives | 28 | 10 |
| `gloves` | Gloves | 16 | 6 |
| `rifles` | Rifles | 90 | 20 |
| `pistols` | Pistols | 74 | 12 |
| `smgs` | SMGs | 54 | 10 |
| `heavy` | Heavy | 37 | 8 |
| `stickers` | Stickers | 82 | 15 |
| `cases_capsules` | Cases & Capsules | 29 | 8 |
| `keys` | Keys | 19 | 5 |
| `collectibles` | Collectibles | 8 | 5 |
| `charms` | Charms | 20 | 12 |
| `agents` | Agents | 16 | 10 |
| `music_kits` | Music Kits | 20 | 10 |
| `pins` | Pins | 22 | 12 |
| `patches` | Patches | 18 | 10 |
| `graffiti` | Graffiti | 17 | 10 |

## JSON schema (`schema_version = 1`)

Top-level fields: `schema_version` (integer), `catalog_version` (string), `generated_at`
(RFC 3339 UTC string), `game`, `currency` (`USD`), `price_unit` (`usd_cents`),
`probability_unit` (`bps`), `float_unit` (`micro`), `source`, `categories`, `rarities`,
`collections`, `base_items`, `skus`, `containers`.

Conventions:

- **Money:** `seed_price_cents` and all prices are positive integer USD cents (never floats).
- **Probabilities:** integer basis points (`bps`); each container drop table sums to
  10000.
- **Floats:** integer micro-units; `1_000_000` = `1.0`. Range bounds come from the source.
- **Wear codes:** `fn` Factory New, `mw` Minimal Wear, `ft` Field-Tested, `ww` Well-Worn,
  `bs` Battle-Scarred.
- **Editions:** `normal`, `stattrak`, `souvenir`.
- **SKU kinds:** `unique_skin_variant` (one instance per unit, bound to `wear`/`edition`)
  or `stackable` (quantity-based stickers, containers, keys, collectibles, charms, agents,
  music kits, pins, patches and sealed graffiti — none of these carry wear or float).
- **IDs:** base ids use the source id (`skin-…`, `sticker-…`, `crate-…`, `key-…`,
  `collectible-…`, `keychain-…`, `agent-…`, `music_kit-…`, `patch-…`, `graffiti-…`);
  SKU ids are `<base>_<wear>_<edition>` for skins and `<base>_stack` for stackables.
  Container `id` equals its container base item id.

### `source`

`name`, `repository_url`, `license`, `data_base_url`, `files` (array),
`snapshot_sha256` (SHA-256 of sorted source file names + bytes), `attribution`.

### `categories` / `rarities` / `collections`

- Category: `id`, `name`, `slug`, `order` (1-based display order).
- Rarity: `id` (source rarity id), `name`, `color` (`#rrggbb`), `tier` (global sort axis:
  0 Base Grade, 1 Consumer, 2 Industrial, 3 Mil-Spec/High Grade, 4 Restricted/Remarkable,
  5 Classified/Exotic, 6 Covert/Extraordinary, 7 Contraband).
- Collection: `id`, `name`, `release_date` (nullable `YYYY-MM-DD`).

### `base_items[]`

`id`, `name`, `type` (`skin`, `sticker`, `container`, `key`, `collectible`, `charm`,
`agent`, `music_kit`, `pin`, `patch`, `graffiti`), `weapon` (skins only), `kind`
(container kind / collectible or stackable subtype / agent team, nullable), `category`,
`rarity`, `collection` (nullable id), `image` (filename inside `data/images/`),
`description` (plain text, nullable, ≤360 chars), `min_float_micro`/`max_float_micro`
(skins only), `wear_available[]`, `editions_available[]`, `stackable`,
`provenance_class` (`none`, `rare`, `premium`), `provenance_eligible`,
optional `pattern` (source finish name) and optional `phase` (source Doppler/Gamma
Doppler phase: `Ruby`, `Sapphire`, `Emerald`, `Black Pearl`, `Phase 1`–`Phase 4`).
Optional metadata fields are omitted when absent and serde-defaulted for older snapshots.

### `skus[]`

`id`, `base_id`, `kind`, `category`, `rarity`, `wear`/`wear_name` (unique variants),
`edition`, `min_float_micro`/`max_float_micro` (unique variants, source range),
`display_name` (full English variant name), `market_hash_name` (nullable),
`image`, `seed_price_cents`, `liquidity_tier` (`high`, `medium`, `low`), `tags[]`,
`stackable`, `provenance_class`, `provenance_eligible`, optional `phase` mirrored from
the base item (skins only).

### `containers[]`

`id`, `base_id`, `sku`, `name`, `kind` (`case`, `sticker_capsule`, `souvenir_package`,
`pins_capsule`), `rarity`, `image`, `requires_key`, `key_base_id`, `key_sku`, `key_name`
(all null for keyless containers), `stat_trak_chance_bps` (1000 for weapon cases, 0
otherwise), `drop_table[]`.

Each `drop_table[]` row: `target_base_id`, `target_sku`, `target_kind`
(`unique_skin_variant` or `stackable`), `target_type` (`skin`, `sticker`, `collectible`,
`pin`),
`rarity`, `group` (rarity id, or `rare_special`), `probability_bps`, `is_rare_special`,
`stat_trak_chance_bps` (0 or 1000), `stat_trak_sku` (nullable matching StatTrak SKU at the
same wear).

## Containers and drop odds

Weapon cases use the standard CS2 rarity ladder and a 26 bps rare-special band:

| Group | Probability |
| --- | ---: |
| Mil-Spec (`rarity_rare_weapon`) | 79.92% (7992 bps) |
| Restricted (`rarity_mythical_weapon`) | 15.98% (1598 bps) |
| Classified (`rarity_legendary_weapon`) | 3.20% (320 bps) |
| Covert (`rarity_ancient_weapon`) | 0.64% (64 bps) |
| Rare special knife/glove (`rare_special`) | 0.26% (26 bps) |

Within each rarity group the curated eligible outcomes split the group evenly using
deterministic largest-remainder allocation (probabilities differ by at most 1 bps).
Each case row carries a 10% (1000 bps) StatTrak upgrade chance to `stat_trak_sku` where
the source has a StatTrak variant at that wear (gloves have no StatTrak). Case targets
are canonical normal variants (preferred wear order ft, mw, fn, ww, bs).

Sticker capsules, the collectible pins capsule and souvenir packages normalize their
present rarity groups to 10000 bps (tier weights 8000 / 1600 / 320 / 64 / 16) and split
each group uniformly across curated outcomes. Souvenir packages target Souvenir-edition
skin variants and have no StatTrak chance; capsules/pins target stackable SKUs.

Key requirements come from `keys.json` reverse mappings (`crates[].id`):

| Container | Kind | Requires key | Key | Rows | Rare rows | Sum bps |
| --- | --- | --- | --- | ---: | ---: | ---: |
| CS20 Case (`crate-4669`) | `case` | true | CS20 Case Key | 9 | 2 | 10000 |
| Chroma Case (`crate-4061`) | `case` | true | Chroma Case Key | 18 | 4 | 10000 |
| Clutch Case (`crate-4471`) | `case` | true | Clutch Case Key | 22 | 5 | 10000 |
| Danger Zone Case (`crate-4548`) | `case` | true | Danger Zone Case Key | 19 | 2 | 10000 |
| Dreams & Nightmares Case (`crate-4818`) | `case` | true | Dreams & Nightmares Case Key | 10 | 3 | 10000 |
| Fever Case (`crate-7007`) | `case` | true | Fever Case Key | 8 | 1 | 10000 |
| Fracture Case (`crate-4698`) | `case` | true | Fracture Case Key | 11 | 3 | 10000 |
| Gallery Case (`crate-7003`) | `case` | true | Gallery Case Key | 9 | 2 | 10000 |
| Gamma Case (`crate-4236`) | `case` | true | Gamma Case Key | 21 | 4 | 10000 |
| Glove Case (`crate-4288`) | `case` | true | Glove Case Key | 24 | 7 | 10000 |
| Horizon Case (`crate-4482`) | `case` | true | Horizon Case Key | 19 | 2 | 10000 |
| Kilowatt Case (`crate-4904`) | `case` | true | Kilowatt Case Key | 9 | 2 | 10000 |
| Operation Wildfire Case (`crate-4187`) | `case` | true | Operation Wildfire Case Key | 17 | 1 | 10000 |
| Prisma Case (`crate-4598`) | `case` | true | Prisma Case Key | 19 | 2 | 10000 |
| Recoil Case (`crate-4846`) | `case` | true | Recoil Case Key | 11 | 4 | 10000 |
| Revolution Case (`crate-4880`) | `case` | true | Revolution Case Key | 12 | 5 | 10000 |
| Snakebite Case (`crate-4747`) | `case` | true | Snakebite Case Key | 21 | 4 | 10000 |
| Spectrum Case (`crate-4351`) | `case` | true | Spectrum Case Key | 19 | 2 | 10000 |
| Bestiary Capsule (`crate-4283`) | `sticker_capsule` | false | — | 14 | 0 | 10000 |
| Enfu Sticker Capsule (`crate-4090`) | `sticker_capsule` | false | — | 5 | 0 | 10000 |
| Perfect World Sticker Capsule 1 (`crate-4404`) | `sticker_capsule` | false | — | 15 | 0 | 10000 |
| Slid3 Capsule (`crate-4184`) | `sticker_capsule` | false | — | 6 | 0 | 10000 |
| Sticker Capsule (`crate-4007`) | `sticker_capsule` | true | CS:GO Capsule Key | 15 | 0 | 10000 |
| Sticker Capsule 2 (`crate-4012`) | `sticker_capsule` | true | CS:GO Capsule Key | 6 | 0 | 10000 |
| Berlin 2019 Vertigo Souvenir Package (`crate-4666`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| ESL One Cologne 2014 Inferno Souvenir Package (`crate-4023`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| Collectible Pins Capsule Series 1 (`crate-4235`) | `pins_capsule` | false | — | 6 | 0 | 10000 |
| Collectible Pins Capsule Series 2 (`crate-4284`) | `pins_capsule` | false | — | 11 | 0 | 10000 |
| Collectible Pins Capsule Series 3 (`crate-4481`) | `pins_capsule` | false | — | 11 | 0 | 10000 |

## Seed price heuristics (placeholder until snapshot prices)

Prices are deterministic integer-cents heuristics for the v1 simulation. They are intended
to be replaced later by a one-time snapshot matched by `market_hash_name`; runtime never
calls external price APIs. Every price applies an FNV-1a 64-bit hash jitter to the SKU id
(no floating-point arithmetic):

| Category / type | Base cents | Jitter bps | Clamp (cents) |
| --- | ---: | ---: | --- |
| Knives (base, before wear/edition) | 48000 | 6500–13500 | 6000–90000 |
| Gloves (base, before wear/edition) | 38000 | 6500–13500 | 6000–90000 |
| Rifles/Pistols/SMGs/Heavy rarity base: Consumer 12, Industrial 30, Mil-Spec 180, Restricted 750, Classified 2800, Covert 9500, Contraband 25000 | × category multiplier | 7500–12500 | 1–90000 |
| Weapon category multipliers | Pistols 0.80, SMGs 0.75, Heavy 0.65, Rifles 1.00 | — | — |
| Sticker rarity base: High Grade 30, Remarkable 120, Exotic 480, Extraordinary 1400, Contraband 2000 | hash jitter | 8000–12000 | 5–3000 |
| Keys | 249 | 9600–10400 | 30–3000 |
| Containers: Case 900, Sticker capsule 300, Pins capsule 600, Souvenir package 800 | hash jitter (case 4000–24000, sticker capsule 7000–18000, pins 8000–16000, package 5000–22000) | 30–3000 |
| Collectibles rarity base: High Grade 80, Remarkable 180, Exotic 450, Extraordinary 1600, Contraband 2000 | hash jitter | 7500–12500 | 30–3000 |
| Charms rarity base: High Grade 250, Remarkable 650, Exotic 1800, Extraordinary 4500 | hash jitter 7500–12500 | 50–8000 |
| Agents rarity base: Distinguished 400, Exceptional 900, Superior 2200, Master 5000 | hash jitter 7500–12500 | 100–12000 |
| Music kits: standard 320, StatTrak 520 | hash jitter 7500–12500 | 100–3000 |
| Pins rarity base: Base Grade 100, High Grade 220, Remarkable 520, Exotic 1400, Extraordinary 3200 | hash jitter 7500–12500 | 50–8000 |
| Patches rarity base: High Grade 100, Remarkable 300, Exotic 1200, Extraordinary 2800 | hash jitter 7500–12500 | 30–5000 |
| Graffiti rarity base: Base Grade 50, High Grade 150, Remarkable 600, Exotic 1800, Extraordinary 3000 | hash jitter 7500–12500 | 25–5000 |

Wear multipliers (unique skins): Factory New 1.00; Minimal Wear 0.82 (knives/gloves) or
0.80 (weapons); Field-Tested 0.62 (knives/gloves) or 0.60 (weapons); Well-Worn 0.48;
Battle-Scarred 0.30 (knives/gloves) or 0.35 (weapons). Edition multipliers: Normal 1.00,
StatTrak 1.35, Souvenir 1.25. Each multiplier is applied with integer half-up rounding
(`(value × bps + 5000) / 10000`) in the order base → jitter → wear → edition → clamp.
Liquidity tiers and provenance classes are deterministic tables in `crates/importer/src/pricing.rs`
(knives/gloves/Covert/Contraband are low-liquidity and provenance-eligible; common items are
high-liquidity; only non-stackable knives, gloves, Covert, Contraband and Classified skins
are marked provenance-eligible). Skin `pattern` and `phase` metadata comes directly from
the ByMykel source (`pattern.name` / `phase`); Doppler and Gamma Doppler
phases are real source values, not heuristics. Paint-seed-derived Fade/Case Hardened
percentages are intentionally not fabricated here and remain a follow-up.

## Images

- Each base item references one filename inside `data/images/` (`<base_id>.<ext>`), shared
by all of its SKUs and any container entity. File extension matches the verified HTTP
`Content-Type` and magic bytes: `image/png` → `.png`, `image/jpeg` → `.jpg`,
`image/webp` → `.webp`. Payloads are capped at 2 MiB.
- `placeholder-item.svg` is original VAULT730 artwork (no Valve assets, no external
references). Missing, invalid, oversized, or failed downloads fall back to it gracefully;
the validator accepts the placeholder wherever an image file exists.
- All images are committed and served locally (`/images/<filename>`); runtime never hotlinks
or depends on the network. Files are cached under `data/` and reused on re-import.
- Committed images are downscaled/optimized to WebP to keep the repository and Docker image
compact; the importer reuses existing PNG/JPEG/WebP files by base id on offline imports.

## Validation and CI

```sh
cargo run -p importer -- validate --data-dir data
```

The validator checks: schema/top-level unit constants and source attribution; unique
categories/rarities/collections/base items/SKUs/containers; safe ids and filenames; base
references and minimum counts per category plus total 350–550; SKU-to-base/category/rarity
references; positive integer seed prices; SKU kind/stackable consistency; wear/edition/
float ranges and per-base availability; optional phase values; image files exist and match
extension magic (or placeholder SVG); container/key SKU references; drop-table
probabilities sum to exactly 10000 bps, are positive, group-uniform within 1 bps, and
obey kind/edition/StatTrak rules; at least one keyless container and one key-required case.
Negative tests mutate a valid catalog to prove each corruption fails
(`crates/importer/tests/catalog_validation.rs`). CI runs the validator as a dedicated step;
`cargo test --workspace` also validates the committed catalog.

Minimum per-category counts enforced: `knives` ≥ 10, `gloves` ≥ 6, `rifles` ≥ 20, `pistols` ≥ 12, `smgs` ≥ 10, `heavy` ≥ 8, `stickers` ≥ 15, `cases_capsules` ≥ 8, `keys` ≥ 5, `collectibles` ≥ 5, `charms` ≥ 12, `agents` ≥ 10, `music_kits` ≥ 10, `pins` ≥ 12, `patches` ≥ 10, `graffiti` ≥ 10.

## Regenerating

```sh
# Use cached downloads when present; pass --refresh to fetch the latest upstream data
cargo run -p importer -- import-catalog --data-dir data --docs-dir docs --refresh \
--generated-at 2026-12-20T00:00:00Z
# Reproducible offline build from a local directory of the source JSON files
cargo run -p importer -- import-catalog --source-dir /path/to/csgo-api/en --offline
```

`generated_at` is the only time-varying field; pass `--generated-at` to reproduce byte-for-byte
identical JSON and docs. Transient download caches live under `data/.cache/` (gitignored).
Newer optional source files (`agents.json`, `graffiti.json`, `keychains.json`,
`music_kits.json`, `patches.json`) are tolerated as missing (treated as empty lists).

## Attribution and licence

- CS2 item names, rarities, categories and images © **Valve Corporation**. Used in a
private, non-commercial fan project with no affiliation to Valve or CS.MONEY.
- Catalog source datasets by **ByMykel/CSGO-API**, MIT license
           (<https://github.com/ByMykel/CSGO-API>).
- All prices, odds, floats and balances are simulated integers; there are no real trades,
payments or Steam integrations.

