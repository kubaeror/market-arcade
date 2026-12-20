//! Contact questlines (part 1 of 2): Mara, Snipe, Mina, Boris, Iris, Nadia.
//! Each contact gets an intro quest (milestone 0), five trust milestones
//! (1–5) and one optional side quest — 7 definitions per contact.

use super::{
    Objective, Prerequisites, Quest, Reward, TrustPrerequisite, cash, filter_event, filter_promo,
    filter_venue, obj, obj_filter, obj_value, q, trust_reward, xp,
};
use crate::content::quests::filter_rarity;

/// A contact questline row: milestone (0 = intro, 1–5, None = side), title,
/// description, objectives, rewards and completion journal.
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
    quests.extend(line("mara_voss", mara_rows()));
    quests.extend(line("snipe_hale", snipe_rows()));
    quests.extend(line("mina_park", mina_rows()));
    quests.extend(line("boris_volkov", boris_rows()));
    quests.extend(line("iris_chen", iris_rows()));
    quests.extend(line("nadia_reyes", nadia_rows()));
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

fn mara_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "The First Lesson",
            "Mara's first lesson is simple: trade in size you can defend. Complete two public trades.",
            vec![obj_filter("trade_count", 2, filter_venue(&["market"]))],
            vec![trust_reward("mara_voss", 100), xp(100)],
            "Lesson one, learned. Mara nodded once.",
        ),
        (
            Some(1),
            "Provide the Bid",
            "Rest two orders and keep them alive until they trade or you cancel them cleanly.",
            vec![obj_filter("place_orders", 2, filter_venue(&["market"]))],
            vec![trust_reward("mara_voss", 150), cash("market", 300), xp(150)],
            "Two resting orders. The desk's philosophy in miniature.",
        ),
        (
            Some(2),
            "Earn the Spread",
            "Bank $20 of realized profit from two-sided trading.",
            vec![obj_value("realized_profit", 1, 2_000)],
            vec![trust_reward("mara_voss", 200), cash("market", 500), xp(250)],
            "The spread earned its keep. Mara filed the lesson.",
        ),
        (
            Some(3),
            "Use the Desk",
            "Move one block through the Liquidity Desk and read the OTC print on the tape.",
            vec![obj_filter("trade_count", 1, filter_venue(&["otc"]))],
            vec![trust_reward("mara_voss", 250), cash("market", 600), xp(300)],
            "One block, one OTC print. The desk worked as promised.",
        ),
        (
            Some(4),
            "Six Quotes",
            "Keep six resting orders alive at once, across at least two different items.",
            vec![obj_filter("place_orders", 6, filter_venue(&["market"]))],
            vec![trust_reward("mara_voss", 300), cash("market", 700), xp(400)],
            "Six quotes at once. The book looks like a professional's now.",
        ),
        (
            Some(5),
            "The Ledger's Balance",
            "Reach $2,000 in net worth the way Mara taught: structure first, size second.",
            vec![obj_value("net_worth", 1, 200_000)],
            vec![
                trust_reward("mara_voss", 400),
                cash("market", 1_000),
                xp(500),
            ],
            "Two thousand in fair value. The Ledger is proud of you.",
        ),
        (
            None,
            "The Block Party",
            "Help Mara clear a big block: execute a single trade worth at least $1,000.",
            vec![obj_value("trade_volume", 1, 100_000)],
            vec![cash("market", 800), trust_reward("mara_voss", 300)],
            "The block cleared. The desk owes you one.",
        ),
    ]
}

fn snipe_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "First Deal",
            "Snipe only teaches fast learners. Catch one promo item before it sells out.",
            vec![obj_filter("vault_purchase", 1, filter_promo())],
            vec![trust_reward("snipe_hale", 100), xp(100)],
            "Promo stock, caught in time. Snipe was impressed.",
        ),
        (
            Some(1),
            "Two Quick Flips",
            "Complete two trades while the ticker is still printing the previous deal.",
            vec![obj_filter("trade_count", 2, filter_venue(&["market"]))],
            vec![
                trust_reward("snipe_hale", 150),
                cash("market", 300),
                xp(150),
            ],
            "Two flips, no hesitation. Speed is a language.",
        ),
        (
            Some(2),
            "Promo Season",
            "Buy two items on sale before the banners change.",
            vec![obj_filter("vault_purchase", 2, filter_promo())],
            vec![trust_reward("snipe_hale", 200), cash("vault", 400), xp(200)],
            "Two promos bagged. The snipers are starting to watch you.",
        ),
        (
            Some(3),
            "Turn the Deal",
            "Bank $15 of realized profit from deal-feed trades.",
            vec![obj_value("realized_profit", 1, 1_500)],
            vec![
                trust_reward("snipe_hale", 250),
                cash("market", 500),
                xp(250),
            ],
            "The deal turned into profit. The feed was right again.",
        ),
        (
            Some(4),
            "Deeper Discounts",
            "Bank $30 of realized profit without holding anything overnight.",
            vec![obj_value("realized_profit", 1, 3_000)],
            vec![
                trust_reward("snipe_hale", 300),
                cash("market", 700),
                xp(350),
            ],
            "Thirty dollars, same-day. No bags held.",
        ),
        (
            Some(5),
            "Apex Flip",
            "Bank $80 of realized profit in a single game day.",
            vec![obj_value("realized_profit", 1, 8_000)],
            vec![
                trust_reward("snipe_hale", 400),
                cash("market", 1_000),
                xp(500),
            ],
            "Eighty in a day. Snipe offered you a chair.",
        ),
        (
            None,
            "Beat the Sniper",
            "Catch a promo and close $10 of profit on it before the timer ends.",
            vec![
                obj_filter("vault_purchase", 1, filter_promo()),
                obj_value("realized_profit", 1, 1_000),
            ],
            vec![cash("market", 600), trust_reward("snipe_hale", 300)],
            "You beat the sniper to the shelf and to the exit.",
        ),
    ]
}

fn mina_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "Stock the Shelves",
            "Mina wants to see you work both sides of the storefront. Buy two items from the Vault.",
            vec![obj("vault_purchase", 2)],
            vec![trust_reward("mina_park", 100), xp(100)],
            "Two items shelved out. Mina logged the sale.",
        ),
        (
            Some(1),
            "Feed the Intake",
            "Sell three items back to VAULT730 and watch your daily quota tick down.",
            vec![obj("vault_buyback", 3)],
            vec![trust_reward("mina_park", 150), cash("vault", 300), xp(150)],
            "Three buybacks, quota respected. The intake smiled.",
        ),
        (
            Some(2),
            "Sale Radar",
            "Buy an item during a clearance and check the stock-left bar before it empties.",
            vec![obj_filter("vault_purchase", 1, filter_promo())],
            vec![trust_reward("mina_park", 200), cash("vault", 400), xp(200)],
            "Clearance caught. The stock bar barely moved before you.",
        ),
        (
            Some(3),
            "Regular Flow",
            "Sell five items to the Vault across at least two categories.",
            vec![obj("vault_buyback", 5)],
            vec![trust_reward("mina_park", 250), cash("vault", 500), xp(250)],
            "Five units in, two categories. The shelves thank you.",
        ),
        (
            Some(4),
            "Buyback Flip",
            "Bank $30 of realized profit by selling into the Vault at the right time.",
            vec![obj_value("realized_profit", 1, 3_000)],
            vec![trust_reward("mina_park", 300), cash("vault", 700), xp(350)],
            "The buyback flip worked. Mina raised your priority.",
        ),
        (
            Some(5),
            "Trusted Supplier",
            "Move ten units into the Vault in a single game day.",
            vec![obj("vault_buyback", 10)],
            vec![
                trust_reward("mina_park", 400),
                cash("vault", 1_000),
                xp(500),
            ],
            "Ten units in a day. You are a supplier now.",
        ),
        (
            None,
            "Clear the Shelf",
            "Help clear an overstocked shelf: three promo buys and five buybacks in one session.",
            vec![
                obj_filter("vault_purchase", 3, filter_promo()),
                obj("vault_buyback", 5),
            ],
            vec![cash("vault", 600), trust_reward("mina_park", 300)],
            "The shelf is clear and the intake state just reopened.",
        ),
    ]
}

fn boris_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "Open the Batch",
            "Boris trusts people who read the odds. Open two containers and compare their drop tables.",
            vec![obj("open_containers", 2)],
            vec![trust_reward("boris_volkov", 100), xp(100)],
            "Two containers, two tables. The odds are now a habit.",
        ),
        (
            Some(1),
            "First Contract",
            "Run your first trade-up and show Boris the float math.",
            vec![obj("trade_up", 1)],
            vec![
                trust_reward("boris_volkov", 150),
                cash("market", 300),
                xp(150),
            ],
            "The contract resolved. The normalized float matched the forecast.",
        ),
        (
            Some(2),
            "Five Opens",
            "Open five containers and log the best pull of the batch.",
            vec![obj("open_containers", 5)],
            vec![
                trust_reward("boris_volkov", 200),
                cash("vault", 400),
                xp(200),
            ],
            "Five opens, one pull worth logging. Boris keeps a ledger too.",
        ),
        (
            Some(3),
            "Two Contracts",
            "Run two trade-ups, at least one across collections.",
            vec![obj("trade_up", 2)],
            vec![
                trust_reward("boris_volkov", 250),
                cash("market", 500),
                xp(250),
            ],
            "Two contracts. The collection math is starting to feel natural.",
        ),
        (
            Some(4),
            "The Big Batch",
            "Open ten containers in one session.",
            vec![obj("open_containers", 10)],
            vec![
                trust_reward("boris_volkov", 300),
                cash("vault", 700),
                xp(350),
            ],
            "Ten opens. The batch's EV settled close to the table.",
        ),
        (
            Some(5),
            "Positive EV",
            "Run a profitable trade-up: bank $50 of realized profit on contract outputs.",
            vec![obj("trade_up", 1), obj_value("realized_profit", 1, 5_000)],
            vec![
                trust_reward("boris_volkov", 400),
                cash("market", 1_000),
                xp(500),
            ],
            "A positive-EV contract, closed. Tinker salutes you.",
        ),
        (
            None,
            "The Spreadsheet",
            "Combine the arts: three opens and one contract in a single session.",
            vec![obj("open_containers", 3), obj("trade_up", 1)],
            vec![cash("market", 600), trust_reward("boris_volkov", 300)],
            "The spreadsheet gained a new row with your name on it.",
        ),
    ]
}

fn iris_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "A First Specimen",
            "Iris collects intent. Acquire a Restricted-or-better skin and show her the float.",
            vec![obj_filter(
                "acquire_item",
                1,
                filter_rarity("rarity_mythical_weapon"),
            )],
            vec![trust_reward("iris_chen", 100), xp(100)],
            "A first specimen. Iris noted the float in her catalog.",
        ),
        (
            Some(1),
            "Fill Her Wish",
            "Fulfill one of Iris' Wanted ads and deliver exactly what she asked for.",
            vec![obj_filter(
                "wanted_fulfill",
                1,
                super::filter_contact("iris_chen"),
            )],
            vec![trust_reward("iris_chen", 150), cash("vault", 300), xp(150)],
            "Her wish, fulfilled. The Circle heard about it.",
        ),
        (
            Some(2),
            "The Float Hunt",
            "Acquire a skin with float at or below 0.10 — the range collectors fight over.",
            vec![obj_filter(
                "acquire_item",
                1,
                super::ObjectiveFilters {
                    max_float_micro: Some(100_000),
                    ..super::ObjectiveFilters::default()
                },
            )],
            vec![trust_reward("iris_chen", 200), cash("market", 400), xp(200)],
            "Float 0.10 or better. The hunt rewarded the patient.",
        ),
        (
            Some(3),
            "Post and Fill",
            "Work both sides of the board: post one Wanted ad and fulfill one.",
            vec![obj("wanted_post", 1), obj("wanted_fulfill", 1)],
            vec![trust_reward("iris_chen", 250), cash("vault", 500), xp(250)],
            "Both sides of the board, cleanly handled.",
        ),
        (
            Some(4),
            "Classified Piece",
            "Acquire a Classified-tier skin for the collection.",
            vec![obj_filter(
                "acquire_item",
                1,
                filter_rarity("rarity_legendary_weapon"),
            )],
            vec![trust_reward("iris_chen", 300), cash("market", 700), xp(350)],
            "A Classified piece. The catalog is richer for it.",
        ),
        (
            Some(5),
            "Covert Caliber",
            "Acquire a Covert-tier skin. Iris reserves her warmest word for this: impeccable.",
            vec![obj_filter(
                "acquire_item",
                1,
                filter_rarity("rarity_ancient_weapon"),
            )],
            vec![
                trust_reward("iris_chen", 400),
                cash("market", 1_000),
                xp(500),
            ],
            "Covert, acquired. 'Impeccable,' Iris said, and meant it.",
        ),
        (
            None,
            "Certify the Piece",
            "Deliver a Classified piece and fill a collector's ad in the same week.",
            vec![
                obj_filter("acquire_item", 1, filter_rarity("rarity_legendary_weapon")),
                obj("wanted_fulfill", 1),
            ],
            vec![cash("vault", 600), trust_reward("iris_chen", 300)],
            "The piece is certified in her eyes. The fee was worth it.",
        ),
    ]
}

fn nadia_rows() -> Vec<Row> {
    vec![
        (
            Some(0),
            "Say Hi to the Chat",
            "Nadia trades with the chat watching. Make one trade and read the attention it draws.",
            vec![obj_filter("trade_count", 1, filter_venue(&["market"]))],
            vec![trust_reward("nadia_reyes", 100), xp(100)],
            "One trade, one clip. The chat noticed.",
        ),
        (
            Some(1),
            "Three for the Stream",
            "Complete three trades while the stream is live.",
            vec![obj_filter("trade_count", 3, filter_venue(&["market"]))],
            vec![
                trust_reward("nadia_reyes", 150),
                cash("market", 300),
                xp(150),
            ],
            "Three trades, clipped and clipped again.",
        ),
        (
            Some(2),
            "Catch the Hype",
            "Be present when a hype event ignites, and trade inside its window.",
            vec![
                obj_filter(
                    "witness_event",
                    1,
                    filter_event(&["streamer_hype", "major"]),
                ),
                obj_filter("trade_count", 1, filter_event(&["streamer_hype", "major"])),
            ],
            vec![
                trust_reward("nadia_reyes", 200),
                cash("market", 400),
                xp(200),
            ],
            "The hype window paid. The chat said you were early.",
        ),
        (
            Some(3),
            "Ride the Trend",
            "Bank $20 of realized profit on a trending item.",
            vec![obj_value("realized_profit", 1, 2_000)],
            vec![
                trust_reward("nadia_reyes", 250),
                cash("market", 500),
                xp(250),
            ],
            "The trend rose, you rode it, it paid.",
        ),
        (
            Some(4),
            "Sell the Peak",
            "Bank $50 of realized profit and get out before the cool-off.",
            vec![obj_value("realized_profit", 1, 5_000)],
            vec![
                trust_reward("nadia_reyes", 300),
                cash("market", 700),
                xp(350),
            ],
            "Sold at the peak. The cool-off never touched you.",
        ),
        (
            Some(5),
            "Headline Trader",
            "Execute a trade worth at least $500 and bank $80 of realized profit in the same day.",
            vec![
                obj_value("trade_volume", 1, 50_000),
                obj_value("realized_profit", 1, 8_000),
            ],
            vec![
                trust_reward("nadia_reyes", 400),
                cash("market", 1_000),
                xp(500),
            ],
            "A $500 print and $80 banked. The stream clipped the headline.",
        ),
        (
            None,
            "Feed the Hype",
            "Catch a promo item and close $20 of profit before the trend cools.",
            vec![
                obj_filter("vault_purchase", 1, filter_promo()),
                obj_value("realized_profit", 1, 2_000),
            ],
            vec![cash("market", 600), trust_reward("nadia_reyes", 300)],
            "You fed the hype and the hype fed you back.",
        ),
    ]
}
