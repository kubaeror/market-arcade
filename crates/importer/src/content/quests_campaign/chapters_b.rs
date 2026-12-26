use super::{
    Choice, Quest, campaign_quest, cash, effect_flag, effect_reward, effect_trust, filter_article,
    filter_category, filter_container_kind, filter_event, filter_rarity, filter_source,
    filter_sticker_count, filter_venue, obj, obj_filter, obj_filter_value, obj_scaled_value,
    obj_value, title_reward, trust_reward, unlock_contact_reward, xp,
};

pub(super) fn chapter8() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_8_1",
        8,
        2,
        "Pick Your Corner",
        "Viktor corners floats for sport. Pick a liquid-enough SKU and hold 5% of its estimated float.",
        "viktor_orlov",
        vec![obj("hold_float_percent", 5)],
        vec![
            cash("market", 400),
            xp(250),
            unlock_contact_reward("viktor_orlov"),
        ],
    );
    q1.journal
        .push_str("A small corner, but yours. The float map shows it.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_8_2",
        8,
        2,
        "Defend the Position",
        "Hold through the noise: keep 8% of the float and do not panic-sell into the first dip.",
        "viktor_orlov",
        vec![obj("hold_float_percent", 8)],
        vec![xp(300), trust_reward("viktor_orlov", 100)],
    );
    q2.journal
        .push_str("The dip came. The position held. Viktor nodded.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_8_3",
        8,
        2,
        "Take Profit",
        "Corners are only real when you exit. Realize at least $20 of profit from the position.",
        "viktor_orlov",
        vec![obj_value("realized_profit", 1, 2_000)],
        vec![cash("market", 500), xp(300)],
    );
    q3.journal
        .push_str("Distributed into strength. The corner paid.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_8_4",
        8,
        2,
        "Choose a Side",
        "With Act III ahead, the patrons are watching. Bank $30 of realized profit, then decide who gets your loyalty.",
        "mara_voss",
        vec![obj_value("realized_profit", 1, 3_000)],
        vec![xp(400), cash("market", 600)],
    );
    q4.choices = vec![
        Choice {
            id: "camp_8_4_choice".to_owned(),
            prompt: "Viktor wants your corner notes before the next wave. Share them?".to_owned(),
            effects: vec![
                effect_trust("viktor_orlov", 3),
                effect_flag("warned_viktor"),
            ],
            journal: "You shared the notes. Viktor owes you one, loudly.".to_owned(),
        },
        Choice {
            id: "camp_8_4_choice_2".to_owned(),
            prompt: "Keep the notes for the public record instead?".to_owned(),
            effects: vec![effect_trust("nadia_reyes", 3)],
            journal: "You kept the notes public. Nadia respects the play.".to_owned(),
        },
    ];
    q4.journal
        .push_str("Act II closes. The patrons have read your tape.");
    v.push(q4);
    v
}

pub(super) fn chapter9() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_9_1",
        9,
        3,
        "Plug In",
        "Hana runs the Armory like a terminal. Buy an Armory Pass from Vault Balance and activate it.",
        "hana_sato",
        vec![obj("armory_pass", 1)],
        vec![xp(250), unlock_contact_reward("hana_sato")],
    );
    q1.journal
        .push_str("Pass activated. Forty credits wait at the end of the XP meter.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_9_2",
        9,
        3,
        "Earn the Meter",
        "Every 100 XP mints a credit. Earn ten Armory Credits while the pass is active.",
        "hana_sato",
        vec![obj("armory_credits", 10)],
        vec![xp(300), cash("vault", 250)],
    );
    q2.journal
        .push_str("Ten credits minted. The meter ticks with the work.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_9_3",
        9,
        3,
        "Spend the Credits",
        "Redeem an offer from the current rotation and watch the supply signal hit the market.",
        "hana_sato",
        vec![obj("armory_redeem", 1)],
        vec![xp(300), cash("vault", 300)],
    );
    q3.journal
        .push_str("Redeemed. The rotation's supply just grew by one.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_9_4",
        9,
        3,
        "Flip the Rotation",
        "Rotation items are fresh supply. Realize $15 of profit on an item sourced from the Armory.",
        "hana_sato",
        vec![obj_filter_value(
            "realized_profit",
            1,
            filter_source("armory"),
            1_500,
        )],
        vec![cash("vault", 500), xp(400), trust_reward("hana_sato", 100)],
    );
    q4.journal
        .push_str("The rotation flip closed. Hana filed it under 'terminal velocity'.");
    v.push(q4);
    v
}

pub(super) fn chapter10() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_10_1",
        10,
        3,
        "Peel the Capsule",
        "Major season means capsules. Open three sticker capsules and read the demand heatmap afterward.",
        "mira_okafor",
        vec![obj_filter(
            "open_containers",
            3,
            filter_container_kind("sticker_capsule"),
        )],
        vec![xp(200), unlock_contact_reward("mira_okafor")],
    );
    q1.journal
        .push_str("Three capsules peeled. The heatmap found the winners.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_10_2",
        10,
        3,
        "Four of a Kind",
        "Craft a four-of-a-kind: the same sticker in four slots (weapon skins hold up to five). Mira grades composition, not luck.",
        "mira_okafor",
        vec![obj_filter("apply_sticker", 4, filter_sticker_count(4))],
        vec![xp(400), cash("market", 400)],
    );
    q2.journal
        .push_str("Four matching stickers. The studio calls it a story.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_10_3",
        10,
        3,
        "Move the Stickers",
        "Stickers are inventory. Complete three sticker trades and keep the best one for yourself.",
        "mira_okafor",
        vec![obj_filter("trade_count", 3, filter_category("stickers"))],
        vec![cash("market", 350), xp(250)],
    );
    q3.journal
        .push_str("Three sticker trades. One stays on the wall.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_10_4",
        10,
        3,
        "Crown the Shelf",
        "Collectors want rarity, not volume. Acquire an Exotic-tier sticker for the collection.",
        "iris_chen",
        vec![{
            let mut f = filter_rarity("rarity_legendary");
            f.category = Some("stickers".to_owned());
            obj_filter("acquire_item", 1, f)
        }],
        vec![
            xp(300),
            cash("market", 400),
            trust_reward("mira_okafor", 100),
        ],
    );
    q4.journal
        .push_str("An Exotic sticker, in the shelf, under glass.");
    v.push(q4);
    v
}

pub(super) fn chapter11() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_11_1",
        11,
        3,
        "Smell the Smoke",
        "Firms fail in waves. Be present when a bankruptcy wave hits and read the Liquidation Wire.",
        "elias_ward",
        vec![obj_filter(
            "witness_event",
            1,
            filter_event(&["bankruptcy_wave"]),
        )],
        vec![xp(200), unlock_contact_reward("elias_ward")],
    );
    q1.journal
        .push_str("The wave broke. The Wire listed the wreckage.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_11_2",
        11,
        3,
        "Buy the Wreckage",
        "Elias packs failed firms into lots. Buy a liquidation lot and read its full contents before you confirm.",
        "elias_ward",
        vec![obj_filter("lot_buy", 1, filter_source("liquidation"))],
        vec![cash("vault", 400), xp(300), trust_reward("elias_ward", 100)],
    );
    q2.journal
        .push_str("A lot of someone's failure, at a price you liked.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_11_3",
        11,
        3,
        "Sell the Pieces",
        "Distressed assets pay when they move. Realize $20 of profit on items from liquidation.",
        "elias_ward",
        vec![obj_filter_value(
            "realized_profit",
            1,
            filter_source("liquidation"),
            2_000,
        )],
        vec![cash("market", 500), xp(350)],
    );
    q3.journal
        .push_str("The pieces sold. The wreckage turned a profit.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_11_4",
        11,
        3,
        "Pick a Rescue",
        "A small firm is drowning. Buy another lot, then choose: help it stay afloat, or take its assets.",
        "elias_ward",
        vec![obj_filter("lot_buy", 2, filter_source("liquidation"))],
        vec![xp(400), cash("vault", 500)],
    );
    q4.choices = vec![
        Choice {
            id: "camp_11_4_choice".to_owned(),
            prompt: "The firm's founder asks for a bridge. Fund the rescue?".to_owned(),
            effects: vec![effect_trust("elias_ward", 2), effect_flag("aided_firm")],
            journal: "You funded the bridge. The firm lives, and it remembers.".to_owned(),
        },
        Choice {
            id: "camp_11_4_choice_2".to_owned(),
            prompt: "Take the assets and let the market decide?".to_owned(),
            effects: vec![effect_reward(cash("vault", 300)), effect_flag("took_lot")],
            journal: "You took the lot. The market does not mourn long.".to_owned(),
        },
    ];
    q4.journal
        .push_str("The wave passes. Some firms you save, some you buy.");
    v.push(q4);
    v
}

pub(super) fn chapter12() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_12_1",
        12,
        3,
        "Open the Ledger",
        "The investigation begins in the archives. Read two Gazette issues and connect the house's history.",
        "theo_ghost",
        vec![obj_filter("read_article", 2, filter_article("gazette"))],
        vec![xp(250), cash("market", 200)],
    );
    q1.journal
        .push_str("Old Gazettes, older margins. The Vault's past is in the print.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_12_2",
        12,
        3,
        "Follow the Money",
        "Evidence lives in trades. Complete three public trades, then decide where the findings go.",
        "theo_ghost",
        vec![obj_filter(
            "trade_count",
            3,
            filter_venue(&["market", "otc"]),
        )],
        vec![cash("market", 500), xp(300)],
    );
    q2.choices = vec![
        Choice {
            id: "camp_12_2_choice".to_owned(),
            prompt: "The findings could run tomorrow. Give them to Ghost?".to_owned(),
            effects: vec![effect_trust("theo_ghost", 3), effect_flag("told_theo")],
            journal: "The story runs tomorrow. The floor will read about the house.".to_owned(),
        },
        Choice {
            id: "camp_12_2_choice_2".to_owned(),
            prompt: "Warn Cipher first and let the desk prepare?".to_owned(),
            effects: vec![
                effect_trust("cipher_nowak", 3),
                effect_flag("warned_cipher"),
            ],
            journal: "Cipher read the file before it ran. He was ready.".to_owned(),
        },
    ];
    q2.journal
        .push_str("The money trail ends at a desk you know.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_12_3",
        12,
        3,
        "The Quiet Ledger",
        "Some pages are missing from the public record. Settle two quiet trades and two prediction contracts to reconstruct them.",
        "cipher_nowak",
        vec![obj("quiet_trade", 2), obj("prediction_trade", 2)],
        vec![cash("vault", 500), xp(350)],
    );
    q3.journal
        .push_str("The quiet ledger and the odds board complete the picture.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_12_4",
        12,
        3,
        "The Verdict",
        "Bank $50 of realized profit as the investigation closes, and cast the verdict on the house.",
        "mara_voss",
        vec![obj_scaled_value(
            "realized_profit",
            1,
            5_000,
            800_000,
            1_200_000,
        )],
        vec![
            xp(500),
            cash("market", 800),
            title_reward("title_vault_files_solved"),
        ],
    );
    q4.choices = vec![
        Choice {
            id: "camp_12_4_choice".to_owned(),
            prompt: "Verdict: the house's margins were earned. Protect the institution?".to_owned(),
            effects: vec![effect_trust("mara_voss", 3)],
            journal: "You closed the file with the house's name intact.".to_owned(),
        },
        Choice {
            id: "camp_12_4_choice_2".to_owned(),
            prompt: "Verdict: the quiet desks kept secrets from the tape. Publish and reform?"
                .to_owned(),
            effects: vec![effect_trust("theo_ghost", 3)],
            journal: "The verdict pushed the house to publish more. Reform, loudly.".to_owned(),
        },
    ];
    q4.journal
        .push_str("Act III closes. Your path opens in Act IV.");
    v.push(q4);
    v
}
