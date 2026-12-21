use super::{
    Choice, Quest, cash, effect_flag, effect_trust, filter_event, filter_source, loot_sku, obj,
    obj_filter, obj_filter_value, obj_scaled_value, path_quest, prereq_quest, prereq_trust,
    title_reward, trust_reward, xp,
};

#[allow(clippy::too_many_lines)]
pub(super) fn signal() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q131 = path_quest(
        "path_signal_13_1",
        "signal",
        13,
        "Tune the Antenna",
        "Hana's terminal is humming. Earn 20 Armory Credits and trade three prediction contracts to read the cycle.",
        "hana_sato",
        vec![obj("armory_credits", 20), obj("prediction_trade", 3)],
        vec![cash("vault", 500), xp(400), trust_reward("hana_sato", 150)],
    );
    prereq_quest(&mut q131, "camp_12_4");
    q131.journal
        .push_str("Twenty credits, three contracts. The antenna is tuned.");
    v.push(q131);
    let mut q132 = path_quest(
        "path_signal_13_2",
        "signal",
        13,
        "Position Early",
        "Rotations are announced before they land. Be present at the next Armory rotation and trade inside its window.",
        "hana_sato",
        vec![
            obj_filter("witness_event", 1, filter_event(&["armory_rotation"])),
            obj_filter("trade_count", 2, filter_event(&["armory_rotation"])),
        ],
        vec![
            cash("market", 500),
            xp(450),
            trust_reward("theo_ghost", 100),
        ],
    );
    prereq_quest(&mut q132, "path_signal_13_1");
    q132.journal
        .push_str("Positioned before the banner. The rotation confirmed the read.");
    v.push(q132);
    let mut q141 = path_quest(
        "path_signal_14_1",
        "signal",
        14,
        "The Window",
        "Events open windows. Realize $30 of profit while a Major, Operation or rotation is active.",
        "nadia_reyes",
        vec![obj_filter_value(
            "realized_profit",
            1,
            filter_event(&["major", "content_update", "armory_rotation"]),
            3_000,
        )],
        vec![
            cash("market", 700),
            xp(600),
            trust_reward("nadia_reyes", 150),
        ],
    );
    prereq_quest(&mut q141, "path_signal_13_2");
    q141.journal
        .push_str("The window closed, the profit stayed. Cycles pay callers.");
    v.push(q141);
    let mut q142 = path_quest(
        "path_signal_14_2",
        "signal",
        14,
        "Three Bets",
        "Diversify the signal: four prediction trades and one Armory redemption, then read the consensus shift.",
        "theo_ghost",
        vec![obj("prediction_trade", 4), obj("armory_redeem", 1)],
        vec![cash("vault", 600), xp(550)],
    );
    prereq_quest(&mut q142, "path_signal_14_1");
    q142.journal
        .push_str("Four contracts, one redemption. The consensus moved with you.");
    v.push(q142);
    let mut q151 = path_quest(
        "path_signal_15_1",
        "signal",
        15,
        "The Call",
        "The Major is close. Call the cycle — up or down — and be present when it settles.",
        "theo_ghost",
        vec![obj_filter("witness_event", 1, filter_event(&["major"]))],
        vec![xp(700), cash("market", 800)],
    );
    prereq_quest(&mut q151, "path_signal_14_2");
    q151.choices = vec![
        Choice {
            id: "path_signal_15_1_choice".to_owned(),
            prompt: "Your Signal Call for the Major: the sticker cycle runs hot. Call it up?"
                .to_owned(),
            effects: vec![
                effect_trust("nadia_reyes", 2),
                effect_flag("signal_call_bull"),
            ],
            journal: "The call is up. The cycle will grade you at the bell.".to_owned(),
        },
        Choice {
            id: "path_signal_15_1_choice_2".to_owned(),
            prompt: "Call it down: oversupply will crush the sticker pump?".to_owned(),
            effects: vec![
                effect_trust("theo_ghost", 2),
                effect_flag("signal_call_bear"),
            ],
            journal: "The call is down. Short the hype, not the market.".to_owned(),
        },
    ];
    q151.journal
        .push_str("The call is on record. The cycle will grade you at the bell.");
    v.push(q151);
    let mut q152 = path_quest(
        "path_signal_15_2",
        "signal",
        15,
        "Cycle Complete",
        "Close the rotation: $50 of profit from Armory-sourced items and a full pass worth of credits.",
        "hana_sato",
        vec![
            obj_filter_value("realized_profit", 1, filter_source("armory"), 5_000),
            obj("armory_credits", 40),
        ],
        vec![cash("vault", 900), xp(700), trust_reward("hana_sato", 200)],
    );
    prereq_quest(&mut q152, "path_signal_15_1");
    q152.journal
        .push_str("A full pass, a closed rotation. The terminal shows green.");
    v.push(q152);
    let mut q161 = path_quest(
        "path_signal_16_1",
        "signal",
        16,
        "The Final Window",
        "The last known event of the cycle: trade three times inside a Major or Operation window and bank $60.",
        "theo_ghost",
        vec![
            obj_filter("trade_count", 3, filter_event(&["major", "content_update"])),
            obj_filter_value(
                "realized_profit",
                1,
                filter_event(&["major", "content_update"]),
                6_000,
            ),
        ],
        vec![xp(900), cash("market", 1_000)],
    );
    prereq_trust(&mut q161, "path_signal_15_2", "theo_ghost", 2);
    q161.journal
        .push_str("The final window closed on schedule. Exactly as called.");
    v.push(q161);
    let mut q162 = path_quest(
        "path_signal_16_2",
        "signal",
        16,
        "Call the Cycle",
        "The capstone: bank $120 of realized profit across the cycle and settle two final prediction contracts before the bell.",
        "hana_sato",
        vec![
            obj_scaled_value("realized_profit", 1, 12_000, 800_000, 1_200_000),
            obj("prediction_trade", 2),
        ],
        vec![
            title_reward("title_the_signal"),
            cash("market", 2_000),
            xp(1_500),
            loot_sku(
                "crate-4184_stack",
                1,
                "A Slid3 capsule from Hana's desk drawer.",
            ),
        ],
    );
    prereq_trust(&mut q162, "path_signal_16_1", "hana_sato", 3);
    q162.choices = vec![Choice {
        id: "path_signal_16_2_choice".to_owned(),
        prompt: "The epilogue question: sell the Signal, or keep calling cycles for yourself?"
            .to_owned(),
        effects: vec![effect_trust("nadia_reyes", 5)],
        journal: "The Signal stays yours. The streamers will just have to follow.".to_owned(),
    }];
    q162.journal
        .push_str("The bell rings. Your call was right, and the cycle paid it.");
    v.push(q162);
    v
}
