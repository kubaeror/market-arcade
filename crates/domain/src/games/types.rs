//! Constants, enums and serde models of the games artifact schema.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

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

pub(super) const GAME_CASE_COUNT: usize = 100;
pub(super) const GAME_SEASONAL_CASES_PER_SEASON: usize = 5;
pub(super) const GAME_EVENT_TAG_MAX: usize = 4;
pub(super) const GAME_EVENT_TAGS_PER_SEASON_MAX: usize = 1;
pub(super) const GAME_MAX_CASE_TAGS: usize = 8;
pub(super) const GAME_MAX_NAME_CHARS: usize = 120;
pub(super) const GAME_MAX_DESCRIPTION_CHARS: usize = 512;
pub(super) const GAME_MAX_ID_CHARS: usize = 64;
pub(super) const GAME_MAX_TAG_CHARS: usize = 32;
pub(super) const GAME_MAX_THEME_FIELD_CHARS: usize = 64;
pub(super) const GAME_MAX_SKU_CHARS: usize = 128;
pub(super) const GAME_MAX_HERO_SKUS: usize = 4;
pub(super) const BPS_DENOMINATOR: i128 = 10_000;
pub(super) const RTP_MIN_BPS: i64 = 8_500;
pub(super) const RTP_MAX_BPS: i64 = 9_200;
pub(super) const TARGET_RTP_BPS: [i64; 6] = [8_950, 9_000, 9_050, 9_100, 9_150, 9_200];
pub(super) const EXPECTED_FAMILY_COUNTS: [usize; 7] = [24, 20, 14, 12, 12, 8, 10];
pub(super) const EXPECTED_STANDARD_POOL_COUNTS: [usize; 7] = [4, 3, 3, 2, 1, 6, 5];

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
