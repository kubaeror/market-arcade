//! Core world vocabulary: difficulty, wallets, venues, locks and paths.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Profile difficulty. Chosen once at profile creation and immutable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    /// Gentler bots, bigger intake, deeper promos; 1.25x quest cash.
    Casual,
    /// Balanced baseline.
    Standard,
    /// Aggressive bots, tighter intake, higher volatility.
    Hardcore,
}

impl Difficulty {
    /// All difficulties in picker order.
    pub const ALL: [Self; 3] = [Self::Casual, Self::Standard, Self::Hardcore];

    /// Canonical lowercase key matching `config.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Casual => "casual",
            Self::Standard => "standard",
            Self::Hardcore => "hardcore",
        }
    }

    /// Parses a difficulty key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidDifficulty`] for unknown values.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "casual" => Ok(Self::Casual),
            "standard" => Ok(Self::Standard),
            "hardcore" => Ok(Self::Hardcore),
            other => Err(DomainError::InvalidDifficulty(other.to_string())),
        }
    }
}

impl fmt::Display for Difficulty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Difficulty {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// The two separated wallets. Funds never move directly between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wallet {
    /// Market Balance: exchange trading, OTC on the market.
    Market,
    /// Vault Balance: VAULT730 storefront, buyback, Exchange, Armory.
    Vault,
}

impl Wallet {
    /// Both wallets in display order.
    pub const ALL: [Self; 2] = [Self::Market, Self::Vault];

    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Market => "market",
            Self::Vault => "vault",
        }
    }

    /// Parses a wallet key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidWallet`] for unknown values.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "market" => Ok(Self::Market),
            "vault" => Ok(Self::Vault),
            other => Err(DomainError::InvalidWallet(other.to_string())),
        }
    }
}

impl fmt::Display for Wallet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Wallet {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Venues where trades settle (Global Tape and quest filters).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Venue {
    /// Order-book exchange.
    Market,
    /// VAULT730 storefront sale.
    VaultRetail,
    /// VAULT730 instant buyback.
    VaultBuyback,
    /// Player-to-player exchange.
    Exchange,
    /// Wanted Board fill.
    Wanted,
    /// Block OTC trade with a contact.
    Otc,
    /// Quiet Desk trade (never on public tape).
    Quiet,
    /// Bundle lot sale.
    Bundle,
    /// Collector auction.
    Auction,
    /// Liquidation lot.
    Liquidation,
}

impl Venue {
    /// Every venue in vocabulary order.
    pub const ALL: [Self; 10] = [
        Self::Market,
        Self::VaultRetail,
        Self::VaultBuyback,
        Self::Exchange,
        Self::Wanted,
        Self::Otc,
        Self::Quiet,
        Self::Bundle,
        Self::Auction,
        Self::Liquidation,
    ];

    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Market => "market",
            Self::VaultRetail => "vault_retail",
            Self::VaultBuyback => "vault_buyback",
            Self::Exchange => "exchange",
            Self::Wanted => "wanted",
            Self::Otc => "otc",
            Self::Quiet => "quiet",
            Self::Bundle => "bundle",
            Self::Auction => "auction",
            Self::Liquidation => "liquidation",
        }
    }
}

impl fmt::Display for Venue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Venue {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|venue| venue.as_str() == s)
            .ok_or_else(|| DomainError::UnknownVocabulary {
                kind: "venue",
                value: s.to_string(),
            })
    }
}

/// Platform used to evaluate trade locks.
///
/// Platform 1 is the Market order book; Platform 2 is VAULT730 and every
/// other venue (Vault checkout/buyback, Exchange/Trade, OTC, Quiet Desk, Lot
/// House, Wanted Board, Credit, rewards, containers, trade-up, Armory and
/// Games). Locks only block cross-platform actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradePlatform {
    /// Platform 1: the public Market.
    Market,
    /// Platform 2: VAULT730 and every non-Market venue.
    NonMarket,
}

impl TradePlatform {
    /// Both platforms in display order.
    pub const ALL: [Self; 2] = [Self::Market, Self::NonMarket];

    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Market => "market",
            Self::NonMarket => "non_market",
        }
    }

    /// Scope of the lock written to the receiving side of an acquisition or
    /// transfer settled on this platform: the lock blocks the opposite
    /// platform only.
    #[must_use]
    pub const fn acquisition_lock_scope(self) -> LockScope {
        match self {
            Self::Market => LockScope::NonMarket,
            Self::NonMarket => LockScope::Market,
        }
    }
}

impl fmt::Display for TradePlatform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TradePlatform {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|platform| platform.as_str() == s.trim().to_ascii_lowercase())
            .ok_or_else(|| DomainError::UnknownVocabulary {
                kind: "trade_platform",
                value: s.to_string(),
            })
    }
}

/// Platform scope of an active trade lock.
///
/// `Market` blocks Platform 1 (Market) actions; `NonMarket` blocks Platform 2
/// actions; `Both` blocks both platforms. Legacy snapshots and generic locks
/// default to `Both` (safe compatibility). Acquisitions always write the
/// concrete opposite-platform scope.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LockScope {
    /// Blocks Market (Platform 1) actions only.
    Market,
    /// Blocks non-Market (Platform 2) actions only.
    NonMarket,
    /// Legacy/generic lock blocking both platforms.
    #[default]
    Both,
}

impl LockScope {
    /// Every lock scope in display order.
    pub const ALL: [Self; 3] = [Self::Market, Self::NonMarket, Self::Both];

    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Market => "market",
            Self::NonMarket => "non_market",
            Self::Both => "both",
        }
    }

    /// Whether this scope blocks actions on `platform`.
    #[must_use]
    pub const fn blocks(self, platform: TradePlatform) -> bool {
        matches!(
            (self, platform),
            (Self::Both, _)
                | (Self::Market, TradePlatform::Market)
                | (Self::NonMarket, TradePlatform::NonMarket)
        )
    }

    /// Whether this scope blocks Market (Platform 1) actions.
    #[must_use]
    pub const fn blocks_market(self) -> bool {
        matches!(self, Self::Market | Self::Both)
    }

    /// Whether this scope blocks non-Market (Platform 2) actions.
    #[must_use]
    pub const fn blocks_non_market(self) -> bool {
        matches!(self, Self::NonMarket | Self::Both)
    }

    /// Whether this is the legacy/generic `Both` scope.
    #[must_use]
    pub const fn is_both(&self) -> bool {
        matches!(self, Self::Both)
    }
}

impl fmt::Display for LockScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for LockScope {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|scope| scope.as_str() == s.trim().to_ascii_lowercase())
            .ok_or_else(|| DomainError::UnknownVocabulary {
                kind: "lock_scope",
                value: s.to_string(),
            })
    }
}

/// Kind of trade lock applied to an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockKind {
    /// Freshly bought on a market: short purchase lock.
    Purchase,
    /// Reward / quest item lock.
    Reward,
    /// Container outcome lock.
    Container,
    /// Trade-up outcome lock.
    TradeUp,
    /// Armory redemption lock.
    Armory,
}

impl LockKind {
    /// Every lock kind.
    pub const ALL: [Self; 5] = [
        Self::Purchase,
        Self::Reward,
        Self::Container,
        Self::TradeUp,
        Self::Armory,
    ];

    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Purchase => "purchase",
            Self::Reward => "reward",
            Self::Container => "container",
            Self::TradeUp => "trade_up",
            Self::Armory => "armory",
        }
    }

    /// Whether this lock uses the reward duration (6 game hours) rather than
    /// the purchase duration (30 game minutes).
    #[must_use]
    pub const fn uses_reward_duration(self) -> bool {
        !matches!(self, Self::Purchase)
    }
}

/// The four skill paths of the campaign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillPath {
    /// Architect: lots, auctions, house building.
    Architect,
    /// Curator: collections, provenance, certification.
    Curator,
    /// Syndicate: quiet desk, credit, leverage.
    Syndicate,
    /// Signal: predictions, armory, information.
    Signal,
}

impl SkillPath {
    /// Every path.
    pub const ALL: [Self; 4] = [
        Self::Architect,
        Self::Curator,
        Self::Syndicate,
        Self::Signal,
    ];

    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Architect => "architect",
            Self::Curator => "curator",
            Self::Syndicate => "syndicate",
            Self::Signal => "signal",
        }
    }
}
