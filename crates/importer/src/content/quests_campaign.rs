//! Campaign "The Vault Files": shared chapters 1–12 (Acts I–III), campaign
//! metadata and the world-flag vocabulary.

use super::{
    ActMeta, CampaignMeta, ChapterMeta, Choice, FlagDef, Quest, cash, effect_flag, effect_reward,
    effect_trust, filter_article, filter_category, filter_contact, filter_container_kind,
    filter_event, filter_promo, filter_quest_category, filter_rarity, filter_source,
    filter_sticker_count, filter_venue, loot_category, loot_sku, obj, obj_filter, obj_filter_value,
    obj_scaled_value, obj_value, q, title_reward, trust_reward, unlock_contact_reward, xp,
};
use std::collections::BTreeMap;

pub(super) fn campaign_meta() -> CampaignMeta {
    CampaignMeta {
        id: "vault_files".to_owned(),
        title: "The Vault Files".to_owned(),
        description: "A four-act campaign following the money through the house of VAULT730. Chapters 1-12 are shared; chapters 13-16 branch by skill path.".to_owned(),
        acts: vec![
            ActMeta {
                number: 1,
                title: "Entry".to_owned(),
                chapters: vec![
                    chapter(1, "First Deposits", "First buys and sells on Market and in the Vault; resting orders, promos and the newsroom."),
                    chapter(2, "The Spread", "Flip the spread between Steam Price, Market and Vault; first promo and buyback."),
                    chapter(3, "Sealed & Unsealed", "Containers, keys, trade-up contracts and the first sticker craft."),
                    chapter(4, "Social Capital", "Exchange with the Trade Desk, the Wanted Board and a net-worth milestone."),
                ],
            },
            ActMeta {
                number: 2,
                title: "Order Flow".to_owned(),
                chapters: vec![
                    chapter(5, "Tape Reading", "Reading the Global Tape, candles and venues; spotting big prints."),
                    chapter(6, "Signal & Noise", "Rumors, the calendar, predictions and the first daily contracts."),
                    chapter(7, "The Quiet Invitation", "Cipher's invitation and the first Quiet Desk trades."),
                    chapter(8, "The First Corner", "Build a position, hold a share of float and exit with profit. Paths open at the end of this act."),
                ],
            },
            ActMeta {
                number: 3,
                title: "The Great Game".to_owned(),
                chapters: vec![
                    chapter(9, "Terminal Velocity", "The Armory cycle: pass, credits, redemptions and rotation flips."),
                    chapter(10, "Paper Crowns", "Major season: capsules, sticker crafts and collector demand."),
                    chapter(11, "Distressed Assets", "Bankruptcy waves and liquidation lots; choose who to rescue."),
                    chapter(12, "The Vault Files", "The investigation into the house and Mara's past; choices echo into Act IV."),
                ],
            },
            ActMeta {
                number: 4,
                title: "Closing Bell".to_owned(),
                chapters: vec![
                    path_chapter(13, &[
                        ("architect", "Brick by Brick"),
                        ("curator", "The Hunt"),
                        ("syndicate", "Shadow Entry"),
                        ("signal", "Antenna"),
                    ], "Three path chapters with four variants each, one per skill path."),
                    path_chapter(14, &[
                        ("architect", "The Block"),
                        ("curator", "The Craft"),
                        ("syndicate", "The Pump"),
                        ("signal", "The Window"),
                    ], "Mid-capstone operations in each path's element."),
                    path_chapter(15, &[
                        ("architect", "The House Edge"),
                        ("curator", "The Showcase"),
                        ("syndicate", "Exposé"),
                        ("signal", "The Call"),
                    ], "Final preparations before the closing bell."),
                    path_chapter(16, &[
                        ("architect", "The House Always Wins"),
                        ("curator", "Signature Piece"),
                        ("syndicate", "Shadow Cycle"),
                        ("signal", "Call the Cycle"),
                    ], "The finale: a path-specific capstone cycle and the epilogue."),
                ],
            },
        ],
    }
}

fn chapter(number: u8, title: &str, summary: &str) -> ChapterMeta {
    ChapterMeta {
        number,
        title: title.to_owned(),
        summary: summary.to_owned(),
        path_titles: BTreeMap::new(),
    }
}

fn path_chapter(number: u8, titles: &[(&str, &str)], summary: &str) -> ChapterMeta {
    ChapterMeta {
        number,
        title: "Path Chapters".to_owned(),
        summary: summary.to_owned(),
        path_titles: titles
            .iter()
            .map(|(path, title)| ((*path).to_owned(), (*title).to_owned()))
            .collect(),
    }
}

pub(super) fn flag_defs() -> Vec<FlagDef> {
    vec![
        flag(
            "warned_viktor",
            "You warned Viktor before taking profit on your first corner.",
        ),
        flag(
            "told_theo",
            "You shared the Vault Files evidence with Theo \"Ghost\".",
        ),
        flag(
            "warned_cipher",
            "You warned Cipher about the investigation instead of the press.",
        ),
        flag(
            "aided_firm",
            "You helped a drowning firm survive the bankruptcy wave.",
        ),
        flag(
            "took_lot",
            "You took over a failing firm's liquidation lot.",
        ),
        flag(
            "quiet_counterparty_premium",
            "You chose premium quiet counterparties over discount routes.",
        ),
        flag(
            "quiet_counterparty_discount",
            "You chose fast, cheap quiet counterparties.",
        ),
        flag(
            "sold_to_iris",
            "Your signature piece went to Iris' Collector Circle.",
        ),
        flag(
            "auctioned_piece",
            "Your signature piece sold at a Collector Auction.",
        ),
        flag(
            "quiet_exit",
            "You exited your shadow position through the Quiet Desk.",
        ),
        flag(
            "public_exit",
            "You exited your shadow position on the public tape.",
        ),
        flag(
            "signal_call_bull",
            "You called the cycle up and were graded on it.",
        ),
        flag(
            "signal_call_bear",
            "You called the cycle down and were graded on it.",
        ),
        flag(
            "exposed_and_recovered",
            "You survived an Expose and repaired your relationships.",
        ),
        flag(
            "kept_exposure_low",
            "You ran the whole shadow cycle without triggering a leak.",
        ),
    ]
}

fn flag(id: &str, description: &str) -> FlagDef {
    FlagDef {
        id: id.to_owned(),
        description: description.to_owned(),
    }
}

/// Assembles the 48 shared-chapter campaign quests (4 per chapter).
pub(super) fn shared_chapters() -> Vec<Quest> {
    let mut quests = Vec::new();
    quests.extend(chapter1());
    quests.extend(chapter2());
    quests.extend(chapter3());
    quests.extend(chapter4());
    quests.extend(chapter5());
    quests.extend(chapter6());
    quests.extend(chapter7());
    quests.extend(chapter8());
    quests.extend(chapter9());
    quests.extend(chapter10());
    quests.extend(chapter11());
    quests.extend(chapter12());
    quests
}

// Authored data-row builder: one parameter per column of the table.
#[allow(clippy::too_many_arguments)]
fn campaign_quest(
    id: &str,
    chapter: u8,
    act: u8,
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
    quest.chapter = Some(chapter);
    quest.act = Some(act);
    quest.tags = vec![format!("act-{act}")];
    quest
}

fn chapter1() -> Vec<Quest> {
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

fn chapter2() -> Vec<Quest> {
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

fn chapter3() -> Vec<Quest> {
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

fn chapter4() -> Vec<Quest> {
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

fn chapter5() -> Vec<Quest> {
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

fn chapter6() -> Vec<Quest> {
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

fn chapter7() -> Vec<Quest> {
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

fn chapter8() -> Vec<Quest> {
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

fn chapter9() -> Vec<Quest> {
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

fn chapter10() -> Vec<Quest> {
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
        "Craft a four-of-a-kind: the same sticker in all four slots. Mira grades composition, not luck.",
        "mira_okafor",
        vec![obj_filter("apply_sticker", 4, filter_sticker_count(4))],
        vec![xp(400), cash("market", 400)],
    );
    q2.journal
        .push_str("Four matching slots. The studio calls it a story.");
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

fn chapter11() -> Vec<Quest> {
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

fn chapter12() -> Vec<Quest> {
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
