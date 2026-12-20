//! Campaign Act IV: path variants for chapters 13–15 and the chapter 16
//! finale (two quests per path per chapter), plus the path definitions.

use super::{
    Choice, PathDef, Prerequisites, Quest, TrustPrerequisite, cash, effect_flag, effect_trust,
    filter_contact, filter_event, filter_source, filter_venue, loot_sku, obj, obj_filter,
    obj_filter_value, obj_scaled_value, obj_value, q, title_reward, trust_reward, xp,
};

pub(super) fn path_defs() -> Vec<PathDef> {
    vec![
        PathDef {
            id: "architect".to_owned(),
            name: "The Architect".to_owned(),
            description: "The liquidity architect builds the market's structure: two-sided quotes, block exits and distressed-asset operations.".to_owned(),
            fantasy: "Animate the spread, move blocks and keep the market liquid when everyone else runs.".to_owned(),
            title_reward: "title_market_architect".to_owned(),
            patrons: vec!["mara_voss".to_owned(), "mina_park".to_owned(), "elias_ward".to_owned()],
            allies: vec!["snipe_hale".to_owned()],
            capstone_quest: "path_architect_16_2".to_owned(),
        },
        PathDef {
            id: "curator".to_owned(),
            name: "The Curator".to_owned(),
            description: "The curator hunts rarity: floats, patterns, sticker crafts and the five-into-one Covert contract.".to_owned(),
            fantasy: "Find the missing piece, craft the signature and place it where collectors pay premiums.".to_owned(),
            title_reward: "title_the_curator".to_owned(),
            patrons: vec!["iris_chen".to_owned(), "mira_okafor".to_owned(), "boris_volkov".to_owned()],
            allies: Vec::new(),
            capstone_quest: "path_curator_16_2".to_owned(),
        },
        PathDef {
            id: "syndicate".to_owned(),
            name: "The Syndicate".to_owned(),
            description: "The shadow operator accumulates quietly, rides the pump and exits without footprints — managing Exposure all the way.".to_owned(),
            fantasy: "Build the position in the dark, sell into the light, and survive the Expose.".to_owned(),
            title_reward: "title_shadow_baron".to_owned(),
            patrons: vec!["viktor_orlov".to_owned(), "cipher_nowak".to_owned()],
            allies: vec!["nadia_reyes".to_owned()],
            capstone_quest: "path_syndicate_16_2".to_owned(),
        },
        PathDef {
            id: "signal".to_owned(),
            name: "The Signal".to_owned(),
            description: "The cycle caller reads the calendar: Armory rotations, Operations, Majors and the rumor mill — and trades the windows between them.".to_owned(),
            fantasy: "Position before the rotation, bank the event window, and close your own call.".to_owned(),
            title_reward: "title_the_signal".to_owned(),
            patrons: vec!["theo_ghost".to_owned(), "nadia_reyes".to_owned(), "hana_sato".to_owned()],
            allies: Vec::new(),
            capstone_quest: "path_signal_16_2".to_owned(),
        },
    ]
}

pub(super) fn path_chapters() -> Vec<Quest> {
    let mut quests = Vec::new();
    quests.extend(architect());
    quests.extend(curator());
    quests.extend(syndicate());
    quests.extend(signal());
    quests
}

// Authored data-row builder: one parameter per column of the table.
#[allow(clippy::too_many_arguments)]
fn path_quest(
    id: &str,
    path: &str,
    chapter: u8,
    title: &str,
    description: &str,
    giver: &str,
    objectives: Vec<super::Objective>,
    rewards: Vec<super::Reward>,
) -> Quest {
    let mut quest = q(
        id,
        "campaign",
        title,
        description,
        giver,
        objectives,
        rewards,
    );
    quest.path = Some(path.to_owned());
    quest.chapter = Some(chapter);
    quest.act = Some(4);
    quest.requires_active_path = true;
    quest.tags = vec![format!("path-{path}")];
    quest
}

fn prereq_quest(quest: &mut Quest, previous: &str) {
    quest.prerequisites = Prerequisites {
        quests: vec![previous.to_owned()],
        flags: Vec::new(),
        trust: Vec::new(),
    };
}

fn prereq_trust(quest: &mut Quest, previous: &str, contact: &str, min_level: u8) {
    quest.prerequisites = Prerequisites {
        quests: vec![previous.to_owned()],
        flags: Vec::new(),
        trust: vec![TrustPrerequisite {
            contact: contact.to_owned(),
            min_level,
        }],
    };
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn architect() -> Vec<Quest> {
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

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn curator() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q131 = path_quest(
        "path_curator_13_1",
        "curator",
        13,
        "The Spec",
        "Iris wants a low-float specimen. Acquire a skin with float at or below 0.15 and show her the numbers.",
        "iris_chen",
        vec![obj_filter(
            "acquire_item",
            1,
            super::ObjectiveFilters {
                max_float_micro: Some(150_000),
                ..super::ObjectiveFilters::default()
            },
        )],
        vec![cash("market", 400), xp(300), trust_reward("iris_chen", 100)],
    );
    prereq_quest(&mut q131, "camp_12_4");
    q131.journal
        .push_str("Float 0.13, clean range. Iris filed the specimen.");
    v.push(q131);
    let mut q132 = path_quest(
        "path_curator_13_2",
        "curator",
        13,
        "The Missing Piece",
        "Hunt a Classified-tier skin for the collection, then decide where it goes.",
        "iris_chen",
        vec![obj_filter(
            "acquire_item",
            1,
            super::filter_rarity("rarity_legendary_weapon"),
        )],
        vec![cash("market", 500), xp(350), trust_reward("iris_chen", 150)],
    );
    prereq_quest(&mut q132, "path_curator_13_1");
    q132.choices = vec![
        Choice {
            id: "path_curator_13_2_choice".to_owned(),
            prompt: "Iris is offering above market. Sell to the Collector Circle?".to_owned(),
            effects: vec![effect_trust("iris_chen", 2), effect_flag("sold_to_iris")],
            journal: "The piece joined the Circle. Iris paid the premium.".to_owned(),
        },
        Choice {
            id: "path_curator_13_2_choice_2".to_owned(),
            prompt: "Consign it to a Collector Auction instead?".to_owned(),
            effects: vec![
                effect_trust("mira_okafor", 2),
                effect_flag("auctioned_piece"),
            ],
            journal: "The auction ran. Mira handled the consignment.".to_owned(),
        },
    ];
    q132.journal.push_str("A missing piece, found and placed.");
    v.push(q132);
    let mut q141 = path_quest(
        "path_curator_14_1",
        "curator",
        14,
        "The Composition",
        "Craft another four-of-a-kind, this time with intent: pick a skin and stickers that collectors will remember.",
        "mira_okafor",
        vec![obj_filter(
            "apply_sticker",
            4,
            super::filter_sticker_count(4),
        )],
        vec![
            xp(500),
            cash("market", 500),
            trust_reward("mira_okafor", 150),
        ],
    );
    prereq_quest(&mut q141, "path_curator_13_2");
    q141.journal
        .push_str("Four slots, one composition. The studio took notes.");
    v.push(q141);
    let mut q142 = path_quest(
        "path_curator_14_2",
        "curator",
        14,
        "Five Into One",
        "The Covert contract: five Covert skins become one knife or pair of gloves. Boris checks the collection math with you.",
        "boris_volkov",
        vec![obj("trade_up", 1)],
        vec![
            xp(600),
            cash("market", 600),
            trust_reward("boris_volkov", 150),
        ],
    );
    prereq_quest(&mut q142, "path_curator_14_1");
    q142.journal
        .push_str("Five went in. The collection odds held. The result is yours.");
    v.push(q142);
    let mut q151 = path_quest(
        "path_curator_15_1",
        "curator",
        15,
        "The Signature Piece",
        "The capstone craft: a four-of-a-kind on a Covert-tier skin. This is the piece your title will be measured by.",
        "mira_okafor",
        vec![
            obj_filter("apply_sticker", 4, super::filter_sticker_count(4)),
            obj_filter(
                "acquire_item",
                1,
                super::filter_rarity("rarity_ancient_weapon"),
            ),
        ],
        vec![
            xp(700),
            cash("market", 700),
            trust_reward("mira_okafor", 200),
        ],
    );
    prereq_quest(&mut q151, "path_curator_14_2");
    q151.journal
        .push_str("The signature piece exists. It only needs a buyer worthy of it.");
    v.push(q151);
    let mut q152 = path_quest(
        "path_curator_15_2",
        "curator",
        15,
        "The Showcase",
        "Place the piece: sell it through the Collector Circle or broker it at auction. Either way, the floor must see it.",
        "iris_chen",
        vec![
            obj_filter("exchange_trade", 1, filter_contact("iris_chen")),
            obj("auction_win", 1),
        ],
        vec![cash("market", 800), xp(600)],
    );
    prereq_quest(&mut q152, "path_curator_15_1");
    q152.journal
        .push_str("The showcase sold. The gallery has a new centerpiece.");
    v.push(q152);
    let mut q161 = path_quest(
        "path_curator_16_1",
        "curator",
        16,
        "The Grade",
        "The final grade: hold a Covert-tier specimen and complete one more four-of-a-kind craft before the bell.",
        "iris_chen",
        vec![
            obj_filter(
                "acquire_item",
                1,
                super::filter_rarity("rarity_ancient_weapon"),
            ),
            obj_filter("apply_sticker", 4, super::filter_sticker_count(4)),
        ],
        vec![xp(900), cash("market", 1_000)],
    );
    prereq_trust(&mut q161, "path_curator_15_2", "iris_chen", 2);
    q161.journal
        .push_str("The grade is set. One auction remains.");
    v.push(q161);
    let mut q162 = path_quest(
        "path_curator_16_2",
        "curator",
        16,
        "Signature Piece",
        "Close the cycle: win an auction with your signature piece and bank $100 of realized profit on the craft.",
        "mira_okafor",
        vec![
            obj_scaled_value("realized_profit", 1, 10_000, 800_000, 1_200_000),
            obj("auction_win", 1),
        ],
        vec![
            title_reward("title_the_curator"),
            cash("vault", 2_000),
            xp(1_500),
            loot_sku(
                "crate-4235_stack",
                1,
                "A pins capsule from Mira's private shelf.",
            ),
        ],
    );
    prereq_trust(&mut q162, "path_curator_16_1", "mira_okafor", 3);
    q162.choices = vec![Choice {
        id: "path_curator_16_2_choice".to_owned(),
        prompt: "The epilogue question: keep the signature piece in your showcase, or sell it to fund the next hunt?".to_owned(),
        effects: vec![effect_trust("iris_chen", 5)],
        journal: "The showcase has its centerpiece. The hunt continues anyway.".to_owned(),
    }];
    q162.journal
        .push_str("The bell rings. Your signature piece is in the Gazette tonight.");
    v.push(q162);
    v
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn syndicate() -> Vec<Quest> {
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

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn signal() -> Vec<Quest> {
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
