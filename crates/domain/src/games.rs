//! Serializable games case artifact (`data/games.json`) and pure validation.
//!
//! The artifact contains the fixed season calendar, the 100 explicit game case
//! definitions (drop tables, prices, EV/RTP metadata, pool/rarity/family
//! metadata) and game-owned cosmetic progression definitions. This module
//! performs no I/O: callers read the JSON text or decoded value and pass the
//! catalog/content references to the pure validators below.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::catalog::{BaseItem, Catalog, Sku};
use crate::content::ContentBundle;
use crate::error::DomainError;
use crate::pricebook::{ALLOWED_VERSIONS, Availability, PriceBookEntry};

/// Version of the JSON schema described by this module.
pub const GAMES_SCHEMA_VERSION: u32 = 1;
/// Semantic version of the games artifact format.
pub const GAMES_VERSION: &str = "1.0.0";
/// Exact `price_basis` string recorded on every case definition.
pub const PRICE_BASIS_LIVE_MEDIAN: &str = "pricebook_live_listing_median_price_cents";
/// Minimum estimated intrinsic value in cents for a case drop to enter the feed.
pub const GAME_FEED_MIN_VALUE_CENTS: i64 = 500;
/// Exact top-tier probability per rarity for `standard` and `seasonal` cases.
pub const GAME_STANDARD_TOP_CHANCE_BPS: [(GameCaseRarity, i64); 6] = [
    (GameCaseRarity::Common, 250),
    (GameCaseRarity::Uncommon, 300),
    (GameCaseRarity::Rare, 400),
    (GameCaseRarity::Epic, 500),
    (GameCaseRarity::Legendary, 650),
    (GameCaseRarity::Mythic, 800),
];
/// Catalog categories allowed in game drop tables, pools and Upgrader targets.
pub const ELIGIBLE_GAME_CATEGORIES: [&str; 15] = [
    "knives",
    "gloves",
    "rifles",
    "pistols",
    "smgs",
    "heavy",
    "equipment",
    "stickers",
    "charms",
    "agents",
    "music_kits",
    "pins",
    "patches",
    "graffiti",
    "collectibles",
];
/// Case rarity tiers ordered `common < uncommon < rare < epic < legendary < mythic`.
pub const GAME_RARITY_TIERS: [GameCaseRarity; 6] = GameCaseRarity::ALL;
/// Fixed Upgrader house edge in basis points (5%).
pub const GAME_UPGRADER_HOUSE_EDGE_BPS: i64 = 500;
/// Maximum Upgrader win chance in basis points (80%).
pub const GAME_UPGRADER_MAX_CHANCE_BPS: i64 = 8_000;
/// Minimum eligible raw Upgrader chance in basis points (1%).
pub const GAME_UPGRADER_MIN_RAW_CHANCE_BPS: i64 = 100;
/// Maximum item units staked in one Upgrader request.
pub const GAME_UPGRADER_MAX_STAKE_UNITS: usize = 20;
/// Maximum target steps in one Upgrader plan.
pub const GAME_UPGRADER_MAX_STEPS: usize = 5;
/// Maximum cases opened in one bulk case-open request.
pub const GAME_CASE_BULK_MAX: usize = 100;
/// Maximum bot opponents in one case battle.
pub const GAME_BATTLE_MAX_OPPONENTS: usize = 3;
/// Maximum cases in one case battle sequence.
pub const GAME_BATTLE_MAX_CASES: usize = 5;
/// Maximum drop-table entries in one game case.
pub const GAME_CASE_DROP_MAX_ENTRIES: usize = 24;
/// Maximum persisted game history records per profile.
pub const GAME_HISTORY_LIMIT: usize = 50;
/// Maximum public live-feed entries.
pub const GAME_FEED_LIMIT: usize = 50;
/// Maximum favorite cases or target SKUs per profile preference.
pub const GAME_PREFERENCES_MAX_FAVORITES: usize = 50;
/// Maximum item references in one result-action batch.
pub const GAME_RESULT_ACTION_MAX_ITEMS: usize = 100;
/// Maximum compact bulk case-open wire response size in bytes.
pub const GAME_WIRE_MAX_BYTES: usize = 32_768;
/// Maximum serialized per-profile history record size in bytes.
pub const GAME_HISTORY_RECORD_MAX_BYTES: usize = 12_288;
/// Minimum duration in milliseconds for an event tag to qualify as long-lived.
pub const GAME_EVENT_MIN_DURATION_MS: i64 = 43_200_000;
/// Minimum number of cases always purchasable in every season/event state.
pub const GAME_MIN_ALWAYS_PURCHASABLE: usize = 80;
/// Length of one game season in game days.
pub const GAME_SEASON_DAYS: u64 = 30;
/// Number of seasons in the calendar.
pub const GAME_SEASON_COUNT: usize = 4;
/// Maximum number of game-owned cosmetic titles in the artifact.
pub const GAME_MAX_TITLES: usize = 64;
/// Exact number of Arcade Pass tiers.
pub const GAME_PASS_TIER_COUNT: usize = 10;
/// Exact number of season missions per season.
pub const GAME_MISSIONS_PER_SEASON: usize = 5;
/// Exact number of lifetime achievements.
pub const GAME_ACHIEVEMENT_COUNT: usize = 12;

const GAME_CASE_COUNT: usize = 100;
const GAME_SEASONAL_CASES_PER_SEASON: usize = 5;
const GAME_EVENT_TAG_MAX: usize = 4;
const GAME_EVENT_TAGS_PER_SEASON_MAX: usize = 1;
const GAME_MAX_CASE_TAGS: usize = 8;
const GAME_MAX_NAME_CHARS: usize = 120;
const GAME_MAX_DESCRIPTION_CHARS: usize = 512;
const GAME_MAX_ID_CHARS: usize = 64;
const GAME_MAX_TAG_CHARS: usize = 32;
const GAME_MAX_THEME_FIELD_CHARS: usize = 64;
const GAME_MAX_SKU_CHARS: usize = 128;
const GAME_MAX_HERO_SKUS: usize = 4;
const BPS_DENOMINATOR: i128 = 10_000;
const RTP_MIN_BPS: i64 = 8_500;
const RTP_MAX_BPS: i64 = 9_200;
const TARGET_RTP_BPS: [i64; 6] = [8_950, 9_000, 9_050, 9_100, 9_150, 9_200];
const EXPECTED_FAMILY_COUNTS: [usize; 7] = [24, 20, 14, 12, 12, 8, 10];
const EXPECTED_STANDARD_POOL_COUNTS: [usize; 7] = [4, 3, 3, 2, 1, 6, 5];

/// Games case odds family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GameCaseFamily {
    /// Classic multi-tier standard case.
    #[serde(rename = "standard")]
    Standard,
    /// Seasonal rotation case.
    #[serde(rename = "seasonal")]
    Seasonal,
    /// 1% top-tier odds family.
    #[serde(rename = "chance_1")]
    Chance1,
    /// 5% top-tier odds family.
    #[serde(rename = "chance_5")]
    Chance5,
    /// 10% top-tier odds family.
    #[serde(rename = "chance_10")]
    Chance10,
    /// 50/50 two-outcome family.
    #[serde(rename = "coinflip_50_50")]
    Coinflip50_50,
    /// 0.1% ultra-rare family.
    #[serde(rename = "ultra_0_1")]
    Ultra0_1,
}

impl GameCaseFamily {
    /// All families in canonical count-array order.
    pub const ALL: [Self; 7] = [
        Self::Standard,
        Self::Seasonal,
        Self::Chance1,
        Self::Chance5,
        Self::Chance10,
        Self::Coinflip50_50,
        Self::Ultra0_1,
    ];

    /// Exact wire string for the family.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Seasonal => "seasonal",
            Self::Chance1 => "chance_1",
            Self::Chance5 => "chance_5",
            Self::Chance10 => "chance_10",
            Self::Coinflip50_50 => "coinflip_50_50",
            Self::Ultra0_1 => "ultra_0_1",
        }
    }

    /// Index of the family in [`GameCaseFamily::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Standard => 0,
            Self::Seasonal => 1,
            Self::Chance1 => 2,
            Self::Chance5 => 3,
            Self::Chance10 => 4,
            Self::Coinflip50_50 => 5,
            Self::Ultra0_1 => 6,
        }
    }

    /// Family for a canonical index, if valid.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Standard),
            1 => Some(Self::Seasonal),
            2 => Some(Self::Chance1),
            3 => Some(Self::Chance5),
            4 => Some(Self::Chance10),
            5 => Some(Self::Coinflip50_50),
            6 => Some(Self::Ultra0_1),
            _ => None,
        }
    }
}

/// Case rarity/collection difficulty tier, ordered common to mythic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GameCaseRarity {
    /// Common tier.
    #[serde(rename = "common")]
    Common,
    /// Uncommon tier.
    #[serde(rename = "uncommon")]
    Uncommon,
    /// Rare tier.
    #[serde(rename = "rare")]
    Rare,
    /// Epic tier.
    #[serde(rename = "epic")]
    Epic,
    /// Legendary tier.
    #[serde(rename = "legendary")]
    Legendary,
    /// Mythic tier.
    #[serde(rename = "mythic")]
    Mythic,
}

impl GameCaseRarity {
    /// All rarity tiers in canonical order.
    pub const ALL: [Self; 6] = [
        Self::Common,
        Self::Uncommon,
        Self::Rare,
        Self::Epic,
        Self::Legendary,
        Self::Mythic,
    ];

    /// Exact wire string for the rarity tier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Uncommon => "uncommon",
            Self::Rare => "rare",
            Self::Epic => "epic",
            Self::Legendary => "legendary",
            Self::Mythic => "mythic",
        }
    }

    /// Index of the rarity in [`GameCaseRarity::ALL`] / [`GAME_RARITY_TIERS`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Common => 0,
            Self::Uncommon => 1,
            Self::Rare => 2,
            Self::Epic => 3,
            Self::Legendary => 4,
            Self::Mythic => 5,
        }
    }

    /// Rarity tier for a canonical index, if valid.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Common),
            1 => Some(Self::Uncommon),
            2 => Some(Self::Rare),
            3 => Some(Self::Epic),
            4 => Some(Self::Legendary),
            5 => Some(Self::Mythic),
            _ => None,
        }
    }
}

/// Category focus of a game case drop table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PoolType {
    /// Knives only.
    #[serde(rename = "knife_only")]
    KnifeOnly,
    /// Gloves only.
    #[serde(rename = "glove_only")]
    GloveOnly,
    /// Stickers only.
    #[serde(rename = "sticker_only")]
    StickerOnly,
    /// Agents only.
    #[serde(rename = "agent_only")]
    AgentOnly,
    /// Charms only.
    #[serde(rename = "charm_only")]
    CharmOnly,
    /// Rifles, pistols, SMGs, heavy and equipment only.
    #[serde(rename = "weapon_only")]
    WeaponOnly,
    /// Any of the 15 eligible game categories.
    #[serde(rename = "mixed")]
    Mixed,
}

impl PoolType {
    /// All pool types in canonical count-array order.
    pub const ALL: [Self; 7] = [
        Self::KnifeOnly,
        Self::GloveOnly,
        Self::StickerOnly,
        Self::AgentOnly,
        Self::CharmOnly,
        Self::WeaponOnly,
        Self::Mixed,
    ];

    /// Exact wire string for the pool type.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KnifeOnly => "knife_only",
            Self::GloveOnly => "glove_only",
            Self::StickerOnly => "sticker_only",
            Self::AgentOnly => "agent_only",
            Self::CharmOnly => "charm_only",
            Self::WeaponOnly => "weapon_only",
            Self::Mixed => "mixed",
        }
    }

    /// Index of the pool type in [`PoolType::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::KnifeOnly => 0,
            Self::GloveOnly => 1,
            Self::StickerOnly => 2,
            Self::AgentOnly => 3,
            Self::CharmOnly => 4,
            Self::WeaponOnly => 5,
            Self::Mixed => 6,
        }
    }

    /// Pool type for a canonical index, if valid.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::KnifeOnly),
            1 => Some(Self::GloveOnly),
            2 => Some(Self::StickerOnly),
            3 => Some(Self::AgentOnly),
            4 => Some(Self::CharmOnly),
            5 => Some(Self::WeaponOnly),
            6 => Some(Self::Mixed),
            _ => None,
        }
    }
}

/// Case battle winner determination mode.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub enum BattleMode {
    /// Highest total outcome value wins.
    #[default]
    #[serde(rename = "highest")]
    Highest,
    /// Lowest total outcome value wins.
    #[serde(rename = "underdog")]
    Underdog,
}

impl BattleMode {
    /// All battle modes in canonical order.
    pub const ALL: [Self; 2] = [Self::Highest, Self::Underdog];

    /// Exact wire string for the mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Highest => "highest",
            Self::Underdog => "underdog",
        }
    }

    /// Index of the mode in [`BattleMode::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Highest => 0,
            Self::Underdog => 1,
        }
    }

    /// Battle mode for a canonical index, if valid.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Highest),
            1 => Some(Self::Underdog),
            _ => None,
        }
    }
}

/// Kind of game-owned cosmetic title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GameTitleKind {
    /// Arcade Pass tier title.
    #[serde(rename = "title")]
    Title,
    /// Mission or achievement badge title.
    #[serde(rename = "badge")]
    Badge,
}

impl GameTitleKind {
    /// All title kinds in canonical order.
    pub const ALL: [Self; 2] = [Self::Title, Self::Badge];

    /// Exact wire string for the kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Badge => "badge",
        }
    }

    /// Index of the kind in [`GameTitleKind::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Title => 0,
            Self::Badge => 1,
        }
    }

    /// Title kind for a canonical index, if valid.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Title),
            1 => Some(Self::Badge),
            _ => None,
        }
    }
}

/// Counter tracked by a deterministic season mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MissionCounter {
    /// Total cases opened.
    #[serde(rename = "cases_opened")]
    CasesOpened,
    /// Knife-only cases opened.
    #[serde(rename = "knife_only_cases_opened")]
    KnifeOnlyCasesOpened,
    /// Upgrader wins.
    #[serde(rename = "upgrade_wins")]
    UpgradeWins,
    /// Case battle wins.
    #[serde(rename = "battle_wins")]
    BattleWins,
    /// Underdog case battle wins.
    #[serde(rename = "underdog_wins")]
    UnderdogWins,
}

impl MissionCounter {
    /// All mission counters in canonical order.
    pub const ALL: [Self; 5] = [
        Self::CasesOpened,
        Self::KnifeOnlyCasesOpened,
        Self::UpgradeWins,
        Self::BattleWins,
        Self::UnderdogWins,
    ];

    /// Exact wire string for the counter.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CasesOpened => "cases_opened",
            Self::KnifeOnlyCasesOpened => "knife_only_cases_opened",
            Self::UpgradeWins => "upgrade_wins",
            Self::BattleWins => "battle_wins",
            Self::UnderdogWins => "underdog_wins",
        }
    }

    /// Index of the counter in [`MissionCounter::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::CasesOpened => 0,
            Self::KnifeOnlyCasesOpened => 1,
            Self::UpgradeWins => 2,
            Self::BattleWins => 3,
            Self::UnderdogWins => 4,
        }
    }

    /// Mission counter for a canonical index, if valid.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::CasesOpened),
            1 => Some(Self::KnifeOnlyCasesOpened),
            2 => Some(Self::UpgradeWins),
            3 => Some(Self::BattleWins),
            4 => Some(Self::UnderdogWins),
            _ => None,
        }
    }
}

/// Lifetime counter evaluated for an achievement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AchievementCounter {
    /// Lifetime cases opened.
    #[serde(rename = "cases_opened")]
    CasesOpened,
    /// Lifetime knife-only cases opened.
    #[serde(rename = "knife_only_cases_opened")]
    KnifeOnlyCasesOpened,
    /// Lifetime Upgrader wins (single or terminal plan win).
    #[serde(rename = "upgrade_wins")]
    UpgradeWins,
    /// Lifetime Upgrader plan wins.
    #[serde(rename = "upgrade_plan_wins")]
    UpgradePlanWins,
    /// Lifetime case battle wins.
    #[serde(rename = "battle_wins")]
    BattleWins,
    /// Lifetime underdog case battle wins.
    #[serde(rename = "underdog_wins")]
    UnderdogWins,
    /// Largest single outcome intrinsic value in cents.
    #[serde(rename = "largest_pull_value_cents")]
    LargestPullValueCents,
}

impl AchievementCounter {
    /// All achievement counters in canonical order.
    pub const ALL: [Self; 7] = [
        Self::CasesOpened,
        Self::KnifeOnlyCasesOpened,
        Self::UpgradeWins,
        Self::UpgradePlanWins,
        Self::BattleWins,
        Self::UnderdogWins,
        Self::LargestPullValueCents,
    ];

    /// Exact wire string for the counter.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CasesOpened => "cases_opened",
            Self::KnifeOnlyCasesOpened => "knife_only_cases_opened",
            Self::UpgradeWins => "upgrade_wins",
            Self::UpgradePlanWins => "upgrade_plan_wins",
            Self::BattleWins => "battle_wins",
            Self::UnderdogWins => "underdog_wins",
            Self::LargestPullValueCents => "largest_pull_value_cents",
        }
    }

    /// Index of the counter in [`AchievementCounter::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::CasesOpened => 0,
            Self::KnifeOnlyCasesOpened => 1,
            Self::UpgradeWins => 2,
            Self::UpgradePlanWins => 3,
            Self::BattleWins => 4,
            Self::UnderdogWins => 5,
            Self::LargestPullValueCents => 6,
        }
    }

    /// Achievement counter for a canonical index, if valid.
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::CasesOpened),
            1 => Some(Self::KnifeOnlyCasesOpened),
            2 => Some(Self::UpgradeWins),
            3 => Some(Self::UpgradePlanWins),
            4 => Some(Self::BattleWins),
            5 => Some(Self::UnderdogWins),
            6 => Some(Self::LargestPullValueCents),
            _ => None,
        }
    }
}

/// Top-level `data/games.json` games artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GamesArtifact {
    /// Schema version; currently [`GAMES_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Semantic version; currently [`GAMES_VERSION`].
    pub games_version: String,
    /// RFC 3339 UTC timestamp when the artifact was generated.
    pub generated_at: String,
    /// Four ordered season definitions.
    pub seasons: Vec<SeasonDef>,
    /// Game-owned cosmetic title definitions.
    pub game_titles: Vec<GameTitleDef>,
    /// Ten Arcade Pass tier definitions.
    pub pass_tiers: Vec<PassTierDef>,
    /// Twenty deterministic season mission definitions.
    pub missions: Vec<GameMissionDef>,
    /// Twelve lifetime achievement definitions.
    pub achievements: Vec<GameAchievementDef>,
    /// Exactly 100 game case definitions.
    pub cases: Vec<GameCaseDef>,
}

/// Season calendar definition with presentation theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeasonDef {
    /// Stable season id (`spring`, `summer`, `autumn`, `winter`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// One-based order in the season cycle.
    pub order: u32,
    /// Presentation theme.
    pub theme: SeasonTheme,
}

/// Season presentation theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeasonTheme {
    /// Palette key.
    pub palette: String,
    /// Icon key.
    pub icon: String,
    /// Accent color in `#rrggbb` form.
    pub accent: String,
}

/// One game case definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameCaseDef {
    /// Stable case id (`gcase_####`).
    pub id: String,
    /// Unique display name.
    pub name: String,
    /// Description shown in case details.
    pub description: String,
    /// Odds family.
    pub family: GameCaseFamily,
    /// Case rarity/collection difficulty tier.
    pub rarity: GameCaseRarity,
    /// Category focus validated against every drop entry.
    pub pool_type: PoolType,
    /// Season reference for seasonal cases, else `null`.
    pub season_id: Option<String>,
    /// Long-lived event/boom tag for event-gated seasonal cases, else `null`.
    pub event_tag: Option<String>,
    /// Purchase price in integer USD cents.
    pub price_cents: i64,
    /// Reference expected prize value in integer USD cents.
    pub reference_ev_cents: i64,
    /// Target RTP in basis points used to derive `price_cents`.
    pub target_rtp_bps: i64,
    /// Floor RTP in basis points computed from reference EV and price.
    pub computed_rtp_bps: i64,
    /// Exact sum of top-tier drop probabilities in basis points.
    pub top_chance_bps: i64,
    /// Presentation theme and hero SKUs.
    pub theme: GameCaseTheme,
    /// Bounded metadata tags.
    pub tags: Vec<String>,
    /// Explicit drop table sorted canonically.
    pub drop_table: Vec<GameDropEntry>,
    /// Exact price basis string; always [`PRICE_BASIS_LIVE_MEDIAN`].
    pub price_basis: String,
}

/// Game case presentation theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameCaseTheme {
    /// Palette key.
    pub palette: String,
    /// Icon key.
    pub icon: String,
    /// Accent color in `#rrggbb` form.
    pub accent: String,
    /// One to four unique hero SKUs present in the case drop table.
    pub hero_skus: Vec<String>,
}

/// One explicit drop table outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameDropEntry {
    /// Exact catalog SKU delivered when rolled.
    pub sku: String,
    /// Positive probability in basis points.
    pub probability_bps: i64,
    /// Whether this entry is part of the top-tier outcome set.
    pub is_top_tier: bool,
}

/// Game-owned cosmetic title definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameTitleDef {
    /// Stable title id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Cosmetic kind (`title` or `badge`).
    pub kind: GameTitleKind,
    /// Optional season association for seasonal badges.
    pub season_id: Option<String>,
}

/// One Arcade Pass tier definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassTierDef {
    /// One-based tier number.
    pub tier: u8,
    /// Cumulative XP required for the tier.
    pub xp_required: u64,
    /// Cosmetic title granted by the tier.
    pub title_id: String,
}

/// One deterministic season mission definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameMissionDef {
    /// Stable mission id.
    pub id: String,
    /// Season the mission belongs to.
    pub season_id: String,
    /// Counter tracked for the mission.
    pub counter: MissionCounter,
    /// Required counter target.
    pub target: u64,
    /// XP reward on claim.
    pub xp_reward: u64,
    /// Cosmetic title granted on claim.
    pub title_id: String,
}

/// One lifetime achievement definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameAchievementDef {
    /// Stable achievement id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Cosmetic title granted once.
    pub title_id: String,
    /// Counter evaluated for the achievement.
    pub counter: AchievementCounter,
    /// Counter threshold that earns the achievement.
    pub threshold: i64,
}

/// Allowed long-lived event/boom tags mapped to guaranteed duration in ms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventTagPolicy {
    /// Tag key (`world_event:<kind>` or `boom:<kind>`) to duration in ms.
    pub allowed: BTreeMap<String, i64>,
}

/// Parses games artifact JSON text without performing any I/O.
///
/// Decoding only: unknown fields are rejected by serde and schema/semantic
/// invariants are checked separately by [`validate_games_artifact`].
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the JSON is malformed, misses a
/// required field or carries an unknown field.
pub fn parse_games_artifact(text: &str) -> Result<GamesArtifact, DomainError> {
    serde_json::from_str::<GamesArtifact>(text)
        .map_err(|source| DomainError::Validation(format!("invalid games artifact JSON: {source}")))
}

/// Validates all structural, economic, season/event and progression invariants
/// of a games artifact without consulting the catalog.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] with a deterministic message naming the
/// failing case id/field, or [`DomainError::Arithmetic`] if checked math fails.
#[allow(clippy::too_many_lines)]
pub fn validate_games_artifact(artifact: &GamesArtifact) -> Result<(), DomainError> {
    validate_games_header(artifact)?;
    let season_ids = validate_seasons(&artifact.seasons)?;

    if artifact.cases.len() != GAME_CASE_COUNT {
        return Err(DomainError::Validation(format!(
            "games artifact case count is {}, expected {GAME_CASE_COUNT}",
            artifact.cases.len()
        )));
    }
    validate_case_ids_and_names(&artifact.cases)?;

    let mut family_counts = [0_usize; GameCaseFamily::ALL.len()];
    let mut rarity_counts = [[0_usize; GameCaseRarity::ALL.len()]; GameCaseFamily::ALL.len()];
    let mut standard_pool_counts = [0_usize; PoolType::ALL.len()];
    for case in &artifact.cases {
        family_counts[case.family.index()] += 1;
        rarity_counts[case.family.index()][case.rarity.index()] += 1;
        if case.family == GameCaseFamily::Standard {
            standard_pool_counts[case.pool_type.index()] += 1;
        }
    }
    for (index, family) in GameCaseFamily::ALL.iter().enumerate() {
        let actual = family_counts[index];
        let expected = EXPECTED_FAMILY_COUNTS[index];
        if actual != expected {
            return Err(DomainError::Validation(format!(
                "games artifact family count for {} is {actual}, expected {expected}",
                family.as_str()
            )));
        }
    }
    let percentage_cases = family_counts[GameCaseFamily::Chance1.index()]
        + family_counts[GameCaseFamily::Chance5.index()]
        + family_counts[GameCaseFamily::Chance10.index()]
        + family_counts[GameCaseFamily::Coinflip50_50.index()]
        + family_counts[GameCaseFamily::Ultra0_1.index()];
    if percentage_cases != 56 {
        return Err(DomainError::Validation(format!(
            "games artifact family count for percentage families is {percentage_cases}, expected 56"
        )));
    }
    for (rarity_index, rarity) in GAME_RARITY_TIERS.iter().enumerate() {
        let count = rarity_counts[GameCaseFamily::Standard.index()][rarity_index];
        if count != 4 {
            return Err(DomainError::Validation(format!(
                "games artifact standard rarity count for {} is {count}, expected 4",
                rarity.as_str()
            )));
        }
    }
    for family in GameCaseFamily::ALL {
        if family == GameCaseFamily::Standard {
            continue;
        }
        for (rarity_index, rarity) in GAME_RARITY_TIERS.iter().enumerate() {
            let count = rarity_counts[family.index()][rarity_index];
            if count == 0 {
                return Err(DomainError::Validation(format!(
                    "games artifact family {} rarity count for {} is 0, expected at least 1",
                    family.as_str(),
                    rarity.as_str()
                )));
            }
        }
    }
    for (rarity_index, rarity) in GAME_RARITY_TIERS.iter().enumerate() {
        let overall: usize = rarity_counts.iter().map(|row| row[rarity_index]).sum();
        if overall == 0 {
            return Err(DomainError::Validation(format!(
                "games artifact overall rarity count for {} is 0, expected at least 1",
                rarity.as_str()
            )));
        }
    }
    for (index, pool_type) in PoolType::ALL.iter().enumerate() {
        let actual = standard_pool_counts[index];
        let expected = EXPECTED_STANDARD_POOL_COUNTS[index];
        if actual != expected {
            return Err(DomainError::Validation(format!(
                "games artifact standard pool_type count for {} is {actual}, expected {expected}",
                pool_type.as_str()
            )));
        }
    }

    let mut seasonal_counts: BTreeMap<&str, usize> =
        season_ids.iter().map(|id| (*id, 0_usize)).collect();
    let mut event_tag_total = 0_usize;
    let mut event_tags_per_season: BTreeMap<&str, usize> = BTreeMap::new();
    for case in &artifact.cases {
        let context = format!("games artifact case `{}`", case.id);
        validate_text_field(
            &case.description,
            &context,
            "description",
            GAME_MAX_DESCRIPTION_CHARS,
        )?;
        validate_case_tags(case, &context)?;
        validate_drop_table(case, &context)?;

        match (case.family, case.season_id.as_deref()) {
            (GameCaseFamily::Seasonal, Some(season_id)) => {
                if !season_ids.contains(season_id) {
                    return Err(DomainError::Validation(format!(
                        "{context} references unknown season_id `{season_id}`"
                    )));
                }
                *seasonal_counts.entry(season_id).or_insert(0) += 1;
            }
            (GameCaseFamily::Seasonal, None) => {
                return Err(DomainError::Validation(format!(
                    "{context} seasonal case must declare season_id"
                )));
            }
            (_, Some(season_id)) => {
                return Err(DomainError::Validation(format!(
                    "{context} season_id `{season_id}` is only allowed on seasonal cases"
                )));
            }
            (_, None) => {}
        }

        if let Some(event_tag) = case.event_tag.as_deref() {
            if case.family != GameCaseFamily::Seasonal || case.season_id.is_none() {
                return Err(DomainError::Validation(format!(
                    "{context} event_tag `{event_tag}` is only allowed on seasonal cases"
                )));
            }
            validate_event_tag_grammar(event_tag, &context)?;
            event_tag_total += 1;
            if let Some(season_id) = case.season_id.as_deref() {
                *event_tags_per_season.entry(season_id).or_insert(0) += 1;
            }
        }

        validate_case_theme(case, &context)?;
        validate_case_price(case, &context)?;
    }

    for season in &artifact.seasons {
        let count = seasonal_counts
            .get(season.id.as_str())
            .copied()
            .unwrap_or(0);
        if count != GAME_SEASONAL_CASES_PER_SEASON {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` seasonal case count is {count}, expected {GAME_SEASONAL_CASES_PER_SEASON}",
                season.id
            )));
        }
    }
    if event_tag_total > GAME_EVENT_TAG_MAX {
        return Err(DomainError::Validation(format!(
            "games artifact event_tag count is {event_tag_total}, max {GAME_EVENT_TAG_MAX}"
        )));
    }
    for season in &artifact.seasons {
        let count = event_tags_per_season
            .get(season.id.as_str())
            .copied()
            .unwrap_or(0);
        if count > GAME_EVENT_TAGS_PER_SEASON_MAX {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` has {count} event_tag cases, max {GAME_EVENT_TAGS_PER_SEASON_MAX}",
                season.id
            )));
        }
    }

    let non_seasonal_always = artifact
        .cases
        .iter()
        .filter(|case| case.season_id.is_none() && case.event_tag.is_none())
        .count();
    for season in &artifact.seasons {
        let seasonal_always = artifact
            .cases
            .iter()
            .filter(|case| {
                case.season_id.as_deref() == Some(season.id.as_str()) && case.event_tag.is_none()
            })
            .count();
        let always_purchasable = non_seasonal_always + seasonal_always;
        if always_purchasable < GAME_MIN_ALWAYS_PURCHASABLE {
            return Err(DomainError::Validation(format!(
                "games artifact always-purchasable case count for season `{}` is {always_purchasable}, expected at least {GAME_MIN_ALWAYS_PURCHASABLE}",
                season.id
            )));
        }
    }

    validate_progression(artifact, &season_ids)
}

fn validate_games_header(artifact: &GamesArtifact) -> Result<(), DomainError> {
    if artifact.schema_version != GAMES_SCHEMA_VERSION {
        return Err(DomainError::Validation(format!(
            "games artifact schema_version is {}, expected {GAMES_SCHEMA_VERSION}",
            artifact.schema_version
        )));
    }
    if artifact.games_version != GAMES_VERSION {
        return Err(DomainError::Validation(format!(
            "games artifact games_version is `{}`, expected `{GAMES_VERSION}`",
            artifact.games_version
        )));
    }
    if crate::pricebook::parse_utc_rfc3339_seconds(&artifact.generated_at).is_none() {
        return Err(DomainError::Validation(format!(
            "games artifact generated_at must be a UTC RFC 3339 timestamp, got `{}`",
            artifact.generated_at
        )));
    }
    Ok(())
}

fn validate_seasons(seasons: &[SeasonDef]) -> Result<BTreeSet<&str>, DomainError> {
    if seasons.len() != GAME_SEASON_COUNT {
        return Err(DomainError::Validation(format!(
            "games artifact season count is {}, expected {GAME_SEASON_COUNT}",
            seasons.len()
        )));
    }
    let mut ids = BTreeSet::new();
    for (index, season) in seasons.iter().enumerate() {
        validate_safe_id(&season.id, "season id", "games artifact")?;
        if !ids.insert(season.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate season id `{}`",
                season.id
            )));
        }
        let context = format!("games artifact season `{}`", season.id);
        if usize::try_from(season.order).ok() != Some(index + 1) {
            return Err(DomainError::Validation(format!(
                "{context} order is {}, expected {}",
                season.order,
                index + 1
            )));
        }
        validate_text_field(&season.name, &context, "name", GAME_MAX_NAME_CHARS)?;
        validate_text_field(
            &season.theme.palette,
            &context,
            "theme.palette",
            GAME_MAX_THEME_FIELD_CHARS,
        )?;
        validate_text_field(
            &season.theme.icon,
            &context,
            "theme.icon",
            GAME_MAX_THEME_FIELD_CHARS,
        )?;
        validate_hex_accent(&season.theme.accent, &context)?;
    }
    Ok(ids)
}

fn validate_case_ids_and_names(cases: &[GameCaseDef]) -> Result<(), DomainError> {
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for case in cases {
        validate_safe_id(&case.id, "case id", "games artifact")?;
        if !ids.insert(case.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate case id `{}`",
                case.id
            )));
        }
        let context = format!("games artifact case `{}`", case.id);
        validate_text_field(&case.name, &context, "name", GAME_MAX_NAME_CHARS)?;
        if !names.insert(case.name.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate case name `{}`",
                case.name
            )));
        }
    }
    Ok(())
}

fn validate_case_tags(case: &GameCaseDef, context: &str) -> Result<(), DomainError> {
    if case.tags.len() > GAME_MAX_CASE_TAGS {
        return Err(DomainError::Validation(format!(
            "{context} tags count is {}, max {GAME_MAX_CASE_TAGS}",
            case.tags.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for tag in &case.tags {
        if tag.is_empty()
            || tag.chars().count() > GAME_MAX_TAG_CHARS
            || tag
                .chars()
                .any(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':' | '.')))
        {
            return Err(DomainError::Validation(format!(
                "{context} tag `{tag}` must be 1..={GAME_MAX_TAG_CHARS} safe characters"
            )));
        }
        if !seen.insert(tag.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} has duplicate tag `{tag}`"
            )));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn validate_drop_table(case: &GameCaseDef, context: &str) -> Result<(), DomainError> {
    let entry_count = case.drop_table.len();
    if !(2..=GAME_CASE_DROP_MAX_ENTRIES).contains(&entry_count) {
        return Err(DomainError::Validation(format!(
            "{context} drop_table has {entry_count} entries, expected 2..={GAME_CASE_DROP_MAX_ENTRIES}"
        )));
    }
    if case.family == GameCaseFamily::Coinflip50_50 && entry_count != 2 {
        return Err(DomainError::Validation(format!(
            "{context} coinflip_50_50 drop_table must have exactly 2 entries, got {entry_count}"
        )));
    }
    let mut seen = BTreeSet::new();
    let mut probability_sum = 0_i128;
    for entry in &case.drop_table {
        if entry.sku.trim().is_empty()
            || entry.sku.trim() != entry.sku
            || entry.sku.chars().count() > GAME_MAX_SKU_CHARS
        {
            return Err(DomainError::Validation(format!(
                "{context} drop_table sku `{}` must be 1..={GAME_MAX_SKU_CHARS} unpadded characters",
                entry.sku
            )));
        }
        if !seen.insert(entry.sku.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} drop_table has duplicate sku `{}`",
                entry.sku
            )));
        }
        if entry.probability_bps <= 0 {
            return Err(DomainError::Validation(format!(
                "{context} drop_table sku `{}` has non-positive probability_bps {}",
                entry.sku, entry.probability_bps
            )));
        }
        probability_sum = probability_sum
            .checked_add(i128::from(entry.probability_bps))
            .ok_or_else(|| DomainError::arithmetic("games drop probability sum"))?;
    }
    if probability_sum != BPS_DENOMINATOR {
        return Err(DomainError::Validation(format!(
            "{context} drop_table probability_bps sum is {probability_sum}, expected 10000"
        )));
    }
    for pair in case.drop_table.windows(2) {
        let previous = &pair[0];
        let next = &pair[1];
        let out_of_order = previous.probability_bps < next.probability_bps
            || (previous.probability_bps == next.probability_bps && previous.sku > next.sku);
        if out_of_order {
            return Err(DomainError::Validation(format!(
                "{context} drop_table is not canonically sorted (probability_bps descending, sku ascending)"
            )));
        }
    }
    if !case.drop_table.iter().any(|entry| entry.is_top_tier) {
        return Err(DomainError::Validation(format!(
            "{context} drop_table requires at least one is_top_tier entry"
        )));
    }
    let mut top_count = 0_usize;
    let mut top_sum = 0_i128;
    for entry in &case.drop_table {
        if entry.is_top_tier {
            top_count += 1;
            top_sum = top_sum
                .checked_add(i128::from(entry.probability_bps))
                .ok_or_else(|| DomainError::arithmetic("games top-tier probability sum"))?;
        }
    }
    if i128::from(case.top_chance_bps) != top_sum {
        return Err(DomainError::Validation(format!(
            "{context} top_chance_bps is {}, expected top-tier probability sum {top_sum}",
            case.top_chance_bps
        )));
    }
    match case.family {
        GameCaseFamily::Coinflip50_50 => {
            if entry_count != 2
                || case
                    .drop_table
                    .iter()
                    .any(|entry| entry.probability_bps != 5_000)
            {
                return Err(DomainError::Validation(format!(
                    "{context} coinflip_50_50 drop_table must have exactly 2 entries of 5000 bps each"
                )));
            }
            if top_count != 1 {
                return Err(DomainError::Validation(format!(
                    "{context} coinflip_50_50 drop_table must flag exactly 1 is_top_tier entry, got {top_count}"
                )));
            }
            if top_sum != 5_000 {
                return Err(DomainError::Validation(format!(
                    "{context} coinflip_50_50 top-tier probability sum is {top_sum}, expected 5000"
                )));
            }
        }
        GameCaseFamily::Chance1 => {
            require_family_top_sum(context, case.family, top_sum, 100)?;
        }
        GameCaseFamily::Chance5 => {
            require_family_top_sum(context, case.family, top_sum, 500)?;
        }
        GameCaseFamily::Chance10 => {
            require_family_top_sum(context, case.family, top_sum, 1_000)?;
        }
        GameCaseFamily::Ultra0_1 => {
            require_family_top_sum(context, case.family, top_sum, 10)?;
        }
        GameCaseFamily::Standard | GameCaseFamily::Seasonal => {
            let expected = standard_top_chance_bps(case.rarity).ok_or_else(|| {
                DomainError::Validation(format!(
                    "{context} has no standard top-chance mapping for rarity {}",
                    case.rarity.as_str()
                ))
            })?;
            if top_sum != i128::from(expected) {
                return Err(DomainError::Validation(format!(
                    "{context} {} rarity top_chance_bps is {top_sum}, expected {expected} bps for {}",
                    case.family.as_str(),
                    case.rarity.as_str()
                )));
            }
        }
    }
    Ok(())
}

fn require_family_top_sum(
    context: &str,
    family: GameCaseFamily,
    top_sum: i128,
    expected: i128,
) -> Result<(), DomainError> {
    if top_sum != expected {
        return Err(DomainError::Validation(format!(
            "{context} family {} top-tier probability sum is {top_sum} bps, expected {expected}",
            family.as_str()
        )));
    }
    Ok(())
}

fn standard_top_chance_bps(rarity: GameCaseRarity) -> Option<i64> {
    GAME_STANDARD_TOP_CHANCE_BPS
        .iter()
        .find(|(tier, _)| *tier == rarity)
        .map(|(_, bps)| *bps)
}

fn validate_case_theme(case: &GameCaseDef, context: &str) -> Result<(), DomainError> {
    validate_text_field(
        &case.theme.palette,
        context,
        "theme.palette",
        GAME_MAX_THEME_FIELD_CHARS,
    )?;
    validate_text_field(
        &case.theme.icon,
        context,
        "theme.icon",
        GAME_MAX_THEME_FIELD_CHARS,
    )?;
    validate_hex_accent(&case.theme.accent, context)?;
    let hero_count = case.theme.hero_skus.len();
    if !(1..=GAME_MAX_HERO_SKUS).contains(&hero_count) {
        return Err(DomainError::Validation(format!(
            "{context} theme.hero_skus count is {hero_count}, expected 1..={GAME_MAX_HERO_SKUS}"
        )));
    }
    let mut seen = BTreeSet::new();
    for sku in &case.theme.hero_skus {
        if sku.trim().is_empty() || sku.trim() != sku || sku.chars().count() > GAME_MAX_SKU_CHARS {
            return Err(DomainError::Validation(format!(
                "{context} theme.hero_skus sku `{sku}` must be 1..={GAME_MAX_SKU_CHARS} unpadded characters"
            )));
        }
        if !seen.insert(sku.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} theme.hero_skus contains duplicate sku `{sku}`"
            )));
        }
    }
    let drop_skus: BTreeSet<&str> = case
        .drop_table
        .iter()
        .map(|entry| entry.sku.as_str())
        .collect();
    for sku in &case.theme.hero_skus {
        if !drop_skus.contains(sku.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} theme.hero_skus sku `{sku}` is not present in the case drop_table"
            )));
        }
    }
    Ok(())
}

fn validate_case_price(case: &GameCaseDef, context: &str) -> Result<(), DomainError> {
    if case.price_basis != PRICE_BASIS_LIVE_MEDIAN {
        return Err(DomainError::Validation(format!(
            "{context} price_basis is `{}`, expected `{PRICE_BASIS_LIVE_MEDIAN}`",
            case.price_basis
        )));
    }
    if case.reference_ev_cents <= 0 {
        return Err(DomainError::Validation(format!(
            "{context} reference_ev_cents must be a positive integer, got {}",
            case.reference_ev_cents
        )));
    }
    if case.price_cents <= 0 {
        return Err(DomainError::Validation(format!(
            "{context} price_cents must be a positive integer, got {}",
            case.price_cents
        )));
    }
    if !TARGET_RTP_BPS.contains(&case.target_rtp_bps) {
        return Err(DomainError::Validation(format!(
            "{context} target_rtp_bps {} is not in {TARGET_RTP_BPS:?}",
            case.target_rtp_bps
        )));
    }
    if case.price_cents < case.reference_ev_cents {
        return Err(DomainError::Validation(format!(
            "{context} price_cents {} must be >= reference_ev_cents {}",
            case.price_cents, case.reference_ev_cents
        )));
    }
    let reference_ev = i128::from(case.reference_ev_cents);
    let price = i128::from(case.price_cents);
    let target = i128::from(case.target_rtp_bps);
    let numerator = reference_ev
        .checked_mul(BPS_DENOMINATOR)
        .ok_or_else(|| DomainError::arithmetic("games case RTP numerator"))?;
    let computed_rtp = numerator
        .checked_div(price)
        .ok_or_else(|| DomainError::arithmetic("games case computed RTP"))?;
    if i128::from(case.computed_rtp_bps) != computed_rtp {
        return Err(DomainError::Validation(format!(
            "{context} computed_rtp_bps is {}, expected floor(reference_ev_cents * 10000 / price_cents) = {computed_rtp}",
            case.computed_rtp_bps
        )));
    }
    if !(RTP_MIN_BPS..=RTP_MAX_BPS).contains(&case.computed_rtp_bps) {
        return Err(DomainError::Validation(format!(
            "{context} computed_rtp_bps {} must be in {RTP_MIN_BPS}..={RTP_MAX_BPS}",
            case.computed_rtp_bps
        )));
    }
    let expected_price = numerator
        .checked_add(target - 1)
        .and_then(|value| value.checked_div(target))
        .ok_or_else(|| DomainError::arithmetic("games case price ceil"))?;
    if price != expected_price {
        return Err(DomainError::Validation(format!(
            "{context} price_cents {} does not match ceil(reference_ev_cents * 10000 / target_rtp_bps) = {expected_price}",
            case.price_cents
        )));
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn validate_progression(
    artifact: &GamesArtifact,
    season_ids: &BTreeSet<&str>,
) -> Result<(), DomainError> {
    if artifact.game_titles.len() > GAME_MAX_TITLES {
        return Err(DomainError::Validation(format!(
            "games artifact game_titles count is {}, max {GAME_MAX_TITLES}",
            artifact.game_titles.len()
        )));
    }
    let mut titles = BTreeMap::new();
    for title in &artifact.game_titles {
        validate_safe_id(&title.id, "game title id", "games artifact")?;
        if titles.insert(title.id.as_str(), title).is_some() {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate game title id `{}`",
                title.id
            )));
        }
        let context = format!("games artifact game title `{}`", title.id);
        validate_text_field(&title.name, &context, "name", GAME_MAX_NAME_CHARS)?;
        validate_text_field(
            &title.description,
            &context,
            "description",
            GAME_MAX_DESCRIPTION_CHARS,
        )?;
        if let Some(season_id) = title.season_id.as_deref()
            && !season_ids.contains(season_id)
        {
            return Err(DomainError::Validation(format!(
                "{context} references unknown season_id `{season_id}`"
            )));
        }
    }

    if artifact.pass_tiers.len() != GAME_PASS_TIER_COUNT {
        return Err(DomainError::Validation(format!(
            "games artifact pass tiers count is {}, expected {GAME_PASS_TIER_COUNT}",
            artifact.pass_tiers.len()
        )));
    }
    let mut previous_xp: Option<u64> = None;
    for (index, tier) in artifact.pass_tiers.iter().enumerate() {
        let expected_tier = u8::try_from(index + 1)
            .map_err(|_| DomainError::Validation("pass tier exceeds u8".to_owned()))?;
        if tier.tier != expected_tier {
            return Err(DomainError::Validation(format!(
                "games artifact pass tiers entry {} has tier {}, expected {expected_tier}",
                index, tier.tier
            )));
        }
        if tier.xp_required == 0 {
            return Err(DomainError::Validation(format!(
                "games artifact pass tiers entry tier {expected_tier} xp_required must be positive"
            )));
        }
        if let Some(previous) = previous_xp
            && tier.xp_required <= previous
        {
            return Err(DomainError::Validation(format!(
                "games artifact pass tiers xp_required must be strictly ascending at tier {expected_tier}"
            )));
        }
        previous_xp = Some(tier.xp_required);
        if !titles.contains_key(tier.title_id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact pass tier {expected_tier} references unknown title_id `{}`",
                tier.title_id
            )));
        }
    }

    let mut mission_ids = BTreeSet::new();
    let mut mission_counts: BTreeMap<&str, usize> = season_ids
        .iter()
        .map(|season_id| (*season_id, 0_usize))
        .collect();
    for mission in &artifact.missions {
        validate_safe_id(&mission.id, "mission id", "games artifact")?;
        if !mission_ids.insert(mission.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate mission id `{}`",
                mission.id
            )));
        }
        let context = format!("games artifact mission `{}`", mission.id);
        if !season_ids.contains(mission.season_id.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} references unknown season_id `{}`",
                mission.season_id
            )));
        }
        if mission.target == 0 {
            return Err(DomainError::Validation(format!(
                "{context} target must be positive"
            )));
        }
        if mission.xp_reward == 0 {
            return Err(DomainError::Validation(format!(
                "{context} xp_reward must be positive"
            )));
        }
        if !titles.contains_key(mission.title_id.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} references unknown title_id `{}`",
                mission.title_id
            )));
        }
        *mission_counts
            .entry(mission.season_id.as_str())
            .or_insert(0) += 1;
    }
    for season in &artifact.seasons {
        let count = mission_counts.get(season.id.as_str()).copied().unwrap_or(0);
        if count != GAME_MISSIONS_PER_SEASON {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` mission count is {count}, expected {GAME_MISSIONS_PER_SEASON}",
                season.id
            )));
        }
    }
    let mut season_counters: BTreeMap<&str, [bool; MissionCounter::ALL.len()]> = BTreeMap::new();
    for mission in &artifact.missions {
        let counters = season_counters
            .entry(mission.season_id.as_str())
            .or_insert([false; MissionCounter::ALL.len()]);
        let index = mission.counter.index();
        if counters[index] {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` has duplicate mission counter `{}`",
                mission.season_id,
                mission.counter.as_str()
            )));
        }
        counters[index] = true;
    }

    if artifact.achievements.len() != GAME_ACHIEVEMENT_COUNT {
        return Err(DomainError::Validation(format!(
            "games artifact achievements count is {}, expected {GAME_ACHIEVEMENT_COUNT}",
            artifact.achievements.len()
        )));
    }
    let mut achievement_ids = BTreeSet::new();
    for achievement in &artifact.achievements {
        validate_safe_id(&achievement.id, "achievement id", "games artifact")?;
        if !achievement_ids.insert(achievement.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate achievement id `{}`",
                achievement.id
            )));
        }
        let context = format!("games artifact achievement `{}`", achievement.id);
        validate_text_field(&achievement.name, &context, "name", GAME_MAX_NAME_CHARS)?;
        validate_text_field(
            &achievement.description,
            &context,
            "description",
            GAME_MAX_DESCRIPTION_CHARS,
        )?;
        if achievement.threshold <= 0 {
            return Err(DomainError::Validation(format!(
                "{context} threshold must be a positive integer"
            )));
        }
        if !titles.contains_key(achievement.title_id.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} references unknown title_id `{}`",
                achievement.title_id
            )));
        }
    }
    Ok(())
}

/// Validates every case drop/hero SKU against the committed catalog.
///
/// Checks SKU resolution, eligible categories (excluding `cases_capsules` and
/// `keys`), vanilla/no-float unique exclusion, unique usable bounds, pool-type
/// category restrictions and seasonal/event tag structural references.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] naming the failing case/field.
pub fn validate_games_catalog_refs(
    artifact: &GamesArtifact,
    catalog: &Catalog,
) -> Result<(), DomainError> {
    let season_ids: BTreeSet<&str> = artifact
        .seasons
        .iter()
        .map(|season| season.id.as_str())
        .collect();
    let skus: BTreeMap<&str, &Sku> = catalog
        .skus
        .iter()
        .map(|sku| (sku.id.as_str(), sku))
        .collect();
    let bases: BTreeMap<&str, &BaseItem> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    for case in &artifact.cases {
        let context = format!("games artifact case `{}`", case.id);
        if let Some(season_id) = case.season_id.as_deref()
            && !season_ids.contains(season_id)
        {
            return Err(DomainError::Validation(format!(
                "{context} references unknown season_id `{season_id}`"
            )));
        }
        if let Some(event_tag) = case.event_tag.as_deref() {
            if case.family != GameCaseFamily::Seasonal || case.season_id.is_none() {
                return Err(DomainError::Validation(format!(
                    "{context} event_tag `{event_tag}` is only allowed on seasonal cases"
                )));
            }
            validate_event_tag_grammar(event_tag, &context)?;
        }
        let mut drop_skus = BTreeSet::new();
        for entry in &case.drop_table {
            if !drop_skus.insert(entry.sku.as_str()) {
                return Err(DomainError::Validation(format!(
                    "{context} drop_table has duplicate sku `{}`",
                    entry.sku
                )));
            }
            validate_case_reference_sku(case, &entry.sku, &skus, &bases, "drop_table")?;
        }
        for hero_sku in &case.theme.hero_skus {
            if !drop_skus.contains(hero_sku.as_str()) {
                return Err(DomainError::Validation(format!(
                    "{context} theme.hero_skus sku `{hero_sku}` is not present in the case drop_table"
                )));
            }
            validate_case_reference_sku(case, hero_sku, &skus, &bases, "theme.hero_skus")?;
        }
    }
    Ok(())
}

fn validate_case_reference_sku(
    case: &GameCaseDef,
    sku_id: &str,
    skus: &BTreeMap<&str, &Sku>,
    bases: &BTreeMap<&str, &BaseItem>,
    field: &str,
) -> Result<(), DomainError> {
    let context = format!("games artifact case `{}`", case.id);
    let sku = skus.get(sku_id).copied().ok_or_else(|| {
        DomainError::Validation(format!(
            "{context} {field} references unknown sku `{sku_id}`"
        ))
    })?;
    if bases
        .get(sku.base_id.as_str())
        .is_some_and(|base| base.souvenir_only)
    {
        return Err(DomainError::Validation(format!(
            "{context} {field} sku `{sku_id}` is a souvenir-only sticker excluded from game pools"
        )));
    }
    if !ELIGIBLE_GAME_CATEGORIES.contains(&sku.category.as_str()) {
        let reason = if sku.category == "cases_capsules" || sku.category == "keys" {
            "is excluded from game pools"
        } else {
            "is not an eligible game category"
        };
        return Err(DomainError::Validation(format!(
            "{context} {field} sku `{sku_id}` category `{}` {reason}",
            sku.category
        )));
    }
    if !sku.stackable && sku.min_float_micro.is_none() && sku.max_float_micro.is_none() {
        return Err(DomainError::Validation(format!(
            "{context} {field} sku `{sku_id}` is a vanilla/no-float unique SKU"
        )));
    }
    if !sku.stackable {
        match (sku.min_float_micro, sku.max_float_micro) {
            (Some(min), Some(max)) if min <= max => {}
            (Some(min), Some(max)) => {
                return Err(DomainError::Validation(format!(
                    "{context} {field} sku `{sku_id}` unique float bounds are inverted ({min} > {max})"
                )));
            }
            _ => {
                return Err(DomainError::Validation(format!(
                    "{context} {field} sku `{sku_id}` unique SKU must declare usable min_float_micro and max_float_micro bounds"
                )));
            }
        }
    }
    if !pool_type_allows_category(case.pool_type, &sku.category) {
        return Err(DomainError::Validation(format!(
            "{context} {field} sku `{sku_id}` category `{}` violates pool_type `{}`",
            sku.category,
            case.pool_type.as_str()
        )));
    }
    Ok(())
}

fn pool_type_allows_category(pool_type: PoolType, category: &str) -> bool {
    match pool_type {
        PoolType::KnifeOnly => category == "knives",
        PoolType::GloveOnly => category == "gloves",
        PoolType::StickerOnly => category == "stickers",
        PoolType::AgentOnly => category == "agents",
        PoolType::CharmOnly => category == "charms",
        PoolType::WeaponOnly => matches!(
            category,
            "rifles" | "pistols" | "smgs" | "heavy" | "equipment"
        ),
        PoolType::Mixed => ELIGIBLE_GAME_CATEGORIES.contains(&category),
    }
}

/// Extracts the long-lived event/boom tags from the content `events` document.
///
/// World events use `duration_ms` and boom templates use the first entry of
/// `duration_range_ms`; only tags with at least [`GAME_EVENT_MIN_DURATION_MS`]
/// are allowed. Flash, macro and promo templates are ignored.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the events document, arrays or
/// required `kind`/duration fields are missing or malformed.
pub fn event_tag_policy(content: &ContentBundle) -> Result<EventTagPolicy, DomainError> {
    let events = content.raw("events").ok_or_else(|| {
        DomainError::Validation("content is missing `events` for game event tags".to_owned())
    })?;
    let world_events = events
        .get("world_events")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DomainError::Validation("events content must contain a `world_events` array".to_owned())
        })?;
    let boom_events = events
        .get("boom_events")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DomainError::Validation("events content must contain a `boom_events` array".to_owned())
        })?;

    let mut allowed = BTreeMap::new();
    for event in world_events {
        let kind = event
            .get("kind")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                DomainError::Validation(
                    "world_events entry is missing a non-empty `kind`".to_owned(),
                )
            })?;
        let duration_ms = event
            .get("duration_ms")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                DomainError::Validation(format!(
                    "world_events kind `{kind}` is missing integer `duration_ms`"
                ))
            })?;
        if duration_ms < 0 {
            return Err(DomainError::Validation(format!(
                "world_events kind `{kind}` has negative duration_ms {duration_ms}"
            )));
        }
        if duration_ms >= GAME_EVENT_MIN_DURATION_MS {
            allowed.insert(format!("world_event:{kind}"), duration_ms);
        }
    }
    for boom in boom_events {
        let kind = boom
            .get("kind")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                DomainError::Validation(
                    "boom_events entry is missing a non-empty `kind`".to_owned(),
                )
            })?;
        let minimum_ms = boom
            .get("duration_range_ms")
            .and_then(Value::as_array)
            .and_then(|range| range.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                DomainError::Validation(format!(
                    "boom_events kind `{kind}` must declare a non-empty `duration_range_ms` array with an integer minimum"
                ))
            })?;
        if minimum_ms < 0 {
            return Err(DomainError::Validation(format!(
                "boom_events kind `{kind}` has negative duration_range_ms minimum {minimum_ms}"
            )));
        }
        if minimum_ms >= GAME_EVENT_MIN_DURATION_MS {
            allowed.insert(format!("boom:{kind}"), minimum_ms);
        }
    }
    Ok(EventTagPolicy { allowed })
}

/// Validates that every event-tagged case references an allowed long-lived
/// event/boom tag, is seasonal-only, and respects total/per-season caps.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] naming the failing case/tag/count.
pub fn validate_games_event_tags(
    artifact: &GamesArtifact,
    policy: &EventTagPolicy,
) -> Result<(), DomainError> {
    let season_ids: BTreeSet<&str> = artifact
        .seasons
        .iter()
        .map(|season| season.id.as_str())
        .collect();
    let mut total = 0_usize;
    let mut per_season: BTreeMap<&str, usize> = BTreeMap::new();
    for case in &artifact.cases {
        let Some(event_tag) = case.event_tag.as_deref() else {
            continue;
        };
        let context = format!("games artifact case `{}`", case.id);
        if case.family != GameCaseFamily::Seasonal || case.season_id.is_none() {
            return Err(DomainError::Validation(format!(
                "{context} event_tag `{event_tag}` is only allowed on seasonal cases"
            )));
        }
        validate_event_tag_grammar(event_tag, &context)?;
        let season_id = case.season_id.as_deref().ok_or_else(|| {
            DomainError::Validation(format!(
                "{context} event_tag `{event_tag}` requires season_id"
            ))
        })?;
        if !season_ids.contains(season_id) {
            return Err(DomainError::Validation(format!(
                "{context} event_tag `{event_tag}` references unknown season_id `{season_id}`"
            )));
        }
        match policy.allowed.get(event_tag) {
            Some(duration_ms) if *duration_ms >= GAME_EVENT_MIN_DURATION_MS => {}
            Some(duration_ms) => {
                return Err(DomainError::Validation(format!(
                    "{context} event_tag `{event_tag}` duration {duration_ms}ms is shorter than {GAME_EVENT_MIN_DURATION_MS}ms"
                )));
            }
            None => {
                return Err(DomainError::Validation(format!(
                    "{context} event_tag `{event_tag}` is not an allowed long-lived event tag"
                )));
            }
        }
        total += 1;
        *per_season.entry(season_id).or_insert(0) += 1;
    }
    if total > GAME_EVENT_TAG_MAX {
        return Err(DomainError::Validation(format!(
            "games artifact event_tag count is {total}, max {GAME_EVENT_TAG_MAX}"
        )));
    }
    for season in &artifact.seasons {
        let count = per_season.get(season.id.as_str()).copied().unwrap_or(0);
        if count > GAME_EVENT_TAGS_PER_SEASON_MAX {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` has {count} event_tag cases, max {GAME_EVENT_TAGS_PER_SEASON_MAX}",
                season.id
            )));
        }
    }
    Ok(())
}

fn validate_event_tag_grammar(tag: &str, context: &str) -> Result<(), DomainError> {
    let malformed = || {
        DomainError::Validation(format!(
            "{context} event_tag `{tag}` is malformed (expected world_event:<kind> or boom:<kind>)"
        ))
    };
    if tag.chars().count() > GAME_MAX_ID_CHARS {
        return Err(malformed());
    }
    let Some((prefix, kind)) = tag.split_once(':') else {
        return Err(malformed());
    };
    let prefix_ok = prefix == "world_event" || prefix == "boom";
    let kind_ok = !kind.is_empty()
        && kind
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'));
    if !prefix_ok || !kind_ok {
        return Err(malformed());
    }
    Ok(())
}

/// Returns the usable live-listing median price for game valuation.
///
/// Requires [`Availability::LiveListing`], positive listing quantity and a
/// positive `median_price_cents`; all other entries return `None`.
#[must_use]
pub fn is_usable_pricebook_entry(entry: &PriceBookEntry) -> Option<i64> {
    if entry.availability != Availability::LiveListing || entry.quantity <= 0 {
        return None;
    }
    entry.median_price_cents.filter(|value| *value > 0)
}

/// Maps a SKU's optional phase to the allowed `PriceBook` `version` key.
///
/// Returns `phase` only when it is one of [`ALLOWED_VERSIONS`], otherwise
/// `None`.
#[must_use]
pub fn pricebook_version_for(phase: Option<&str>) -> Option<&str> {
    match phase {
        Some(version) if ALLOWED_VERSIONS.contains(&version) => Some(version),
        _ => None,
    }
}

fn validate_safe_id(value: &str, what: &str, owner: &str) -> Result<(), DomainError> {
    if value.is_empty()
        || value.chars().count() > GAME_MAX_ID_CHARS
        || value
            .chars()
            .any(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-')))
    {
        return Err(DomainError::Validation(format!(
            "{owner} {what} `{value}` must be 1..={GAME_MAX_ID_CHARS} safe characters (ascii alphanumeric, `_` or `-`)"
        )));
    }
    Ok(())
}

fn validate_text_field(
    value: &str,
    context: &str,
    field: &str,
    max_chars: usize,
) -> Result<(), DomainError> {
    if value.trim().is_empty() {
        return Err(DomainError::Validation(format!(
            "{context} {field} must not be empty"
        )));
    }
    if value.chars().count() > max_chars {
        return Err(DomainError::Validation(format!(
            "{context} {field} exceeds {max_chars} chars"
        )));
    }
    Ok(())
}

fn validate_hex_accent(accent: &str, context: &str) -> Result<(), DomainError> {
    let valid = accent
        .strip_prefix('#')
        .is_some_and(|hex| hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit()));
    if !valid {
        return Err(DomainError::Validation(format!(
            "{context} theme.accent must be a #rrggbb hex color, got `{accent}`"
        )));
    }
    Ok(())
}
