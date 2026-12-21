use super::{Analyst, DivisionReward, ExternalFlow, LeagueDivision, NewsroomAuthor, RivalPool};

pub(super) fn rival_pools() -> Vec<RivalPool> {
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

pub(super) fn analysts() -> Vec<Analyst> {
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
pub(super) fn league_divisions() -> Vec<LeagueDivision> {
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

pub(super) fn newsroom_authors() -> Vec<NewsroomAuthor> {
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
pub(super) fn external_flows(difficulty: &str) -> Vec<ExternalFlow> {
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
