use super::{
    Choice, Quest, cash, effect_flag, effect_trust, filter_event, filter_venue, loot_sku, obj,
    obj_filter, obj_scaled_value, obj_value, path_quest, prereq_quest, prereq_trust, title_reward,
    trust_reward, xp,
};

#[allow(clippy::too_many_lines)]
pub(super) fn syndicate() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q131 = path_quest(
        "path_syndicate_13_1",
        "syndicate",
        13,
        "The Quiet Build",
        "Cipher teaches the first rule: accumulate without prints. Settle three quiet trades and hold 10% of a float.",
        "cipher_nowak",
        vec![obj("quiet_trade", 3), obj("hold_float_percent", 10)],
        vec![
            cash("vault", 500),
            xp(400),
            trust_reward("cipher_nowak", 150),
        ],
    );
    prereq_quest(&mut q131, "camp_12_4");
    q131.journal
        .push_str("Three settlements, zero prints. The shadow position grows.");
    v.push(q131);
    let mut q132 = path_quest(
        "path_syndicate_13_2",
        "syndicate",
        13,
        "No Footprints",
        "Five quiet trades and 15% of the float, all without a single public print. Exposure is the price; manage it.",
        "cipher_nowak",
        vec![obj("quiet_trade", 5), obj("hold_float_percent", 15)],
        vec![xp(500), trust_reward("viktor_orlov", 150)],
    );
    prereq_quest(&mut q132, "path_syndicate_13_1");
    q132.journal
        .push_str("The tape shows nothing. Viktor knows anyway, of course.");
    v.push(q132);
    let mut q141 = path_quest(
        "path_syndicate_14_1",
        "syndicate",
        14,
        "The Pump",
        "Hype is a wave. Ride it: three public prints while attention builds, then decide how loud to be.",
        "viktor_orlov",
        vec![obj_filter("trade_count", 3, filter_venue(&["market"]))],
        vec![
            cash("market", 600),
            xp(500),
            trust_reward("viktor_orlov", 100),
        ],
    );
    prereq_quest(&mut q141, "path_syndicate_13_2");
    q141.choices = vec![
        Choice {
            id: "path_syndicate_14_1_choice".to_owned(),
            prompt: "Exit through the Quiet Desk while the crowd is still buying?".to_owned(),
            effects: vec![effect_trust("cipher_nowak", 2), effect_flag("quiet_exit")],
            journal: "You sold into the hype without a print. The crowd never saw you.".to_owned(),
        },
        Choice {
            id: "path_syndicate_14_1_choice_2".to_owned(),
            prompt: "Exit on the public tape and let the market read the move?".to_owned(),
            effects: vec![effect_trust("viktor_orlov", 2), effect_flag("public_exit")],
            journal: "The print landed and the crowd knew. Bold, and profitable.".to_owned(),
        },
    ];
    q141.journal
        .push_str("The pump peaked. The exit is the art.");
    v.push(q141);
    let mut q142 = path_quest(
        "path_syndicate_14_2",
        "syndicate",
        14,
        "The Quiet Exit",
        "Four more quiet settlements to close the cycle without disturbing the book.",
        "cipher_nowak",
        vec![obj("quiet_trade", 4)],
        vec![
            cash("vault", 700),
            xp(600),
            trust_reward("cipher_nowak", 200),
        ],
    );
    prereq_quest(&mut q142, "path_syndicate_14_1");
    q142.journal
        .push_str("The book never felt a thing. Cipher's cut was worth it.");
    v.push(q142);
    let mut q151 = path_quest(
        "path_syndicate_15_1",
        "syndicate",
        15,
        "Survive the Expose",
        "An Expose is coming — or maybe it isn't. Trade through the event window and bank $40 either way.",
        "theo_ghost",
        vec![
            obj_filter("witness_event", 1, filter_event(&["quiet_desk_expose"])),
            obj_value("realized_profit", 1, 4_000),
        ],
        vec![xp(700), cash("market", 700)],
    );
    prereq_quest(&mut q151, "path_syndicate_14_2");
    q151.choices = vec![
        Choice {
            id: "path_syndicate_15_1_choice".to_owned(),
            prompt: "The Expose names the desk. Go public and cooperate with Ghost?".to_owned(),
            effects: vec![
                effect_trust("theo_ghost", 2),
                effect_flag("exposed_and_recovered"),
            ],
            journal: "You cooperated. The story ran with your side in it.".to_owned(),
        },
        Choice {
            id: "path_syndicate_15_1_choice_2".to_owned(),
            prompt: "Stay dark, cool the exposure down and let it blow over?".to_owned(),
            effects: vec![
                effect_trust("cipher_nowak", 2),
                effect_flag("kept_exposure_low"),
            ],
            journal: "Exposure cooled. The desk kept your name out of the print.".to_owned(),
        },
    ];
    q151.journal
        .push_str("The Expose passed. Reputation is a position too.");
    v.push(q151);
    let mut q152 = path_quest(
        "path_syndicate_15_2",
        "syndicate",
        15,
        "Debt to the Desk",
        "Leverage built the shadow. Repay the loan that funded it, and close the credit line clean.",
        "viktor_orlov",
        vec![obj("credit_repay", 1)],
        vec![
            cash("market", 800),
            xp(600),
            trust_reward("viktor_orlov", 150),
        ],
    );
    prereq_quest(&mut q152, "path_syndicate_15_1");
    q152.journal
        .push_str("The debt is repaid. The desk trusts you with bigger lines now.");
    v.push(q152);
    let mut q161 = path_quest(
        "path_syndicate_16_1",
        "syndicate",
        16,
        "The Shadow",
        "The final cycle: six quiet settlements and 20% of the float, all invisible to the tape.",
        "cipher_nowak",
        vec![obj("quiet_trade", 6), obj("hold_float_percent", 20)],
        vec![xp(900), cash("vault", 1_000)],
    );
    prereq_trust(&mut q161, "path_syndicate_15_2", "cipher_nowak", 2);
    q161.journal
        .push_str("The shadow is complete. The bell will ring on an invisible position.");
    v.push(q161);
    let mut q162 = path_quest(
        "path_syndicate_16_2",
        "syndicate",
        16,
        "Shadow Cycle",
        "Close the cycle: unwind the position for at least $120 of realized profit, mixing quiet and public exits as you choose.",
        "cipher_nowak",
        vec![
            obj_scaled_value("realized_profit", 1, 12_000, 800_000, 1_200_000),
            obj("quiet_trade", 2),
        ],
        vec![
            title_reward("title_shadow_baron"),
            cash("vault", 2_000),
            xp(1_500),
            loot_sku(
                "key-1385_stack",
                1,
                "A CS20 Case Key, the broker's usual gift.",
            ),
        ],
    );
    prereq_trust(&mut q162, "path_syndicate_16_1", "viktor_orlov", 3);
    q162.choices = vec![Choice {
        id: "path_syndicate_16_2_choice".to_owned(),
        prompt:
            "The epilogue question: keep the shadow methods, or take a seat at the public table?"
                .to_owned(),
        effects: vec![effect_trust("cipher_nowak", 5)],
        journal: "The shadow remains, but now it has a chair at every table.".to_owned(),
    }];
    q162.journal
        .push_str("The bell rings. The tape never saw the cycle that won it.");
    v.push(q162);
    v
}
