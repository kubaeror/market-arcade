//! `data/content/firms.json` — named bot firms and personas, rival pools,
//! analyst personas, league division metadata, newsroom authors, wire voice
//! snippets and external flow schedules.

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

/// Firms payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Firms {
    pub note: String,
    pub archetypes: Vec<Archetype>,
    pub firms: Vec<Firm>,
    pub rival_pools: Vec<RivalPool>,
    pub analysts: Vec<Analyst>,
    pub league_divisions: Vec<LeagueDivision>,
    pub newsroom_authors: Vec<NewsroomAuthor>,
    pub voices: Voices,
    pub external_flows: ExternalFlows,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archetype {
    pub id: String,
    pub name: String,
    pub description: String,
    pub typical_behavior: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Firm {
    pub id: String,
    pub name: String,
    pub archetype: String,
    pub initials: String,
    pub avatar_color: String,
    pub tagline: String,
    pub bio: String,
    /// Home categories (catalog category ids) the firm prefers.
    pub home_categories: Vec<String>,
    pub risk_profile: String,
    /// Initial capital tier from config.json `bots.capital_tiers`.
    pub capital_tier: u8,
    pub voice_tone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RivalPool {
    pub path: String,
    pub tier: u8,
    pub candidate_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Analyst {
    pub id: String,
    pub name: String,
    pub initials: String,
    pub avatar_color: String,
    pub style: String,
    pub home_categories: Vec<String>,
    pub tagline: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeagueDivision {
    pub id: String,
    pub name: String,
    pub color: String,
    pub order: u8,
    pub cohort_min: u8,
    pub cohort_max: u8,
    pub reward_table: Vec<DivisionReward>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DivisionReward {
    /// "champion" (1st), "top25" (top 25%), "promotion", "participation".
    pub tier: String,
    pub rewards: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsroomAuthor {
    pub id: String,
    pub name: String,
    pub desk: String,
    pub initials: String,
    pub avatar_color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Voices {
    pub unboxing_wire: Vec<String>,
    pub armory_wire: Vec<String>,
    pub liquidation_wire: Vec<String>,
    pub market_wire: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalFlows {
    pub casual: Vec<ExternalFlow>,
    pub standard: Vec<ExternalFlow>,
    pub hardcore: Vec<ExternalFlow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalFlow {
    pub id: String,
    pub kind: String,
    pub description: String,
    /// Cadence of the flow in game ms.
    pub cadence_ms: u64,
    pub amount_range_cents: Vec<i64>,
    /// house | bots | casual (recipient class).
    pub target: String,
    pub categories: Vec<String>,
}

/// Builds the committed firms content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Firms> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Firms {
            note: "Named bot firms and personas populate the world, the rankings, the rival system and the newsroom. Active counts per difficulty and capital tier ranges live in config.json bots; this file provides the named pools, division metadata and voice snippets.".to_owned(),
            archetypes: archetypes(),
            firms: firms(),
            rival_pools: rival_pools(),
            analysts: analysts(),
            league_divisions: league_divisions(),
            newsroom_authors: newsroom_authors(),
            voices: Voices {
                unboxing_wire: vec![
                    "{handle} just pulled {item} from {container}. The chat is losing it.".to_owned(),
                    "Case gods smiled on {handle}: {item} out of {container}.".to_owned(),
                    "A {rarity} pull for {handle}. {value} of luck, catalogued.".to_owned(),
                ],
                armory_wire: vec![
                    "Rotation #{n} is live: {theme}. {count} passes already activated.".to_owned(),
                    "Top redemption this rotation: {item} for {credits} credits.".to_owned(),
                    "Last-chance window: {item} leaves the rotation at the next cycle.".to_owned(),
                ],
                liquidation_wire: vec![
                    "{firm} enters liquidation. {lots} lots are heading to the desk.".to_owned(),
                    "Lot {lot} sold for {value}. The wreckage has owners.".to_owned(),
                    "Receivers confirm: {firm}'s books are closed. Former firm.".to_owned(),
                ],
                market_wire: vec![
                    "{author}: \"{comment}\"".to_owned(),
                    "BIG PRINT: {qty} {item} at {price} by {handle}.".to_owned(),
                    "Spread watch: {item} is trading {pct} off its reference.".to_owned(),
                ],
            },
            external_flows: ExternalFlows {
                casual: external_flows("casual"),
                standard: external_flows("standard"),
                hardcore: external_flows("hardcore"),
            },
        },
    }
}

fn archetypes() -> Vec<Archetype> {
    vec![
        Archetype {
            id: "market_maker".to_owned(),
            name: "Market Maker".to_owned(),
            description: "Liquidity houses quoting both sides around fair value.".to_owned(),
            typical_behavior: "Two-sided quotes, spread widening with volatility, inventory skew, rebuild depth after fills.".to_owned(),
        },
        Archetype {
            id: "flipper".to_owned(),
            name: "Flipper".to_owned(),
            description: "Trading houses living off spreads between Market, Vault and Steam Price.".to_owned(),
            typical_behavior: "Buy undervalued asks and promos, resell with margin, cut prices when cash runs short.".to_owned(),
        },
        Archetype {
            id: "sniper".to_owned(),
            name: "Sniper".to_owned(),
            description: "Fast reactive desks that take obvious opportunities in the first ticks.".to_owned(),
            typical_behavior: "Take asks far below fair value, buy limited promos, race the player with limited capital per tick.".to_owned(),
        },
        Archetype {
            id: "collector_fund".to_owned(),
            name: "Collector Fund".to_owned(),
            description: "Strong hands holding rare variants, patterns, floats and crafts.".to_owned(),
            typical_behavior: "Pay premiums for missing specimens, post Wanted ads, shrink the free float of rarities.".to_owned(),
        },
        Archetype {
            id: "whale".to_owned(),
            name: "Whale".to_owned(),
            description: "Big operators accumulating floats, running pumps and distributing into euphoria.".to_owned(),
            typical_behavior: "Accumulate, provoke momentum, sell into strength; occasionally bankrupt on failed pumps.".to_owned(),
        },
        Archetype {
            id: "casual_cohort".to_owned(),
            name: "Casual Cohort".to_owned(),
            description: "Aggregated regular players: the source of weekly drops and casual demand.".to_owned(),
            typical_behavior: "Weekly Care Packages, cheap listings, capsule buys, promo reactions, budget cart logic.".to_owned(),
        },
        Archetype {
            id: "unboxer_alchemist".to_owned(),
            name: "Unboxer & Alchemist".to_owned(),
            description: "Container openers and trade-up chemists chasing positive EV.".to_owned(),
            typical_behavior: "Open when EV is positive, run 10-to-1 and 5-to-1 contracts, sell results into demand.".to_owned(),
        },
    ]
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn firms() -> Vec<Firm> {
    vec![
        firm(
            "nova_liquidity_group",
            "Nova Liquidity Group",
            "market_maker",
            "NL",
            "#2e5d8f",
            "Depth in every active SKU, weather in none.",
            "The oldest quoting house on the floor. Nova's spreads set the mood for the whole market.",
            &["rifles", "pistols"],
            "balanced",
            4,
            "calm",
        ),
        firm(
            "meridian_desk",
            "Meridian Desk",
            "market_maker",
            "MD",
            "#4a6fa5",
            "We make the price, you make the decision.",
            "A mid-size liquidity desk known for deep books in mid-tier skins and fast refills after fills.",
            &["smgs", "heavy"],
            "balanced",
            3,
            "measured",
        ),
        firm(
            "anchor_capital",
            "Anchor Capital",
            "market_maker",
            "AC",
            "#3f5c74",
            "Anchored to fair value, always.",
            "Value-oriented market maker that widens slowly in stress and tightens fast in calm.",
            &["rifles", "cases_capsules"],
            "conservative",
            3,
            "steady",
        ),
        firm(
            "tide_market",
            "Tide Market",
            "market_maker",
            "TM",
            "#2e6e8f",
            "Two-sided since Tuesday. Every Tuesday.",
            "A cheerful quoting desk with a soft spot for pistol and SMG books.",
            &["pistols", "smgs"],
            "balanced",
            2,
            "friendly",
        ),
        firm(
            "snipe_and_co",
            "Snipe & Co.",
            "flipper",
            "SC",
            "#c2703d",
            "Buy the dip, sell the banner.",
            "Snipe Hale's own house: fast flips on promos and mispriced asks. The deal feed starts here.",
            &["pistols", "smgs"],
            "aggressive",
            2,
            "rat-a-tat",
        ),
        firm(
            "two_way_traders",
            "Two-Way Traders",
            "flipper",
            "TT",
            "#8f7ac2",
            "Both sides, one margin.",
            "A flip house that trades the Market-Vault spread and cuts fast when cash is short.",
            &["rifles", "stickers"],
            "balanced",
            2,
            "brisk",
        ),
        firm(
            "spread_runners",
            "Spread Runners",
            "flipper",
            "SR",
            "#3aa17e",
            "The spread never sleeps.",
            "Specialists in cross-venue flips with a taste for container and key arbitrage.",
            &["cases_capsules", "keys"],
            "aggressive",
            2,
            "quick",
        ),
        firm(
            "daybreak_flips",
            "Daybreak Flips",
            "flipper",
            "DF",
            "#d18a2a",
            "Open the day, close the spread.",
            "Morning-cycle flippers who buy overnight dips and sell the opening push.",
            &["pistols", "smgs"],
            "balanced",
            1,
            "bright",
        ),
        firm(
            "pocket_change_co",
            "Pocket Change Co.",
            "flipper",
            "PC",
            "#c9a227",
            "Small margins, big counts.",
            "High-volume flippers of cheap skins and stickers; always near the checkout.",
            &["stickers", "smgs"],
            "balanced",
            1,
            "chatty",
        ),
        firm(
            "vantage_point",
            "Vantage Point",
            "sniper",
            "VP",
            "#6b3f7a",
            "First tick wins.",
            "A sniper desk with limited capital and perfect timing on obvious misprices.",
            &["rifles", "pistols"],
            "aggressive",
            2,
            "terse",
        ),
        firm(
            "reaction_house",
            "Reaction House",
            "sniper",
            "RH",
            "#9c5a2e",
            "We saw it first.",
            "Speed specialists who race promos and resting bid mistakes before the crowd loads.",
            &["cases_capsules", "keys"],
            "aggressive",
            1,
            "clipped",
        ),
        firm(
            "blink_and_co",
            "Blink & Co.",
            "sniper",
            "BC",
            "#a3415c",
            "Blink and it's ours.",
            "The smallest and fastest sniper on the floor; usually out of capital by mid-day.",
            &["stickers", "pistols"],
            "aggressive",
            1,
            "electric",
        ),
        firm(
            "redline_syndicate",
            "Redline Syndicate",
            "collector_fund",
            "RS",
            "#a3415c",
            "Every float has a home.",
            "Dr. Iris Chen's collector fund: strong hands for rare patterns, floats and crafts.",
            &["rifles", "collectibles"],
            "conservative",
            4,
            "precise",
        ),
        firm(
            "okao_gallery",
            "Okafor Gallery",
            "collector_fund",
            "OG",
            "#9c5a2e",
            "Crafts belong in frames.",
            "Mira Okafor's gallery fund, built around four-of-a-kind crafts and capsule rarities.",
            &["stickers", "collectibles"],
            "conservative",
            3,
            "warm",
        ),
        firm(
            "maelstrom_capital",
            "Maelstrom Capital",
            "whale",
            "MC",
            "#6b3f7a",
            "The float is ours until it isn't.",
            "Viktor Orlov's operation: big accumulations, loud pumps, patient distribution.",
            &["rifles", "pistols"],
            "aggressive",
            4,
            "gravel",
        ),
        firm(
            "keelhaul_fund",
            "Keelhaul Fund",
            "collector_fund",
            "KF",
            "#2f6e63",
            "Deep holds, deeper pockets.",
            "A collector fund that hoards Covert and Classified rifles and almost never sells cheap.",
            &["rifles"],
            "conservative",
            3,
            "slow",
        ),
        firm(
            "silver_lining_collective",
            "Silver Lining Collective",
            "collector_fund",
            "SL",
            "#b9b9c4",
            "The rarest corner of the case.",
            "Small-time collectors of souvenir packages and pins, patient and polite.",
            &["collectibles", "cases_capsules"],
            "conservative",
            1,
            "quiet",
        ),
        firm(
            "hammerhead_trades",
            "Hammerhead Trades",
            "whale",
            "HT",
            "#7d6a3a",
            "Heavy in, heavier out.",
            "A blunt whale that corners mid-cap SKUs and exits with volume, market be damned.",
            &["smgs", "heavy"],
            "aggressive",
            3,
            "loud",
        ),
        firm(
            "undertow_capital",
            "Undertow Capital",
            "whale",
            "UC",
            "#22303a",
            "The pull you never see coming.",
            "A quiet whale that accumulates slowly and dumps in single afternoons.",
            &["gloves", "knives"],
            "aggressive",
            4,
            "low",
        ),
        firm(
            "weekend_warriors",
            "Weekend Warriors",
            "casual_cohort",
            "WW",
            "#3aa17e",
            "Saturday money, Sunday regrets.",
            "A casual cohort that buys shiny rifles on weekends and sells them Monday.",
            &["rifles", "pistols"],
            "balanced",
            1,
            "casual",
        ),
        firm(
            "lunch_break_traders",
            "Lunch Break Traders",
            "casual_cohort",
            "LB",
            "#5c7a4f",
            "Twelve minutes of market wisdom.",
            "Office workers trading on breaks; reliable flow for cheap skins and cases.",
            &["cases_capsules", "stickers"],
            "balanced",
            1,
            "easy",
        ),
        firm(
            "capsule_collectors",
            "Capsule Collectors",
            "casual_cohort",
            "CC",
            "#d18a2a",
            "One more capsule. Okay, two.",
            "A casual cohort that opens capsules for fun and sells the commons cheap.",
            &["cases_capsules", "stickers"],
            "balanced",
            1,
            "cheerful",
        ),
        firm(
            "friday_night_lobby",
            "Friday Night Lobby",
            "casual_cohort",
            "FN",
            "#8f7ac2",
            "The lobby opens cases Friday.",
            "A social cohort whose weekly case openings flood the market every Friday.",
            &["cases_capsules", "keys"],
            "balanced",
            1,
            "social",
        ),
        firm(
            "casewright_alchemy",
            "Casewright Alchemy",
            "unboxer_alchemist",
            "CA",
            "#5c7a4f",
            "Ten in, one out, EV out.",
            "Boris Volkov's operation: spreadsheet-grade unboxing and contract chemistry.",
            &["cases_capsules", "keys"],
            "balanced",
            3,
            "methodical",
        ),
        firm(
            "hatch_labs",
            "Hatch Labs",
            "unboxer_alchemist",
            "HL",
            "#4b4b52",
            "We open the curve.",
            "Data-driven unboxers who scale openings with EV and flood markets with results.",
            &["cases_capsules"],
            "balanced",
            2,
            "clinical",
        ),
        firm(
            "forge_and_five",
            "Forge & Five",
            "unboxer_alchemist",
            "FF",
            "#7d6a3a",
            "Five Covert, one dream.",
            "Covert contract specialists chasing knives and gloves with strict budget rules.",
            &["knives", "gloves"],
            "aggressive",
            3,
            "intense",
        ),
        firm(
            "keymaster_holdings",
            "Keymaster Holdings",
            "unboxer_alchemist",
            "KH",
            "#c9a227",
            "Keys are just options with teeth.",
            "Key and case arbitrageurs who also run bulk trade-ups on cheap rarities.",
            &["keys", "cases_capsules"],
            "balanced",
            2,
            "dry",
        ),
        firm(
            "second_chance_alchemy",
            "Second Chance Alchemy",
            "unboxer_alchemist",
            "SA",
            "#2f6e63",
            "Yesterday's pulls, today's inputs.",
            "Budget alchemists buying flood commons for contracts nobody else wants.",
            &["stickers", "smgs"],
            "aggressive",
            1,
            "scrappy",
        ),
    ]
}

// Authored data-row builder: one parameter per column of the table.
#[allow(clippy::too_many_arguments)]
fn firm(
    id: &str,
    name: &str,
    archetype: &str,
    initials: &str,
    avatar_color: &str,
    tagline: &str,
    bio: &str,
    home_categories: &[&str],
    risk_profile: &str,
    capital_tier: u8,
    voice_tone: &str,
) -> Firm {
    Firm {
        id: id.to_owned(),
        name: name.to_owned(),
        archetype: archetype.to_owned(),
        initials: initials.to_owned(),
        avatar_color: avatar_color.to_owned(),
        tagline: tagline.to_owned(),
        bio: bio.to_owned(),
        home_categories: home_categories.iter().map(|c| (*c).to_owned()).collect(),
        risk_profile: risk_profile.to_owned(),
        capital_tier,
        voice_tone: voice_tone.to_owned(),
    }
}

fn rival_pools() -> Vec<RivalPool> {
    vec![
        pool(
            "architect",
            1,
            &["daybreak_flips", "pocket_change_co", "tide_market"],
        ),
        pool(
            "architect",
            2,
            &["two_way_traders", "spread_runners", "meridian_desk"],
        ),
        pool(
            "architect",
            3,
            &[
                "anchor_capital",
                "hammerhead_trades",
                "nova_liquidity_group",
            ],
        ),
        pool(
            "curator",
            1,
            &[
                "silver_lining_collective",
                "capsule_collectors",
                "keymaster_holdings",
            ],
        ),
        pool(
            "curator",
            2,
            &["keelhaul_fund", "forge_and_five", "second_chance_alchemy"],
        ),
        pool(
            "curator",
            3,
            &["okao_gallery", "redline_syndicate", "casewright_alchemy"],
        ),
        pool(
            "syndicate",
            1,
            &["blink_and_co", "reaction_house", "friday_night_lobby"],
        ),
        pool(
            "syndicate",
            2,
            &["hammerhead_trades", "vantage_point", "two_way_traders"],
        ),
        pool(
            "syndicate",
            3,
            &["undertow_capital", "maelstrom_capital", "keelhaul_fund"],
        ),
        pool(
            "signal",
            1,
            &["weekend_warriors", "lunch_break_traders", "tide_market"],
        ),
        pool(
            "signal",
            2,
            &["hatch_labs", "spread_runners", "meridian_desk"],
        ),
        pool(
            "signal",
            3,
            &[
                "nova_liquidity_group",
                "anchor_capital",
                "redline_syndicate",
            ],
        ),
    ]
}

fn pool(path: &str, tier: u8, candidate_ids: &[&str]) -> RivalPool {
    RivalPool {
        path: path.to_owned(),
        tier,
        candidate_ids: candidate_ids.iter().map(|id| (*id).to_owned()).collect(),
    }
}

fn analysts() -> Vec<Analyst> {
    vec![
        analyst(
            "analyst_selene",
            "Selene Cross",
            "SC",
            "#7fb2e5",
            "bullish",
            &["rifles", "knives"],
            "The cycle always turns up.",
        ),
        analyst(
            "analyst_dorian",
            "Dorian Frost",
            "DF",
            "#8fc8e8",
            "bearish",
            &["cases_capsules", "stickers"],
            "Every rally has a last buyer.",
        ),
        analyst(
            "analyst_priya",
            "Priya Nair",
            "PN",
            "#c39bd1",
            "value",
            &["pistols", "smgs"],
            "Fair value or nothing.",
        ),
        analyst(
            "analyst_marcus",
            "Marcus Vale",
            "MV",
            "#a8c98f",
            "momentum",
            &["knives", "gloves"],
            "The trend is the only edge.",
        ),
        analyst(
            "analyst_inez",
            "Inez Soto",
            "IS",
            "#f5cf7e",
            "neutral",
            &["collectibles", "keys"],
            "It depends. Here is why.",
        ),
        analyst(
            "analyst_otso",
            "Otso Kivi",
            "OK",
            "#b9b9c4",
            "neutral",
            &["heavy", "rifles"],
            "Volume first, narrative second.",
        ),
    ]
}

fn analyst(
    id: &str,
    name: &str,
    initials: &str,
    avatar_color: &str,
    style: &str,
    home_categories: &[&str],
    tagline: &str,
) -> Analyst {
    Analyst {
        id: id.to_owned(),
        name: name.to_owned(),
        initials: initials.to_owned(),
        avatar_color: avatar_color.to_owned(),
        style: style.to_owned(),
        home_categories: home_categories.iter().map(|c| (*c).to_owned()).collect(),
        tagline: tagline.to_owned(),
    }
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn league_divisions() -> Vec<LeagueDivision> {
    vec![
        division(
            "bronze",
            "Bronze",
            "#a97142",
            1,
            20,
            30,
            &[
                ("top25", &["Division badge", "Gazette table entry"]),
                ("promotion", &["Promotion badge"]),
            ],
        ),
        division(
            "silver",
            "Silver",
            "#b9b9c4",
            2,
            20,
            30,
            &[
                ("top25", &["Division badge", "Gazette table entry"]),
                ("promotion", &["Promotion badge"]),
            ],
        ),
        division(
            "gold",
            "Gold",
            "#c9a227",
            3,
            20,
            30,
            &[
                ("top25", &["Division badge", "Gazette table entry"]),
                ("promotion", &["Promotion badge"]),
            ],
        ),
        division(
            "platinum",
            "Platinum",
            "#7fb2e5",
            4,
            20,
            30,
            &[
                ("top25", &["Division badge", "Gazette table entry"]),
                ("promotion", &["Promotion badge"]),
            ],
        ),
        division(
            "diamond",
            "Diamond",
            "#8fc8e8",
            5,
            20,
            30,
            &[
                ("top25", &["Division badge", "Gazette table entry"]),
                ("promotion", &["Promotion badge"]),
            ],
        ),
        division(
            "vault_elite",
            "Vault Elite",
            "#5dd6c8",
            6,
            20,
            30,
            &[
                (
                    "champion",
                    &[
                        "Vault Champion title",
                        "Champion banner",
                        "Hall of Fame entry",
                    ],
                ),
                ("top25", &["Division badge", "Gazette table entry"]),
            ],
        ),
    ]
}

fn division(
    id: &str,
    name: &str,
    color: &str,
    order: u8,
    cohort_min: u8,
    cohort_max: u8,
    rewards: &[(&str, &[&str])],
) -> LeagueDivision {
    LeagueDivision {
        id: id.to_owned(),
        name: name.to_owned(),
        color: color.to_owned(),
        order,
        cohort_min,
        cohort_max,
        reward_table: rewards
            .iter()
            .map(|(tier, entries)| DivisionReward {
                tier: (*tier).to_owned(),
                rewards: entries.iter().map(|entry| (*entry).to_owned()).collect(),
            })
            .collect(),
    }
}

fn newsroom_authors() -> Vec<NewsroomAuthor> {
    vec![
        author("desk_vault", "VAULT730 Desk", "gazette", "V7", "#c9a227"),
        author("desk_market", "Market Wire", "market_wire", "MW", "#7fb2e5"),
        author(
            "desk_unboxing",
            "Unboxing Wire",
            "unboxing_wire",
            "UW",
            "#3aa17e",
        ),
        author("desk_armory", "Armory Wire", "armory_wire", "AW", "#5dd6c8"),
        author(
            "desk_liquidation",
            "Liquidation Wire",
            "liquidation_wire",
            "LW",
            "#7d6a3a",
        ),
        author(
            "desk_opinion",
            "Column: The Quiet Ledger",
            "gazette",
            "QL",
            "#b9b9c4",
        ),
    ]
}

fn author(id: &str, name: &str, desk: &str, initials: &str, avatar_color: &str) -> NewsroomAuthor {
    NewsroomAuthor {
        id: id.to_owned(),
        name: name.to_owned(),
        desk: desk.to_owned(),
        initials: initials.to_owned(),
        avatar_color: avatar_color.to_owned(),
    }
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn external_flows(difficulty: &str) -> Vec<ExternalFlow> {
    match difficulty {
        "casual" => vec![
            flow(
                "flow_casual_wholesale",
                "wholesale_supply",
                "Weekly wholesale stock allocation for the house.",
                604_800_000,
                &[300_000, 500_000],
                "house",
                &["cases_capsules", "stickers"],
            ),
            flow(
                "flow_casual_bot_income",
                "bot_income",
                "External income for bot firms.",
                259_200_000,
                &[50_000, 120_000],
                "bots",
                &[],
            ),
            flow(
                "flow_casual_drops",
                "casual_drops",
                "Weekly casual cohort drops and listings.",
                604_800_000,
                &[80_000, 160_000],
                "casual",
                &["stickers", "cases_capsules"],
            ),
            flow(
                "flow_casual_recap",
                "house_recapitalization",
                "House treasury recapitalization.",
                21_600_000,
                &[100_000, 200_000],
                "house",
                &[],
            ),
            flow(
                "flow_casual_demand",
                "external_demand",
                "External consumer demand at the storefront.",
                86_400_000,
                &[40_000, 90_000],
                "house",
                &["rifles", "pistols"],
            ),
        ],
        "hardcore" => vec![
            flow(
                "flow_hardcore_wholesale",
                "wholesale_supply",
                "Thinner wholesale allocations for the house.",
                604_800_000,
                &[120_000, 240_000],
                "house",
                &["cases_capsules", "stickers"],
            ),
            flow(
                "flow_hardcore_bot_income",
                "bot_income",
                "External income for bot firms.",
                259_200_000,
                &[20_000, 50_000],
                "bots",
                &[],
            ),
            flow(
                "flow_hardcore_drops",
                "casual_drops",
                "Weekly casual cohort drops and listings.",
                604_800_000,
                &[30_000, 70_000],
                "casual",
                &["stickers", "cases_capsules"],
            ),
            flow(
                "flow_hardcore_recap",
                "house_recapitalization",
                "Slower house treasury recapitalization.",
                86_400_000,
                &[40_000, 80_000],
                "house",
                &[],
            ),
            flow(
                "flow_hardcore_demand",
                "external_demand",
                "External consumer demand at the storefront.",
                86_400_000,
                &[15_000, 35_000],
                "house",
                &["rifles", "pistols"],
            ),
        ],
        _ => vec![
            flow(
                "flow_std_wholesale",
                "wholesale_supply",
                "Weekly wholesale stock allocation for the house.",
                604_800_000,
                &[200_000, 350_000],
                "house",
                &["cases_capsules", "stickers"],
            ),
            flow(
                "flow_std_bot_income",
                "bot_income",
                "External income for bot firms.",
                259_200_000,
                &[35_000, 80_000],
                "bots",
                &[],
            ),
            flow(
                "flow_std_drops",
                "casual_drops",
                "Weekly casual cohort drops and listings.",
                604_800_000,
                &[50_000, 110_000],
                "casual",
                &["stickers", "cases_capsules"],
            ),
            flow(
                "flow_std_recap",
                "house_recapitalization",
                "House treasury recapitalization.",
                43_200_000,
                &[60_000, 130_000],
                "house",
                &[],
            ),
            flow(
                "flow_std_demand",
                "external_demand",
                "External consumer demand at the storefront.",
                86_400_000,
                &[25_000, 60_000],
                "house",
                &["rifles", "pistols"],
            ),
        ],
    }
}

fn flow(
    id: &str,
    kind: &str,
    description: &str,
    cadence_ms: u64,
    amount_range_cents: &[i64],
    target: &str,
    categories: &[&str],
) -> ExternalFlow {
    ExternalFlow {
        id: id.to_owned(),
        kind: kind.to_owned(),
        description: description.to_owned(),
        cadence_ms,
        amount_range_cents: amount_range_cents.to_vec(),
        target: target.to_owned(),
        categories: categories.iter().map(|c| (*c).to_owned()).collect(),
    }
}

/// Serializes the firms envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("firms serialize")
}
