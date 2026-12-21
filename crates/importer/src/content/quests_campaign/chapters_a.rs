use super::{
    Choice, Quest, campaign_quest, cash, effect_flag, effect_trust, filter_article, filter_contact,
    filter_container_kind, filter_event, filter_promo, filter_quest_category, filter_venue,
    loot_category, loot_sku, obj, obj_filter, obj_value, trust_reward, unlock_contact_reward, xp,
};

pub(super) fn chapter1() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_1_1",
        1,
        1,
        "Take Your Seat",
        "Mara Voss shows a new trader the floor: place your first public buy on the Market and see your print hit the tape.",
        "mara_voss",
        vec![obj_filter("trade_count", 1, filter_venue(&["market"]))],
        vec![
            cash("market", 200),
            xp(100),
            unlock_contact_reward("mina_park"),
        ],
    );
    q1.journal
        .push_str("The first print is on the tape. The floor knows your handle now.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_1_2",
        1,
        1,
        "Shelve the Goods",
        "Mina walks you through the VAULT730 storefront: buy one item from the shelves and watch the stock count tick down.",
        "mina_park",
        vec![obj("vault_purchase", 1)],
        vec![cash("vault", 200), xp(100)],
    );
    q2.journal
        .push_str("Your first Vault receipt is pinned to the ledger.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_1_3",
        1,
        1,
        "Leave an Offer",
        "Resting orders are the market's patience. Place a resting order and let it wait for the right counterparty.",
        "mara_voss",
        vec![obj_filter("place_orders", 1, filter_venue(&["market"]))],
        vec![cash("market", 150), xp(80)],
    );
    q3.journal
        .push_str("An offer left on the book is a promise with a price.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_1_4",
        1,
        1,
        "Read the Room",
        "Before the next session, read the newsroom headlines and tidy your inventory into a locker. Soft goals, good habits.",
        "newsroom",
        vec![obj_filter(
            "read_article",
            2,
            filter_article("newsroom_headlines"),
        )],
        vec![
            loot_sku("crate-4090_stack", 1, "A welcome capsule from the house."),
            xp(120),
        ],
    );
    q4.optional_objectives = vec![obj("place_locker", 2)];
    q4.journal
        .push_str("Information is inventory too. The shelf is tidy.");
    v.push(q4);
    v
}

pub(super) fn chapter2() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_2_1",
        2,
        1,
        "Buy the Dip",
        "Snipe Hale smells a clearance promo. Buy an item while it is on sale and beat the snipers to the shelf.",
        "snipe_hale",
        vec![obj_filter("vault_purchase", 1, filter_promo())],
        vec![
            cash("market", 250),
            xp(120),
            unlock_contact_reward("snipe_hale"),
        ],
    );
    q1.journal
        .push_str("Promo stock moves in ticks. You were faster.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_2_2",
        2,
        1,
        "Sell the Ask",
        "A flip is only a flip once it's sold. Close a Market sale with at least a dollar of realized profit.",
        "snipe_hale",
        vec![obj_value("realized_profit", 1, 100)],
        vec![cash("market", 300), xp(150)],
    );
    q2.journal
        .push_str("The spread between buy and sell is your first paycheck.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_2_3",
        2,
        1,
        "Feed the Vault",
        "The house is always buying. Sell three items back to VAULT730 and watch the intake state on each card.",
        "mina_park",
        vec![obj("vault_buyback", 3)],
        vec![cash("vault", 250), xp(150)],
    );
    q3.journal
        .push_str("Buyback quotes are live; intake is finite. Learned both.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_2_4",
        2,
        1,
        "Turn the Spread",
        "Work both sides: complete two public trades and bank at least $5 of realized profit in the cycle.",
        "mara_voss",
        vec![
            obj_filter("trade_count", 2, filter_venue(&["market", "vault_retail"])),
            obj_value("realized_profit", 1, 500),
        ],
        vec![cash("market", 400), xp(200), trust_reward("mara_voss", 100)],
    );
    q4.journal
        .push_str("Two sides, one spread. The ledger agrees.");
    v.push(q4);
    v
}

pub(super) fn chapter3() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_3_1",
        3,
        1,
        "Crack the Seal",
        "Boris hands you a keyless capsule. Open it and read the odds screen before you confirm.",
        "boris_volkov",
        vec![obj_filter(
            "open_containers",
            1,
            filter_container_kind("sticker_capsule"),
        )],
        vec![
            xp(150),
            loot_sku(
                "crate-4090_stack",
                1,
                "One more capsule for the collection.",
            ),
            unlock_contact_reward("boris_volkov"),
        ],
    );
    q1.journal
        .push_str("The capsule rolled open. Odds are a promise, not a plan.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_3_2",
        3,
        1,
        "Key in Hand",
        "Weapon cases want their key. Buy a key, open a keyed case and read the StatTrak band.",
        "boris_volkov",
        vec![obj_filter(
            "open_containers",
            1,
            filter_container_kind("case"),
        )],
        vec![cash("vault", 300), xp(200)],
    );
    q2.journal
        .push_str("The key is gone, the case is open, the odds were honest.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_3_3",
        3,
        1,
        "Ten Into One",
        "Run your first trade-up contract: ten inputs of one rarity, one output of the next. Boris grades the inputs.",
        "boris_volkov",
        vec![obj("trade_up", 1)],
        vec![
            cash("market", 400),
            xp(250),
            trust_reward("boris_volkov", 100),
        ],
    );
    q3.journal
        .push_str("Ten went in, one came out. The float math held.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_3_4",
        3,
        1,
        "Make It Yours",
        "Stickers are consumed, not returned. Apply two stickers to a skin and make the variant yours.",
        "mira_okafor",
        vec![obj("apply_sticker", 2)],
        vec![
            loot_category(
                "stickers",
                "rarity_rare",
                2,
                "Two stickers for your next craft.",
            ),
            xp(150),
        ],
    );
    q4.journal
        .push_str("The slots are filled. The skin has a story now.");
    v.push(q4);
    v
}

pub(super) fn chapter4() -> Vec<Quest> {
    let mut v = Vec::new();
    let mut q1 = campaign_quest(
        "camp_4_1",
        4,
        1,
        "Open a Line",
        "The Trade Desk will always talk. Complete your first Exchange trade with the house partner.",
        "mara_voss",
        vec![obj_filter(
            "exchange_trade",
            1,
            filter_contact("trade_desk"),
        )],
        vec![
            cash("vault", 300),
            xp(150),
            unlock_contact_reward("iris_chen"),
        ],
    );
    q1.journal
        .push_str("The desk accepted. Exchange is a market of its own.");
    v.push(q1);
    let mut q2 = campaign_quest(
        "camp_4_2",
        4,
        1,
        "Fill a Wish",
        "The Wanted Board pays in escrow, no commission. Fulfill someone's ad and collect from Vault Balance.",
        "iris_chen",
        vec![obj("wanted_fulfill", 1)],
        vec![cash("vault", 350), xp(200)],
    );
    q2.journal
        .push_str("A stranger's wish, your item, their escrow. Clean.");
    v.push(q2);
    let mut q3 = campaign_quest(
        "camp_4_3",
        4,
        1,
        "Post a Wish",
        "Ask the market for what you need. Post your own Wanted ad with escrow and a deadline.",
        "iris_chen",
        vec![obj("wanted_post", 1)],
        vec![cash("vault", 150), xp(150)],
    );
    q3.journal.push_str("The board now owes you a delivery.");
    v.push(q3);
    let mut q4 = campaign_quest(
        "camp_4_4",
        4,
        1,
        "Worth Knowing",
        "Net worth is the scoreboard of the floor. Grow yours to $500 in fair value and read the breakdown.",
        "newsroom",
        vec![obj_value("net_worth", 1, 50_000)],
        vec![cash("market", 400), xp(300)],
    );
    q4.journal
        .push_str("Fair Value Mark, not ask prices. The floor measures in FVM.");
    v.push(q4);
    v
}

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
