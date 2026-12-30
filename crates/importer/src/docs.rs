//! Generates `docs/CATALOG.md` from the built catalog and validation summary.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result};

use crate::model::{
    BPS_DENOMINATOR, Catalog, Container, is_collectible_classification, is_key_classification,
};
use crate::selection::CATEGORIES;
use crate::validate::{MAX_BASE_ITEMS, MIN_BASE_ITEMS, MIN_CATEGORY_COUNTS, ValidationSummary};

fn dir_stats(images_dir: &Path) -> (usize, u64) {
    let Ok(entries) = std::fs::read_dir(images_dir) else {
        return (0, 0);
    };
    let mut count = 0_usize;
    let mut bytes = 0_u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            count += 1;
            bytes += meta.len();
        }
    }
    (count, bytes)
}

fn file_bytes(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

fn container_drop_summary(container: &Container) -> (i64, usize, usize) {
    let sum: i64 = container
        .drop_table
        .iter()
        .map(|entry| entry.probability_bps)
        .sum();
    let rare = container
        .drop_table
        .iter()
        .filter(|e| e.is_rare_special)
        .count();
    (sum, container.drop_table.len(), rare)
}

fn push_header(
    out: &mut String,
    catalog: &Catalog,
    image_files: usize,
    image_bytes: u64,
    catalog_bytes: u64,
) {
    let _ = writeln!(
        out,
        "# VAULT730 Catalog (`data/catalog.json`)\n\n\
         > Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/BALANCE.md`](BALANCE.md) · [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md)\n\n\
         Real Counter-Strike 2 item names, rarities, images, container odds and deterministic seed prices\n\
         for the curated VAULT730 catalog (skins, stickers, cases, keys, collectibles, charms, agents,\n\
         music kits, pins, patches and sealed graffiti). Everything here is simulated game data for a\n\
         private, non-commercial fan project with no affiliation to Valve or CS.MONEY.\n"
    );
    let _ = writeln!(
        out,
        "## Snapshot and source\n\n\
         | Field | Value |\n| --- | --- |\n\
         | Catalog version | `{}` |\n| Schema version | `{}` |\n| Generated at (UTC) | `{}` |\n\
         | Source | [{}]({}) ({}) |\n| Data base URL | `{}` |\n| Source files | {} |\n\
         | Source snapshot SHA-256 | `{}` |\n| Committed `catalog.json` | {} bytes |\n\
         | Committed `data/images/` | {} files, {} bytes |\n\n\
         Attribution: {}\n",
        catalog.catalog_version,
        catalog.schema_version,
        catalog.generated_at,
        catalog.source.name,
        catalog.source.repository_url,
        catalog.source.license,
        catalog.source.data_base_url,
        catalog
            .source
            .files
            .iter()
            .map(|file| format!("`{file}`"))
            .collect::<Vec<_>>()
            .join(", "),
        catalog.source.snapshot_sha256,
        catalog_bytes,
        image_files,
        image_bytes,
        catalog.source.attribution
    );
}

fn describe_counts(map: &std::collections::BTreeMap<String, usize>) -> String {
    map.iter()
        .map(|(key, count)| format!("{key}: {count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn push_counts(out: &mut String, summary: &ValidationSummary) {
    let _ = writeln!(
        out,
        "## Counts\n\n\
         - Base items: **{}** (target {}–{})\n- SKUs: **{}** ({})\n\
         - Containers: **{}** ({})\n- Keyless containers: **{}**\n\
         - Key-required weapon cases: **{}**\n- Distinct image filenames referenced: **{}**\n\n\
         ### Base items by category\n\n\
         | Category id | Name | Count | Minimum |\n| --- | --- | ---: | ---: |",
        summary.base_items,
        MIN_BASE_ITEMS,
        MAX_BASE_ITEMS,
        summary.skus,
        describe_counts(&summary.sku_kinds),
        summary.containers,
        describe_counts(&summary.container_kinds),
        summary.keyless_containers,
        summary.key_required_cases,
        summary.images_referenced
    );
    for spec in CATEGORIES {
        let count = summary.category_counts.get(spec.id).copied().unwrap_or(0);
        let minimum = MIN_CATEGORY_COUNTS
            .iter()
            .find(|(id, _)| *id == spec.id)
            .map_or(0, |(_, min)| *min);
        let _ = writeln!(
            out,
            "| `{}` | {} | {count} | {minimum} |",
            spec.id, spec.name
        );
    }
    out.push('\n');
}

#[allow(clippy::uninlined_format_args)]
fn push_tradability_policy(out: &mut String, catalog: &Catalog) {
    let key_base_items = catalog
        .base_items
        .iter()
        .filter(|base| is_key_classification(&base.item_type, &base.category))
        .count();
    let collectible_base_items = catalog
        .base_items
        .iter()
        .filter(|base| is_collectible_classification(&base.item_type, &base.category))
        .count();
    let souvenir_only_base_items = catalog
        .base_items
        .iter()
        .filter(|base| base.souvenir_only)
        .count();
    let non_tradable_base_items = key_base_items
        .saturating_add(collectible_base_items)
        .saturating_add(souvenir_only_base_items);
    let pin_base_items = catalog
        .base_items
        .iter()
        .filter(|base| base.item_type == "pin" || base.category == "pins")
        .count();
    let _ = write!(
        out,
        r#"### Non-tradable classification (marketplace policy)

Single-source helper `domain::catalog::is_tradable_classification` (mirrored by
`CatalogIndex::base_is_tradable` / `sku_is_tradable`, `is_sku_retail_sellable`
and `is_sku_promo_eligible`) marks the following catalog items **non-tradable**:

- all keys (`item_type == "key"` or `category == "keys"`): {key_base_items} base items in the
  shipped catalog. Keys stay purchasable from VAULT730 at **normal price only**
  (no promos, no buyback, no trading) and remain allowed as Armory rewards and
  container-opening consumables.
- all collectibles (`item_type == "collectible"` or `category == "collectibles"`):
  {collectible_base_items} base items regardless of `kind` (coins, passes, stars,
  souvenir tokens, medals, trophies and null-kind badges). Hidden from Vault
  retail and excluded from every acquisition/minting source
  (Armory/quests/containers/events/bot seeds) and all trading venues.
- all souvenir-only stickers (`souvenir_only == true`): {souvenir_only_base_items} base items.
  Hidden from Vault retail, promos, intake, buyback, game pools and all trading
  venues.

{non_tradable_base_items} base items are non-tradable in total ({key_base_items} keys +
{collectible_base_items} collectibles + {souvenir_only_base_items} souvenir-only stickers).
Pins ({pin_base_items} base items, separate `pin` type and `pins` category), skins,
regular stickers, cases, capsules, charms, agents, music kits, patches and
graffiti remain tradable. Server read models apply these shared helpers (never
duplicated kind lists) so lists, facets, totals, search, suggestions, cached
rows and ETags stay consistent; legacy owned non-tradables remain in inventory
with `tradable: false` until a reset, and hydration cleanly cancels/refunds
legacy trading state referencing them (see `docs/API.md`).

"#,
        key_base_items = key_base_items,
        collectible_base_items = collectible_base_items,
        souvenir_only_base_items = souvenir_only_base_items,
        non_tradable_base_items = non_tradable_base_items,
        pin_base_items = pin_base_items,
    );
}

fn push_schema(out: &mut String, catalog: &Catalog) {
    let _ = writeln!(
        out,
        "## JSON schema (`schema_version = {}`)\n\n\
         Top-level fields: `schema_version` (integer), `catalog_version` (string), `generated_at`\n\
         (RFC 3339 UTC string), `game`, `currency` (`USD`), `price_unit` (`usd_cents`),\n\
         `probability_unit` (`bps`), `float_unit` (`micro`), `source`, `categories`, `rarities`,\n\
         `collections`, `base_items`, `skus`, `containers`.\n\n\
         Conventions:\n\n\
         - **Money:** `seed_price_cents` and all prices are positive integer USD cents (never floats).\n\
         - **Probabilities:** integer basis points (`bps`); each container drop table sums to\n  {BPS_DENOMINATOR}.\n\
         - **Floats:** integer micro-units; `1_000_000` = `1.0`. Range bounds come from the source.\n\
         - **Wear codes:** `fn` Factory New, `mw` Minimal Wear, `ft` Field-Tested, `ww` Well-Worn,\n  `bs` Battle-Scarred.\n\
         - **Editions:** `normal`, `stattrak`, `souvenir`.\n\
         - **SKU kinds:** `unique_skin_variant` (one instance per unit, bound to `wear`/`edition`)\n  or `stackable` (quantity-based stickers, containers, keys, collectibles, charms, agents,\n  music kits, pins, patches and sealed graffiti — none of these carry wear or float).\n\
         - **IDs:** base ids use the source id (`skin-…`, `sticker-…`, `crate-…`, `key-…`,\n  `collectible-…`, `keychain-…`, `agent-…`, `music_kit-…`, `patch-…`, `graffiti-…`);\n  SKU ids are `<base>_<wear>_<edition>` for skins and `<base>_stack` for stackables.\n  Container `id` equals its container base item id.\n\n\
         ### `source`\n\n\
         `name`, `repository_url`, `license`, `data_base_url`, `files` (array),\n\
         `snapshot_sha256` (SHA-256 of sorted source file names + bytes), `attribution`.\n\n\
         ### `categories` / `rarities` / `collections`\n\n\
         - Category: `id`, `name`, `slug`, `order` (1-based display order).\n\
         - Rarity: `id` (source rarity id), `name`, `color` (`#rrggbb`), `tier` (global sort axis:\n  0 Base Grade, 1 Consumer, 2 Industrial, 3 Mil-Spec/High Grade, 4 Restricted/Remarkable,\n  5 Classified/Exotic, 6 Covert/Extraordinary, 7 Contraband).\n\
         - Collection: `id`, `name`, `release_date` (nullable `YYYY-MM-DD`), and optional\n\
         `contains_base_ids` (sorted, deduplicated base item ids from source collection `contains`\n\
         items plus associated `crates`; omitted when empty).\n\n\
         ### `base_items[]`\n\n\
         `id`, `name`, `type` (`skin`, `sticker`, `container`, `key`, `collectible`, `charm`,\n\
         `agent`, `music_kit`, `pin`, `patch`, `graffiti`), `weapon` (skins only), `kind`\n\
         (container kind / collectible or stackable subtype / agent team, nullable), `category`,\n\
         `rarity`, `collection` (nullable primary collection id), optional `collections` (sorted,\n\
         deduplicated membership ids; omitted when empty), `image` (filename inside `data/images/`),\n\
         `description` (plain text, nullable, ≤360 chars), `min_float_micro`/`max_float_micro`\n\
         (skins only), `wear_available[]`, `editions_available[]`, `stackable`,\n\
         `provenance_class` (`none`, `rare`, `premium`), `provenance_eligible`,\n\
         optional `pattern` (source finish name), optional `phase` (source Doppler/Gamma\n\
         Doppler phase: `Ruby`, `Sapphire`, `Emerald`, `Black Pearl`, `Phase 1`–`Phase 4`) and optional\n\
         `souvenir_only` (boolean, `true` for no-crate tournament stickers that only exist\n\
         factory-applied on Souvenir package weapons; omitted when `false` and defaulted for older\n\
         catalogs/snapshots).\n\
         Optional metadata fields are omitted when absent and serde-defaulted for older snapshots.\n\n\
         ### `skus[]`\n\n\
         `id`, `base_id`, `kind`, `category`, `rarity`, `wear`/`wear_name` (unique variants),\n\
         `edition`, `min_float_micro`/`max_float_micro` (unique variants, source range),\n\
         `display_name` (full English variant name), `market_hash_name` (nullable),\n\
         `image`, `seed_price_cents`, `liquidity_tier` (`high`, `medium`, `low`), `tags[]`,\n\
         `stackable`, `provenance_class`, `provenance_eligible`, optional `phase` mirrored from\n\
         the base item (skins only).\n\n\
         ### `containers[]`\n\n\
         `id`, `base_id`, `sku`, `name`, `kind` (`case`, `sticker_capsule`, `souvenir_package`,\n\
         `pins_capsule`), `rarity`, `image`, `requires_key`, `key_base_id`, `key_sku`, `key_name`\n\
         (all null for keyless containers), `stat_trak_chance_bps` (1000 for weapon cases, 0\n\
         otherwise), `drop_table[]`.\n\n\
         Each `drop_table[]` row: `target_base_id`, `target_sku`, `target_kind`\n\
         (`unique_skin_variant` or `stackable`), `target_type` (`skin`, `sticker`, `collectible`,\n\
         `pin`),\n\
         `rarity`, `group` (rarity id, or `rare_special`), `probability_bps`, `is_rare_special`,\n\
         `stat_trak_chance_bps` (0 or 1000), `stat_trak_sku` (nullable matching StatTrak SKU at the\n\
         same wear).\n",
        catalog.schema_version
    );
}

fn push_containers(out: &mut String, catalog: &Catalog) {
    let _ = writeln!(
        out,
        "## Containers and drop odds\n\n\
         Weapon cases use the standard CS2 rarity ladder and a 26 bps rare-special band:\n\n\
         | Group | Probability |\n| --- | ---: |\n\
         | Mil-Spec (`rarity_rare_weapon`) | 79.92% (7992 bps) |\n\
         | Restricted (`rarity_mythical_weapon`) | 15.98% (1598 bps) |\n\
         | Classified (`rarity_legendary_weapon`) | 3.20% (320 bps) |\n\
         | Covert (`rarity_ancient_weapon`) | 0.64% (64 bps) |\n\
         | Rare special knife/glove (`rare_special`) | 0.26% (26 bps) |\n\n\
         Within each rarity group the curated eligible outcomes split the group evenly using\n\
         deterministic largest-remainder allocation (probabilities differ by at most 1 bps).\n\
         Each case row carries a 10% (1000 bps) StatTrak upgrade chance to `stat_trak_sku` where\n\
         the source has a StatTrak variant at that wear (gloves have no StatTrak). Case targets\n\
         are canonical normal variants (preferred wear order ft, mw, fn, ww, bs).\n\n\
         Sticker capsules, the collectible pins capsule and souvenir packages normalize their\n\
         present rarity groups to 10000 bps (tier weights 8000 / 1600 / 320 / 64 / 16) and split\n\
         each group uniformly across curated outcomes. Souvenir packages target Souvenir-edition\n\
         skin variants and have no StatTrak chance; capsules/pins target stackable SKUs.\n\n\
         Key requirements come from `keys.json` reverse mappings (`crates[].id`):\n\n\
         | Container | Kind | Requires key | Key | Rows | Rare rows | Sum bps |\n\
         | --- | --- | --- | --- | ---: | ---: | ---: |"
    );
    for container in &catalog.containers {
        let (sum, rows, rare) = container_drop_summary(container);
        let key = container.key_name.as_deref().unwrap_or("—");
        let _ = writeln!(
            out,
            "| {} (`{}`) | `{}` | {} | {} | {rows} | {rare} | {sum} |",
            container.name, container.id, container.kind, container.requires_key, key
        );
    }
    out.push('\n');
}

fn push_pricing(out: &mut String) {
    let _ = writeln!(
        out,
        "## Seed price heuristics (placeholder until snapshot prices)\n\n\
         Prices are deterministic integer-cents heuristics for the v1 simulation. They are intended\n\
         to be replaced later by a one-time snapshot matched by `market_hash_name`; runtime never\n\
         calls external price APIs. Every price applies an FNV-1a 64-bit hash jitter to the SKU id\n\
         (no floating-point arithmetic):\n\n\
         | Category / type | Base cents | Jitter bps | Clamp (cents) |\n\
         | --- | ---: | ---: | --- |\n\
         | Knives (base, before wear/edition) | 48000 | 6500–13500 | 6000–90000 |\n\
         | Gloves (base, before wear/edition) | 38000 | 6500–13500 | 6000–90000 |\n\
         | Rifles/Pistols/SMGs/Heavy rarity base: Consumer 12, Industrial 30, Mil-Spec 180, Restricted 750, Classified 2800, Covert 9500, Contraband 25000 | × category multiplier | 7500–12500 | 1–90000 |\n\
         | Weapon category multipliers | Pistols 0.80, SMGs 0.75, Heavy 0.65, Rifles 1.00 | — | — |\n\
         | Sticker rarity base: High Grade 30, Remarkable 120, Exotic 480, Extraordinary 1400, Contraband 2000 | hash jitter | 8000–12000 | 5–3000 |\n\
         | Keys | 249 | 9600–10400 | 30–3000 |\n\
         | Containers: Case 900, Sticker capsule 300, Pins capsule 600, Souvenir package 800 | hash jitter (case 4000–24000, sticker capsule 7000–18000, pins 8000–16000, package 5000–22000) | 30–3000 |\n\
         | Collectibles rarity base: High Grade 80, Remarkable 180, Exotic 450, Extraordinary 1600, Contraband 2000 | hash jitter | 7500–12500 | 30–3000 |\n\
         | Charms rarity base: High Grade 250, Remarkable 650, Exotic 1800, Extraordinary 4500 | hash jitter 7500–12500 | 50–8000 |\n\
         | Agents rarity base: Distinguished 400, Exceptional 900, Superior 2200, Master 5000 | hash jitter 7500–12500 | 100–12000 |\n\
         | Music kits: standard 320, StatTrak 520 | hash jitter 7500–12500 | 100–3000 |\n\
         | Pins rarity base: Base Grade 100, High Grade 220, Remarkable 520, Exotic 1400, Extraordinary 3200 | hash jitter 7500–12500 | 50–8000 |\n\
         | Patches rarity base: High Grade 100, Remarkable 300, Exotic 1200, Extraordinary 2800 | hash jitter 7500–12500 | 30–5000 |\n\
         | Graffiti rarity base: Base Grade 50, High Grade 150, Remarkable 600, Exotic 1800, Extraordinary 3000 | hash jitter 7500–12500 | 25–5000 |\n\n\
         Wear multipliers (unique skins): Factory New 1.00; Minimal Wear 0.82 (knives/gloves) or\n\
         0.80 (weapons); Field-Tested 0.62 (knives/gloves) or 0.60 (weapons); Well-Worn 0.48;\n\
         Battle-Scarred 0.30 (knives/gloves) or 0.35 (weapons). Edition multipliers: Normal 1.00,\n\
         StatTrak 1.35, Souvenir 1.25. Each multiplier is applied with integer half-up rounding\n\
         (`(value × bps + 5000) / 10000`) in the order base → jitter → wear → edition → clamp.\n\
         Liquidity tiers and provenance classes are deterministic tables in `crates/importer/src/pricing.rs`\n\
         (knives/gloves/Covert/Contraband are low-liquidity and provenance-eligible; common items are\n\
         high-liquidity; only non-stackable knives, gloves, Covert, Contraband and Classified skins\n\
         are marked provenance-eligible). Skin `pattern` and `phase` metadata comes directly from\n\
         the ByMykel source (`pattern.name` / `phase`); Doppler and Gamma Doppler\n\
         phases are real source values, not heuristics. Paint-seed-derived Fade/Case Hardened\n\
         percentages are intentionally not fabricated here and remain a follow-up.\n"
    );
}

fn push_images_and_validation(out: &mut String) {
    let _ = writeln!(
        out,
        "## Images\n\n\
         - Each base item references one filename inside `data/images/` (`<base_id>.<ext>`), shared\n\
           by all of its SKUs and any container entity. File extension matches the verified HTTP\n\
           `Content-Type` and magic bytes: `image/png` → `.png`, `image/jpeg` → `.jpg`,\n\
           `image/webp` → `.webp`. Payloads are capped at 2 MiB.\n\
         - `placeholder-item.svg` is original VAULT730 artwork (no Valve assets, no external\n\
           references). Missing, invalid, oversized, or failed downloads fall back to it gracefully;\n\
           the validator accepts the placeholder wherever an image file exists.\n\
         - All images are committed and served locally (`/images/<filename>`); runtime never hotlinks\n\
           or depends on the network. Files are cached under `data/` and reused on re-import.\n\
         - Committed images are downscaled/optimized to WebP to keep the repository and Docker image\n\
           compact; the importer reuses existing PNG/JPEG/WebP files by base id on offline imports.\n\n\
         ## Validation and CI\n\n\
         ```sh\n\
         cargo run -p importer -- validate --data-dir data\n\
         ```\n\n\
         The validator checks: schema/top-level unit constants and source attribution; unique\n\
         categories/rarities/collections/base items/SKUs/containers; safe ids and filenames; base\n\
         references and minimum counts per category plus total 350+ (full source); collection\n\
         membership refs/duplicates and bidirectional `Collection.contains_base_ids` /\n\
         `BaseItem.collections` consistency; SKU-to-base/category/rarity\n\
         references; positive integer seed prices; SKU kind/stackable consistency; wear/edition/\n\
         float ranges and per-base availability; optional phase values; image files exist and match\n\
         extension magic (or placeholder SVG); container/key SKU references; drop-table\n\
         probabilities sum to exactly 10000 bps, are positive, group-uniform within 1 bps, and\n\
         obey kind/edition/StatTrak rules; at least one keyless container and one key-required case.\n\
         Negative tests mutate a valid catalog to prove each corruption fails\n\
         (`crates/importer/tests/catalog_validation.rs`). CI runs the validator as a dedicated step;\n\
         `cargo test --workspace --exclude server` (part of `make test`) also validates the committed catalog.\n\n\
         Minimum per-category counts enforced: {}.\n\n\
         ## Offline audit and drift report\n\n\
         ```sh\n\
         cargo run -p importer -- audit-catalog --data-dir data\n\
         cargo run -p importer -- audit-catalog --data-dir data --json\n\
         ```\n\n\
         `audit-catalog` is an offline, read-only audit of `data/catalog.json` (no images,\n\
         pricebook, database or network access). It emits deterministic per-category counts,\n\
         container availability and odds coverage, the documented excluded base ids, the\n\
         non-tradable policy summary, explicit missing-name/image/odds counters and the sorted\n\
         catalog quality lint issues. `--json` prints stable pretty JSON suitable for CI diffs;\n\
         any issue (missing names/images/odds, unobtainable container, undocumented non-tradable\n\
         category, excluded id present) exits nonzero.\n\n\
         ## Regenerating\n\n\
         ```sh\n\
         # Use cached downloads when present; pass --refresh to fetch the latest upstream data\n\
         cargo run -p importer -- import-catalog --data-dir data --docs-dir docs --refresh \\\n\
           --generated-at 2026-12-20T00:00:00Z\n\
         # Reproducible offline build from a local directory of the source JSON files\n\
         cargo run -p importer -- import-catalog --source-dir /path/to/csgo-api/en --offline\n\
         ```\n\n\
         `generated_at` is the only time-varying field; pass `--generated-at` to reproduce byte-for-byte\n\
         identical JSON and docs. Transient download caches live under `data/.cache/` (gitignored).\n\
         Newer optional source files (`agents.json`, `graffiti.json`, `keychains.json`,\n\
         `music_kits.json`, `patches.json`) are tolerated as missing (treated as empty lists).\n\n\
         ## Attribution and licence\n\n\
         - CS2 item names, rarities, categories and images © **Valve Corporation**. Used in a\n\
           private, non-commercial fan project with no affiliation to Valve or CS.MONEY.\n\
         - Catalog source datasets by **ByMykel/CSGO-API**, MIT license\n           (<https://github.com/ByMykel/CSGO-API>).\n\
         - All prices, odds, floats and balances are simulated integers; there are no real trades,\n\
           payments or Steam integrations.\n",
        MIN_CATEGORY_COUNTS
            .iter()
            .map(|(category, minimum)| format!("`{category}` ≥ {minimum}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

/// Renders the dynamic Markdown documentation for the catalog.
///
/// `data_dir` is used only to report committed artifact sizes.
///
/// # Errors
///
/// Fails if the docs directory cannot be created or the Markdown fails to write.
pub fn write_catalog_docs(
    catalog: &Catalog,
    summary: &ValidationSummary,
    data_dir: &Path,
    docs_dir: &Path,
) -> Result<()> {
    std::fs::create_dir_all(docs_dir)
        .with_context(|| format!("failed to create docs directory {}", docs_dir.display()))?;
    let (image_files, image_bytes) = dir_stats(&data_dir.join("images"));
    let catalog_bytes = file_bytes(&data_dir.join("catalog.json"));
    let mut out = String::new();
    push_header(&mut out, catalog, image_files, image_bytes, catalog_bytes);
    push_counts(&mut out, summary);
    push_tradability_policy(&mut out, catalog);
    push_schema(&mut out, catalog);
    push_containers(&mut out, catalog);
    push_pricing(&mut out);
    push_images_and_validation(&mut out);
    let path = docs_dir.join("CATALOG.md");
    std::fs::write(&path, out)
        .with_context(|| format!("failed to write catalog docs `{}`", path.display()))
}
