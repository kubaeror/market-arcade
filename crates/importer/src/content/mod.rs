//! VAULT730 content data pack: types, deterministic generation and validation
//! for `data/content/*.json` (config, contacts, quests, events, office, firms).
//!
//! The modules in this directory hold the serde models, the deterministic
//! generators (see [`gen`]) and the integrity validator (see [`validate`]).
//! The committed JSON under `data/content/` is the source of truth for the
//! engine; `gen-content` reproduces it byte-for-byte for a fixed timestamp.

pub mod agent_identities;
pub mod config;
pub mod contacts;
pub mod events;
pub mod firms;
pub mod generate;
pub mod office;
pub mod quests;
pub mod validate;

/// Schema version shared by all seven content files.
pub const CONTENT_SCHEMA_VERSION: u32 = 1;
/// Semantic content version, bumped on manual content edits.
pub const CONTENT_VERSION: &str = "1.0.0";
/// Fixed `generated_at` embedded in the committed content files.
pub const COMMITTED_GENERATED_AT: &str = "2026-12-20T00:00:00Z";

/// The four skill paths.
pub const PATHS: [&str; 4] = ["architect", "curator", "syndicate", "signal"];
/// The three difficulty profiles.
pub const DIFFICULTIES: [&str; 3] = ["casual", "standard", "hardcore"];
/// Wallets (cash rewards and escrow targets).
pub const WALLETS: [&str; 2] = ["market", "vault"];
/// Quest categories.
pub const QUEST_CATEGORIES: [&str; 7] = [
    "campaign", "contact", "weekly", "daily", "job", "armory", "legacy",
];
/// Reset groups shared by recurring quest pools.
pub const RESET_GROUPS: [&str; 3] = ["weekly", "daily", "armory_rotation"];

/// Objective kinds from plan §0.2, plus five documented extensions
/// (`place_orders`, `read_article`, `witness_event`, `complete_quests`,
/// `acquire_item`) recorded in `docs/CONTENT.md` under "engine requirements".
pub const OBJECTIVE_KINDS: [&str; 29] = [
    "trade_count",
    "trade_volume",
    "realized_profit",
    "vault_buyback",
    "vault_purchase",
    "open_containers",
    "trade_up",
    "apply_sticker",
    "quiet_trade",
    "lot_buy",
    "auction_win",
    "wanted_fulfill",
    "wanted_post",
    "exchange_trade",
    "armory_pass",
    "armory_redeem",
    "armory_credits",
    "prediction_trade",
    "credit_repay",
    "place_locker",
    "net_worth",
    "hold_float_percent",
    "contact_trust",
    "league_join",
    // Documented extensions (see docs/CONTENT.md §engine requirements):
    "place_orders",
    "read_article",
    "witness_event",
    "complete_quests",
    "acquire_item",
];

/// Reward kinds from plan §0.2.
pub const REWARD_KINDS: [&str; 7] = [
    "cash",
    "loot",
    "xp",
    "trust",
    "armory_credits",
    "title",
    "unlock_contact",
];

/// Choice effect kinds from plan §0.2.
pub const CHOICE_EFFECT_KINDS: [&str; 3] = ["trust", "set_flag", "reward"];

/// Public tape venues.
pub const VENUES: [&str; 10] = [
    "market",
    "vault_retail",
    "vault_buyback",
    "exchange",
    "wanted",
    "otc",
    "quiet",
    "bundle",
    "auction",
    "liquidation",
];

/// Scheduled world-event kinds (Task 9 consumes these fixed kinds).
pub const WORLD_EVENT_KINDS: [&str; 5] = [
    "weekly_reset",
    "armory_rotation",
    "content_update",
    "major",
    "day_cycle",
];

/// Flash event kinds (Task 9 consumes these fixed kinds).
pub const FLASH_EVENT_KINDS: [&str; 19] = [
    "streamer_hype",
    "vault_clearance_sale",
    "case_discontinued",
    "weapon_balance_patch",
    "capsule_flood",
    "rumor_confirmed",
    "rumor_denied",
    "whale_liquidation",
    "trade_up_craze",
    "market_panic",
    "relief_rally",
    "bankruptcy_wave",
    "wholesale_shock",
    "quiet_desk_expose",
    "armory_reveal",
    "vault_awards",
    "vault_anniversary",
    "armory_drop",
    "vault_flash_sale",
];

/// Macro event kinds (Task 9 consumes these fixed kinds).
pub const MACRO_EVENT_KINDS: [&str; 6] = [
    "seasonal_demand_surge",
    "sale_influx",
    "trade_hold_reform_fast",
    "trade_hold_reform_protection",
    "fee_holiday",
    "liquidity_squeeze",
];

/// Boom/correction event kinds (Batch P deterministic scheduler).
pub const BOOM_EVENT_KINDS: [&str; 9] = [
    "sticker_boom",
    "capsule_boom",
    "case_opening_frenzy",
    "knife_glove_fever",
    "collection_rally",
    "sticker_bust",
    "container_correction",
    "charm_agent_boom",
    "rifle_meta_boom",
];

/// Promo campaign kinds (Batch P hero campaigns).
pub const PROMO_CAMPAIGN_KINDS: [&str; 13] = [
    "sticker_boom",
    "capsule_case_sale",
    "knife_glove_deals",
    "flash_sale",
    "daily_deals",
    "category_clearance",
    "collection_spotlight",
    "under_price",
    "boomer",
    "seasonal_cheer",
    "case_opening",
    "collector_carousel",
    "anniversary_sale",
];

/// Firm archetypes.
pub const FIRM_ARCHETYPES: [&str; 7] = [
    "market_maker",
    "flipper",
    "sniper",
    "collector_fund",
    "whale",
    "casual_cohort",
    "unboxer_alchemist",
];

/// Market regimes (used by event gating and prediction resolvers).
pub const REGIMES: [&str; 6] = ["calm", "bull", "euphoria", "fear", "crash", "recovery"];

/// News channels: the four wires plus Gazette and headline desk.
pub const NEWS_CHANNELS: [&str; 6] = [
    "unboxing_wire",
    "armory_wire",
    "liquidation_wire",
    "market_wire",
    "gazette",
    "newsroom_headlines",
];

/// Parameter value used by event/news/prediction `params` maps.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Param {
    Int(i64),
    Text(String),
    IntList(Vec<i64>),
    TextList(Vec<String>),
}

impl Param {
    #[must_use]
    pub fn int(value: i64) -> Self {
        Self::Int(value)
    }
    #[must_use]
    pub fn text(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
    #[must_use]
    pub fn ints(values: &[i64]) -> Self {
        Self::IntList(values.to_vec())
    }
    #[must_use]
    pub fn texts(values: &[&str]) -> Self {
        Self::TextList(values.iter().map(|v| (*v).to_owned()).collect())
    }
}

/// Top-level envelope shared by every content file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ContentEnvelope<T> {
    pub schema_version: u32,
    pub content_version: String,
    pub generated_at: String,
    #[serde(flatten)]
    pub payload: T,
}
