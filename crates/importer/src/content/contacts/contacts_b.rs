use super::{
    Contact, Param, Unlock, Voice, avatar, chapter_condition, perk, stat_condition, trust,
};

pub(super) fn theo() -> Contact {
    Contact {
        id: "theo_ghost".to_owned(),
        name: "Theo \u{201c}Ghost\u{201d}".to_owned(),
        nickname: "The Wire".to_owned(),
        role: "Investigative journalist and leaker with sources in the newsroom".to_owned(),
        firm: "The Vault Gazette".to_owned(),
        bio: "Ghost never appears on camera, but every newsroom has his number. He trades a little and leaks a lot: rumors, calendar slips, whispers about who is quietly moving size.".to_owned(),
        avatar: avatar("TG", "#4b4b52", "#b9b9c4"),
        voice: Voice { tone: "deadpan".to_owned(), greeting: "Off the record: someone moved size last night.".to_owned() },
        services: vec!["info_network".to_owned()],
        patron_of: vec!["signal".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(6, "Introduced during campaign chapter 6 (Signal & Noise)."),
                stat_condition("rumor_articles_read", 3, "Or reading three rumor articles in the newsroom."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "rumor_credibility", "Rumor Credibility",
                "Credibility ratings on every rumor in the mill, from unverified to high confidence.",
                &["rumor_credibility"], &[]),
            perk(2, "calendar_leaks", "Calendar Leaks",
                "Early alerts on new rumors, and known calendar events one game day before publication.",
                &["calendar_leaks"], &[("lead_days", Param::int(1))]),
            perk(3, "tomorrow_paper", "Tomorrow's Paper",
                "A preview of the categories and collections the next update will touch.",
                &["tomorrow_paper"], &[]),
            perk(4, "whispers", "Whispers",
                "Probability estimates for uncertain events and early warnings of instability.",
                &["whispers"], &[]),
            perk(5, "deep_throat", "Deep Throat",
                "The full known calendar well in advance, plus exclusive info contracts.",
                &["deep_throat"], &[]),
        ],
    }
}

pub(super) fn viktor() -> Contact {
    Contact {
        id: "viktor_orlov".to_owned(),
        name: "Viktor Orlov".to_owned(),
        nickname: "Maelstrom".to_owned(),
        role: "Whale and manipulator; builds and unwinds large positions".to_owned(),
        firm: "Maelstrom Capital".to_owned(),
        bio: "Viktor moves quietly until he doesn't. He accumulates floats, waits for the crowd, and distributes into euphoria. His desk books size for those with the balance to take it.".to_owned(),
        avatar: avatar("VO", "#6b3f7a", "#c39bd1"),
        voice: Voice { tone: "gravel".to_owned(), greeting: "The float is thin. Someone should own it.".to_owned() },
        services: vec!["whale_desk".to_owned(), "exchange_partner".to_owned()],
        patron_of: vec!["syndicate".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(8, "Introduced during campaign chapter 8 (The First Corner)."),
                stat_condition("float_share_bps", 1_500, "Or holding at least 15% of any SKU's estimated float."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "whale_watch", "Whale Watch",
                "A feed of big fills and accumulation/distribution signals across the tape.",
                &["whale_watch"], &[]),
            perk(2, "float_map", "Float Map",
                "Estimated free float, strong-hand positions and whale holdings per SKU.",
                &["float_map"], &[]),
            perk(3, "whale_desk", "Whale Desk",
                "Block OTC trades settled from Vault Balance at negotiated prices.",
                &["otc_vault"], &[("min_volume_cents", Param::int(50_000))]),
            perk(4, "liquidation_warnings", "Storm Warnings",
                "Early warnings of large liquidations, plus tighter OTC spreads.",
                &["liquidation_wire", "otc_vault"], &[("commission_bps", Param::int(200))]),
            perk(5, "syndicate_seat", "Syndicate Seat",
                "Occasional advance word on Viktor's targets and moves, with the best desk terms.",
                &["syndicate_seat", "otc_vault"], &[("commission_bps", Param::int(100))]),
        ],
    }
}

pub(super) fn cipher() -> Contact {
    Contact {
        id: "cipher_nowak".to_owned(),
        name: "Tomasz \u{201c}Cipher\u{201d} Nowak".to_owned(),
        nickname: "The Broker".to_owned(),
        role: "Private broker; owns the Quiet Desk".to_owned(),
        firm: "Cipher Desk".to_owned(),
        bio: "Cipher matches buyers and sellers who would rather not be seen. His book is a network of anonymous desks, and his cut falls as your trust rises. Leaks are bad for business — his and yours.".to_owned(),
        avatar: avatar("CN", "#2f6e63", "#7fc4b4"),
        voice: Voice { tone: "low".to_owned(), greeting: "Quietly, then. The tape will never know.".to_owned() },
        services: vec!["quiet_desk".to_owned()],
        patron_of: vec!["syndicate".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(7, "Introduced during campaign chapter 7 (The Quiet Invitation) — unlocks the Quiet Desk."),
                stat_condition("exchange_volume_cents", 50_000, "Or $500 of lifetime Exchange volume."),
                stat_condition("net_worth_cents", 200_000, "Or a net worth of $2,000."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "quiet_desk", "Quiet Desk",
                "Private Quiet bids and asks quoted as a percentage of FVM; broker cut 4.0%.",
                &["quiet_desk"], &[("cut_bps", Param::int(400))]),
            perk(2, "quiet_network", "Wider Network",
                "More counterparties, cut 3.5%, and smaller Exposure gains on small trades.",
                &["quiet_desk"], &[("cut_bps", Param::int(350))]),
            perk(3, "quiet_sourcing", "Quiet Sourcing",
                "Negotiated multi-item exchanges and sourcing orders for specific SKUs; cut 3.0%.",
                &["quiet_desk", "quiet_sourcing"], &[("cut_bps", Param::int(300))]),
            perk(4, "quiet_resilience", "Leak Resistance",
                "Larger counterparties, cut 2.5%, and stronger resistance to leaks.",
                &["quiet_desk"], &[("cut_bps", Param::int(250))]),
            perk(5, "ghost_protocol", "Ghost Protocol",
                "The best counterparties, cut 2.0%, the lowest leak risk and the largest tickets.",
                &["quiet_desk", "ghost_protocol"], &[("cut_bps", Param::int(200))]),
        ],
    }
}

pub(super) fn elias() -> Contact {
    Contact {
        id: "elias_ward".to_owned(),
        name: "Elias Ward".to_owned(),
        nickname: "The Liquidator".to_owned(),
        role: "Liquidator of failed firms; runs the Liquidation Desk and lot auctions".to_owned(),
        firm: "Ward Receivers".to_owned(),
        bio: "Every bankruptcy on the floor ends up on Elias' desk. He prices the wreckage, packs it into lots and runs the auctions — and he always remembers who bought early and paid fair.".to_owned(),
        avatar: avatar("EW", "#7d6a3a", "#d3c07e"),
        voice: Voice { tone: "dry".to_owned(), greeting: "Somewhere a firm is drowning. Bring cash.".to_owned() },
        services: vec!["liquidation_desk".to_owned(), "liquidation_lots".to_owned()],
        patron_of: vec!["architect".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(11, "Introduced during campaign chapter 11 (Distressed Assets)."),
                stat_condition("bankruptcy_witnessed", 1, "Or witnessing your first bankruptcy wave."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "liquidation_wire", "Liquidation Wire",
                "Alerts on upcoming bankruptcies and liquidation lots before they hit the public feed.",
                &["liquidation_wire"], &[]),
            perk(2, "lot_previews", "Lot Previews",
                "Content and valuation previews of lots, plus access to small liquidation lots.",
                &["lot_previews"], &[]),
            perk(3, "liquidation_auctions", "Liquidation Auctions",
                "Bid on larger liquidation lots, settled from Vault Balance.",
                &["liquidation_auctions"], &[]),
            perk(4, "auction_terms", "Preferred Terms",
                "Larger lots, priority viewing and a lower auction fee.",
                &["liquidation_auctions", "lot_previews"], &[("fee_discount_bps", Param::int(5_000))]),
            perk(5, "receivers_circle", "Receiver's Circle",
                "The best packages, plus direct negotiation with drowning whales before public liquidation.",
                &["receivers_circle"], &[]),
        ],
    }
}

pub(super) fn hana() -> Contact {
    Contact {
        id: "hana_sato".to_owned(),
        name: "Hana Sato".to_owned(),
        nickname: "Terminal".to_owned(),
        role: "Armory and rotation analyst; knows the rhythm of offers and cycles".to_owned(),
        firm: "Sato Terminal Research".to_owned(),
        bio: "Hana reverse-engineers the Armory like a clockwork: pass economics, credit shadow prices, rotation themes. If you want to know what the next rotation rewards, she is the terminal to ask.".to_owned(),
        avatar: avatar("HS", "#2e6e8f", "#8fc8e8"),
        voice: Voice { tone: "crisp".to_owned(), greeting: "The rotation resets in four weeks. Position accordingly.".to_owned() },
        services: vec!["armory_desk".to_owned()],
        patron_of: vec!["signal".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(9, "Introduced during campaign chapter 9 (Terminal Velocity)."),
                stat_condition("armory_pass_completed", 1, "Or completing your first Armory Pass."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "armory_ev", "Armory EV Scanner",
                "Credit-implied EV for every Armory offer, benchmarked against live market prices.",
                &["armory_ev"], &[]),
            perk(2, "rotation_preview", "Rotation Preview",
                "A partial preview of the next rotation one game day before publication.",
                &["rotation_preview"], &[("lead_days", Param::int(1))]),
            perk(3, "bulk_pass_desk", "Bulk Pass Desk",
                "Buy passes in discounted bundles (limited), plus the rotation history archive.",
                &["bulk_pass_desk"], &[("discount_bps", Param::int(400)), ("bundle_size", Param::int(3))]),
            perk(4, "terminal_overflow", "Terminal Overflow",
                "Last-chance alerts for offers leaving the rotation, and bigger bundle allocations.",
                &["terminal_overflow"], &[]),
            perk(5, "armory_futures", "Armory Futures",
                "Forecasts of the next Operation or rotation theme, and planned whale redemptions.",
                &["armory_futures"], &[]),
        ],
    }
}

pub(super) fn mira() -> Contact {
    Contact {
        id: "mira_okafor".to_owned(),
        name: "Mira Okafor".to_owned(),
        nickname: "Sticker Queen".to_owned(),
        role: "Collector and patron of sticker crafts; capsule expert".to_owned(),
        firm: "Okafor Gallery".to_owned(),
        bio: "Mira judges a skin by the story on its slots. She commissions four-of-a-kind crafts, brokers masterpieces to collectors and reads capsule supply like weather. Her studio is where stickers become legends.".to_owned(),
        avatar: avatar("MO", "#9c5a2e", "#e3b48a"),
        voice: Voice { tone: "warm".to_owned(), greeting: "Four slots, one story. What will yours say?".to_owned() },
        services: vec!["craft_studio".to_owned(), "capsule_circle".to_owned()],
        patron_of: vec!["curator".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(10, "Introduced during campaign chapter 10 (Paper Crowns)."),
                stat_condition("sticker_craft_4x", 1, "Or completing your first 4x sticker craft."),
                stat_condition("capsule_open_count", 1, "Or opening your first capsule."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "craft_studio", "Craft Studio",
                "A guide to craft compositions, a demand heatmap for stickers and craft valuations.",
                &["craft_studio"], &[]),
            perk(2, "craft_commissions", "Craft Commissions",
                "Premium Wanted ads for specific crafts, paying collectors' premiums.",
                &["craft_commissions"], &[("premium_bps", Param::int(1_200))]),
            perk(3, "capsule_circle", "Capsule Circle",
                "Capsule EV and alerts for new capsules, plus early access to limited capsule batches.",
                &["capsule_circle"], &[]),
            perk(4, "showcase_brokerage", "Showcase Brokerage",
                "Better valuations for crafted items in the Collector Circle and Exchange, plus auction consignment.",
                &["showcase_brokerage", "collector_circle"], &[]),
            perk(5, "masterpiece", "Masterpiece",
                "Trophy craft commissions with the highest premiums, and her private picks before each rotation.",
                &["masterpiece"], &[("premium_bps", Param::int(2_000))]),
        ],
    }
}
