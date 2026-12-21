use super::{
    Contact, Param, Unlock, UnlockCondition, Voice, avatar, chapter_condition, perk,
    stat_condition, trust,
};

pub(super) fn mara() -> Contact {
    Contact {
        id: "mara_voss".to_owned(),
        name: "Mara Voss".to_owned(),
        nickname: "The Ledger".to_owned(),
        role: "Retired market maker turned mentor; runs the Liquidity Desk".to_owned(),
        firm: "Voss Liquidity".to_owned(),
        bio: "Two decades on institutional desks taught Mara that markets reward patience and structure. She now coaches traders who keep their word and their books clean, and her Liquidity Desk quietly moves size for the careful few.".to_owned(),
        avatar: avatar("MV", "#2e5d8f", "#7fb2e5"),
        voice: Voice { tone: "measured".to_owned(), greeting: "The book is open. Show me you can read it.".to_owned() },
        services: vec!["liquidity_desk".to_owned(), "exchange_partner".to_owned()],
        patron_of: vec!["architect".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![UnlockCondition {
                kind: "profile_start".to_owned(),
                value: None,
                chapter: None,
                note: "Mara introduces herself when a new profile enters the world.".to_owned(),
            }],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "fair_value_gauge", "Fair Value Gauge",
                "Shows a fair-value band and spread on every item card, computed from reference price, book depth and Vault quotes.",
                &["valuation"], &[("band_bps", Param::int(200))]),
            perk(2, "order_book_heat", "Order Book Heat",
                "Heatmap of book depth with large walls highlighted, so resting interest is visible at a glance.",
                &["market_book"], &[]),
            perk(3, "liquidity_desk_otc", "Liquidity Desk",
                "Unlocks block OTC trades on the Market, settled from Market Balance at negotiated mid-based prices.",
                &["otc_market"], &[("min_volume_cents", Param::int(20_000)), ("commission_bps", Param::int(250))]),
            perk(4, "liquidity_radar", "Liquidity Radar",
                "Preview of the largest resting orders across active SKUs, plus better OTC terms.",
                &["market_book", "otc_market"], &[("commission_bps", Param::int(175))]),
            perk(5, "market_wrap", "Market Wrap",
                "A personal end-of-day Market Wrap with the day's flow, plus the best OTC terms.",
                &["otc_market"], &[("commission_bps", Param::int(100))]),
        ],
    }
}

pub(super) fn snipe() -> Contact {
    Contact {
        id: "snipe_hale".to_owned(),
        name: "Snipe Hale".to_owned(),
        nickname: "The Flipper".to_owned(),
        role: "Flipper and sniper; runs a small trading house".to_owned(),
        firm: "Snipe & Co.".to_owned(),
        bio: "Snipe made his name pulling discounted listings out from under slower traders. He respects speed, hates bag-holding, and will teach anyone fast enough to keep up with his deal feed.".to_owned(),
        avatar: avatar("SH", "#c2703d", "#f2b279"),
        voice: Voice { tone: "rat-a-tat".to_owned(), greeting: "Deal's live. You in or you watching?".to_owned() },
        services: vec!["exchange_partner".to_owned()],
        patron_of: Vec::new(),
        ally_of: vec!["architect".to_owned()],
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(2, "Introduced during campaign chapter 2 (The Spread)."),
                stat_condition("realized_profit_cents", 2_500, "Or your first $25 of realized profit."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "deal_feed", "Deal Feed",
                "Live feed of listings and promos priced at least 15% below Steam Price from the last tick.",
                &["deal_feed"], &[("discount_threshold_bps", Param::int(1_500))]),
            perk(2, "watchlist_alerts", "Watchlist Alerts",
                "Alerts on your watchlist items, and the deal feed widens to a 10% threshold.",
                &["deal_feed", "watchlist"], &[("discount_threshold_bps", Param::int(1_000))]),
            perk(3, "promo_preview_15m", "Early Promo Preview",
                "VAULT730 promo previews 15 game minutes before the public banner drops.",
                &["promo_preview"], &[("preview_minutes", Param::int(15))]),
            perk(4, "promo_preview_30m", "Priority Promo Alerts",
                "Promo previews 30 game minutes ahead, with priority alerts for the deepest discounts.",
                &["promo_preview"], &[("preview_minutes", Param::int(30))]),
            perk(5, "reserved_lots", "Reserved Lots",
                "Access to limited opportunity packs from restocks, reserved briefly before public listing.",
                &["lot_reserve"], &[("reservation_minutes", Param::int(15))]),
        ],
    }
}

pub(super) fn mina() -> Contact {
    Contact {
        id: "mina_park".to_owned(),
        name: "Mina Park".to_owned(),
        nickname: "The Floor Manager".to_owned(),
        role: "VAULT730 storefront manager: stock, promos and intake".to_owned(),
        firm: "VAULT730".to_owned(),
        bio: "Mina keeps the Vault's shelves turning. She knows exactly how much the house will pay for any skin on any day, and she decides who hears about a sale before the banner goes up.".to_owned(),
        avatar: avatar("MP", "#8f7ac2", "#cbb8f0"),
        voice: Voice { tone: "brisk".to_owned(), greeting: "Shelves are stocked. Mind the intake limits.".to_owned() },
        services: vec!["vault_store".to_owned(), "intake_desk".to_owned()],
        patron_of: vec!["architect".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(1, "Introduced during campaign chapter 1 (First Deposits)."),
                stat_condition("vault_purchase_count", 1, "Or your first VAULT730 purchase."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "intake_overview", "Buyback Calculator",
                "Buyback calculator, the promo calendar and the live Vault intake state on every item card.",
                &["intake_overview"], &[]),
            perk(2, "early_sale_access", "Early Sale Access",
                "Clearance previews 30 game minutes early, plus Intake Priority: your daily buyback quota grows.",
                &["promo_preview", "intake_priority"], &[("preview_minutes", Param::int(30)), ("quota_bonus_bps", Param::int(2_500))]),
            perk(3, "buyback_boost", "Buyback Boost",
                "Buyback quotes improve by 1% within the no-arbitrage limit, and previews come 60 minutes early.",
                &["buyback_boost", "promo_preview"], &[("boost_bps", Param::int(100)), ("preview_minutes", Param::int(60))]),
            perk(4, "clearance_intel", "Clearance Intel",
                "A shortlist of SKUs likely to hit clearance, buyback improves to +1.5%, Intake Priority doubles.",
                &["clearance_intel", "buyback_boost", "intake_priority"], &[("boost_bps", Param::int(150)), ("quota_bonus_bps", Param::int(5_000))]),
            perk(5, "promo_reservation", "Promo Reservation",
                "Buyback improves to +2% and you can reserve up to two units of promo stock for 15 minutes before launch.",
                &["buyback_boost", "promo_reservation"], &[("boost_bps", Param::int(200)), ("reservation_minutes", Param::int(15)), ("reservation_units", Param::int(2))]),
        ],
    }
}

pub(super) fn boris() -> Contact {
    Contact {
        id: "boris_volkov".to_owned(),
        name: "Boris Volkov".to_owned(),
        nickname: "Tinker".to_owned(),
        role: "Alchemist of containers and trade-ups".to_owned(),
        firm: "Casewright Alchemy".to_owned(),
        bio: "Boris treats the trade-up contract as a science: collections, floats, edition odds. He runs the most patient unboxing operation on the floor and shares his spreadsheets with anyone who shares his obsession.".to_owned(),
        avatar: avatar("BV", "#5c7a4f", "#a8c98f"),
        voice: Voice { tone: "methodical".to_owned(), greeting: "Ten go in. One comes out. Choose the ten wisely.".to_owned() },
        services: vec!["exchange_partner".to_owned(), "wanted_board".to_owned()],
        patron_of: vec!["curator".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(3, "Introduced during campaign chapter 3 (Sealed & Unsealed)."),
                stat_condition("trade_up_count", 1, "Or your first trade-up contract."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "tradeup_calculator", "Trade-Up Calculator",
                "Full trade-up calculator: outcomes, collections, odds, normalized float and EV.",
                &["tradeup_calculator"], &[]),
            perk(2, "odds_overlay", "Odds Overlay",
                "Odds and EV overlay on every container card, including StatTrak and rare-special bands.",
                &["odds_overlay"], &[]),
            perk(3, "bulk_lots", "Bulk Container Lots",
                "Bulk container packs from VAULT730 at a small discount, with a daily purchase limit.",
                &["bulk_lots"], &[("discount_bps", Param::int(500)), ("daily_lots", Param::int(3))]),
            perk(4, "bulk_lot_alerts", "Restock Alerts",
                "Larger bulk lots plus alerts when fresh containers land in the Vault's stock.",
                &["bulk_lots", "bulk_lot_alerts"], &[("daily_lots", Param::int(5))]),
            perk(5, "contract_watchlist", "Contract Watchlist",
                "Notifications when a trade-up contract turns positive-EV, plus the best bulk lot terms.",
                &["contract_watchlist"], &[]),
        ],
    }
}

pub(super) fn iris() -> Contact {
    Contact {
        id: "iris_chen".to_owned(),
        name: "Dr. Iris Chen".to_owned(),
        nickname: "The Curator".to_owned(),
        role: "Collector of rare patterns, floats and sticker crafts; runs a collector fund".to_owned(),
        firm: "Redline Syndicate".to_owned(),
        bio: "Iris catalogs the market like a museum: every float range, pattern tier and craft composition has a place. She pays premiums for missing pieces and certifies the few items that deserve a pedigree.".to_owned(),
        avatar: avatar("IC", "#a3415c", "#e79aa8"),
        voice: Voice { tone: "precise".to_owned(), greeting: "Show me something the market has not seen.".to_owned() },
        services: vec!["collector_circle".to_owned(), "certification".to_owned(), "exchange_partner".to_owned()],
        patron_of: vec!["curator".to_owned()],
        ally_of: Vec::new(),
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(4, "Introduced during campaign chapter 4 (Social Capital)."),
                stat_condition("wanted_fulfill_count", 1, "Or fulfilling your first Wanted ad."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "pattern_guide", "Pattern & Float Guide",
                "Pattern and float guide plus Curator's Value: her collector-side valuation of any variant.",
                &["pattern_guide"], &[]),
            perk(2, "curator_wanted_ads", "Curator's Wanted Ads",
                "Premium Wanted ads for rare specimens, often paying above market for the right float.",
                &["wanted_ads"], &[("premium_bps", Param::int(1_000))]),
            perk(3, "collector_circle", "Collector Circle",
                "Trade with fellow collectors at better rare-item valuations, and consign items to Collector Auctions; certification service unlocks.",
                &["collector_circle", "certification"], &[("valuation_bonus_bps", Param::int(300))]),
            perk(4, "collector_preview", "Curator's Targets",
                "Early preview of her collecting targets and priority auction viewing.",
                &["collector_circle"], &[]),
            perk(5, "curator_offers", "Direct Offers",
                "Direct offers from Iris for exceptional specimens, with the highest collector premiums.",
                &["curator_offers"], &[("premium_bps", Param::int(800))]),
        ],
    }
}

pub(super) fn nadia() -> Contact {
    Contact {
        id: "nadia_reyes".to_owned(),
        name: "Nadia Reyes".to_owned(),
        nickname: "Spark".to_owned(),
        role: "Streamer and trendsetter; her attention moves demand".to_owned(),
        firm: "Reyes Live".to_owned(),
        bio: "When Nadia opens a case on stream, the capsule market feels it. She trades loud, hypes fast and cools off quicker — and she always knows what the chat will want next week.".to_owned(),
        avatar: avatar("NR", "#d18a2a", "#f5cf7e"),
        voice: Voice { tone: "electric".to_owned(), greeting: "You saw the trend before it trended, right?".to_owned() },
        services: vec!["trend_contracts".to_owned(), "exchange_partner".to_owned()],
        patron_of: vec!["signal".to_owned()],
        ally_of: vec!["syndicate".to_owned()],
        unlock: Unlock {
            any_of: true,
            conditions: vec![
                chapter_condition(5, "Introduced during campaign chapter 5 (Tape Reading)."),
                stat_condition("major_witnessed", 1, "Or witnessing your first Major cycle."),
            ],
        },
        trust_levels: trust(),
        perks: vec![
            perk(1, "trend_radar", "Trend Radar",
                "A live list of SKUs with rising attention and hype probability.",
                &["trend_radar"], &[]),
            perk(2, "hype_alerts", "Hype Alerts",
                "Signals when a trend ignites and when it peaks or cools.",
                &["hype_alerts"], &[]),
            perk(3, "trend_contracts", "Trend Contracts",
                "Sponsored Wanted ads during hype windows that pay a premium for fast delivery.",
                &["trend_contracts"], &[("premium_bps", Param::int(1_500))]),
            perk(4, "collab_quests", "Collab Quests",
                "Occasional collaborative quests with extra rewards during her featured streams.",
                &["collab_quests"], &[]),
            perk(5, "featured_drops", "Featured Drop Intel",
                "Early word on her next featured drops, plus peak-timing signals.",
                &["featured_drops", "hype_alerts"], &[]),
        ],
    }
}
