use super::{
    Quest, WeeklyRow, cash, filter_promo, filter_venue, loot_sku, obj, obj_filter, obj_value, q, xp,
};

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn weekly_missions() -> Vec<Quest> {
    let rows: Vec<WeeklyRow> = vec![
        (
            "weekly_trading_1",
            "Trading",
            "Five Dollar Club",
            "Bank $50 of realized profit this week.",
            vec![obj_value("realized_profit", 1, 5_000)],
            vec![
                xp(400),
                cash("market", 500),
                loot_sku("crate-4669_stack", 1, "Weekly mission crate."),
            ],
            900,
        ),
        (
            "weekly_trading_2",
            "Trading",
            "Ten Prints",
            "Complete ten public trades this week.",
            vec![obj_filter(
                "trade_count",
                10,
                filter_venue(&["market", "vault_retail"]),
            )],
            vec![xp(350), cash("market", 400)],
            900,
        ),
        (
            "weekly_trading_3",
            "Trading",
            "Hundred Dollar Week",
            "Bank $100 of realized profit this week.",
            vec![obj_value("realized_profit", 1, 10_000)],
            vec![
                xp(500),
                cash("market", 700),
                loot_sku("crate-4090_stack", 1, "Weekly capsule reward."),
            ],
            800,
        ),
        (
            "weekly_trading_4",
            "Trading",
            "One Big Print",
            "Execute a single trade worth at least $250.",
            vec![obj_value("trade_volume", 1, 25_000)],
            vec![xp(300), cash("market", 400)],
            800,
        ),
        (
            "weekly_trading_5",
            "Trading",
            "Churn It",
            "Bank $25 of profit and complete five trades.",
            vec![
                obj_value("realized_profit", 1, 2_500),
                obj_filter("trade_count", 5, filter_venue(&["market"])),
            ],
            vec![xp(450), cash("market", 600)],
            800,
        ),
        (
            "weekly_trading_6",
            "Trading",
            "Vault Flow",
            "Sell eight items to VAULT730 this week.",
            vec![obj("vault_buyback", 8)],
            vec![xp(350), cash("vault", 400)],
            800,
        ),
        (
            "weekly_trading_7",
            "Trading",
            "Deep Pockets",
            "Bank $150 of realized profit this week.",
            vec![obj_value("realized_profit", 1, 15_000)],
            vec![xp(600), cash("market", 1_000)],
            700,
        ),
        (
            "weekly_market_1",
            "Market Work",
            "Rest and Wait",
            "Place four resting orders and let them work.",
            vec![obj_filter("place_orders", 4, filter_venue(&["market"]))],
            vec![xp(300), cash("market", 300)],
            900,
        ),
        (
            "weekly_market_2",
            "Market Work",
            "Wish Granter",
            "Fulfill two Wanted ads this week.",
            vec![obj("wanted_fulfill", 2)],
            vec![xp(350), cash("vault", 400)],
            900,
        ),
        (
            "weekly_market_3",
            "Market Work",
            "Desk Trader",
            "Complete three Exchange trades with any partner.",
            vec![obj("exchange_trade", 3)],
            vec![xp(350), cash("vault", 400)],
            800,
        ),
        (
            "weekly_market_4",
            "Market Work",
            "Supplier",
            "Sell six items to VAULT730 this week.",
            vec![obj("vault_buyback", 6)],
            vec![xp(300), cash("vault", 350)],
            800,
        ),
        (
            "weekly_market_5",
            "Market Work",
            "Shelf Shopper",
            "Buy four items from VAULT730 this week.",
            vec![obj("vault_purchase", 4)],
            vec![xp(300), cash("vault", 350)],
            800,
        ),
        (
            "weekly_market_6",
            "Market Work",
            "Post and Wait",
            "Post two Wanted ads this week.",
            vec![obj("wanted_post", 2)],
            vec![xp(300), cash("vault", 300)],
            800,
        ),
        (
            "weekly_market_7",
            "Market Work",
            "Venue Hopper",
            "Complete six trades across Market, Vault and Exchange.",
            vec![obj_filter(
                "trade_count",
                6,
                filter_venue(&["market", "vault_retail", "exchange"]),
            )],
            vec![xp(400), cash("market", 500)],
            700,
        ),
        (
            "weekly_wild_1",
            "Wildcard",
            "Capsule Weekend",
            "Open five containers this week.",
            vec![obj("open_containers", 5)],
            vec![xp(400), cash("vault", 450)],
            900,
        ),
        (
            "weekly_wild_2",
            "Wildcard",
            "Contract Week",
            "Run one trade-up contract.",
            vec![obj("trade_up", 1)],
            vec![xp(400), cash("market", 450)],
            900,
        ),
        (
            "weekly_wild_3",
            "Wildcard",
            "Craft Night",
            "Apply three stickers this week.",
            vec![obj("apply_sticker", 3)],
            vec![xp(350), cash("market", 400)],
            800,
        ),
        (
            "weekly_wild_4",
            "Wildcard",
            "Sale Hunter",
            "Buy two items on promo this week.",
            vec![obj_filter("vault_purchase", 2, filter_promo())],
            vec![xp(400), cash("vault", 500)],
            800,
        ),
        (
            "weekly_wild_5",
            "Wildcard",
            "Armory Pickup",
            "Redeem one Armory offer this week.",
            vec![obj("armory_redeem", 1)],
            vec![xp(350), cash("vault", 400)],
            800,
        ),
        (
            "weekly_wild_6",
            "Wildcard",
            "Quiet Week",
            "Settle three quiet trades without a leak.",
            vec![obj("quiet_trade", 3)],
            vec![xp(450), cash("vault", 500)],
            700,
        ),
        (
            "weekly_wild_7",
            "Wildcard",
            "Call the Board",
            "Trade three prediction contracts this week.",
            vec![obj("prediction_trade", 3)],
            vec![xp(350), cash("vault", 400)],
            800,
        ),
    ];
    rows.into_iter()
        .map(
            |(id, family, title, description, objectives, rewards, weight)| {
                let mut quest = q(
                    id,
                    "weekly",
                    title,
                    description,
                    "weekly_board",
                    objectives,
                    rewards,
                );
                quest.reset_group = Some(String::from("weekly"));
                quest.visibility = String::from("auto");
                quest.weight_bps = weight;
                quest.tags = vec![format!("family-{family}")];
                quest
            },
        )
        .collect()
}

// Authored data table: many lines of content literals, not logic.
