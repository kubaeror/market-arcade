use super::{
    ChallengeRow, Quest, credits_reward, filter_promo, filter_venue, obj, obj_filter, obj_value, q,
    xp,
};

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
                crate::content::quests::filter_quest_category("daily"),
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
