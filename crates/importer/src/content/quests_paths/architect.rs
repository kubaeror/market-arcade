use super::{
    Choice, Quest, cash, effect_trust, filter_source, filter_venue, loot_sku, obj, obj_filter,
    obj_filter_value, obj_scaled_value, obj_value, path_quest, prereq_quest, prereq_trust,
    title_reward, trust_reward, xp,
};

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn architect() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q131 = path_quest(
        "path_architect_13_1",
        "architect",
        13,
        "Brick by Brick",
        "The Architect's first brick is a two-sided quote. Rest two orders on the Market and let the spread earn while you sleep.",
        "mara_voss",
        vec![obj_filter("place_orders", 2, filter_venue(&["market"]))],
        vec![cash("market", 400), xp(300), trust_reward("mara_voss", 100)],
    );
    prereq_quest(&mut q131, "camp_12_4");
    q131.journal
        .push_str("Two orders, one spread. The wall is started.");
    v.push(q131);
    let mut q132 = path_quest(
        "path_architect_13_2",
        "architect",
        13,
        "Make the Spread",
        "Liquidity pays when both sides trade. Bank $20 of realized profit from spread trades.",
        "mara_voss",
        vec![obj_value("realized_profit", 1, 2_000)],
        vec![cash("market", 500), xp(350), trust_reward("mara_voss", 150)],
    );
    prereq_quest(&mut q132, "path_architect_13_1");
    q132.journal
        .push_str("The spread paid both ways. The wall stands.");
    v.push(q132);
    let mut q141 = path_quest(
        "path_architect_14_1",
        "architect",
        14,
        "The Block",
        "A liquidation lot is on Elias' desk. Buy it, then move the best piece as a block trade.",
        "elias_ward",
        vec![
            obj_filter("lot_buy", 1, filter_source("liquidation")),
            obj_filter("trade_count", 1, filter_venue(&["otc"])),
        ],
        vec![
            cash("market", 600),
            xp(400),
            trust_reward("elias_ward", 100),
        ],
    );
    prereq_quest(&mut q141, "path_architect_13_2");
    q141.choices = vec![
        Choice {
            id: "path_architect_14_1_choice".to_owned(),
            prompt:
                "Route the block through Mara's Liquidity Desk, or break it up on the public book?"
                    .to_owned(),
            effects: vec![effect_trust("mara_voss", 2)],
            journal: "The desk absorbed the block. Clean fill, no book damage.".to_owned(),
        },
        Choice {
            id: "path_architect_14_1_choice_2".to_owned(),
            prompt: "Break it into public ladder sells instead?".to_owned(),
            effects: vec![effect_trust("snipe_hale", 2)],
            journal: "The ladder worked through the book. Snipe approved the hustle.".to_owned(),
        },
    ];
    q141.journal.push_str("A block moved, one way or another.");
    v.push(q141);
    let mut q142 = path_quest(
        "path_architect_14_2",
        "architect",
        14,
        "Liquid and Whole",
        "Distressed lots pay the patient. Realize $30 of profit from liquidation-sourced items.",
        "elias_ward",
        vec![obj_filter_value(
            "realized_profit",
            1,
            filter_source("liquidation"),
            3_000,
        )],
        vec![cash("market", 700), xp(450)],
    );
    prereq_quest(&mut q142, "path_architect_14_1");
    q142.journal
        .push_str("Wreckage in, profit out. The Liquidator approves.");
    v.push(q142);
    let mut q151 = path_quest(
        "path_architect_15_1",
        "architect",
        15,
        "Hold the Line",
        "Volatility is the architect's season. Keep four resting orders alive and hold 10% of a float through the storm.",
        "mara_voss",
        vec![
            obj_filter("place_orders", 4, filter_venue(&["market"])),
            obj("hold_float_percent", 10),
        ],
        vec![xp(500), trust_reward("mara_voss", 200)],
    );
    prereq_quest(&mut q151, "path_architect_14_2");
    q151.journal
        .push_str("The book held while others pulled theirs. That is the job.");
    v.push(q151);
    let mut q152 = path_quest(
        "path_architect_15_2",
        "architect",
        15,
        "The House Edge",
        "Structure compounds. Reach a net worth of $1,000 in fair value while the desk keeps quoting.",
        "mara_voss",
        vec![obj_value("net_worth", 1, 100_000)],
        vec![cash("market", 800), xp(600)],
    );
    prereq_quest(&mut q152, "path_architect_15_1");
    q152.journal
        .push_str("Net worth crossed four figures. The house edge is yours.");
    v.push(q152);
    let mut q161 = path_quest(
        "path_architect_16_1",
        "architect",
        16,
        "Accumulate and Quote",
        "The capstone cycle begins: accumulate 15% of a float and keep six resting orders alive until the bell.",
        "mara_voss",
        vec![
            obj("hold_float_percent", 15),
            obj_filter("place_orders", 6, filter_venue(&["market"])),
        ],
        vec![cash("market", 1_000), xp(800)],
    );
    prereq_trust(&mut q161, "path_architect_15_2", "mara_voss", 2);
    q161.journal
        .push_str("The accumulation is complete. The desk is yours until the bell.");
    v.push(q161);
    let mut q162 = path_quest(
        "path_architect_16_2",
        "architect",
        16,
        "The House Always Wins",
        "Close the cycle: unwind through the Liquidity Desk with at least $100 of realized profit on the cycle.",
        "mara_voss",
        vec![
            obj_scaled_value("realized_profit", 1, 10_000, 800_000, 1_200_000),
            obj_filter("trade_count", 1, filter_venue(&["otc"])),
        ],
        vec![
            title_reward("title_market_architect"),
            cash("market", 2_000),
            xp(1_500),
            loot_sku(
                "crate-4669_stack",
                1,
                "A case from Mara's personal reserve.",
            ),
        ],
    );
    prereq_trust(&mut q162, "path_architect_16_1", "mara_voss", 3);
    q162.choices = vec![Choice {
        id: "path_architect_16_2_choice".to_owned(),
        prompt: "The epilogue question: teach the next trader, or keep the desk for yourself?"
            .to_owned(),
        effects: vec![effect_trust("mara_voss", 5)],
        journal: "You wrote the playbook. The next architect will read it.".to_owned(),
    }];
    q162.journal
        .push_str("The bell rings. The house always wins, and today the house is you.");
    v.push(q162);
    v
}
