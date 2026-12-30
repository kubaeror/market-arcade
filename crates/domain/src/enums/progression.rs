//! Quest objective and reward vocabularies from `docs/CONTENT.md`.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Quest objective kinds: the 24 plan kinds plus five documented extensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveKind {
    /// Count of trades.
    TradeCount,
    /// Traded volume in cents.
    TradeVolume,
    /// Realized profit in cents.
    RealizedProfit,
    /// VAULT730 buyback count/volume.
    VaultBuyback,
    /// VAULT730 purchase count.
    VaultPurchase,
    /// Containers opened.
    OpenContainers,
    /// Trade-up contracts completed.
    TradeUp,
    /// Stickers applied.
    ApplySticker,
    /// Quiet trades completed.
    QuietTrade,
    /// Lot purchases.
    LotBuy,
    /// Auction wins.
    AuctionWin,
    /// Wanted ads fulfilled.
    WantedFulfill,
    /// Wanted ads posted.
    WantedPost,
    /// Exchange trades.
    ExchangeTrade,
    /// Armory passes bought.
    ArmoryPass,
    /// Armory redemptions.
    ArmoryRedeem,
    /// Armory credits earned.
    ArmoryCredits,
    /// Prediction trades.
    PredictionTrade,
    /// Credit repayments.
    CreditRepay,
    /// Items placed in a locker.
    PlaceLocker,
    /// Net worth threshold.
    NetWorth,
    /// Float share percentage held.
    HoldFloatPercent,
    /// Contact trust level.
    ContactTrust,
    /// League joined.
    LeagueJoin,
    /// Resting orders placed (extension).
    PlaceOrders,
    /// Newsroom/Gazette articles read (extension).
    ReadArticle,
    /// Event witnessed (extension).
    WitnessEvent,
    /// Quests completed (extension).
    CompleteQuests,
    /// Distinct items acquired (extension).
    AcquireItem,
}

impl ObjectiveKind {
    /// Every objective kind in vocabulary order.
    pub const ALL: [Self; 29] = [
        Self::TradeCount,
        Self::TradeVolume,
        Self::RealizedProfit,
        Self::VaultBuyback,
        Self::VaultPurchase,
        Self::OpenContainers,
        Self::TradeUp,
        Self::ApplySticker,
        Self::QuietTrade,
        Self::LotBuy,
        Self::AuctionWin,
        Self::WantedFulfill,
        Self::WantedPost,
        Self::ExchangeTrade,
        Self::ArmoryPass,
        Self::ArmoryRedeem,
        Self::ArmoryCredits,
        Self::PredictionTrade,
        Self::CreditRepay,
        Self::PlaceLocker,
        Self::NetWorth,
        Self::HoldFloatPercent,
        Self::ContactTrust,
        Self::LeagueJoin,
        Self::PlaceOrders,
        Self::ReadArticle,
        Self::WitnessEvent,
        Self::CompleteQuests,
        Self::AcquireItem,
    ];

    /// Canonical `snake_case` key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TradeCount => "trade_count",
            Self::TradeVolume => "trade_volume",
            Self::RealizedProfit => "realized_profit",
            Self::VaultBuyback => "vault_buyback",
            Self::VaultPurchase => "vault_purchase",
            Self::OpenContainers => "open_containers",
            Self::TradeUp => "trade_up",
            Self::ApplySticker => "apply_sticker",
            Self::QuietTrade => "quiet_trade",
            Self::LotBuy => "lot_buy",
            Self::AuctionWin => "auction_win",
            Self::WantedFulfill => "wanted_fulfill",
            Self::WantedPost => "wanted_post",
            Self::ExchangeTrade => "exchange_trade",
            Self::ArmoryPass => "armory_pass",
            Self::ArmoryRedeem => "armory_redeem",
            Self::ArmoryCredits => "armory_credits",
            Self::PredictionTrade => "prediction_trade",
            Self::CreditRepay => "credit_repay",
            Self::PlaceLocker => "place_locker",
            Self::NetWorth => "net_worth",
            Self::HoldFloatPercent => "hold_float_percent",
            Self::ContactTrust => "contact_trust",
            Self::LeagueJoin => "league_join",
            Self::PlaceOrders => "place_orders",
            Self::ReadArticle => "read_article",
            Self::WitnessEvent => "witness_event",
            Self::CompleteQuests => "complete_quests",
            Self::AcquireItem => "acquire_item",
        }
    }

    /// Parses an objective kind.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::UnknownVocabulary`] for unknown values.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == value)
            .ok_or_else(|| DomainError::UnknownVocabulary {
                kind: "objective kind",
                value: value.to_string(),
            })
    }

    /// Whether this objective kind is evaluated from live world state rather
    /// than accumulated progress events.
    ///
    /// Repeatable quests must not use these kinds: accept/claim would reward
    /// the same unchanged world state infinitely.
    #[must_use]
    pub const fn is_live_state(self) -> bool {
        matches!(
            self,
            Self::NetWorth
                | Self::HoldFloatPercent
                | Self::ContactTrust
                | Self::LeagueJoin
                | Self::AcquireItem
        )
    }
}

/// Quest reward kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RewardKind {
    /// Cash credited to a wallet.
    Cash,
    /// Item reward (generic spec or explicit SKU/base id).
    Loot,
    /// Experience points.
    Xp,
    /// Contact trust.
    Trust,
    /// Armory credits.
    ArmoryCredits,
    /// Title from `events.json`.
    Title,
    /// Contact unlocked.
    UnlockContact,
}

impl RewardKind {
    /// Every reward kind.
    pub const ALL: [Self; 7] = [
        Self::Cash,
        Self::Loot,
        Self::Xp,
        Self::Trust,
        Self::ArmoryCredits,
        Self::Title,
        Self::UnlockContact,
    ];

    /// Canonical `snake_case` key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Loot => "loot",
            Self::Xp => "xp",
            Self::Trust => "trust",
            Self::ArmoryCredits => "armory_credits",
            Self::Title => "title",
            Self::UnlockContact => "unlock_contact",
        }
    }

    /// Parses a reward kind.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::UnknownVocabulary`] for unknown values.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == value)
            .ok_or_else(|| DomainError::UnknownVocabulary {
                kind: "reward kind",
                value: value.to_string(),
            })
    }
}
