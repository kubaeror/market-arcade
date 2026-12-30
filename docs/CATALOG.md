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
| Generated at (UTC) | `2026-12-20T00:00:00Z` |
| Source | [ByMykel/CSGO-API](https://github.com/ByMykel/CSGO-API) (MIT) |
| Data base URL | `https://raw.githubusercontent.com/ByMykel/CSGO-API/8e67bdd5dde05ed70ff3d00b2683685a5ace21a7/public/api/en/` |
| Source files | `agents.json`, `collectibles.json`, `collections.json`, `crates.json`, `graffiti.json`, `keychains.json`, `keys.json`, `music_kits.json`, `patches.json`, `skins.json`, `skins_not_grouped.json`, `stickers.json` |
| Source snapshot SHA-256 | `0077f91ccddd09d845b08ce98e76319521f4df305114ee339e22a4c53ad6d7b2` |
| Committed `catalog.json` | 52567773 bytes |
| Committed `data/images/` | 17970 files, 244199154 bytes |

Attribution: CS2 item names, rarities, categories and images are the property of Valve Corporation. Catalog data by ByMykel/CSGO-API (MIT license). Private, non-commercial fan project; not affiliated with Valve or CS.MONEY. All prices, odds and balances are simulated.

## Counts

- Base items: **17969** (target 350–100000)
- SKUs: **38330** (stackable: 15723, unique_skin_variant: 22607)
- Containers: **473** (autograph_capsule: 138, case: 42, graffiti_box: 3, music_kit_box: 13, patch_capsule: 7, pins_capsule: 4, source_pack: 6, souvenir_highlight: 14, souvenir_package: 150, sticker_capsule: 96)
- Keyless containers: **428**
- Key-required weapon cases: **42**
- Distinct image filenames referenced: **17969**

### Base items by category

| Category id | Name | Count | Minimum |
| --- | --- | ---: | ---: |
| `knives` | Knives | 696 | 10 |
| `gloves` | Gloves | 94 | 6 |
| `rifles` | Rifles | 489 | 20 |
| `pistols` | Pistols | 440 | 12 |
| `smgs` | SMGs | 304 | 10 |
| `heavy` | Heavy | 216 | 8 |
| `stickers` | Stickers | 11927 | 15 |
| `cases_capsules` | Cases & Capsules | 476 | 8 |
| `keys` | Keys | 39 | 5 |
| `collectibles` | Collectibles | 604 | 5 |
| `charms` | Charms | 78 | 12 |
| `agents` | Agents | 63 | 10 |
| `music_kits` | Music Kits | 201 | 10 |
| `pins` | Pins | 79 | 12 |
| `patches` | Patches | 112 | 10 |
| `graffiti` | Graffiti | 2144 | 10 |

### Non-tradable classification (marketplace policy)

Single-source helper `domain::catalog::is_tradable_classification` (mirrored by
`CatalogIndex::base_is_tradable` / `sku_is_tradable`, `is_sku_retail_sellable`
and `is_sku_promo_eligible`) marks the following catalog items **non-tradable**:

- all keys (`item_type == "key"` or `category == "keys"`): 39 base items in the
  shipped catalog. Keys stay purchasable from VAULT730 at **normal price only**
  (no promos, no buyback, no trading) and remain allowed as Armory rewards and
  container-opening consumables.
- all collectibles (`item_type == "collectible"` or `category == "collectibles"`):
  604 base items regardless of `kind` (coins, passes, stars,
  souvenir tokens, medals, trophies and null-kind badges). Hidden from Vault
  retail and excluded from every acquisition/minting source
  (Armory/quests/containers/events/bot seeds) and all trading venues.
- all souvenir-only stickers (`souvenir_only == true`): 924 base items.
  Hidden from Vault retail, promos, intake, buyback, game pools and all trading
  venues.

1567 base items are non-tradable in total (39 keys +
604 collectibles + 924 souvenir-only stickers).
Pins (79 base items, separate `pin` type and `pins` category), skins,
regular stickers, cases, capsules, charms, agents, music kits, patches and
graffiti remain tradable. Server read models apply these shared helpers (never
duplicated kind lists) so lists, facets, totals, search, suggestions, cached
rows and ETags stay consistent; legacy owned non-tradables remain in inventory
with `tradable: false` until a reset, and hydration cleanly cancels/refunds
legacy trading state referencing them (see `docs/API.md`).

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
- Collection: `id`, `name`, `release_date` (nullable `YYYY-MM-DD`), and optional
`contains_base_ids` (sorted, deduplicated base item ids from source collection `contains`
items plus associated `crates`; omitted when empty).

### `base_items[]`

`id`, `name`, `type` (`skin`, `sticker`, `container`, `key`, `collectible`, `charm`,
`agent`, `music_kit`, `pin`, `patch`, `graffiti`), `weapon` (skins only), `kind`
(container kind / collectible or stackable subtype / agent team, nullable), `category`,
`rarity`, `collection` (nullable primary collection id), optional `collections` (sorted,
deduplicated membership ids; omitted when empty), `image` (filename inside `data/images/`),
`description` (plain text, nullable, ≤360 chars), `min_float_micro`/`max_float_micro`
(skins only), `wear_available[]`, `editions_available[]`, `stackable`,
`provenance_class` (`none`, `rare`, `premium`), `provenance_eligible`,
optional `pattern` (source finish name), optional `phase` (source Doppler/Gamma
Doppler phase: `Ruby`, `Sapphire`, `Emerald`, `Black Pearl`, `Phase 1`–`Phase 4`) and optional
`souvenir_only` (boolean, `true` for no-crate tournament stickers that only exist
factory-applied on Souvenir package weapons; omitted when `false` and defaulted for older
catalogs/snapshots).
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
| CS20 Case (`crate-4669`) | `case` | true | CS20 Case Key | 30 | 13 | 10000 |
| CS:GO Weapon Case (`crate-4001`) | `case` | true | CS:GO Case Key | 74 | 65 | 10000 |
| CS:GO Weapon Case 2 (`crate-4004`) | `case` | true | CS:GO Case Key | 77 | 65 | 10000 |
| CS:GO Weapon Case 3 (`crate-4010`) | `case` | true | CS:GO Case Key | 77 | 65 | 10000 |
| Chroma 2 Case (`crate-4089`) | `case` | true | Chroma 2 Case Key | 75 | 60 | 10000 |
| Chroma 3 Case (`crate-4233`) | `case` | true | Chroma 3 Case Key | 77 | 60 | 10000 |
| Chroma Case (`crate-4061`) | `case` | true | Chroma Case Key | 74 | 60 | 10000 |
| Clutch Case (`crate-4471`) | `case` | true | Clutch Case Key | 41 | 24 | 10000 |
| Danger Zone Case (`crate-4548`) | `case` | true | Danger Zone Case Key | 69 | 52 | 10000 |
| Dreams & Nightmares Case (`crate-4818`) | `case` | true | Dreams & Nightmares Case Key | 67 | 50 | 10000 |
| Falchion Case (`crate-4091`) | `case` | true | Falchion Case Key | 29 | 13 | 10000 |
| Fever Case (`crate-7007`) | `case` | true | Fever Case Key | 69 | 52 | 10000 |
| Fracture Case (`crate-4698`) | `case` | true | Fracture Case Key | 69 | 52 | 10000 |
| Gallery Case (`crate-7003`) | `case` | true | Gallery Case Key | 30 | 13 | 10000 |
| Gamma 2 Case (`crate-4281`) | `case` | true | Gamma 2 Case Key | 67 | 50 | 10000 |
| Gamma Case (`crate-4236`) | `case` | true | Gamma Case Key | 67 | 50 | 10000 |
| Glove Case (`crate-4288`) | `case` | true | Glove Case Key | 41 | 24 | 10000 |
| Horizon Case (`crate-4482`) | `case` | true | Horizon Case Key | 69 | 52 | 10000 |
| Huntsman Weapon Case (`crate-4017`) | `case` | true | Huntsman Case Key | 28 | 13 | 10000 |
| Kilowatt Case (`crate-4904`) | `case` | true | Kilowatt Case Key | 30 | 13 | 10000 |
| Operation Bravo Case (`crate-4003`) | `case` | true | CS:GO Case Key | 80 | 65 | 10000 |
| Operation Breakout Weapon Case (`crate-4018`) | `case` | true | Operation Breakout Case Key | 27 | 13 | 10000 |
| Operation Broken Fang Case (`crate-4717`) | `case` | true | Operation Broken Fang Case Key | 41 | 24 | 10000 |
| Operation Hydra Case (`crate-4352`) | `case` | true | Operation Hydra Case Key | 41 | 24 | 10000 |
| Operation Phoenix Weapon Case (`crate-4011`) | `case` | true | Operation Phoenix Case Key | 78 | 65 | 10000 |
| Operation Riptide Case (`crate-4790`) | `case` | true | Operation Riptide Case Key | 67 | 50 | 10000 |
| Operation Vanguard Weapon Case (`crate-4029`) | `case` | true | Operation Vanguard Case Key | 79 | 65 | 10000 |
| Operation Wildfire Case (`crate-4187`) | `case` | true | Operation Wildfire Case Key | 29 | 13 | 10000 |
| Prisma 2 Case (`crate-4695`) | `case` | true | Prisma 2 Case Key | 69 | 52 | 10000 |
| Prisma Case (`crate-4598`) | `case` | true | Prisma Case Key | 69 | 52 | 10000 |
| Recoil Case (`crate-4846`) | `case` | true | Recoil Case Key | 41 | 24 | 10000 |
| Revolution Case (`crate-4880`) | `case` | true | Revolution Case Key | 41 | 24 | 10000 |
| Revolver Case (`crate-4186`) | `case` | true | Revolver Case Key | 82 | 65 | 10000 |
| Shadow Case (`crate-4138`) | `case` | true | Shadow Case Key | 29 | 13 | 10000 |
| Shattered Web Case (`crate-4620`) | `case` | true | Shattered Web Case Key | 69 | 52 | 10000 |
| Snakebite Case (`crate-4747`) | `case` | true | Snakebite Case Key | 41 | 24 | 10000 |
| Spectrum 2 Case (`crate-4403`) | `case` | true | Spectrum 2 Case Key | 77 | 60 | 10000 |
| Spectrum Case (`crate-4351`) | `case` | true | Spectrum Case Key | 77 | 60 | 10000 |
| Winter Offensive Weapon Case (`crate-4009`) | `case` | true | Winter Offensive Case Key | 78 | 65 | 10000 |
| eSports 2013 Case (`crate-4002`) | `case` | true | eSports Key | 74 | 65 | 10000 |
| eSports 2013 Winter Case (`crate-4005`) | `case` | true | eSports Key | 77 | 65 | 10000 |
| eSports 2014 Summer Case (`crate-4019`) | `case` | true | eSports Key | 82 | 65 | 10000 |
| 10 Year Birthday Sticker Capsule (`crate-4847`) | `sticker_capsule` | false | — | 65 | 0 | 10000 |
| 2020 RMR Challengers (`crate-4744`) | `sticker_capsule` | false | — | 32 | 0 | 10000 |
| 2020 RMR Contenders (`crate-4745`) | `sticker_capsule` | false | — | 32 | 0 | 10000 |
| 2020 RMR Legends (`crate-4743`) | `sticker_capsule` | false | — | 32 | 0 | 10000 |
| 2021 Community Sticker Capsule (`crate-4782`) | `sticker_capsule` | false | — | 21 | 0 | 10000 |
| Ambush Sticker Capsule (`crate-4905`) | `sticker_capsule` | false | — | 21 | 0 | 10000 |
| Antwerp 2022 Challengers Sticker Capsule (`crate-4833`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Antwerp 2022 Contenders Sticker Capsule (`crate-4834`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Antwerp 2022 Legends Sticker Capsule (`crate-4832`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Atlanta 2017 Challengers (Holo/Foil) (`crate-4324`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Atlanta 2017 Legends (Holo/Foil) (`crate-4323`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Austin 2025 Challengers Sticker Capsule (`crate-5118`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Austin 2025 Contenders Sticker Capsule (`crate-5119`) | `sticker_capsule` | false | — | 68 | 0 | 10000 |
| Austin 2025 Legends Sticker Capsule (`crate-5117`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Battlefield 2042 Sticker Capsule (`crate-4789`) | `sticker_capsule` | false | — | 17 | 0 | 10000 |
| Berlin 2019 Legends (Holo/Foil) (`crate-4654`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Berlin 2019 Minor Challengers (Holo/Foil) (`crate-4656`) | `sticker_capsule` | false | — | 24 | 0 | 10000 |
| Berlin 2019 Returning Challengers (Holo/Foil) (`crate-4655`) | `sticker_capsule` | false | — | 12 | 0 | 10000 |
| Bestiary Capsule (`crate-4283`) | `sticker_capsule` | false | — | 14 | 0 | 10000 |
| Boston 2018 Attending Legends (Holo/Foil) (`crate-4478`) | `sticker_capsule` | false | — | 16 | 0 | 10000 |
| Boston 2018 Legends (Holo/Foil) (`crate-4456`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Boston 2018 Minor Challengers (Holo/Foil) (`crate-4458`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Boston 2018 Minor Challengers with Flash Gaming (Holo/Foil) (`crate-4474`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Boston 2018 Returning Challengers (Holo/Foil) (`crate-4457`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Broken Fang Sticker Collection (`crate-4729`) | `sticker_capsule` | false | — | 16 | 0 | 10000 |
| Budapest 2025 Challengers Sticker Capsule (`crate-5217`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Budapest 2025 Contenders Sticker Capsule (`crate-5218`) | `sticker_capsule` | false | — | 68 | 0 | 10000 |
| Budapest 2025 Legends Sticker Capsule (`crate-5216`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| CS20 Sticker Capsule (`crate-4670`) | `sticker_capsule` | false | — | 20 | 0 | 10000 |
| Chicken Capsule (`crate-4477`) | `sticker_capsule` | false | — | 17 | 0 | 10000 |
| Cologne 2016 Challengers (Holo/Foil) (`crate-4255`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Cologne 2016 Legends (Holo/Foil) (`crate-4254`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Community Capsule 2018 (`crate-4470`) | `sticker_capsule` | false | — | 14 | 0 | 10000 |
| Community Sticker Capsule 1 (`crate-4016`) | `sticker_capsule` | true | Community Sticker Capsule 1 Key | 17 | 0 | 10000 |
| Copenhagen 2024 Challengers Sticker Capsule (`crate-4924`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Copenhagen 2024 Contenders Sticker Capsule (`crate-4925`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Copenhagen 2024 Legends Sticker Capsule (`crate-4923`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| DreamHack 2014 Legends (Holo/Foil) (`crate-4030`) | `sticker_capsule` | false | — | 13 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Challengers (Foil) (`crate-4157`) | `sticker_capsule` | false | — | 9 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Legends (Foil) (`crate-4156`) | `sticker_capsule` | false | — | 9 | 0 | 10000 |
| EMS Katowice 2014 Challengers (`crate-4014`) | `sticker_capsule` | false | — | 17 | 0 | 10000 |
| EMS Katowice 2014 Legends (`crate-4015`) | `sticker_capsule` | false | — | 17 | 0 | 10000 |
| ESL One Cologne 2014 Challengers (`crate-4021`) | `sticker_capsule` | false | — | 19 | 0 | 10000 |
| ESL One Cologne 2014 Legends (`crate-4020`) | `sticker_capsule` | false | — | 15 | 0 | 10000 |
| ESL One Cologne 2015 Challengers (Foil) (`crate-4110`) | `sticker_capsule` | false | — | 9 | 0 | 10000 |
| ESL One Cologne 2015 Legends (Foil) (`crate-4109`) | `sticker_capsule` | false | — | 9 | 0 | 10000 |
| ESL One Katowice 2015 Challengers (Holo/Foil) (`crate-4087`) | `sticker_capsule` | false | — | 17 | 0 | 10000 |
| ESL One Katowice 2015 Legends (Holo/Foil) (`crate-4086`) | `sticker_capsule` | false | — | 17 | 0 | 10000 |
| Enfu Sticker Capsule (`crate-4090`) | `sticker_capsule` | false | — | 15 | 0 | 10000 |
| Espionage Sticker Capsule (`crate-4879`) | `sticker_capsule` | false | — | 21 | 0 | 10000 |
| Feral Predators Capsule (`crate-4599`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Half-Life: Alyx Sticker Capsule (`crate-4694`) | `sticker_capsule` | false | — | 13 | 0 | 10000 |
| Halo Capsule (`crate-4597`) | `sticker_capsule` | false | — | 17 | 0 | 10000 |
| Jackass Sticker Capsule (`crate-7041`) | `sticker_capsule` | false | — | 39 | 0 | 10000 |
| Katowice 2019 Legends (Holo/Foil) (`crate-4584`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Katowice 2019 Minor Challengers (Holo/Foil) (`crate-4586`) | `sticker_capsule` | false | — | 22 | 0 | 10000 |
| Katowice 2019 Returning Challengers (Holo/Foil) (`crate-4585`) | `sticker_capsule` | false | — | 14 | 0 | 10000 |
| Krakow 2017 Challengers (Holo/Foil) (`crate-4392`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Krakow 2017 Legends (Holo/Foil) (`crate-4391`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| London 2018 Legends (Holo/Foil) (`crate-4533`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| London 2018 Minor Challengers (Holo/Foil) (`crate-4535`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| London 2018 Returning Challengers (Holo/Foil) (`crate-4534`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| MLG Columbus 2016 Challengers (Holo/Foil) (`crate-4206`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| MLG Columbus 2016 Legends (Holo/Foil) (`crate-4205`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Operation Riptide Sticker Collection (`crate-4783`) | `sticker_capsule` | false | — | 14 | 0 | 10000 |
| Paris 2023 Challengers Sticker Capsule (`crate-4891`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Paris 2023 Contenders Sticker Capsule (`crate-4892`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Paris 2023 Legends Sticker Capsule (`crate-4890`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Perfect World Sticker Capsule 1 (`crate-4404`) | `sticker_capsule` | false | — | 15 | 0 | 10000 |
| Perfect World Sticker Capsule 2 (`crate-4405`) | `sticker_capsule` | false | — | 15 | 0 | 10000 |
| Pinups Capsule (`crate-4183`) | `sticker_capsule` | false | — | 12 | 0 | 10000 |
| Poorly Drawn Capsule (`crate-4746`) | `sticker_capsule` | false | — | 20 | 0 | 10000 |
| Recoil Sticker Collection (`crate-4719`) | `sticker_capsule` | false | — | 32 | 0 | 10000 |
| Rio 2022 Challengers Sticker Capsule (`crate-4858`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Rio 2022 Contenders Sticker Capsule (`crate-4859`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Rio 2022 Legends Sticker Capsule (`crate-4857`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Riptide Surf Shop Sticker Collection (`crate-4779`) | `sticker_capsule` | false | — | 72 | 0 | 10000 |
| Shanghai 2024 Challengers Sticker Capsule (`crate-4965`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Shanghai 2024 Contenders Sticker Capsule (`crate-4966`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Shanghai 2024 Legends Sticker Capsule (`crate-4964`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Shattered Web Sticker Collection (`crate-4600`) | `sticker_capsule` | false | — | 9 | 0 | 10000 |
| Skill Groups Capsule (`crate-4547`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Slid3 Capsule (`crate-4184`) | `sticker_capsule` | false | — | 15 | 0 | 10000 |
| Sticker Capsule (`crate-4007`) | `sticker_capsule` | true | CS:GO Capsule Key | 15 | 0 | 10000 |
| Sticker Capsule 2 (`crate-4012`) | `sticker_capsule` | true | CS:GO Capsule Key | 16 | 0 | 10000 |
| Stockholm 2021 Challengers Sticker Capsule (`crate-4804`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Stockholm 2021 Contenders Sticker Capsule (`crate-4805`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Stockholm 2021 Legends Sticker Capsule (`crate-4803`) | `sticker_capsule` | false | — | 36 | 0 | 10000 |
| Sugarface Capsule (`crate-4282`) | `sticker_capsule` | false | — | 14 | 0 | 10000 |
| Team Roles Capsule (`crate-4185`) | `sticker_capsule` | false | — | 11 | 0 | 10000 |
| The Boardroom Sticker Capsule (`crate-4784`) | `sticker_capsule` | false | — | 22 | 0 | 10000 |
| Warhammer 40,000 Adeptus Astartes Sticker Capsule (`crate-7013`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Warhammer 40,000 Imperium Sticker Capsule (`crate-7015`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Warhammer 40,000 Sticker Capsule (`crate-4616`) | `sticker_capsule` | false | — | 17 | 0 | 10000 |
| Warhammer 40,000 Traitor Astartes Sticker Capsule (`crate-7011`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Warhammer 40,000 Xenos Sticker Capsule (`crate-7017`) | `sticker_capsule` | false | — | 18 | 0 | 10000 |
| Antwerp 2022 Challengers Autograph Capsule (`crate-4843`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Antwerp 2022 Champions Autograph Capsule (`crate-4845`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Antwerp 2022 Contenders Autograph Capsule (`crate-4844`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Antwerp 2022 Legends Autograph Capsule (`crate-4842`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Austin 2025 Challengers Autograph Capsule (`crate-5132`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Austin 2025 Champions Autograph Capsule (`crate-5134`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Austin 2025 Contenders Autograph Capsule (`crate-5133`) | `autograph_capsule` | false | — | 320 | 0 | 10000 |
| Austin 2025 Legends Autograph Capsule (`crate-5131`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Autograph Capsule | Astralis | Atlanta 2017 (`crate-4327`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Astralis | Cologne 2016 (`crate-4270`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Astralis | MLG Columbus 2016 (`crate-4221`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Challengers (Foil) | Atlanta 2017 (`crate-4325`) | `autograph_capsule` | false | — | 40 | 0 | 10000 |
| Autograph Capsule | Challengers (Foil) | Cluj-Napoca 2015 (`crate-4158`) | `autograph_capsule` | false | — | 40 | 0 | 10000 |
| Autograph Capsule | Challengers (Foil) | Cologne 2016 (`crate-4256`) | `autograph_capsule` | false | — | 40 | 0 | 10000 |
| Autograph Capsule | Challengers (Foil) | MLG Columbus 2016 (`crate-4207`) | `autograph_capsule` | false | — | 40 | 0 | 10000 |
| Autograph Capsule | Cloud9 G2A | Cologne 2015 (`crate-4130`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Cloud9 | Cluj-Napoca 2015 (`crate-4169`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Cloud9 | MLG Columbus 2016 (`crate-4218`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Counter Logic Gaming | Cluj-Napoca 2015 (`crate-4162`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Counter Logic Gaming | Cologne 2015 (`crate-4129`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Counter Logic Gaming | Cologne 2016 (`crate-4260`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Counter Logic Gaming | MLG Columbus 2016 (`crate-4211`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | FaZe Clan | Atlanta 2017 (`crate-4329`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | FaZe Clan | Cologne 2016 (`crate-4269`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | FaZe Clan | MLG Columbus 2016 (`crate-4220`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Flipsid3 Tactics | Atlanta 2017 (`crate-4330`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Flipsid3 Tactics | Cluj-Napoca 2015 (`crate-4164`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Flipsid3 Tactics | Cologne 2015 (`crate-4128`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Flipsid3 Tactics | Cologne 2016 (`crate-4262`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Flipsid3 Tactics | MLG Columbus 2016 (`crate-4213`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Fnatic | Atlanta 2017 (`crate-4331`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Fnatic | Cluj-Napoca 2015 (`crate-4174`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Fnatic | Cologne 2015 (`crate-4115`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Fnatic | Cologne 2016 (`crate-4272`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Fnatic | MLG Columbus 2016 (`crate-4223`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | G2 Esports | Atlanta 2017 (`crate-4332`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | G2 Esports | Cluj-Napoca 2015 (`crate-4170`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | G2 Esports | Cologne 2016 (`crate-4268`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | G2 Esports | MLG Columbus 2016 (`crate-4219`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | GODSENT | Atlanta 2017 (`crate-4334`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Gambit Gaming | Atlanta 2017 (`crate-4333`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Gambit Gaming | Cologne 2016 (`crate-4261`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Gambit Gaming | MLG Columbus 2016 (`crate-4212`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Group A (Foil) | Cologne 2015 (`crate-4111`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Autograph Capsule | Group B (Foil) | Cologne 2015 (`crate-4112`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Autograph Capsule | Group C (Foil) | Cologne 2015 (`crate-4113`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Autograph Capsule | Group D (Foil) | Cologne 2015 (`crate-4114`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Autograph Capsule | HellRaisers | Atlanta 2017 (`crate-4335`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Legends (Foil) | Atlanta 2017 (`crate-4326`) | `autograph_capsule` | false | — | 40 | 0 | 10000 |
| Autograph Capsule | Legends (Foil) | Cluj-Napoca 2015 (`crate-4159`) | `autograph_capsule` | false | — | 40 | 0 | 10000 |
| Autograph Capsule | Legends (Foil) | Cologne 2016 (`crate-4257`) | `autograph_capsule` | false | — | 40 | 0 | 10000 |
| Autograph Capsule | Legends (Foil) | MLG Columbus 2016 (`crate-4208`) | `autograph_capsule` | false | — | 40 | 0 | 10000 |
| Autograph Capsule | Luminosity Gaming | Cluj-Napoca 2015 (`crate-4175`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Luminosity Gaming | Cologne 2015 (`crate-4116`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Luminosity Gaming | MLG Columbus 2016 (`crate-4224`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Natus Vincere | Atlanta 2017 (`crate-4337`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Natus Vincere | Cluj-Napoca 2015 (`crate-4167`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Natus Vincere | Cologne 2015 (`crate-4117`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Natus Vincere | Cologne 2016 (`crate-4265`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Natus Vincere | MLG Columbus 2016 (`crate-4216`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Ninjas in Pyjamas | Cluj-Napoca 2015 (`crate-4160`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Ninjas in Pyjamas | Cologne 2015 (`crate-4118`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Ninjas in Pyjamas | Cologne 2016 (`crate-4258`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Ninjas in Pyjamas | MLG Columbus 2016 (`crate-4209`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | North | Atlanta 2017 (`crate-4338`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | OpTic Gaming | Atlanta 2017 (`crate-4339`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | OpTic Gaming | Cologne 2016 (`crate-4259`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Renegades | Cologne 2015 (`crate-4124`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | SK Gaming | Atlanta 2017 (`crate-4340`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | SK Gaming | Cologne 2016 (`crate-4267`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Splyce | MLG Columbus 2016 (`crate-4210`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team Dignitas | Cluj-Napoca 2015 (`crate-4161`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team Dignitas | Cologne 2016 (`crate-4273`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team EnVyUs | Atlanta 2017 (`crate-4328`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team EnVyUs | Cluj-Napoca 2015 (`crate-4173`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team EnVyUs | Cologne 2015 (`crate-4119`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team EnVyUs | Cologne 2016 (`crate-4271`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team EnVyUs | MLG Columbus 2016 (`crate-4222`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team Immunity | Cologne 2015 (`crate-4125`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team Kinguin | Cologne 2015 (`crate-4127`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team Liquid | Atlanta 2017 (`crate-4341`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team Liquid | Cluj-Napoca 2015 (`crate-4165`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team Liquid | Cologne 2016 (`crate-4263`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team Liquid | MLG Columbus 2016 (`crate-4214`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team SoloMid | Cluj-Napoca 2015 (`crate-4172`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team SoloMid | Cologne 2015 (`crate-4121`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Team eBettle | Cologne 2015 (`crate-4126`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Titan | Cluj-Napoca 2015 (`crate-4171`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Titan | Cologne 2015 (`crate-4120`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Vexed Gaming | Cluj-Napoca 2015 (`crate-4163`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Virtus.Pro | Atlanta 2017 (`crate-4342`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Virtus.Pro | Cluj-Napoca 2015 (`crate-4168`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Virtus.Pro | Cologne 2015 (`crate-4122`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Virtus.Pro | Cologne 2016 (`crate-4266`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | Virtus.Pro | MLG Columbus 2016 (`crate-4217`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | mousesports | Atlanta 2017 (`crate-4336`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | mousesports | Cluj-Napoca 2015 (`crate-4166`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | mousesports | Cologne 2015 (`crate-4123`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | mousesports | Cologne 2016 (`crate-4264`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Autograph Capsule | mousesports | MLG Columbus 2016 (`crate-4215`) | `autograph_capsule` | false | — | 5 | 0 | 10000 |
| Berlin 2019 Legends Autograph Capsule (`crate-4657`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| Berlin 2019 Minor Challengers Autograph Capsule (`crate-4659`) | `autograph_capsule` | false | — | 165 | 0 | 10000 |
| Berlin 2019 Returning Challengers Autograph Capsule (`crate-4658`) | `autograph_capsule` | false | — | 75 | 0 | 10000 |
| Boston 2018 Attending Legends Autograph Capsule (`crate-4479`) | `autograph_capsule` | false | — | 105 | 0 | 10000 |
| Boston 2018 Legends Autograph Capsule (`crate-4459`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| Boston 2018 Minor Challengers Autograph Capsule (`crate-4461`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| Boston 2018 Minor Challengers with Flash Gaming Autograph Capsule (`crate-4475`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| Boston 2018 Returning Challengers Autograph Capsule (`crate-4460`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| Budapest 2025 Challengers Autograph Capsule (`crate-5231`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Budapest 2025 Champions Autograph Capsule (`crate-5233`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Budapest 2025 Contenders Autograph Capsule (`crate-5232`) | `autograph_capsule` | false | — | 320 | 0 | 10000 |
| Budapest 2025 Legends Autograph Capsule (`crate-5230`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Copenhagen 2024 Challengers Autograph Capsule (`crate-4938`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Copenhagen 2024 Champions Autograph Capsule (`crate-4940`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Copenhagen 2024 Contenders Autograph Capsule (`crate-4939`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Copenhagen 2024 Legends Autograph Capsule (`crate-4937`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Katowice 2019 Legends Autograph Capsule (`crate-4587`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| Katowice 2019 Minor Challengers Autograph Capsule (`crate-4589`) | `autograph_capsule` | false | — | 150 | 0 | 10000 |
| Katowice 2019 Returning Challengers Autograph Capsule (`crate-4588`) | `autograph_capsule` | false | — | 90 | 0 | 10000 |
| Krakow 2017 Challengers Autograph Capsule (`crate-4393`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| Krakow 2017 Legends Autograph Capsule (`crate-4394`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| London 2018 Legends Autograph Capsule (`crate-4536`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| London 2018 Minor Challengers Autograph Capsule (`crate-4538`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| London 2018 Returning Challengers Autograph Capsule (`crate-4537`) | `autograph_capsule` | false | — | 120 | 0 | 10000 |
| Paris 2023 Challengers Autograph Capsule (`crate-4901`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Paris 2023 Champions Autograph Capsule (`crate-4903`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Paris 2023 Contenders Autograph Capsule (`crate-4902`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Paris 2023 Legends Autograph Capsule (`crate-4900`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Rio 2022 Challengers Autograph Capsule (`crate-4868`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Rio 2022 Champions Autograph Capsule (`crate-4870`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Rio 2022 Contenders Autograph Capsule (`crate-4869`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Rio 2022 Legends Autograph Capsule (`crate-4867`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Shanghai 2024 Challengers Autograph Capsule (`crate-4979`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Shanghai 2024 Champions Autograph Capsule (`crate-4981`) | `autograph_capsule` | false | — | 20 | 0 | 10000 |
| Shanghai 2024 Contenders Autograph Capsule (`crate-4980`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Shanghai 2024 Legends Autograph Capsule (`crate-4978`) | `autograph_capsule` | false | — | 160 | 0 | 10000 |
| Stockholm 2021 Champions Autograph Capsule (`crate-4816`) | `autograph_capsule` | false | — | 15 | 0 | 10000 |
| Stockholm 2021 Finalists Autograph Capsule (`crate-4817`) | `autograph_capsule` | false | — | 105 | 0 | 10000 |
| Antwerp 2022 Ancient Souvenir Package (`crate-4839`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Antwerp 2022 Dust II Souvenir Package (`crate-4837`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Antwerp 2022 Inferno Souvenir Package (`crate-4835`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Antwerp 2022 Mirage Souvenir Package (`crate-4836`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Antwerp 2022 Nuke Souvenir Package (`crate-4840`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Antwerp 2022 Overpass Souvenir Package (`crate-4838`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Antwerp 2022 Vertigo Souvenir Package (`crate-4841`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Atlanta 2017 Cache Souvenir Package (`crate-4348`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| Atlanta 2017 Cobblestone Souvenir Package (`crate-4346`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Atlanta 2017 Dust II Souvenir Package (`crate-4344`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| Atlanta 2017 Mirage Souvenir Package (`crate-4345`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Atlanta 2017 Nuke Souvenir Package (`crate-4350`) | `souvenir_package` | false | — | 9 | 0 | 10000 |
| Atlanta 2017 Overpass Souvenir Package (`crate-4347`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Atlanta 2017 Train Souvenir Package (`crate-4349`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Austin 2025 Ancient Souvenir Package (`crate-5124`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Austin 2025 Anubis Souvenir Package (`crate-5122`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Austin 2025 Dust II Souvenir Package (`crate-5123`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Austin 2025 Inferno Souvenir Package (`crate-5120`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Austin 2025 Mirage Souvenir Package (`crate-5121`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Austin 2025 Nuke Souvenir Package (`crate-5125`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Austin 2025 Train Souvenir Package (`crate-5126`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| Berlin 2019 Dust II Souvenir Package (`crate-4662`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| Berlin 2019 Inferno Souvenir Package (`crate-4660`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Berlin 2019 Mirage Souvenir Package (`crate-4661`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Berlin 2019 Nuke Souvenir Package (`crate-4665`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Berlin 2019 Overpass Souvenir Package (`crate-4663`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Berlin 2019 Train Souvenir Package (`crate-4664`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Berlin 2019 Vertigo Souvenir Package (`crate-4666`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| Boston 2018 Cache Souvenir Package (`crate-4467`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| Boston 2018 Cobblestone Souvenir Package (`crate-4465`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Boston 2018 Inferno Souvenir Package (`crate-4463`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| Boston 2018 Mirage Souvenir Package (`crate-4464`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Boston 2018 Nuke Souvenir Package (`crate-4469`) | `souvenir_package` | false | — | 9 | 0 | 10000 |
| Boston 2018 Overpass Souvenir Package (`crate-4466`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Boston 2018 Train Souvenir Package (`crate-4468`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Budapest 2025 Ancient Souvenir Package (`crate-5223`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Budapest 2025 Dust II Souvenir Package (`crate-5222`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Budapest 2025 Inferno Souvenir Package (`crate-5219`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Budapest 2025 Mirage Souvenir Package (`crate-5220`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Budapest 2025 Nuke Souvenir Package (`crate-5224`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Budapest 2025 Overpass Souvenir Package (`crate-5221`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| Budapest 2025 Train Souvenir Package (`crate-5225`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| Cologne 2016 Cache Souvenir Package (`crate-4278`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| Cologne 2016 Cobblestone Souvenir Package (`crate-4276`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Cologne 2016 Dust II Souvenir Package (`crate-4274`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| Cologne 2016 Mirage Souvenir Package (`crate-4275`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Cologne 2016 Nuke Souvenir Package (`crate-4280`) | `souvenir_package` | false | — | 9 | 0 | 10000 |
| Cologne 2016 Overpass Souvenir Package (`crate-4277`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Cologne 2016 Train Souvenir Package (`crate-4279`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Copenhagen 2024 Ancient Souvenir Package (`crate-4930`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Copenhagen 2024 Anubis Souvenir Package (`crate-4928`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Copenhagen 2024 Inferno Souvenir Package (`crate-4926`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Copenhagen 2024 Mirage Souvenir Package (`crate-4927`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Copenhagen 2024 Nuke Souvenir Package (`crate-4931`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Copenhagen 2024 Overpass Souvenir Package (`crate-4929`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Copenhagen 2024 Vertigo Souvenir Package (`crate-4932`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| DreamHack 2013 Souvenir Package (`crate-4006`) | `souvenir_package` | false | — | 92 | 0 | 10000 |
| DreamHack 2014 Cache Souvenir Package (`crate-4035`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| DreamHack 2014 Cobblestone Souvenir Package (`crate-4036`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| DreamHack 2014 Dust II Souvenir Package (`crate-4031`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| DreamHack 2014 Inferno Souvenir Package (`crate-4032`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| DreamHack 2014 Mirage Souvenir Package (`crate-4033`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| DreamHack 2014 Nuke Souvenir Package (`crate-4034`) | `souvenir_package` | false | — | 9 | 0 | 10000 |
| DreamHack 2014 Overpass Souvenir Package (`crate-4037`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Cache Souvenir Package (`crate-4181`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Cobblestone Souvenir Package (`crate-4179`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Dust II Souvenir Package (`crate-4176`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Inferno Souvenir Package (`crate-4178`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Mirage Souvenir Package (`crate-4177`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Overpass Souvenir Package (`crate-4180`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| DreamHack Cluj-Napoca 2015 Train Souvenir Package (`crate-4182`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| EMS One 2014 Souvenir Package (`crate-4013`) | `souvenir_package` | false | — | 91 | 0 | 10000 |
| ESL One Cologne 2014 Cache Souvenir Package (`crate-4026`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| ESL One Cologne 2014 Cobblestone Souvenir Package (`crate-4027`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Cologne 2014 Dust II Souvenir Package (`crate-4022`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| ESL One Cologne 2014 Inferno Souvenir Package (`crate-4023`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| ESL One Cologne 2014 Mirage Souvenir Package (`crate-4024`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Cologne 2014 Nuke Souvenir Package (`crate-4025`) | `souvenir_package` | false | — | 9 | 0 | 10000 |
| ESL One Cologne 2014 Overpass Souvenir Package (`crate-4028`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Cologne 2015 Cache Souvenir Package (`crate-4136`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| ESL One Cologne 2015 Cobblestone Souvenir Package (`crate-4134`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Cologne 2015 Dust II Souvenir Package (`crate-4131`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| ESL One Cologne 2015 Inferno Souvenir Package (`crate-4133`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| ESL One Cologne 2015 Mirage Souvenir Package (`crate-4132`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Cologne 2015 Overpass Souvenir Package (`crate-4135`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Cologne 2015 Train Souvenir Package (`crate-4137`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Katowice 2015 Cache Souvenir Package (`crate-4083`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| ESL One Katowice 2015 Cobblestone Souvenir Package (`crate-4084`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Katowice 2015 Dust II Souvenir Package (`crate-4079`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| ESL One Katowice 2015 Inferno Souvenir Package (`crate-4080`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| ESL One Katowice 2015 Mirage Souvenir Package (`crate-4081`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| ESL One Katowice 2015 Nuke Souvenir Package (`crate-4082`) | `souvenir_package` | false | — | 9 | 0 | 10000 |
| ESL One Katowice 2015 Overpass Souvenir Package (`crate-4085`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Katowice 2019 Cache Souvenir Package (`crate-4594`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| Katowice 2019 Dust II Souvenir Package (`crate-4592`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| Katowice 2019 Inferno Souvenir Package (`crate-4590`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Katowice 2019 Mirage Souvenir Package (`crate-4591`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Katowice 2019 Nuke Souvenir Package (`crate-4596`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Katowice 2019 Overpass Souvenir Package (`crate-4593`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Katowice 2019 Train Souvenir Package (`crate-4595`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Krakow 2017 Cache Souvenir Package (`crate-4400`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| Krakow 2017 Cobblestone Souvenir Package (`crate-4398`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Krakow 2017 Inferno Souvenir Package (`crate-4396`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| Krakow 2017 Mirage Souvenir Package (`crate-4397`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Krakow 2017 Nuke Souvenir Package (`crate-4402`) | `souvenir_package` | false | — | 9 | 0 | 10000 |
| Krakow 2017 Overpass Souvenir Package (`crate-4399`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Krakow 2017 Train Souvenir Package (`crate-4401`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| London 2018 Cache Souvenir Package (`crate-4544`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| London 2018 Dust II Souvenir Package (`crate-4542`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| London 2018 Inferno Souvenir Package (`crate-4540`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| London 2018 Mirage Souvenir Package (`crate-4541`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| London 2018 Nuke Souvenir Package (`crate-4546`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| London 2018 Overpass Souvenir Package (`crate-4543`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| London 2018 Train Souvenir Package (`crate-4545`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| MLG Columbus 2016 Cache Souvenir Package (`crate-4230`) | `souvenir_package` | false | — | 13 | 0 | 10000 |
| MLG Columbus 2016 Cobblestone Souvenir Package (`crate-4228`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| MLG Columbus 2016 Dust II Souvenir Package (`crate-4225`) | `souvenir_package` | false | — | 16 | 0 | 10000 |
| MLG Columbus 2016 Inferno Souvenir Package (`crate-4227`) | `souvenir_package` | false | — | 6 | 0 | 10000 |
| MLG Columbus 2016 Mirage Souvenir Package (`crate-4226`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| MLG Columbus 2016 Nuke Souvenir Package (`crate-4232`) | `souvenir_package` | false | — | 9 | 0 | 10000 |
| MLG Columbus 2016 Overpass Souvenir Package (`crate-4229`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| MLG Columbus 2016 Train Souvenir Package (`crate-4231`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Paris 2023 Ancient Souvenir Package (`crate-4897`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Paris 2023 Anubis Souvenir Package (`crate-4895`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Paris 2023 Inferno Souvenir Package (`crate-4893`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Paris 2023 Mirage Souvenir Package (`crate-4894`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Paris 2023 Nuke Souvenir Package (`crate-4898`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Paris 2023 Overpass Souvenir Package (`crate-4896`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Paris 2023 Vertigo Souvenir Package (`crate-4899`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Rio 2022 Ancient Souvenir Package (`crate-4864`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Rio 2022 Dust II Souvenir Package (`crate-4862`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Rio 2022 Inferno Souvenir Package (`crate-4860`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Rio 2022 Mirage Souvenir Package (`crate-4861`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Rio 2022 Nuke Souvenir Package (`crate-4865`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Rio 2022 Overpass Souvenir Package (`crate-4863`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Rio 2022 Vertigo Souvenir Package (`crate-4866`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Shanghai 2024 Ancient Souvenir Package (`crate-4971`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Shanghai 2024 Anubis Souvenir Package (`crate-4969`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Shanghai 2024 Dust II Souvenir Package (`crate-4970`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Shanghai 2024 Inferno Souvenir Package (`crate-4967`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Shanghai 2024 Mirage Souvenir Package (`crate-4968`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Shanghai 2024 Nuke Souvenir Package (`crate-4972`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Shanghai 2024 Vertigo Souvenir Package (`crate-4973`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Stockholm 2021 Ancient Souvenir Package (`crate-4813`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Stockholm 2021 Dust II Souvenir Package (`crate-4811`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Stockholm 2021 Inferno Souvenir Package (`crate-4809`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Stockholm 2021 Mirage Souvenir Package (`crate-4810`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Stockholm 2021 Nuke Souvenir Package (`crate-4814`) | `souvenir_package` | false | — | 18 | 0 | 10000 |
| Stockholm 2021 Overpass Souvenir Package (`crate-4812`) | `souvenir_package` | false | — | 15 | 0 | 10000 |
| Stockholm 2021 Vertigo Souvenir Package (`crate-4815`) | `souvenir_package` | false | — | 19 | 0 | 10000 |
| Austin 2025 Ancient Souvenir Highlight Package (`crate-5124_highlight`) | `souvenir_highlight` | false | — | 19 | 0 | 10000 |
| Austin 2025 Anubis Souvenir Highlight Package (`crate-5122_highlight`) | `souvenir_highlight` | false | — | 19 | 0 | 10000 |
| Austin 2025 Dust II Souvenir Highlight Package (`crate-5123_highlight`) | `souvenir_highlight` | false | — | 19 | 0 | 10000 |
| Austin 2025 Inferno Souvenir Highlight Package (`crate-5120_highlight`) | `souvenir_highlight` | false | — | 18 | 0 | 10000 |
| Austin 2025 Mirage Souvenir Highlight Package (`crate-5121_highlight`) | `souvenir_highlight` | false | — | 19 | 0 | 10000 |
| Austin 2025 Nuke Souvenir Highlight Package (`crate-5125_highlight`) | `souvenir_highlight` | false | — | 18 | 0 | 10000 |
| Austin 2025 Train Souvenir Highlight Package (`crate-5126_highlight`) | `souvenir_highlight` | false | — | 16 | 0 | 10000 |
| Budapest 2025 Ancient Souvenir Highlight Package (`crate-5223_highlight`) | `souvenir_highlight` | false | — | 19 | 0 | 10000 |
| Budapest 2025 Dust II Souvenir Highlight Package (`crate-5222_highlight`) | `souvenir_highlight` | false | — | 19 | 0 | 10000 |
| Budapest 2025 Inferno Souvenir Highlight Package (`crate-5219_highlight`) | `souvenir_highlight` | false | — | 18 | 0 | 10000 |
| Budapest 2025 Mirage Souvenir Highlight Package (`crate-5220_highlight`) | `souvenir_highlight` | false | — | 19 | 0 | 10000 |
| Budapest 2025 Nuke Souvenir Highlight Package (`crate-5224_highlight`) | `souvenir_highlight` | false | — | 18 | 0 | 10000 |
| Budapest 2025 Overpass Souvenir Highlight Package (`crate-5221_highlight`) | `souvenir_highlight` | false | — | 16 | 0 | 10000 |
| Budapest 2025 Train Souvenir Highlight Package (`crate-5225_highlight`) | `souvenir_highlight` | false | — | 16 | 0 | 10000 |
| Collectible Pins Capsule Series 1 (`crate-4235`) | `pins_capsule` | false | — | 11 | 0 | 10000 |
| Collectible Pins Capsule Series 2 (`crate-4284`) | `pins_capsule` | false | — | 11 | 0 | 10000 |
| Collectible Pins Capsule Series 3 (`crate-4481`) | `pins_capsule` | false | — | 11 | 0 | 10000 |
| Half-Life: Alyx Collectible Pins Capsule (`crate-4693`) | `pins_capsule` | false | — | 12 | 0 | 10000 |
| CS:GO Patch Pack (`crate-4610`) | `patch_capsule` | false | — | 21 | 0 | 10000 |
| Half-Life: Alyx Patch Pack (`crate-4615`) | `patch_capsule` | false | — | 11 | 0 | 10000 |
| Metal Skill Group Patch Collection (`crate-4614`) | `patch_capsule` | false | — | 17 | 0 | 10000 |
| Operation Riptide Patch Collection (`crate-4795`) | `patch_capsule` | false | — | 13 | 0 | 10000 |
| Stockholm 2021 Challengers Patch Pack (`crate-4807`) | `patch_capsule` | false | — | 18 | 0 | 10000 |
| Stockholm 2021 Contenders Patch Pack (`crate-4808`) | `patch_capsule` | false | — | 18 | 0 | 10000 |
| Stockholm 2021 Legends Patch Pack (`crate-4806`) | `patch_capsule` | false | — | 18 | 0 | 10000 |
| Deluge Music Kit Box (`crate-7019`) | `music_kit_box` | false | — | 10 | 0 | 10000 |
| Initiators Music Kit Box (`crate-4848`) | `music_kit_box` | false | — | 6 | 0 | 10000 |
| Masterminds 2 Music Kit Box (`crate-4946`) | `music_kit_box` | false | — | 8 | 0 | 10000 |
| Masterminds Music Kit Box (`crate-4696`) | `music_kit_box` | false | — | 7 | 0 | 10000 |
| NIGHTMODE Music Kit Box (`crate-4914`) | `music_kit_box` | false | — | 6 | 0 | 10000 |
| StatTrak™ Deluge Music Kit Box (`crate-7021`) | `music_kit_box` | false | — | 10 | 0 | 10000 |
| StatTrak™ Initiators Music Kit Box (`crate-4849`) | `music_kit_box` | false | — | 6 | 0 | 10000 |
| StatTrak™ Masterminds 2 Music Kit Box (`crate-4947`) | `music_kit_box` | false | — | 8 | 0 | 10000 |
| StatTrak™ Masterminds Music Kit Box (`crate-4697`) | `music_kit_box` | false | — | 7 | 0 | 10000 |
| StatTrak™ NIGHTMODE Music Kit Box (`crate-4915`) | `music_kit_box` | false | — | 6 | 0 | 10000 |
| StatTrak™ Radicals Box (`crate-4287`) | `music_kit_box` | false | — | 7 | 0 | 10000 |
| StatTrak™ Tacticians Music Kit Box (`crate-4755`) | `music_kit_box` | false | — | 6 | 0 | 10000 |
| Tacticians Music Kit Box (`crate-4754`) | `music_kit_box` | false | — | 6 | 0 | 10000 |
| CS:GO Graffiti Box (`crate-4285`) | `graffiti_box` | false | — | 18 | 0 | 10000 |
| Community Graffiti Box 1 (`crate-4234`) | `graffiti_box` | false | — | 18 | 0 | 10000 |
| Perfect World Graffiti Box (`crate-4286`) | `graffiti_box` | false | — | 18 | 0 | 10000 |
| Anubis Collection Package (`crate-4882`) | `source_pack` | false | — | 19 | 0 | 10000 |
| Rio 2022 Storage Unit with Glitter Stickers (`crate-4872`) | `source_pack` | false | — | 145 | 0 | 10000 |
| Rio 2022 Storage Unit with Paper Stickers (`crate-4871`) | `source_pack` | false | — | 145 | 0 | 10000 |
| Sealed Dead Hand Terminal (`crate-5181`) | `source_pack` | false | — | 39 | 0 | 10000 |
| Sealed Genesis Terminal (`crate-5176`) | `source_pack` | false | — | 17 | 0 | 10000 |
| X-Ray P250 Package (`crate-4668`) | `source_pack` | false | — | 1 | 0 | 10000 |

### Limited/unmapped containers (balance policy)

Ten `cases_capsules` containers have no `PriceBook` row (9 with
`market_hash_name: null` plus `Austin 2025 Ancient Souvenir Highlight Package`):
the Broken Fang, Operation Riptide, Recoil, Riptide Surf Shop and Shattered Web
sticker collections; `Rio 2022 Storage Unit with Glitter Stickers` and
`Rio 2022 Storage Unit with Paper Stickers`; `Metal Skill Group Patch
Collection` and `Operation Riptide Patch Collection`; and
`Austin 2025 Ancient Souvenir Highlight Package` (SKUs `crate-4600_stack`,
`crate-4614_stack`, `crate-4719_stack`, `crate-4729_stack`,
`crate-4779_stack`, `crate-4783_stack`, `crate-4795_stack`,
`crate-4871_stack`, `crate-4872_stack`, `crate-5124_highlight_stack`).
They remain in the catalog and are tradable/listed/openable, but the engine
classifies them deterministically as finite limited containers: Vault stock
`1`, target `2`, soft `2`, hard `4`, with no restock, boom/capsule-flood/event
supply, campaign top-up or promo/clearance selection. The engine keeps the
canonical list in `engine::vault::supply::LIMITED_CONTAINER_SKUS`; adding a
new limited container to the catalog requires updating that list.

### Container EV repricing (balance)

To enforce the container opening EV house-edge ceiling
(`crafting.containers.ev_house_edge_bps` 1000), committed container seed
prices (`seed_price_cents`) were updated for 40 container SKUs in
`data/catalog.json` (29 fallback-only + 11 live-mapped fallbacks) and 122
live-mapped container `median_price_cents` (plus `max_price_cents` where
needed for ordering) entries were raised synthetically in
`data/pricebook.json`. The heuristic table below still describes initial
catalog generation defaults; those committed containers intentionally carry
the repriced seeds/references documented in `docs/PRICEBOOK.md`.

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
references and minimum counts per category plus total 350+ (full source); collection
membership refs/duplicates and bidirectional `Collection.contains_base_ids` /
`BaseItem.collections` consistency; SKU-to-base/category/rarity
references; positive integer seed prices; SKU kind/stackable consistency; wear/edition/
float ranges and per-base availability; optional phase values; image files exist and match
extension magic (or placeholder SVG); container/key SKU references; drop-table
probabilities sum to exactly 10000 bps, are positive, group-uniform within 1 bps, and
obey kind/edition/StatTrak rules; at least one keyless container and one key-required case.
Negative tests mutate a valid catalog to prove each corruption fails
(`crates/importer/tests/catalog_validation.rs`). CI runs the validator as a dedicated step;
`cargo test --workspace --exclude server` (part of `make test`) also validates the committed catalog.

Minimum per-category counts enforced: `knives` ≥ 10, `gloves` ≥ 6, `rifles` ≥ 20, `pistols` ≥ 12, `smgs` ≥ 10, `heavy` ≥ 8, `stickers` ≥ 15, `cases_capsules` ≥ 8, `keys` ≥ 5, `collectibles` ≥ 5, `charms` ≥ 12, `agents` ≥ 10, `music_kits` ≥ 10, `pins` ≥ 12, `patches` ≥ 10, `graffiti` ≥ 10.

## Offline audit and drift report

```sh
cargo run -p importer -- audit-catalog --data-dir data
cargo run -p importer -- audit-catalog --data-dir data --json
```

`audit-catalog` is an offline, read-only audit of `data/catalog.json` (no images,
pricebook, database or network access). It emits deterministic per-category counts,
container availability and odds coverage, the documented excluded base ids, the
non-tradable policy summary, explicit missing-name/image/odds counters and the sorted
catalog quality lint issues. `--json` prints stable pretty JSON suitable for CI diffs;
any issue (missing names/images/odds, unobtainable container, undocumented non-tradable
category, excluded id present) exits nonzero.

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

