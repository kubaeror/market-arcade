//! Deterministic `docs/GAMES.md` renderer.
//!
//! The document is generated only from the games artifact and its validation
//! summary, so regeneration is byte-identical and always reflects committed
//! counts and constants.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use domain::games::{
    GAME_ACHIEVEMENT_COUNT, GAME_BATTLE_MAX_CASES, GAME_BATTLE_MAX_OPPONENTS, GAME_CASE_BULK_MAX,
    GAME_EVENT_MIN_DURATION_MS, GAME_FEED_LIMIT, GAME_FEED_MIN_VALUE_CENTS, GAME_HISTORY_LIMIT,
    GAME_HISTORY_RECORD_MAX_BYTES, GAME_MIN_ALWAYS_PURCHASABLE, GAME_MISSIONS_PER_SEASON,
    GAME_PASS_TIER_COUNT, GAME_PREFERENCES_MAX_FAVORITES, GAME_RESULT_ACTION_MAX_ITEMS,
    GAME_SEASON_DAYS, GAME_STANDARD_TOP_CHANCE_BPS, GAME_UPGRADER_HOUSE_EDGE_BPS,
    GAME_UPGRADER_MAX_CHANCE_BPS, GAME_UPGRADER_MAX_STAKE_UNITS, GAME_UPGRADER_MAX_STEPS,
    GAME_UPGRADER_MIN_RAW_CHANCE_BPS, GAME_WIRE_MAX_BYTES, GameCaseFamily, GameTitleKind,
    GamesArtifact, PRICE_BASIS_LIVE_MEDIAN, PoolType,
};

use crate::games::generate::GamesValidationSummary;

fn format_counts(map: &BTreeMap<String, usize>) -> String {
    let mut out = String::new();
    for (index, (key, count)) in map.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        let _ = write!(&mut out, "`{key}`: {count}");
    }
    out
}

fn standard_pool_counts(artifact: &GamesArtifact) -> BTreeMap<PoolType, usize> {
    let mut counts: BTreeMap<PoolType, usize> = PoolType::ALL
        .iter()
        .map(|pool_type| (*pool_type, 0_usize))
        .collect();
    for case in artifact
        .cases
        .iter()
        .filter(|case| case.family == GameCaseFamily::Standard)
    {
        *counts.entry(case.pool_type).or_insert(0) += 1;
    }
    counts
}

fn rarity_map_string() -> String {
    GAME_STANDARD_TOP_CHANCE_BPS
        .iter()
        .map(|(_, bps)| bps.to_string())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// Renders the complete games documentation for an artifact and summary.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn render_games_doc(artifact: &GamesArtifact, summary: &GamesValidationSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# VAULT730 Games Arcade (`data/games.json`)\n\n\
         > Related docs: [`README.md`](../README.md) · [`docs/API.md`](API.md) · [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) · [`docs/CATALOG.md`](CATALOG.md) · [`docs/CONTENT.md`](CONTENT.md) · [`docs/PRICEBOOK.md`](PRICEBOOK.md)\n\n\
         This document is generated deterministically from the committed game-case blueprint,\n\
         catalog, PriceBook live-listing medians, content config/events and fixed progression\n\
         definitions. It documents every odds, valuation, delivery, season, progression and\n\
         idempotency rule enforced by `validate-games` and the runtime engine.\n\n\
         ## Snapshot\n\n\
         | Field | Value |\n| --- | --- |\n\
         | Schema version | `{}` |\n| Games version | `{}` |\n| Generated at (UTC) | `{}` |\n\
         | Seasons | {} |\n| Game cases | {} ({} percentage-based, {} standard/seasonal) |\n\
         | Game-owned titles/badges | {} ({} tier titles, {} mission badges, {} achievement badges) |\n\
         | Arcade Pass tiers | {} |\n| Season missions | {} ({} per season) |\n| Achievements | {} |\n\
         | Distinct drop SKUs | {} |\n| Price range (cents) | {}..={} |\n| Computed RTP range (bps) | {}..={} |\n\n",
        artifact.schema_version,
        artifact.games_version,
        artifact.generated_at,
        summary.seasons,
        summary.cases,
        summary.percentage_bases,
        summary.cases - summary.percentage_bases,
        summary.game_titles,
        artifact
            .game_titles
            .iter()
            .filter(|title| title.kind == GameTitleKind::Title)
            .count(),
        artifact
            .game_titles
            .iter()
            .filter(|title| title.kind == GameTitleKind::Badge && title.season_id.is_some())
            .count(),
        artifact
            .game_titles
            .iter()
            .filter(|title| title.kind == GameTitleKind::Badge && title.season_id.is_none())
            .count(),
        summary.pass_tiers,
        summary.missions,
        summary.missions / artifact.seasons.len().max(1),
        summary.achievements,
        summary.distinct_skus,
        summary.min_price_cents,
        summary.max_price_cents,
        summary.min_rtp_bps,
        summary.max_rtp_bps,
    );

    let _ = writeln!(
        out,
        "## Case families, rarities and pool types\n\n\
         - Families ({} cases): {}\n\
         - Case rarity tiers overall (`common < uncommon < rare < epic < legendary < mythic`): {}\n\
         - Pool types overall: {}\n\n\
         Standard cases have exactly 4 cases per rarity tier (24 total) and use the exact\n\
         pool-type mix below:\n\n\
         | Standard pool type | Cases | Category restriction |\n| --- | ---: | --- |",
        summary.cases,
        format_counts(&summary.families),
        format_counts(&summary.rarities),
        format_counts(&summary.pool_types),
    );
    let standard_pools = standard_pool_counts(artifact);
    for pool_type in PoolType::ALL {
        let restriction = match pool_type {
            PoolType::KnifeOnly => "knives only",
            PoolType::GloveOnly => "gloves only",
            PoolType::StickerOnly => "stickers only",
            PoolType::AgentOnly => "agents only",
            PoolType::CharmOnly => "charms only",
            PoolType::WeaponOnly => "rifles/pistols/smgs/heavy/equipment only",
            PoolType::Mixed => "any of the 15 eligible categories",
        };
        let _ = writeln!(
            out,
            "| `{}` | {} | {} |",
            pool_type.as_str(),
            standard_pools.get(&pool_type).copied().unwrap_or(0),
            restriction
        );
    }
    let _ = writeln!(
        out,
        "\nCase rarity is case tier/collection difficulty metadata, never item rarity or odds.\n\
         Seasonal cases are 5 per season (20 total); every family other than standard covers\n\
         all six case rarity tiers. Case ids are stable `gcase_0001..gcase_0100` with unique names.\n"
    );

    let _ = writeln!(
        out,
        "## Odds rules\n\n\
         - Every open is an independent draw with replacement from that case's explicit\n  \
           `drop_table`; the same SKU may repeat freely.\n\
         - There is no pity, guarantee, forced drop, history/profile/time/seed bias, hidden\n  \
           weight, dedup/anti-repeat rule, or probability dependence on mode, case rarity,\n  \
           pool type, season or event state.\n\
         - Each roll is one `below(10_000)`; the engine chooses the first entry whose\n  \
           cumulative `probability_bps` strictly exceeds the roll.\n\
         - Every drop table has 2..=24 entries, unique SKUs per case, positive integer\n  \
           `probability_bps` summing exactly 10,000, and canonical sort: `probability_bps`\n  \
           descending, then `sku` ascending.\n\
         - Each case has at least one `is_top_tier` entry; `top_chance_bps` is the exact\n  \
           top-tier probability sum. Family top-tier sums: `chance_1` = 100 bps,\n  \
           `chance_5` = 500 bps, `chance_10` = 1,000 bps, `coinflip_50_50` = 2 × 5,000 bps\n  \
           (exactly 2 entries; higher-value entry flagged top-tier, `top_chance_bps` 5,000),\n  \
           `ultra_0_1` = 10 bps.\n\
         - Standard and seasonal cases must match the exact rarity→top-chance mapping below;\n  \
           non-coinflip top entries must have strictly higher expected intrinsic value than\n  \
           every non-top entry.\n\
         - Determinism exists only for persistence/replay via `(seed, \"games_case_open\", serial)`.\n"
    );

    let _ = writeln!(
        out,
        "## Intrinsic valuation and PriceBook eligibility\n\n\
         Intrinsic game value is the single valuation contract for stakes, target/prize EV,\n\
         case EV/RTP and result reporting:\n\n\
         ```text\n\
         intrinsic_value_cents = base_usable_reference_cents\n  \
             * (10_000 + float_premium_bps + pattern_premium_bps) / 10_000\n\
         ```\n\n\
         The scaling is integer half-up with `i128` intermediates, using the engine's real\n\
         `FloatTailWeights::DEFAULT` float distribution and `pattern_for` rules/caps configured\n\
         by `config.crafting.unique_pricing`. Stickers and provenance are excluded everywhere\n\
         from game math; `instance_value_cents` remains display-only in inventory/Market.\n\n\
         - Usable PriceBook reference rule: only `availability == live_listing` entries with\n  \
           `quantity > 0` and `median_price_cents > 0` are accepted. The composite key is\n  \
           `(market_hash_name, version)` where `version = phase` only when `phase` is one of\n  \
           `Phase 1..4`, `Ruby`, `Sapphire`, `Black Pearl`, `Emerald`, otherwise `None`.\n\
         - Suggested-only prices, unavailable entries, fallback `1` seed prices and\n  \
           `seed_price_cents` are never used for game valuation. If usable pricing is\n  \
           unavailable, game mutations fail closed (`games_unavailable`).\n\
         - Vanilla/no-float unique SKUs (non-stackable with `min_float_micro == null` and\n  \
           `max_float_micro == null`, the vanilla knives) are excluded from case drop tables,\n  \
           Upgrader targets and all game prize rolls; the unique roller never mints them.\n\
         - Every drop and hero SKU must resolve in the catalog to one of the 15 eligible\n  \
           categories (`knives`, `gloves`, `rifles`, `pistols`, `smgs`, `heavy`, `equipment`,\n  \
           `stickers`, `charms`, `agents`, `music_kits`, `pins`, `patches`, `graffiti`,\n  \
           `collectibles`) and respect the case's `pool_type`. `cases_capsules` and `keys`\n  \
           are excluded.\n\
         - `reference_ev_cents = floor(sum(probability_bps * expected_value_cents) / 10_000)`;\n  \
           `price_cents = ceil(reference_ev_cents * 10_000 / target_rtp_bps)` with\n  \
           `target_rtp_bps` in `{{8950, 9000, 9050, 9100, 9150, 9200}}`;\n  \
           `computed_rtp_bps = floor(reference_ev_cents * 10_000 / price_cents)` in\n  \
           `8,500..=9,200` bps. Every case records\n  \
           `price_basis = \"{PRICE_BASIS_LIVE_MEDIAN}\"`.\n\
         - Exact-SKU delivery: outcomes deliver the exact chosen SKU as an unlocked normal\n  \
           item (stackable → stack qty 1; unique → unique instance with float clamped to the\n  \
           SKU's authored bounds ∩ wear band and pattern via `pattern_for`), never re-resolving\n  \
           to another wear variant. Prizes have `promo_purchase = false`, no stickers, inactive\n  \
           provenance, `source` in `{{\"game_case\",\"upgrader\",\"game_battle\"}}`, creation\n  \
           provenance, auto-file for profiles, MIB supply/attention signals and big-pull\n  \
           detection using `config.crafting.containers.big_pull_threshold_cents`.\n"
    );

    let _ = writeln!(
        out,
        "## Bulk open, compact DTO and history budgets\n\n\
         - Bulk open `qty` is `1..={GAME_CASE_BULK_MAX}` (default 1) and atomic: all funds are\n  \
           validated upfront (`qty * price_cents` checked/`i128`), the total is debited once,\n  \
           outcomes roll sequentially from one stream, and the serial increments **once per\n  \
           request** (not per open). Each outcome basis equals that case's open price.\n\
         - The compact wire DTO is at most **32 KiB serialized** for `qty={GAME_CASE_BULK_MAX}`\n  \
           (`GAME_WIRE_MAX_BYTES = {GAME_WIRE_MAX_BYTES}` bytes) and fits the global\n  \
           idempotency cache. It carries no display names or images.\n\
         - Per-outcome persisted history tuples retain item ref/kind, SKU, estimated intrinsic\n  \
           value, roll and compact unique float/pattern keys, capped at\n  \
           `{GAME_CASE_BULK_MAX}` tuples and at most **12 KiB serialized per record**\n  \
           (`GAME_HISTORY_RECORD_MAX_BYTES = {GAME_HISTORY_RECORD_MAX_BYTES}` bytes). History\n  \
           has no display names/images/repeated blobs; the UI resolves metadata from the\n  \
           catalog with SKU fallback. History is bounded to `{GAME_HISTORY_LIMIT}` records per\n  \
           profile, newest first, and remains readable without the artifact via denormalized\n  \
           fallback keys/values. The persisted `World.games` state is omitted while empty so\n  \
           legacy snapshots without game usage serialize unchanged at the JSON\n  \
           layer (`WORLD_SCHEMA_VERSION` is `2`).\n"
    );

    let _ = writeln!(
        out,
        "## Result actions and sell-below batch\n\n\
         Outcomes and result actions are grouped by SKU: `GameOutcomeGrid` renders\n\
         `Name ×N` cards with image, count, unique float range and total estimated value,\n\
         expandable to individual outcome details (single outcomes keep the old card);\n\
         `GameResultActions` shows the grouped summary before actions with per-group\n\
         `Sell all ×N`, batch **Sell all**, **Sell all below $X** and explicit\n\
         **Auto-sell groups below $X**, plus **Keep**, **Sell to VAULT** (single) and\n\
         **List on Market**. Single Sell/List reuse the existing Vault buyback/Market\n\
         listing endpoints, guards, fees, margins and locks. Grouped names always come\n\
         from catalog display names, never raw SKUs.\n\n\
         The batch sell-to-vault endpoints (`POST /api/games/result-actions/sell-to-vault/preview`\n\
         and `POST /api/games/result-actions/sell-to-vault`) accept at most\n\
         `{GAME_RESULT_ACTION_MAX_ITEMS}` item refs and one required idempotency key. They select\n\
         returned outcomes whose estimated intrinsic value is **strictly `< threshold_cents`**\n\
         (strict comparator) and whose Vault buyback is available. Preview shows each grouped\n\
         buyback quote and total; the grouped confirmation preview lists `Name ×N` rows and\n\
         totals. Execution is **all-or-nothing atomic**: every selected item is\n\
         validated (game-origin ref, ownership, unlocked, non-promo, tradable, buyback\n\
         available/state) before delegating to existing buyback execution; non-tradable\n\
         items report line error `item_not_tradable` in preview and execute\n\
         `400 game_result_action_failed` with `item_code: \"item_not_tradable\"`; any failure\n\
         returns exact `item_id`/`item_code` extras (plus `message`) and no mutation. Exact stack-lot semantics are preserved by\n\
         consuming the referenced stack lots through internal buyback `stack_id` with existing\n\
         half-up basis handling; missing usable price refs fail closed (`games_unavailable`,\n\
         never zero). No buyback step-downs, margins or suspension are bypassed. Execute\n\
         responses include grouped `sold_groups` (`sku`, `display_name`, `qty`,\n\
         `proceeds_cents`) and `skipped_groups` (`sku`, `display_name`, `qty`, `reason`)\n\
         summaries in addition to per-item exact refs.\n\n\
         The saved profile preference `auto_sell_threshold_cents` is an explicit **opt-in**\n\
         (default off / null). Only when set, result creation (`POST /api/games/cases/{{case_id}}/open`,\n\
         Upgrader execute and player-won Case Battle execute) runs server-authoritative\n\
         atomic batch auto-sell after the result is created for eligible outcome groups\n\
         strictly below the threshold and returns an `auto_sell` summary\n\
         (`threshold_cents`, `sold_groups`, `skipped_groups`, `total_proceeds_cents`,\n\
         `wallet_vault_after_cents`). Promo-purchased, locked, collateral/escrowed,\n\
         non-tradable or otherwise protected groups are skipped with explicit reasons\n\
         (never sold), proceeds credit the recipient Vault balance immediately, and\n\
         idempotency-key replay replays the identical response without re-selling or\n\
         double-crediting. Clearing the preference disables auto-sell; explicit\n\
         result-action sales remain user-triggered and follow-up sales do not pollute\n\
         game-result history.\n"
    );

    let _ = writeln!(
        out,
        "## Upgrader\n\n\
         - Upgrader fixed house edge is **{GAME_UPGRADER_HOUSE_EDGE_BPS} bps (5%)**; maximum chance is\n  \
           **8,000 bps (80%)** (`GAME_UPGRADER_MAX_CHANCE_BPS = {GAME_UPGRADER_MAX_CHANCE_BPS}`); minimum eligible raw chance is\n  \
           **{GAME_UPGRADER_MIN_RAW_CHANCE_BPS} bps (1%)**; max stake is\n  \
           `{GAME_UPGRADER_MAX_STAKE_UNITS}` item units; plan steps are `1..={GAME_UPGRADER_MAX_STEPS}`;\n  \
           there is no plan-level `stop_on_win` field.\n\
         - Formula: with `S = actual intrinsic input value`, `T = expected intrinsic prize value`\n  \
           of the target SKU, `raw_bps = floor(S * (10_000 - 500) / T)` in `i128`. Require\n  \
           `T > S` (`upgrade_target_too_cheap`) and `raw_bps >= 100` (`upgrade_chance_too_low`,\n  \
           never clamp low chances up); then `chance_bps = min(raw_bps, 8000)`. Roll\n  \
           `rng.below(10_000)` from `StreamRng::derive(seed, \"games_upgrade\", serial)` and win\n  \
           iff `roll_bps < chance_bps`.\n\
         - Targets allow the 15 catalog categories above; only `cases_capsules` and `keys` are\n  \
           excluded, along with usable-price and non-vanilla requirements. Non-tradable SKUs\n  \
           (keys, collectibles and souvenir-only stickers) are excluded from target search\n  \
           and rejected as targets/stakes with `item_not_tradable`. Target expected value\n  \
           must be strictly greater than stake.\n\
         - Stakes must be owned, unlocked, non-escrowed/non-collateral/non-reserved, tradable\n  \
           and not `promo_purchase`. Stack inputs `{{sku, qty}}` operate on separate `ItemStack` lots:\n  \
           duplicate SKU lines, non-stackables and zero qty are rejected; fully available lots\n  \
           are sorted by `(acquired_at_ms, id)`; requested qty is allocated across lots and\n  \
           consumed with half-up basis split preserving remaining lot basis; consumed units emit\n  \
           negative MIB `SupplyChange` signals. Consumed stakes are permanently removed and\n  \
           their exact basis is carried to the delivered target. Insufficient eligible units\n  \
           rejects the whole request (`upgrade_item_unavailable`).\n\
         - Auto-upgrade ladder is **all-or-nothing** consecutive-win steps `1..=5`: the first\n  \
           step stake is the actual intrinsic input sum, each later step uses the previous\n  \
           target's expected intrinsic prize value, rolls run sequentially from the single\n  \
           `games_upgrade` stream for the request serial, inputs are consumed once, serial\n  \
           increments once, intermediate targets are never minted, only a terminal winning step\n  \
           mints that step's target with initial consumed basis, and any loss ends the plan and\n  \
           forfeits the stake. Preview returns per-step and cumulative success probability plus\n  \
           compounded EV and is read-only; business-invalid preview returns HTTP 200\n  \
           `{{valid:false, errors:[...]}}`. No internal retry/loops/balance top-up.\n"
    );

    let _ = writeln!(
        out,
        "## Standard and seasonal rarity top-chance mapping\n\n\
         Standard and seasonal cases derive `top_chance_bps` exactly from case rarity:\n\n\
         | Case rarity | Top chance (bps) |\n| --- | ---: |"
    );
    for (rarity, bps) in GAME_STANDARD_TOP_CHANCE_BPS {
        let _ = writeln!(out, "| `{}` | {bps} |", rarity.as_str());
    }
    let _ = writeln!(
        out,
        "\nExact mapping sequence: **{}** bps for\n\
         `common / uncommon / rare / epic / legendary / mythic`. Lower-tier odds families use\n\
         their explicit family top sums (100 / 500 / 1,000 / 5,000 / 10 bps).\n",
        rarity_map_string()
    );

    let _ = writeln!(
        out,
        "## Case battles: Highest and Underdog\n\n\
         - `case_ids` sequence length is `1..={GAME_BATTLE_MAX_CASES}` (repetition allowed) and\n  \
           `opponents` is `1..={GAME_BATTLE_MAX_OPPONENTS}` (seats 1..=4: seat 0 player + 1–3\n  \
           bots). Free-for-all only: 1v1, 3-player and 4-player; no best-of-3/5, themed/restricted\n  \
           modes, bot difficulty tiers or 2v2/team battles in v1. There are no responsible-play\n  \
           budget/session/self-exclusion controls in v1.\n\
         - Every seat opens every case in the sequence once (rounds in sequence order). Entry fee\n  \
           per seat equals the sum of `case.price_cents` for the sequence; all seats pay the same\n  \
           fee and both modes have identical fees and identical drop probabilities.\n\
         - Mathematical randomness: each seat/case opening is an independent draw from explicit\n  \
           case probabilities — no predetermined winner, no seat/actor/ranking bias, no forced\n  \
           bot outcome, no mode-dependent probabilities. Player and bot outcomes come from the\n  \
           same `StreamRng::derive(seed, \"games_battle\", serial)` stream with deterministic order\n  \
           (seat 0..N ascending; case sequence order 0..len; one `below(10_000)` per opening plus\n  \
           unique-attribute draws where needed). Roll order is independent of mode.\n\
         - Bot opponents are active, non-analyst `BotFirm`s with actor venue account, sufficient\n  \
           `venue_balance(actor_id, Wallet::Vault)` and effective current-week weekly budget\n  \
           remaining for the entry fee using game time `world_time_ms` and\n  \
           `progression::time::week_index` (never real `now_ms`). Selection is deterministic by\n  \
           hash of `(world.seed, planned_battle_serial = world.games.next_serial, actor_id)` with\n  \
           tie-break `actor_id`; quote is read-only/non-binding and execute atomically\n  \
           re-evaluates eligibility; fewer eligible bots than `opponents` fails\n  \
           `insufficient_battle_bots` before mutation with no partial table/subsidy/replenishment.\n\
         - Winner rules use the same rolls/seat vectors in both modes:\n  \
           - **Highest**: highest sum of outcome `estimated_value_cents` wins. Tie comparator:\n    \
             sorted-descending outcome value vector lexicographically **higher** wins; if still\n    \
             equal, uniform tie draw `tie_rng.below(tied_count)` from the same battle stream in\n    \
             ascending tied-seat order after all outcome rolls; no further rolls follow; no split\n    \
             pot.\n  \
           - **Underdog**: **lowest** sum wins. Tie comparator: sorted-descending outcome value\n    \
             vector lexicographically **lower** wins; if still equal, the same uniform\n    \
             `below(tied_count)` draw in ascending tied-seat order. Mode changes only winner\n    \
             ordering/comparator, never probabilities or draws; identical outcomes give each seat\n    \
             a 1/N win chance, including all-equal 3/4-seat ties.\n\
         - Execution is atomic: validate player funds/cases/availability/bots; debit all entry\n  \
           fees into house revenue; increment serial once; roll all seats/cases; determine the\n  \
           winner; then mint all outcomes from all seats directly to the winner's inventory\n  \
           (no duplicate mint/transfer) as unlocked items source `\"game_battle\"`, auto-file for\n  \
           the player, creation provenance, MIB supply/big-pull attention. Cost basis equals the\n  \
           winner's own entry fee allocated deterministically across minted outcomes proportional\n  \
           to estimated intrinsic value (half-up with deterministic remainder rule) summing\n  \
           exactly to the winner entry fee; losing player entry is realized loss. Response/history\n  \
           is bounded to 4×5=20 compact per-seat outcomes with totals, mode, winner, tie-break,\n  \
           fees, player net and rolls.\n"
    );

    let _ = writeln!(
        out,
        "## Seasons, event tags and Case of the Day\n\n\
         - Seasons: 4 seasons of {GAME_SEASON_DAYS} game days using `progression::time::day_index`\n  \
           and `day_start_ms`; `season_number = day_index / 30`,\n  \
           `season_index = season_number % 4`. Cycle order from the artifact: `spring`, `summer`,\n  \
           `autumn`, `winter`.\n\
         - Seasonal cases are available only when `case.season_id == current_season.id`;\n  \
           off-season cases are returned with `available:false` plus explicit rotation reason and\n  \
           there is no mutation at season boundaries. Exactly 5 seasonal cases exist per season\n  \
           (20 total).\n\
         - Event tags exist only on seasonal cases: at most 4 event-tagged cases total and at\n  \
           most 1 per season, referencing long-lived `world_event:<kind>` (world event\n  \
           `duration_ms >= {GAME_EVENT_MIN_DURATION_MS}` = 12 game hours) or `boom:<kind>` (boom\n  \
           template minimum `duration_range_ms >= {GAME_EVENT_MIN_DURATION_MS}`). No flash/short\n  \
           events qualify. Availability requires matching season window AND an active matching\n  \
           world/boom event from `world.world_events` at game `world_time_ms`; locked reason is\n  \
           explicit and execute revalidates (`game_case_unavailable_event`).\n\
         - At least {GAME_MIN_ALWAYS_PURCHASABLE} cases must remain always purchasable in every\n  \
           season/day/event state; the committed blueprint has 84 (24 standard + 56\n  \
           percentage-based + 5 in-season seasonal − 1 event-gated max = 84).\n\
         - **Case of the Day** is a deterministic presentation-only spotlight from\n  \
           `(game_day_index, sorted ids of currently season-available non-event-gated cases)`\n  \
           using index `(day_index % candidate_len)` over sorted candidate ids (documented so\n  \
           event state cannot alter it). Event start/end cannot change or relock the spotlight\n  \
           mid-day; price, odds, EV and RTP are unchanged; there is no discount or free case.\n"
    );

    let _ = writeln!(
        out,
        "## Progression and leaderboards\n\n\
         Arcade Pass XP rules: **1 XP per opened case** (counting bulk qty), **5 XP per terminal\n\
         Upgrader single/plan win**, and **10 XP per Case Battle win**. Progression is\n\
         game-owned cosmetic only — never cash, items, free cases, credit or EV rewards — and\n\
         cosmetic titles/badges are defined only in this artifact's `game_titles` (never in\n\
         content `events.json` or `quests.json`; no `ObjectiveKind` change in v1).\n\n\
         - {GAME_PASS_TIER_COUNT} deterministic Arcade Pass tiers with fixed cumulative XP thresholds\n  \
           `[100, 250, 450, 700, 1,000, 1,400, 1,900, 2,500, 3,200, 4,000]`; tier titles are\n  \
           `game_tier_1..game_tier_10` (`kind = title`).\n\
         - {GAME_MISSIONS_PER_SEASON} deterministic season missions per season from fixed bank\n  \
           `cases_opened` (target 25, 200 XP), `knife_only_cases_opened` (3, 300 XP),\n  \
           `upgrade_wins` (3, 300 XP), `battle_wins` (3, 400 XP), `underdog_wins` (1, 500 XP),\n  \
           tracked from current-season counters; ids `game_mission_{{season}}_{{counter}}` with badges\n  \
           `game_mission_title_{{season}}_{{counter}}` (`kind = badge`, seasonal).\n\
         - {GAME_ACHIEVEMENT_COUNT} lifetime achievements (first case, 100 cases, 1,000 cases,\n  \
           knife-only pull, first upgrade win, 10 upgrade wins, first plan win, first battle win,\n  \
           10 battle wins, 25 battle wins, first underdog win, largest pull ≥ 100,000 cents),\n  \
           granting game-owned cosmetic badge titles once idempotently.\n\
         - Claims are idempotent via a required idempotency key and include expected\n  \
           `season_index`; a stale season claim rejects `stale_season_claim` even with a fresh\n  \
           key. Unclaimed tiers/missions forfeit at rollover with visible countdown/warning.\n  \
           `GET progression` is strictly read-only and never mutates/resets (it derives the\n  \
           effective current-season view when stored season is old); persisted reset/rollover\n  \
           happens only on the next mutating game/claim action. Retire/purge removes profile\n  \
           games state/history/stats/preferences/progression and profile-authored feed entries;\n  \
           inactive/retired/bankrupt bots are pruned from bot stats and leaderboards.\n\
         - Leaderboards are derived on read from bounded profile stats and bounded bot battle\n  \
           stats (no stored top-20 structures), top **20** (`limit` 1..=20), sorted value desc\n  \
           then earliest achievement `world_time_ms` asc then `actor_id` asc. Boards:\n  \
           `largest_pull` (actual intrinsic outcome value, players only), `upgrader_value`\n  \
           (delivered intrinsic value, players only), `upgrader_multiplier` (delivered intrinsic /\n  \
           initial intrinsic stake bps, players only, stake > 0), `battle_wins` (players + bots\n  \
           from player-initiated battles), `underdog_wins` (players + bots), `season_xp` (players\n  \
           only). Scopes are `lifetime` and `season` where meaningful (current season). Retired\n  \
           profiles and inactive/retired/bankrupt bots are excluded and cleaned; no fabricated\n  \
           entries.\n\
         - Preferences/favorites: per-profile `GamesPreferences` with favorite case ids and\n  \
           target SKUs each at most `{GAME_PREFERENCES_MAX_FAVORITES}`, instant-resolve bool,\n  \
           default battle mode and optional opt-in `auto_sell_threshold_cents` (default off,\n  \
           explicit null clears; bounds validated and cleared on retire/purge). Saved\n  \
           filter/sort/pool views live in URL/local UI state only. Public cached endpoints\n  \
           never embed per-profile favorite/preference flags; the client merges preferences.\n"
    );

    let _ = writeln!(
        out,
        "## Idempotency and retry\n\n\
         Every game mutation requires `X-Idempotency-Key` and goes through existing\n\
         `commit_idempotent_mutation` with a canonical scope plus request hash covering profile,\n\
         route, case/item ids, qty, mode, plan steps, refs, season and threshold (preference\n\
         patch canonical JSON distinguishes absent field from explicit `null`). Scopes are\n\
         `games.cases.open`, `games.preferences.patch`, `games.progression.claim`,\n\
         `games.upgrader.execute`, `games.battles.execute` and\n\
         `games.result_actions.sell_to_vault`. Replaying a key\n\
         after restart returns the identical compact response without recharging, rerolling or\n\
         duplicate claiming. Key reuse with a different body returns `409\n\
         idempotency_key_reused`; missing/invalid key returns `400 invalid_request` (reusing\n\
         existing codes); validation failures are not cached. Malformed/auth requests use\n\
         normal 4xx; preview business-invalid returns HTTP 200 `{{valid:false, errors:[...]}}`.\n\
         Request bounds (array lengths, qty, strings, enums, `i128` checked arithmetic) are\n\
         enforced server and engine; request DTOs/engine structs use `#[serde(deny_unknown_fields)]`\n\
         so unknown fields reject as 422 `invalid_request` (never `invalid_upgrade_plan`).\n\
         Retry/repeat/rematch with the preserved idempotency key returns the original result;\n\
         a deliberately fresh key performs a new mutation.\n"
    );

    let _ = writeln!(
        out,
        "## Live feed floor\n\n\
         The public live feed is bounded to `{GAME_FEED_LIMIT}` global real entries, newest\n\
         first, with no fabricated entries and no private balances/fields. Case drops enter only\n\
         at or above the explicit v1 visibility floor **`GAME_FEED_MIN_VALUE_CENTS = {GAME_FEED_MIN_VALUE_CENTS}`**\n\
         cents — documented as the v1 visibility floor, not per-world configurable. Upgrader\n\
         wins and battle winners (including bot battle wins from player-initiated battles, with\n\
         mode for battles) are always included. Entries are removed on profile retire/purge\n\
         where applicable.\n"
    );

    let _ = writeln!(
        out,
        "## Alert and notification rules\n\n\
         Watchlist and Wanted matches emit private `game_watchlist_match` / `game_wanted_match`\n\
         notifications when a winning/dropped SKU matches exact SKU-id watchlist entries or an\n\
         active unexpired Wanted ad via existing criteria semantics. At most one watchlist and\n\
         one wanted notification are emitted per mutation (bulk 100 produces one summary with\n\
         bounded matched outcomes, deduped per outcome/ad) to respect `MAX_NOTIFICATIONS=100`.\n\
         There is no auto-buy, auto-list, watchlist/Wanted/order mutation and no alert for\n\
         bot-owned/traded items. Time bases: bot week/budget and seasons use `world_time_ms` and\n\
         `progression::time`, never real `now_ms`; preview/quote/GET never consume RNG or serial\n\
         or mutate world.\n"
    );

    let _ = writeln!(
        out,
        "## Audit honesty\n\n\
         Game outcomes are mathematically random draws from the explicit probability tables,\n\
         and seeds/serials make outcomes reproducible for persistence, replay and audit. This\n\
         determinism is an **audit trail for simulation reproducibility, not a provably-fair\n\
         real-money fairness guarantee**. VAULT730 is a simulated game with no real money,\n\
         deposits, withdrawals, external asset APIs or provably-fair real-money claims.\n"
    );

    let _ = writeln!(
        out,
        "## EV, buyback and fee realization\n\n\
         Reference EV/RTP in this artifact are computed from **FVM-estimated intrinsic value**\n\
         (usable PriceBook live-listing median × float/pattern premium). Live EV/RTP uses the\n\
         current server price source and intrinsic helper and is always labelled alongside the\n\
         reference values; neither is a promise of cash. Actual realization differs:\n\n\
         - Selling to Vault buyback applies existing buyback step-downs, margins and intake\n  \
           rules, so proceeds can be below FVM EV.\n\
         - Listing on Market incurs existing market fees/margins and price movement, so net\n  \
           proceeds can be below FVM EV and are not guaranteed to sell.\n\
         - Stickers and provenance never contribute to game math EV, and game outcomes award\n  \
           items only — never wallet credit, free cases or cash.\n\n\
         The EV calculator and UI disclose both the FVM-estimated EV and the rough buyback / fee\n\
         realization so players can compare odds against realistic proceeds.\n"
    );

    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}
