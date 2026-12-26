//! Contact questlines (part 2 of 2): Theo, Viktor, Cipher, Elias, Hana, Mira.
//! Mirrors `quests_contacts` structure: intro + five milestones + side quest.

use super::{
    Objective, Prerequisites, Quest, Reward, TrustPrerequisite, cash, filter_article,
    filter_category, filter_container_kind, filter_event, filter_source, filter_sticker_count,
    filter_venue, obj, obj_filter, obj_filter_value, obj_value, q, trust_reward, xp,
};

type Row = (
    Option<u8>,
    &'static str,
    &'static str,
    Vec<Objective>,
    Vec<Reward>,
    &'static str,
);

pub(super) fn contact_questlines() -> Vec<Quest> {
    let mut quests = Vec::new();
    quests.extend(line("theo_ghost", theo_rows()));
    quests.extend(line("viktor_orlov", viktor_rows()));
    quests.extend(line("cipher_nowak", cipher_rows()));
    quests.extend(line("elias_ward", elias_rows()));
    quests.extend(line("hana_sato", hana_rows()));
    quests.extend(line("mira_okafor", mira_rows()));
    quests
}

fn line(contact: &str, rows: Vec<Row>) -> Vec<Quest> {
    rows.into_iter()
        .map(
            |(milestone, title, description, objectives, rewards, journal)| {
                let id = match milestone {
                    Some(0) => format!("{contact}_intro"),
                    Some(n) => format!("{contact}_m{n}"),
                    None => format!("{contact}_side"),
                };
                let mut quest = q(
                    &id,
                    "contact",
                    title,
                    description,
                    contact,
                    objectives,
                    rewards,
                );
                quest.contact_questline = Some(contact.to_owned());
                quest.milestone = milestone;
                quest.visibility = String::from("auto");
                quest.tags = vec![format!("contact-{contact}")];
                if milestone.is_some_and(|n| n >= 1) {
                    quest.prerequisites = Prerequisites {
                        quests: Vec::new(),
                        flags: Vec::new(),
                        trust: vec![TrustPrerequisite {
                            contact: contact.to_owned(),
                            min_level: milestone.expect("checked above"),
                        }],
                    };
                }
                quest.journal.push_str(journal);
                quest
            },
        )
        .collect()
}

fn theo_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "Read the Wire",
            "Ghost trades in paper. Read two newsroom articles and tell him which one is noise.",
            vec![obj_filter(
                "read_article",
                2,
                filter_article("newsroom_headlines"),
            )],
            vec![trust_reward("theo_ghost", 100), xp(100)],
            "Two articles read, one called noise. He agreed.",
        ),
        (
            Some(1),
            "Two Contracts",
            "Put your money where the rumors are: trade two prediction contracts.",
            vec![obj("prediction_trade", 2)],
            vec![trust_reward("theo_ghost", 150), cash("vault", 300), xp(150)],
            "Two contracts on the book. Ghost approves of informed bets.",
        ),
        (
            Some(2),
            "Three Papers",
            "Read three more articles and check the credibility bars before you trade.",
            vec![obj_filter(
                "read_article",
                3,
                filter_article("newsroom_headlines"),
            )],
            vec![
                trust_reward("theo_ghost", 200),
                cash("market", 400),
                xp(200),
            ],
            "Three papers, three bars. The mill is a map now.",
        ),
        (
            Some(3),
            "Five Bets",
            "Trade five prediction contracts and hold them to resolution.",
            vec![obj("prediction_trade", 5)],
            vec![trust_reward("theo_ghost", 250), cash("vault", 500), xp(250)],
            "Five bets settled by facts. The mill pays the patient.",
        ),
        (
            Some(4),
            "Watch the Verdict",
            "Be present when a rumor is confirmed or denied, and note how the market reacts.",
            vec![obj_filter(
                "witness_event",
                1,
                filter_event(&["rumor_confirmed", "rumor_denied"]),
            )],
            vec![
                trust_reward("theo_ghost", 300),
                cash("market", 700),
                xp(350),
            ],
            "The verdict landed. The market's reaction matched the file.",
        ),
        (
            Some(5),
            "Ten Bets",
            "Trade ten prediction contracts across at least two different market templates.",
            vec![obj("prediction_trade", 10)],
            vec![
                trust_reward("theo_ghost", 400),
                cash("vault", 1_000),
                xp(500),
            ],
            "Ten contracts, two templates. Deep Throat speaks to you now.",
        ),
        (
            None,
            "Call the Rumor",
            "Trade three contracts and be present when a rumor is confirmed.",
            vec![
                obj("prediction_trade", 3),
                obj_filter("witness_event", 1, filter_event(&["rumor_confirmed"])),
            ],
            vec![cash("vault", 600), trust_reward("theo_ghost", 300)],
            "You called the rumor before it was confirmed. The Wire noticed.",
        ),
    ]
}

fn viktor_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "First Position",
            "Viktor measures traders by their positions. Hold 5% of a SKU's estimated float.",
            vec![obj("hold_float_percent", 5)],
            vec![trust_reward("viktor_orlov", 100), xp(100)],
            "Five percent, held. Viktor noted the SKU.",
        ),
        (
            Some(1),
            "Double Down",
            "Grow the position: hold 10% of the float without dumping on the way in.",
            vec![obj("hold_float_percent", 10)],
            vec![
                trust_reward("viktor_orlov", 150),
                cash("market", 300),
                xp(150),
            ],
            "Ten percent, quietly built. The float map is filling in.",
        ),
        (
            Some(2),
            "Make a Mark",
            "Execute a single trade worth at least $250 and read the Whale Watch feed after.",
            vec![obj_value("trade_volume", 1, 25_000)],
            vec![
                trust_reward("viktor_orlov", 200),
                cash("market", 400),
                xp(200),
            ],
            "A $250 print. The Watch listed it; Viktor listed you.",
        ),
        (
            Some(3),
            "The Corner",
            "Hold 15% of the float through one full market cycle.",
            vec![obj("hold_float_percent", 15)],
            vec![
                trust_reward("viktor_orlov", 250),
                cash("market", 500),
                xp(250),
            ],
            "Fifteen percent through the cycle. A corner, if a small one.",
        ),
        (
            Some(4),
            "Use the Whale Desk",
            "Move one block through Viktor's Whale Desk and settle it from Vault Balance.",
            vec![obj_filter("trade_count", 1, filter_venue(&["otc"]))],
            vec![
                trust_reward("viktor_orlov", 300),
                cash("vault", 700),
                xp(350),
            ],
            "The Whale Desk settled it. No book damage at all.",
        ),
        (
            Some(5),
            "A Quarter of the Float",
            "Hold 25% of a SKU's estimated float. Viktor calls this 'a statement'.",
            vec![obj("hold_float_percent", 25)],
            vec![
                trust_reward("viktor_orlov", 400),
                cash("market", 1_000),
                xp(500),
            ],
            "Twenty-five percent. A statement, and the market read it.",
        ),
        (
            None,
            "The Exit",
            "Hold 15% of a float and bank $50 of realized profit on the exit.",
            vec![
                obj("hold_float_percent", 15),
                obj_value("realized_profit", 1, 5_000),
            ],
            vec![cash("market", 600), trust_reward("viktor_orlov", 300)],
            "The exit was clean and the profit was real. Maelstrom approved.",
        ),
    ]
}

fn cipher_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "The Quiet First",
            "Cipher's book opens with one quiet trade. Settle it and check that the tape stayed silent.",
            vec![obj("quiet_trade", 1)],
            vec![trust_reward("cipher_nowak", 100), xp(100)],
            "One settlement. The tape stayed silent, as promised.",
        ),
        (
            Some(1),
            "Three Settlements",
            "Settle three quiet trades without triggering a leak.",
            vec![obj("quiet_trade", 3)],
            vec![
                trust_reward("cipher_nowak", 150),
                cash("vault", 300),
                xp(150),
            ],
            "Three settlements, no leaks. The desk's spread held.",
        ),
        (
            Some(2),
            "Five and Counting",
            "Settle five quiet trades and keep your Exposure below the cooling-off line.",
            vec![obj("quiet_trade", 5)],
            vec![
                trust_reward("cipher_nowak", 200),
                cash("vault", 400),
                xp(200),
            ],
            "Five settlements. Exposure stayed green.",
        ),
        (
            Some(3),
            "Multi-Item Desk",
            "Negotiate a multi-item exchange through the desk: complete two quiet trades in one session.",
            vec![
                obj("quiet_trade", 2),
                obj_filter("exchange_trade", 1, super::filter_contact("cipher_nowak")),
            ],
            vec![
                trust_reward("cipher_nowak", 250),
                cash("vault", 500),
                xp(250),
            ],
            "A multi-item deal, negotiated and settled. The sourcing book is open.",
        ),
        (
            Some(4),
            "Eight Settlements",
            "Settle eight quiet trades and watch the leak odds shrink with your standing.",
            vec![obj("quiet_trade", 8)],
            vec![
                trust_reward("cipher_nowak", 300),
                cash("vault", 700),
                xp(350),
            ],
            "Eight settlements. The desk treats you as a regular now.",
        ),
        (
            Some(5),
            "A Dozen",
            "Settle twelve quiet trades. Cipher personally vouches for you to the big counterparties.",
            vec![obj("quiet_trade", 12)],
            vec![
                trust_reward("cipher_nowak", 400),
                cash("vault", 1_000),
                xp(500),
            ],
            "Twelve settlements. The big desks know your code now.",
        ),
        (
            None,
            "No Leaks",
            "Settle five quiet trades and finish with Exposure below the resume line.",
            vec![obj("quiet_trade", 5)],
            vec![cash("vault", 600), trust_reward("cipher_nowak", 300)],
            "Five settlements, zero leaks, exposure cooled. The Protocol suits you.",
        ),
    ]
}

fn elias_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "First Lot",
            "Elias prices wreckage by the pound. Buy one liquidation lot and read its contents.",
            vec![obj_filter("lot_buy", 1, filter_source("liquidation"))],
            vec![trust_reward("elias_ward", 100), xp(100)],
            "One lot bought. The contents were better than the sticker price.",
        ),
        (
            Some(1),
            "Second Lot",
            "Buy another liquidation lot, this time knowing exactly what you are bidding on.",
            vec![obj_filter("lot_buy", 1, filter_source("liquidation"))],
            vec![trust_reward("elias_ward", 150), cash("vault", 300), xp(150)],
            "Second lot. The previews are getting easier to read.",
        ),
        (
            Some(2),
            "Sell the Pieces",
            "Bank $20 of realized profit on liquidation-sourced items.",
            vec![obj_filter_value(
                "realized_profit",
                1,
                filter_source("liquidation"),
                2_000,
            )],
            vec![
                trust_reward("elias_ward", 200),
                cash("market", 400),
                xp(200),
            ],
            "The pieces sold above the lot price. That is the business.",
        ),
        (
            Some(3),
            "Win an Auction",
            "Win a liquidation auction without overpaying your private ceiling.",
            vec![obj("auction_win", 1)],
            vec![trust_reward("elias_ward", 250), cash("vault", 500), xp(250)],
            "Auction won, under your ceiling. Elias tipped his hat.",
        ),
        (
            Some(4),
            "Two Lots, One Week",
            "Buy two liquidation lots in a single game week.",
            vec![obj_filter("lot_buy", 2, filter_source("liquidation"))],
            vec![trust_reward("elias_ward", 300), cash("vault", 700), xp(350)],
            "Two lots in a week. The Receiver's Circle is watching.",
        ),
        (
            Some(5),
            "Big Wreckage",
            "Bank $80 of realized profit on liquidation items and the lots will come to you.",
            vec![obj_filter_value(
                "realized_profit",
                1,
                filter_source("liquidation"),
                8_000,
            )],
            vec![
                trust_reward("elias_ward", 400),
                cash("market", 1_000),
                xp(500),
            ],
            "Eighty from wreckage. You have a seat at the receivers' table.",
        ),
        (
            None,
            "The Receiver",
            "Buy one lot and win one auction in the same session.",
            vec![
                obj_filter("lot_buy", 1, filter_source("liquidation")),
                obj("auction_win", 1),
            ],
            vec![cash("vault", 600), trust_reward("elias_ward", 300)],
            "Bought and won in one session. The desk has a new regular.",
        ),
    ]
}

fn hana_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "Plug In",
            "Hana's terminal starts with a pass. Activate one Armory Pass and read its credit schedule.",
            vec![obj("armory_pass", 1)],
            vec![trust_reward("hana_sato", 100), xp(100)],
            "Pass activated. Forty credits, one hundred XP each.",
        ),
        (
            Some(1),
            "First Ten Credits",
            "Earn ten Armory Credits and watch the shadow price of a credit move.",
            vec![obj("armory_credits", 10)],
            vec![trust_reward("hana_sato", 150), cash("vault", 300), xp(150)],
            "Ten credits minted. The EV scanner liked the timing.",
        ),
        (
            Some(2),
            "First Redemption",
            "Redeem one offer from the current rotation and log its supply effect.",
            vec![obj("armory_redeem", 1)],
            vec![trust_reward("hana_sato", 200), cash("vault", 400), xp(200)],
            "Redeemed. The supply signal hit the wire right on cue.",
        ),
        (
            Some(3),
            "Twenty-Five Credits",
            "Earn twenty-five Armory Credits in a single rotation.",
            vec![obj("armory_credits", 25)],
            vec![trust_reward("hana_sato", 250), cash("vault", 500), xp(250)],
            "Twenty-five credits. The rotation is yours to farm.",
        ),
        (
            Some(4),
            "Rotation Profit",
            "Bank $20 of realized profit on items sourced from the Armory.",
            vec![obj_filter_value(
                "realized_profit",
                1,
                filter_source("armory"),
                2_000,
            )],
            vec![trust_reward("hana_sato", 300), cash("vault", 700), xp(350)],
            "Rotation profit, banked. The terminal shows a clean curve.",
        ),
        (
            Some(5),
            "Full Pass",
            "Complete a full pass: forty Armory Credits before the rotation ends.",
            vec![obj("armory_credits", 40)],
            vec![
                trust_reward("hana_sato", 400),
                cash("vault", 1_000),
                xp(500),
            ],
            "A full pass, completed. The futures desk shares its forecasts now.",
        ),
        (
            None,
            "Rotation Sweep",
            "Redeem two offers and earn twenty credits in the same rotation.",
            vec![obj("armory_redeem", 2), obj("armory_credits", 20)],
            vec![cash("vault", 600), trust_reward("hana_sato", 300)],
            "A rotation sweep. The last-chance alerts saved you twice.",
        ),
    ]
}

fn mira_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "First Slot",
            "Mira judges first crafts kindly. Apply one sticker and let the slot tell a story.",
            vec![obj("apply_sticker", 1)],
            vec![trust_reward("mira_okafor", 100), xp(100)],
            "One slot, one sticker, one story started.",
        ),
        (
            Some(1),
            "Peel a Capsule",
            "Open a sticker capsule and read the demand heatmap before you choose the next craft.",
            vec![obj_filter(
                "open_containers",
                1,
                filter_container_kind("sticker_capsule"),
            )],
            vec![
                trust_reward("mira_okafor", 150),
                cash("vault", 300),
                xp(150),
            ],
            "One capsule, peeled. The heatmap pointed the way.",
        ),
        (
            Some(2),
            "Two Slots",
            "Apply two stickers to a single skin and mind the composition.",
            vec![obj("apply_sticker", 2)],
            vec![
                trust_reward("mira_okafor", 200),
                cash("market", 400),
                xp(200),
            ],
            "Two slots, one composition. The studio took notes.",
        ),
        (
            Some(3),
            "Four of a Kind",
            "Craft a four-of-a-kind: the same sticker in four slots (weapon skins hold up to five).",
            vec![obj_filter("apply_sticker", 4, filter_sticker_count(4))],
            vec![
                trust_reward("mira_okafor", 250),
                cash("market", 500),
                xp(250),
            ],
            "Four matching stickers. Mira called it 'a real craft'.",
        ),
        (
            Some(4),
            "Move the Stickers",
            "Complete two sticker trades and keep the best one for the wall.",
            vec![obj_filter("trade_count", 2, filter_category("stickers"))],
            vec![
                trust_reward("mira_okafor", 300),
                cash("market", 700),
                xp(350),
            ],
            "Two sticker trades. The wall gained a keeper.",
        ),
        (
            Some(5),
            "The Masterpiece",
            "Craft another four-of-a-kind and bank $50 of profit on a crafted item.",
            vec![
                obj_filter("apply_sticker", 4, filter_sticker_count(4)),
                obj_value("realized_profit", 1, 5_000),
            ],
            vec![
                trust_reward("mira_okafor", 400),
                cash("market", 1_000),
                xp(500),
            ],
            "A masterpiece, placed with a collector. The gallery has your name.",
        ),
        (
            None,
            "Capsule Season",
            "Open three sticker capsules and log the best pull of the batch.",
            vec![obj_filter(
                "open_containers",
                3,
                filter_container_kind("sticker_capsule"),
            )],
            vec![cash("vault", 600), trust_reward("mira_okafor", 300)],
            "Three capsules, one pull for the gallery. Season's greetings.",
        ),
    ]
}
