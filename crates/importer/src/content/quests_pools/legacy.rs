use super::{
    ChallengeRow, Quest, cash, filter_event, filter_rarity, filter_source, obj, obj_filter,
    obj_filter_value, obj_value, q, title_reward, xp,
};

#[allow(clippy::too_many_lines)]
pub(super) fn legacy_contracts() -> Vec<Quest> {
    let rows: Vec<ChallengeRow> = vec![
        (
            "legacy_1",
            "The Long Run",
            "Bank $500 of realized profit over a full market cycle.",
            vec![obj_value("realized_profit", 1, 50_000)],
            vec![cash("market", 3_000), xp(1_500)],
        ),
        (
            "legacy_2",
            "A Quiet Fortune",
            "Settle twenty quiet trades without a single leak.",
            vec![obj("quiet_trade", 20)],
            vec![cash("vault", 3_000), xp(1_500)],
        ),
        (
            "legacy_3",
            "The Collection",
            "Hold three Covert-tier skins at once.",
            vec![obj_filter(
                "acquire_item",
                3,
                filter_rarity("rarity_ancient_weapon"),
            )],
            vec![cash("market", 2_500), xp(1_200)],
        ),
        (
            "legacy_4",
            "Cycle Master",
            "Bank $50 of realized profit on Armory-sourced items.",
            vec![obj_filter_value(
                "realized_profit",
                1,
                filter_source("armory"),
                5_000,
            )],
            vec![cash("vault", 2_500), xp(1_200)],
        ),
        (
            "legacy_5",
            "The Liquidator",
            "Bank $200 of realized profit on liquidation-sourced items.",
            vec![obj_filter_value(
                "realized_profit",
                1,
                filter_source("liquidation"),
                20_000,
            )],
            vec![cash("market", 2_500), xp(1_200)],
        ),
        (
            "legacy_6",
            "Top of the League",
            "Join the league and reach a net worth of $5,000.",
            vec![obj("league_join", 1), obj_value("net_worth", 1, 500_000)],
            vec![cash("market", 3_000), xp(1_500)],
        ),
        (
            "legacy_7",
            "Survive the Storm",
            "Trade through a market panic and bank $100 of profit despite it.",
            vec![
                obj_filter("witness_event", 1, filter_event(&["market_panic"])),
                obj_value("realized_profit", 1, 10_000),
            ],
            vec![cash("market", 2_500), xp(1_200)],
        ),
        (
            "legacy_8",
            "Thirty Percent",
            "Hold 30% of a SKU's estimated float.",
            vec![obj("hold_float_percent", 30)],
            vec![cash("market", 3_000), xp(1_500)],
        ),
        (
            "legacy_9",
            "The Corner King",
            "Hold 50% of a SKU's estimated float — a corner the whole floor can see.",
            vec![obj("hold_float_percent", 50)],
            vec![
                cash("market", 4_000),
                xp(2_000),
                title_reward("title_corner_king"),
            ],
        ),
        (
            "legacy_10",
            "Vault Legend",
            "Reach a net worth of $10,000 in fair value.",
            vec![obj_value("net_worth", 1, 1_000_000)],
            vec![
                cash("market", 5_000),
                xp(3_000),
                title_reward("title_vault_legend"),
            ],
        ),
    ];
    rows.into_iter()
        .map(|(id, title, description, objectives, rewards)| {
            let mut quest = q(
                id,
                "legacy",
                title,
                description,
                "legacy_board",
                objectives,
                rewards,
            );
            quest.visibility = String::from("board");
            // Only event-accumulated legacy contracts are repeatable; live-state
            // objectives would re-complete instantly on every accept→claim cycle.
            quest.repeatable = !quest
                .objectives
                .iter()
                .chain(quest.optional_objectives.iter())
                .any(|objective| {
                    domain::enums::ObjectiveKind::parse(&objective.kind)
                        .is_ok_and(domain::enums::ObjectiveKind::is_live_state)
                });
            quest.weight_bps = 1_000;
            quest
        })
        .collect()
}
