use super::{
    Quest, campaign_quest, cash, filter_article, filter_contact, filter_container_kind,
    filter_promo, filter_venue, loot_category, loot_sku, obj, obj_filter, obj_value, trust_reward,
    unlock_contact_reward, xp,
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
