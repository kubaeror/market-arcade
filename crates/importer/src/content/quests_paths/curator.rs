use super::{
    Choice, Quest, cash, effect_flag, effect_trust, filter_contact, loot_sku, obj, obj_filter,
    obj_scaled_value, path_quest, prereq_quest, prereq_trust, title_reward, trust_reward, xp,
};

#[allow(clippy::too_many_lines)]
pub(super) fn curator() -> Vec<Quest> {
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
            crate::content::quests::ObjectiveFilters {
                max_float_micro: Some(150_000),
                ..crate::content::quests::ObjectiveFilters::default()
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
            crate::content::quests::filter_rarity("rarity_legendary_weapon"),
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
            crate::content::quests::filter_sticker_count(4),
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
            obj_filter(
                "apply_sticker",
                4,
                crate::content::quests::filter_sticker_count(4),
            ),
            obj_filter(
                "acquire_item",
                1,
                crate::content::quests::filter_rarity("rarity_ancient_weapon"),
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
                crate::content::quests::filter_rarity("rarity_ancient_weapon"),
            ),
            obj_filter(
                "apply_sticker",
                4,
                crate::content::quests::filter_sticker_count(4),
            ),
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
