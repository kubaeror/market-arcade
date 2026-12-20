//! `data/content/contacts.json` — the twelve world contacts, trust ladder,
//! perks (engine feature flags) and unlock conditions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope, Param,
};

/// Contacts payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contacts {
    pub note: String,
    pub trust_ladder_note: String,
    pub contacts: Vec<Contact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub nickname: String,
    pub role: String,
    pub firm: String,
    pub bio: String,
    pub avatar: Avatar,
    pub voice: Voice,
    pub services: Vec<String>,
    pub patron_of: Vec<String>,
    pub ally_of: Vec<String>,
    pub unlock: Unlock,
    /// Five levels (1–5) with cumulative trust XP required at each level.
    pub trust_levels: Vec<TrustLevel>,
    /// Five perks, one per level.
    pub perks: Vec<Perk>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Avatar {
    pub initials: String,
    pub color: String,
    pub accent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Voice {
    pub tone: String,
    pub greeting: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unlock {
    /// When true, any single condition unlocks the contact (OR). When false,
    /// all listed conditions must be met (AND).
    pub any_of: bool,
    pub conditions: Vec<UnlockCondition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnlockCondition {
    pub kind: String,
    /// Numeric threshold for stat conditions (cents, counts, bps).
    pub value: Option<i64>,
    /// Campaign chapter for `campaign_chapter` conditions (1–16).
    pub chapter: Option<u8>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustLevel {
    pub level: u8,
    pub xp_required: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Perk {
    pub level: u8,
    pub id: String,
    pub name: String,
    pub description: String,
    /// Engine feature tags consumed by the relevant systems; the full
    /// vocabulary is documented in docs/CONTENT.md.
    pub feature_tags: Vec<String>,
    /// Integer params (bps/cents/micros) for the engine feature.
    pub params: BTreeMap<String, Param>,
}

/// Builds the committed contacts content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Contacts> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Contacts {
            note: "Twelve persistent world characters. Each contact unlocks at Trust level 1 with their first perk; levels 2–5 are earned with Trust XP. Contacts never leave the network (§12.4).".to_owned(),
            trust_ladder_note: "Cumulative Trust XP required per level. Base values are scaled by the difficulty trust_threshold_multiplier_micro from config.json (Casual 0.8x, Standard 1.0x, Hardcore 1.2x).".to_owned(),
            contacts: vec![
                mara(),
                snipe(),
                mina(),
                boris(),
                iris(),
                nadia(),
                theo(),
                viktor(),
                cipher(),
                elias(),
                hana(),
                mira(),
            ],
        },
    }
}

fn avatar(initials: &str, color: &str, accent: &str) -> Avatar {
    Avatar {
        initials: initials.to_owned(),
        color: color.to_owned(),
        accent: accent.to_owned(),
    }
}

fn trust() -> Vec<TrustLevel> {
    vec![
        TrustLevel {
            level: 1,
            xp_required: 0,
        },
        TrustLevel {
            level: 2,
            xp_required: 1_000,
        },
        TrustLevel {
            level: 3,
            xp_required: 3_000,
        },
        TrustLevel {
            level: 4,
            xp_required: 7_000,
        },
        TrustLevel {
            level: 5,
            xp_required: 15_000,
        },
    ]
}

fn chapter_condition(chapter: u8, note: &str) -> UnlockCondition {
    UnlockCondition {
        kind: "campaign_chapter".to_owned(),
        value: None,
        chapter: Some(chapter),
        note: note.to_owned(),
    }
}

fn stat_condition(kind: &str, value: i64, note: &str) -> UnlockCondition {
    UnlockCondition {
        kind: kind.to_owned(),
        value: Some(value),
        chapter: None,
        note: note.to_owned(),
    }
}

fn perk(
    level: u8,
    id: &str,
    name: &str,
    description: &str,
    tags: &[&str],
    params: &[(&str, Param)],
) -> Perk {
    Perk {
        level,
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        feature_tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        params: params
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    }
}

fn mara() -> Contact {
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

fn snipe() -> Contact {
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

fn mina() -> Contact {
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

fn boris() -> Contact {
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

fn iris() -> Contact {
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

fn nadia() -> Contact {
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

fn theo() -> Contact {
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

fn viktor() -> Contact {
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

fn cipher() -> Contact {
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

fn elias() -> Contact {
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

fn hana() -> Contact {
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

fn mira() -> Contact {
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

/// Serializes the contacts envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("contacts serialize")
}
