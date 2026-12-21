use super::{
    Choice, Quest, campaign_quest, cash, effect_flag, effect_trust, filter_article, filter_contact,
    filter_event, filter_quest_category, filter_venue, obj, obj_filter, obj_value, trust_reward,
    unlock_contact_reward, xp,
};

pub(super) fn chapter5() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_5_1",
        5,
        2,
        "Follow the Tape",
        "Every public fill prints. Complete three Market trades and read each print back on the Global Tape.",
        "nadia_reyes",
        vec![obj_filter("trade_count", 3, filter_venue(&["market"]))],
        vec![
            cash("market", 300),
            xp(200),
            unlock_contact_reward("nadia_reyes"),
        ],
    );
    q1.journal
        .push_str("Three prints, three stories, one tape.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_5_2",
        5,
        2,
        "Spot the Big Print",
        "Big prints move the room. Execute a single trade worth at least $250 and watch the ticker react.",
        "nadia_reyes",
        vec![obj_value("trade_volume", 1, 25_000)],
        vec![cash("market", 350), xp(250)],
    );
    q2.journal
        .push_str("The ticker blinked. A big print has friends.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_5_3",
        5,
        2,
        "Read the Candles",
        "Candles compress a market into shapes. Complete two more Market trades and compare the five-minute bars.",
        "mara_voss",
        vec![obj_filter("trade_count", 2, filter_venue(&["market"]))],
        vec![cash("market", 250), xp(150)],
    );
    q3.journal
        .push_str("Open, high, low, close. The bars agree with the tape.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_5_4",
        5,
        2,
        "Know Your Venue",
        "Venues price differently. Sell twice to VAULT730 and complete one Exchange trade, then compare the quotes.",
        "mina_park",
        vec![obj("vault_buyback", 2), obj("exchange_trade", 1)],
        vec![cash("vault", 350), xp(250)],
    );
    q4.journal
        .push_str("Same skin, three prices. Venue matters.");
    v.push(q4);
    v
}

pub(super) fn chapter6() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_6_1",
        6,
        2,
        "Tune the Static",
        "Rumors are the market's weather. Read the rumor mill and pick the story you believe.",
        "theo_ghost",
        vec![obj_filter(
            "read_article",
            1,
            filter_article("newsroom_headlines"),
        )],
        vec![xp(150), unlock_contact_reward("theo_ghost")],
    );
    q1.journal
        .push_str("A rumor with a credibility bar. Now you're reading properly.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_6_2",
        6,
        2,
        "Trade the Calendar",
        "Events are scheduled and visible. Complete two trades while a known world event is active.",
        "theo_ghost",
        vec![obj_filter(
            "trade_count",
            2,
            filter_event(&["weekly_reset", "major", "armory_rotation"]),
        )],
        vec![cash("market", 300), xp(200)],
    );
    q2.journal
        .push_str("The calendar paid. Events are edges for the patient.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_6_3",
        6,
        2,
        "Bet on the Story",
        "Predictions settle on facts. Trade two contracts and hold them until resolution or exit early.",
        "theo_ghost",
        vec![obj("prediction_trade", 2)],
        vec![cash("vault", 300), xp(200)],
    );
    q3.journal
        .push_str("YES and NO at 1 to 99 cents. The story settles the bet.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_6_4",
        6,
        2,
        "A Day's Work",
        "The board posts daily contracts. Accept and finish one before it expires.",
        "daily_board",
        vec![obj_filter(
            "complete_quests",
            1,
            filter_quest_category("daily"),
        )],
        vec![cash("market", 300), xp(250)],
    );
    q4.optional_objectives = vec![obj_filter(
        "witness_event",
        1,
        filter_event(&["rumor_confirmed", "rumor_denied"]),
    )];
    q4.journal
        .push_str("Daily contract claimed. The grind has a rhythm.");
    v.push(q4);
    v
}

pub(super) fn chapter7() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_7_1",
        7,
        2,
        "The Invitation",
        "A sealed note from Cipher: trade once through his network and the Quiet Desk opens its book to you.",
        "cipher_nowak",
        vec![obj_filter(
            "exchange_trade",
            1,
            filter_contact("cipher_nowak"),
        )],
        vec![
            cash("vault", 300),
            xp(200),
            unlock_contact_reward("cipher_nowak"),
        ],
    );
    q1.journal
        .push_str("The invitation is accepted. The Quiet Desk has a new client.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_7_2",
        7,
        2,
        "A Quiet First Move",
        "Quiet trades price in percent of FVM and never print. Settle your first one and check the tape: nothing.",
        "cipher_nowak",
        vec![obj_filter("quiet_trade", 1, filter_contact("cipher_nowak"))],
        vec![
            cash("vault", 400),
            xp(250),
            trust_reward("cipher_nowak", 150),
        ],
    );
    q2.journal
        .push_str("Settled at 102% of FVM. The tape shows nothing at all.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_7_3",
        7,
        2,
        "Keep It Dark",
        "Ghost has heard whispers about quiet flow. Finish two quiet trades, then decide: tell him, or keep Cipher's confidence.",
        "cipher_nowak",
        vec![obj("quiet_trade", 2)],
        vec![cash("vault", 350), xp(200)],
    );
    q3.choices = vec![
        Choice {
            id: "camp_7_3_choice".to_owned(),
            prompt: "Ghost is asking questions about unseen flow. What do you tell him?".to_owned(),
            effects: vec![effect_trust("theo_ghost", 2), effect_flag("told_theo")],
            journal: "You gave Ghost a thread to pull. The newsroom will follow it.".to_owned(),
        },
        Choice {
            id: "camp_7_3_choice_2".to_owned(),
            prompt: "Keep the desk's confidence instead?".to_owned(),
            effects: vec![
                effect_trust("cipher_nowak", 2),
                effect_flag("warned_cipher"),
            ],
            journal: "You said nothing. Cipher noticed the discretion.".to_owned(),
        },
    ];
    q3.journal
        .push_str("The quiet ledger grew, and someone almost found out.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_7_4",
        7,
        2,
        "Leave No Print",
        "Build the habit: three more quiet settlements, no public prints, exposure managed.",
        "cipher_nowak",
        vec![obj("quiet_trade", 3)],
        vec![
            xp(300),
            trust_reward("cipher_nowak", 200),
            cash("vault", 500),
        ],
    );
    q4.journal
        .push_str("Three settlements, zero prints. Exposure ticking, quietly.");
    v.push(q4);
    v
}
