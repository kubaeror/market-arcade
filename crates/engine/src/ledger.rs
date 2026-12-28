//! Append-only cash ledger and external-inflow classification.
//!
//! Every movement of money records one [`LedgerEntry`]. Entries are never
//! edited; the world keeps a bounded tail of the most recent entries to keep
//! snapshots compact while preserving a monotonic id for auditing.

use serde::{Deserialize, Serialize};

use domain::Wallet;

/// Maximum number of ledger entries retained in the world snapshot.
pub const MAX_LEDGER_ENTRIES: usize = 5_000;

/// Classification of a cash movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedgerKind {
    /// Starting balances granted at profile creation.
    StartingBalance,
    /// Operator code redeemed by the profile.
    CodeRedeem,
    /// Cash reward from a quest, mission or contract.
    QuestCashReward,
    /// External flow (bot income, house recapitalization, contact stipend).
    ExternalFlow,
    /// Market trade settlement.
    MarketSettlement,
    /// VAULT730 purchase.
    VaultPurchase,
    /// VAULT730 buyback.
    VaultBuyback,
    /// Exchange settlement.
    ExchangeSettlement,
    /// Wanted Board settlement.
    WantedSettlement,
    /// OTC block trade settlement.
    OtcSettlement,
    /// Quiet Desk settlement.
    QuietSettlement,
    /// Lot House settlement.
    LotSettlement,
    /// Armory Pass purchase (cash sink to House Treasury).
    ArmoryPass,
    /// Fee charged by a platform.
    Fee,
    /// Prediction market trade (buy/sell cash movement).
    PredictionTrade,
    /// Prediction market settlement payout to Vault Balance.
    PredictionPayout,
    /// Derivative instrument collateral escrow lock/release (T45).
    InstrumentEscrow,
    /// Derivative instrument trade buy/sell cash movement (T45).
    InstrumentTrade,
    /// Derivative instrument settlement payout/residual (T45).
    InstrumentSettlement,
    /// Credit loan disbursement to Vault Balance (not external inflow).
    CreditDisbursement,
    /// Credit repayment from Vault Balance (not external inflow).
    CreditRepayment,
    /// Credit origination/liquidation fee.
    CreditFee,
    /// VAULT730 game case opening purchase (cash sink to House Treasury).
    GameCaseOpen,
    /// VAULT730 game case battle entry fee (cash sink to House Treasury).
    GameBattleEntry,
    /// House Liquidation Desk proceeds credited before debt repayment.
    LiquidationProceeds,
    /// Operator adjustment.
    Adjustment,
    /// Interbank credit principal transfer between agents.
    InterbankLending,
    /// Interbank loan repayment transfer.
    InterbankRepayment,
    /// Interbank loan interest transfer.
    InterbankInterest,
    /// Credit insurance premium transfer into the guarantee pool.
    InsurancePremium,
    /// Credit insurance claim payout from the guarantee pool.
    InsuranceClaim,
    /// Defaulted-collateral auction proceeds routed to borrower/creditor.
    DefaultAuctionProceeds,
    /// Agent operating cost paid to the house/external sector.
    OperatingCost,
    /// Agent payroll paid to an employee/account.
    Payroll,
    /// Dividend paid to an owner/shareholder.
    Dividend,
    /// External investor contribution into an agent.
    InvestorContribution,
    /// External investor capital buyback out of an agent.
    InvestorBuyback,
    /// Sponsor contract payment/ownership funding transfer (T56).
    Sponsorship,
    /// Ownership stake capital contribution (T56).
    OwnershipStake,
    /// League prize payment to a winning firm/profile (T56).
    LeaguePrize,
    /// Any other movement.
    Other,
}

impl LedgerKind {
    /// Whether this movement is an external inflow (starting balances, codes,
    /// cash rewards and external flows). External inflows are excluded from
    /// trading P&L and ROI by design §5.6.
    #[must_use]
    pub const fn is_external_inflow(self) -> bool {
        matches!(
            self,
            Self::StartingBalance
                | Self::CodeRedeem
                | Self::QuestCashReward
                | Self::ExternalFlow
                | Self::InvestorContribution
        )
    }

    /// Parses a `snake_case` ledger kind key for API filters.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        let kind = match key {
            "starting_balance" => Self::StartingBalance,
            "code_redeem" => Self::CodeRedeem,
            "quest_cash_reward" => Self::QuestCashReward,
            "external_flow" => Self::ExternalFlow,
            "market_settlement" => Self::MarketSettlement,
            "vault_purchase" => Self::VaultPurchase,
            "vault_buyback" => Self::VaultBuyback,
            "exchange_settlement" => Self::ExchangeSettlement,
            "wanted_settlement" => Self::WantedSettlement,
            "otc_settlement" => Self::OtcSettlement,
            "quiet_settlement" => Self::QuietSettlement,
            "lot_settlement" => Self::LotSettlement,
            "armory_pass" => Self::ArmoryPass,
            "fee" => Self::Fee,
            "prediction_trade" => Self::PredictionTrade,
            "prediction_payout" => Self::PredictionPayout,
            "instrument_escrow" => Self::InstrumentEscrow,
            "instrument_trade" => Self::InstrumentTrade,
            "instrument_settlement" => Self::InstrumentSettlement,
            "credit_disbursement" => Self::CreditDisbursement,
            "credit_repayment" => Self::CreditRepayment,
            "credit_fee" => Self::CreditFee,
            "game_case_open" => Self::GameCaseOpen,
            "game_battle_entry" => Self::GameBattleEntry,
            "liquidation_proceeds" => Self::LiquidationProceeds,
            "adjustment" => Self::Adjustment,
            "interbank_lending" => Self::InterbankLending,
            "interbank_repayment" => Self::InterbankRepayment,
            "interbank_interest" => Self::InterbankInterest,
            "insurance_premium" => Self::InsurancePremium,
            "insurance_claim" => Self::InsuranceClaim,
            "default_auction_proceeds" => Self::DefaultAuctionProceeds,
            "operating_cost" => Self::OperatingCost,
            "payroll" => Self::Payroll,
            "dividend" => Self::Dividend,
            "investor_contribution" => Self::InvestorContribution,
            "investor_buyback" => Self::InvestorBuyback,
            "sponsorship" => Self::Sponsorship,
            "ownership_stake" => Self::OwnershipStake,
            "league_prize" => Self::LeaguePrize,
            "other" => Self::Other,
            _ => return None,
        };
        Some(kind)
    }
}

/// One append-only ledger entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// Monotonic entry id (1-based).
    pub id: u64,
    /// Real UTC timestamp in milliseconds.
    pub at_ms: i64,
    /// World virtual time in milliseconds.
    pub world_time_ms: i64,
    /// Profile the entry belongs to.
    pub profile_id: String,
    /// Wallet that moved.
    pub wallet: Wallet,
    /// Signed amount in cents (positive credit, negative debit).
    pub amount_cents: i64,
    /// Balance of the wallet after the movement.
    pub balance_after_cents: i64,
    /// Movement classification.
    pub kind: LedgerKind,
    /// Optional reference (code, trade id, quest id, …).
    pub reference: Option<String>,
    /// Short human-readable note.
    pub note: String,
    /// Public label of the counterparty when known (never a raw actor id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
}

impl LedgerEntry {
    /// Whether this entry is classified as an external inflow.
    #[must_use]
    pub const fn is_external_inflow(&self) -> bool {
        self.kind.is_external_inflow()
    }
}
