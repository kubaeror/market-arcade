//! Recurring quest pools: weekly missions (21), daily contracts (30),
//! path job boards (8 per path), Armory challenges (14) and Legacy
//! contracts (10).

use super::{
    Quest, cash, credits_reward, filter_article, filter_category, filter_container_kind,
    filter_event, filter_promo, filter_source, filter_sticker_count, filter_venue, loot_sku, obj,
    obj_filter, obj_filter_value, obj_value, q, title_reward, trust_reward, xp,
};
use crate::content::quests::filter_rarity;

/// Weekly mission pool row: id, family, title, description, objectives, rewards, weight.
type WeeklyRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Vec<super::Objective>,
    Vec<super::Reward>,
    u64,
);
/// Daily contract pool row: id, giver, title, description, objectives, rewards.
type DailyRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Vec<super::Objective>,
    Vec<super::Reward>,
);
/// Path job pool row: id, path, giver, title, description, objectives, rewards.
type JobRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Vec<super::Objective>,
    Vec<super::Reward>,
);
/// Armory challenge / Legacy contract pool row: id, title, description, objectives, rewards.
type ChallengeRow = (
    &'static str,
    &'static str,
    &'static str,
    Vec<super::Objective>,
    Vec<super::Reward>,
);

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
#[allow(clippy::too_many_lines)]
pub(super) fn daily_contracts() -> Vec<Quest> {
    let rows: Vec<DailyRow> = vec![
        (
            "daily_1",
            "daily_board",
            "Daily Flip",
            "Bank $5 of realized profit before the day ends.",
            vec![obj_value("realized_profit", 1, 500)],
            vec![cash("market", 150), xp(80)],
        ),
        (
            "daily_2",
            "daily_board",
            "Shelf Duty",
            "Buy two items from VAULT730 today.",
            vec![obj("vault_purchase", 2)],
            vec![cash("vault", 150), xp(80)],
        ),
        (
            "daily_3",
            "daily_board",
            "Feed the Vault",
            "Sell three items to VAULT730 today.",
            vec![obj("vault_buyback", 3)],
            vec![cash("vault", 150), xp(80)],
        ),
        (
            "daily_4",
            "daily_board",
            "Three Prints",
            "Complete three public trades today.",
            vec![obj_filter(
                "trade_count",
                3,
                filter_venue(&["market", "vault_retail"]),
            )],
            vec![cash("market", 150), xp(80)],
        ),
        (
            "daily_5",
            "daily_board",
            "Crack Two",
            "Open two containers today.",
            vec![obj("open_containers", 2)],
            vec![cash("vault", 150), xp(80)],
        ),
        (
            "daily_6",
            "daily_board",
            "Wish of the Day",
            "Fulfill one Wanted ad today.",
            vec![obj("wanted_fulfill", 1)],
            vec![cash("vault", 150), xp(80)],
        ),
        (
            "daily_7",
            "daily_board",
            "Leave Two Offers",
            "Place two resting orders today.",
            vec![obj_filter("place_orders", 2, filter_venue(&["market"]))],
            vec![cash("market", 120), xp(60)],
        ),
        (
            "daily_8",
            "daily_board",
            "Desk Visit",
            "Complete one Exchange trade today.",
            vec![obj("exchange_trade", 1)],
            vec![cash("vault", 150), xp(80)],
        ),
        (
            "daily_9",
            "daily_board",
            "Promo Catch",
            "Buy one item on promo today.",
            vec![obj_filter("vault_purchase", 1, filter_promo())],
            vec![cash("vault", 180), xp(90)],
        ),
        (
            "daily_10",
            "daily_board",
            "Ten Into One",
            "Run one trade-up contract today.",
            vec![obj("trade_up", 1)],
            vec![cash("market", 200), xp(100)],
        ),
        (
            "daily_11",
            "daily_board",
            "Sticker Break",
            "Apply two stickers today.",
            vec![obj("apply_sticker", 2)],
            vec![cash("market", 120), xp(60)],
        ),
        (
            "daily_12",
            "daily_board",
            "Quiet Errand",
            "Settle one quiet trade without a leak.",
            vec![obj("quiet_trade", 1)],
            vec![cash("vault", 200), xp(100)],
        ),
        (
            "daily_13",
            "daily_board",
            "Two Contracts",
            "Trade two prediction contracts today.",
            vec![obj("prediction_trade", 2)],
            vec![cash("vault", 150), xp(80)],
        ),
        (
            "daily_14",
            "daily_board",
            "Fifteen Today",
            "Bank $15 of realized profit today.",
            vec![obj_value("realized_profit", 1, 1_500)],
            vec![cash("market", 200), xp(100)],
        ),
        (
            "daily_15",
            "daily_board",
            "Rifle Business",
            "Complete two rifle trades today.",
            vec![obj_filter("trade_count", 2, filter_category("rifles"))],
            vec![cash("market", 150), xp(80)],
        ),
        (
            "daily_16",
            "daily_board",
            "Sticker Flow",
            "Complete two sticker trades today.",
            vec![obj_filter("trade_count", 2, filter_category("stickers"))],
            vec![cash("market", 120), xp(60)],
        ),
        (
            "daily_17",
            "daily_board",
            "Keyed Open",
            "Open one keyed case today.",
            vec![obj_filter(
                "open_containers",
                1,
                filter_container_kind("case"),
            )],
            vec![cash("vault", 150), xp(80)],
        ),
        (
            "daily_18",
            "daily_board",
            "Five Credits",
            "Earn five Armory Credits today.",
            vec![obj("armory_credits", 5)],
            vec![credits_reward(2), xp(60)],
        ),
        (
            "daily_19",
            "daily_board",
            "Armory Run",
            "Redeem one Armory offer today.",
            vec![obj("armory_redeem", 1)],
            vec![cash("vault", 150), xp(80)],
        ),
        (
            "daily_20",
            "daily_board",
            "Lot Pick",
            "Buy one lot today.",
            vec![obj("lot_buy", 1)],
            vec![cash("vault", 200), xp(100)],
        ),
        (
            "daily_21",
            "daily_board",
            "Close the Line",
            "Repay one credit line today.",
            vec![obj("credit_repay", 1)],
            vec![cash("market", 150), xp(80)],
        ),
        (
            "daily_22",
            "daily_board",
            "Tidy Up",
            "File three items into lockers today.",
            vec![obj("place_locker", 3)],
            vec![cash("market", 100), xp(50)],
        ),
        (
            "daily_23",
            "daily_board",
            "Seven Fifty",
            "Reach a net worth of $750.",
            vec![obj_value("net_worth", 1, 75_000)],
            vec![cash("market", 150), xp(80)],
        ),
        (
            "daily_24",
            "daily_board",
            "Post a Wish",
            "Post one Wanted ad today.",
            vec![obj("wanted_post", 1)],
            vec![cash("vault", 120), xp(60)],
        ),
        (
            "daily_25",
            "daily_board",
            "Three Digits",
            "Execute a single trade worth at least $100.",
            vec![obj_value("trade_volume", 1, 10_000)],
            vec![cash("market", 150), xp(80)],
        ),
        (
            "daily_26",
            "daily_board",
            "Small Corner",
            "Hold 3% of any SKU's estimated float.",
            vec![obj("hold_float_percent", 3)],
            vec![cash("market", 150), xp(80)],
        ),
        (
            "daily_27",
            "daily_board",
            "Five to the Vault",
            "Sell five items to VAULT730 today.",
            vec![obj("vault_buyback", 5)],
            vec![cash("vault", 180), xp(90)],
        ),
        (
            "daily_28",
            "daily_board",
            "Full Loop",
            "Complete three trades across Market and Vault today.",
            vec![obj_filter(
                "trade_count",
                3,
                filter_venue(&["market", "vault_retail", "vault_buyback"]),
            )],
            vec![cash("market", 150), xp(80)],
        ),
        (
            "daily_29",
            "daily_board",
            "One Contract",
            "Trade one prediction contract today.",
            vec![obj("prediction_trade", 1)],
            vec![cash("vault", 120), xp(60)],
        ),
        (
            "daily_30",
            "daily_board",
            "Morning Paper",
            "Read two newsroom articles today.",
            vec![obj_filter(
                "read_article",
                2,
                filter_article("newsroom_headlines"),
            )],
            vec![cash("market", 100), xp(50)],
        ),
    ];
    rows.into_iter()
        .map(|(id, giver, title, description, objectives, rewards)| {
            let mut quest = q(id, "daily", title, description, giver, objectives, rewards);
            quest.reset_group = Some(String::from("daily"));
            quest.visibility = String::from("board");
            quest.time_limit_ms = Some(86_400_000);
            quest.weight_bps = 1_000;
            quest
        })
        .collect()
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn jobs() -> Vec<Quest> {
    let rows: Vec<JobRow> = vec![
        (
            "job_architect_1",
            "architect",
            "mara_voss",
            "Quote the Book",
            "Rest three orders and keep them alive until they trade or you cancel.",
            vec![obj_filter("place_orders", 3, filter_venue(&["market"]))],
            vec![cash("market", 400), trust_reward("mara_voss", 100), xp(200)],
        ),
        (
            "job_architect_2",
            "architect",
            "mara_voss",
            "Spread Income",
            "Bank $30 of realized profit from two-sided trading.",
            vec![obj_value("realized_profit", 1, 3_000)],
            vec![cash("market", 500), trust_reward("mara_voss", 100), xp(200)],
        ),
        (
            "job_architect_3",
            "architect",
            "elias_ward",
            "Lot to Profit",
            "Buy one liquidation lot and bank $15 of profit on it.",
            vec![
                obj_filter("lot_buy", 1, filter_source("liquidation")),
                obj_value("realized_profit", 1, 1_500),
            ],
            vec![cash("vault", 600), trust_reward("elias_ward", 150), xp(250)],
        ),
        (
            "job_architect_4",
            "architect",
            "mara_voss",
            "Block Run",
            "Move one block through the Liquidity Desk.",
            vec![obj_filter("trade_count", 1, filter_venue(&["otc"]))],
            vec![cash("market", 500), trust_reward("mara_voss", 150), xp(250)],
        ),
        (
            "job_architect_5",
            "architect",
            "mina_park",
            "Intake Helper",
            "Sell six items to VAULT730 while intake is open.",
            vec![obj("vault_buyback", 6)],
            vec![cash("vault", 400), trust_reward("mina_park", 100), xp(200)],
        ),
        (
            "job_architect_6",
            "architect",
            "mara_voss",
            "Five Quotes",
            "Keep five resting orders alive at once.",
            vec![obj_filter("place_orders", 5, filter_venue(&["market"]))],
            vec![cash("market", 500), trust_reward("mara_voss", 150), xp(250)],
        ),
        (
            "job_architect_7",
            "architect",
            "mina_park",
            "Promo Architect",
            "Buy two promo items and hold them through the sale window.",
            vec![obj_filter("vault_purchase", 2, filter_promo())],
            vec![cash("vault", 400), trust_reward("mina_park", 150), xp(200)],
        ),
        (
            "job_architect_8",
            "architect",
            "mara_voss",
            "Four Figures",
            "Reach a net worth of $1,000.",
            vec![obj_value("net_worth", 1, 100_000)],
            vec![cash("market", 800), trust_reward("mara_voss", 200), xp(400)],
        ),
        (
            "job_curator_1",
            "curator",
            "iris_chen",
            "Low Float",
            "Acquire a skin with float at or below 0.15.",
            vec![obj_filter(
                "acquire_item",
                1,
                super::ObjectiveFilters {
                    max_float_micro: Some(150_000),
                    ..super::ObjectiveFilters::default()
                },
            )],
            vec![cash("market", 400), trust_reward("iris_chen", 100), xp(200)],
        ),
        (
            "job_curator_2",
            "curator",
            "mira_okafor",
            "The Craft",
            "Complete a four-of-a-kind sticker craft.",
            vec![obj_filter("apply_sticker", 4, filter_sticker_count(4))],
            vec![
                cash("market", 500),
                trust_reward("mira_okafor", 150),
                xp(250),
            ],
        ),
        (
            "job_curator_3",
            "curator",
            "boris_volkov",
            "Contract Work",
            "Run one trade-up contract.",
            vec![obj("trade_up", 1)],
            vec![
                cash("market", 400),
                trust_reward("boris_volkov", 100),
                xp(200),
            ],
        ),
        (
            "job_curator_4",
            "curator",
            "boris_volkov",
            "Capsule Study",
            "Open three sticker capsules and log the pulls.",
            vec![obj_filter(
                "open_containers",
                3,
                filter_container_kind("sticker_capsule"),
            )],
            vec![
                cash("vault", 400),
                trust_reward("boris_volkov", 100),
                xp(200),
            ],
        ),
        (
            "job_curator_5",
            "curator",
            "iris_chen",
            "Collector's Errand",
            "Fulfill one collector Wanted ad.",
            vec![obj("wanted_fulfill", 1)],
            vec![cash("vault", 400), trust_reward("iris_chen", 100), xp(200)],
        ),
        (
            "job_curator_6",
            "curator",
            "iris_chen",
            "Classified",
            "Acquire a Classified-tier skin.",
            vec![obj_filter(
                "acquire_item",
                1,
                filter_rarity("rarity_legendary_weapon"),
            )],
            vec![cash("market", 600), trust_reward("iris_chen", 150), xp(300)],
        ),
        (
            "job_curator_7",
            "curator",
            "mira_okafor",
            "Craft Sale",
            "Bank $30 of realized profit on crafted items.",
            vec![obj_value("realized_profit", 1, 3_000)],
            vec![
                cash("market", 500),
                trust_reward("mira_okafor", 150),
                xp(250),
            ],
        ),
        (
            "job_curator_8",
            "curator",
            "mira_okafor",
            "Auction Night",
            "Win one collector auction.",
            vec![obj("auction_win", 1)],
            vec![
                cash("vault", 600),
                trust_reward("mira_okafor", 200),
                xp(300),
            ],
        ),
        (
            "job_syndicate_1",
            "syndicate",
            "cipher_nowak",
            "Two Quiet",
            "Settle two quiet trades without a leak.",
            vec![obj("quiet_trade", 2)],
            vec![
                cash("vault", 500),
                trust_reward("cipher_nowak", 100),
                xp(250),
            ],
        ),
        (
            "job_syndicate_2",
            "syndicate",
            "viktor_orlov",
            "Ten Percent",
            "Hold 10% of a SKU's estimated float.",
            vec![obj("hold_float_percent", 10)],
            vec![
                cash("market", 500),
                trust_reward("viktor_orlov", 100),
                xp(250),
            ],
        ),
        (
            "job_syndicate_3",
            "syndicate",
            "cipher_nowak",
            "Four Quiet",
            "Settle four quiet trades this week.",
            vec![obj("quiet_trade", 4)],
            vec![
                cash("vault", 600),
                trust_reward("cipher_nowak", 150),
                xp(300),
            ],
        ),
        (
            "job_syndicate_4",
            "syndicate",
            "viktor_orlov",
            "The Move",
            "Bank $40 of realized profit on a position.",
            vec![obj_value("realized_profit", 1, 4_000)],
            vec![
                cash("market", 600),
                trust_reward("viktor_orlov", 150),
                xp(300),
            ],
        ),
        (
            "job_syndicate_5",
            "syndicate",
            "cipher_nowak",
            "Small Shadow",
            "Settle one quiet trade and hold 5% of a float.",
            vec![obj("quiet_trade", 1), obj("hold_float_percent", 5)],
            vec![
                cash("vault", 400),
                trust_reward("cipher_nowak", 100),
                xp(200),
            ],
        ),
        (
            "job_syndicate_6",
            "syndicate",
            "viktor_orlov",
            "Whale Block",
            "Move one block through the Whale Desk.",
            vec![obj_filter("trade_count", 1, filter_venue(&["otc"]))],
            vec![
                cash("vault", 500),
                trust_reward("viktor_orlov", 150),
                xp(250),
            ],
        ),
        (
            "job_syndicate_7",
            "syndicate",
            "viktor_orlov",
            "Clean Books",
            "Repay one credit line in full.",
            vec![obj("credit_repay", 1)],
            vec![
                cash("market", 500),
                trust_reward("viktor_orlov", 100),
                xp(250),
            ],
        ),
        (
            "job_syndicate_8",
            "syndicate",
            "cipher_nowak",
            "Six Quiet",
            "Settle six quiet trades this week.",
            vec![obj("quiet_trade", 6)],
            vec![
                cash("vault", 800),
                trust_reward("cipher_nowak", 200),
                xp(400),
            ],
        ),
        (
            "job_signal_1",
            "signal",
            "hana_sato",
            "Credit Run",
            "Earn fifteen Armory Credits.",
            vec![obj("armory_credits", 15)],
            vec![cash("vault", 400), trust_reward("hana_sato", 100), xp(200)],
        ),
        (
            "job_signal_2",
            "signal",
            "theo_ghost",
            "Three Bets",
            "Trade three prediction contracts.",
            vec![obj("prediction_trade", 3)],
            vec![cash("vault", 400), trust_reward("theo_ghost", 100), xp(200)],
        ),
        (
            "job_signal_3",
            "signal",
            "hana_sato",
            "Rotation Window",
            "Complete two trades while an Armory rotation is active.",
            vec![obj_filter(
                "trade_count",
                2,
                filter_event(&["armory_rotation"]),
            )],
            vec![cash("market", 500), trust_reward("hana_sato", 150), xp(250)],
        ),
        (
            "job_signal_4",
            "signal",
            "nadia_reyes",
            "Event Profit",
            "Bank $25 of realized profit during an event window.",
            vec![obj_filter_value(
                "realized_profit",
                1,
                filter_event(&["major", "streamer_hype", "armory_rotation"]),
                2_500,
            )],
            vec![
                cash("market", 500),
                trust_reward("nadia_reyes", 100),
                xp(250),
            ],
        ),
        (
            "job_signal_5",
            "signal",
            "nadia_reyes",
            "Front Row",
            "Be present when a Major event starts.",
            vec![obj_filter("witness_event", 1, filter_event(&["major"]))],
            vec![
                cash("market", 400),
                trust_reward("nadia_reyes", 100),
                xp(200),
            ],
        ),
        (
            "job_signal_6",
            "signal",
            "hana_sato",
            "Redemption",
            "Redeem one Armory offer.",
            vec![obj("armory_redeem", 1)],
            vec![cash("vault", 500), trust_reward("hana_sato", 150), xp(250)],
        ),
        (
            "job_signal_7",
            "signal",
            "theo_ghost",
            "Five Bets",
            "Trade five prediction contracts.",
            vec![obj("prediction_trade", 5)],
            vec![cash("vault", 500), trust_reward("theo_ghost", 150), xp(250)],
        ),
        (
            "job_signal_8",
            "signal",
            "hana_sato",
            "Cycle Close",
            "Bank $40 of profit and earn twenty Armory Credits.",
            vec![
                obj_value("realized_profit", 1, 4_000),
                obj("armory_credits", 20),
            ],
            vec![cash("vault", 700), trust_reward("hana_sato", 200), xp(350)],
        ),
    ];
    rows.into_iter()
        .map(
            |(id, path, giver, title, description, objectives, rewards)| {
                let mut quest = q(id, "job", title, description, giver, objectives, rewards);
                quest.path = Some((*path).to_owned());
                quest.requires_active_path = true;
                quest.reset_group = Some(String::from("weekly"));
                quest.visibility = String::from("board");
                quest.weight_bps = 1_000;
                quest.tags = vec![format!("path-{path}")];
                quest
            },
        )
        .collect()
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn armory_challenges() -> Vec<Quest> {
    let rows: Vec<ChallengeRow> = vec![
        (
            "armory_1",
            "Pass Act",
            "Activate one Armory Pass this rotation.",
            vec![obj("armory_pass", 1)],
            vec![credits_reward(5), xp(200)],
        ),
        (
            "armory_2",
            "Meter Ten",
            "Earn ten Armory Credits this rotation.",
            vec![obj("armory_credits", 10)],
            vec![credits_reward(5), xp(200)],
        ),
        (
            "armory_3",
            "First Redemption",
            "Redeem one offer from the current rotation.",
            vec![obj("armory_redeem", 1)],
            vec![credits_reward(5), xp(250)],
        ),
        (
            "armory_4",
            "Three Trades",
            "Complete three public trades this rotation.",
            vec![obj_filter("trade_count", 3, filter_venue(&["market"]))],
            vec![credits_reward(3), xp(150)],
        ),
        (
            "armory_5",
            "Two Opens",
            "Open two containers this rotation.",
            vec![obj("open_containers", 2)],
            vec![credits_reward(3), xp(150)],
        ),
        (
            "armory_6",
            "Contract Run",
            "Run one trade-up contract this rotation.",
            vec![obj("trade_up", 1)],
            vec![credits_reward(3), xp(200)],
        ),
        (
            "armory_7",
            "Ten Profit",
            "Bank $10 of realized profit this rotation.",
            vec![obj_value("realized_profit", 1, 1_000)],
            vec![credits_reward(4), xp(200)],
        ),
        (
            "armory_8",
            "Meter Twenty-Five",
            "Earn twenty-five Armory Credits this rotation.",
            vec![obj("armory_credits", 25)],
            vec![credits_reward(6), xp(300)],
        ),
        (
            "armory_9",
            "Three Redemptions",
            "Redeem three offers from the current rotation.",
            vec![obj("armory_redeem", 3)],
            vec![credits_reward(6), xp(300)],
        ),
        (
            "armory_10",
            "Promo Pickup",
            "Buy one promo item this rotation.",
            vec![obj_filter("vault_purchase", 1, filter_promo())],
            vec![credits_reward(2), xp(150)],
        ),
        (
            "armory_11",
            "Two Contracts",
            "Trade two prediction contracts this rotation.",
            vec![obj("prediction_trade", 2)],
            vec![credits_reward(2), xp(150)],
        ),
        (
            "armory_12",
            "One Big Trade",
            "Execute a single trade worth at least $100.",
            vec![obj_value("trade_volume", 1, 10_000)],
            vec![credits_reward(3), xp(150)],
        ),
        (
            "armory_13",
            "Contract Day",
            "Complete two daily contracts this rotation.",
            vec![obj_filter(
                "complete_quests",
                2,
                super::filter_quest_category("daily"),
            )],
            vec![credits_reward(2), xp(150)],
        ),
        (
            "armory_14",
            "Full Meter",
            "Complete a full pass: forty Armory Credits.",
            vec![obj("armory_credits", 40)],
            vec![credits_reward(10), xp(500)],
        ),
    ];
    rows.into_iter()
        .map(|(id, title, description, objectives, rewards)| {
            let mut quest = q(
                id,
                "armory",
                title,
                description,
                "armory_board",
                objectives,
                rewards,
            );
            quest.reset_group = Some(String::from("armory_rotation"));
            quest.visibility = String::from("board");
            quest.weight_bps = 1_000;
            quest
        })
        .collect()
}

// Authored data table: many lines of content literals, not logic.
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
            "Bank $200 of realized profit on Armory-sourced items.",
            vec![obj_filter_value(
                "realized_profit",
                1,
                filter_source("armory"),
                20_000,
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
            quest.repeatable = true;
            quest.weight_bps = 1_000;
            quest
        })
        .collect()
}
