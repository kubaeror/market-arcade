//! Serializable state for the Exchange, OTC desks and partner model types.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::venues::StackLine;

/// Partner valuation model tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartnerModel {
    /// VAULT730 Trade Desk (fair value with spread).
    TradeDesk,
    /// Collector paying premiums for rare variants, patterns and crafts.
    Collector,
    /// Flipper buying at a discount and selling near fair value.
    Flipper,
    /// Liquidity sniper with the deepest discount.
    Sniper,
    /// Whale paying/receiving near fair value for blocks.
    Whale,
    /// Fair-value contact (Mara Voss).
    FairValue,
    /// Generic contact model.
    Generic,
    /// Another local profile (manual acceptance; FVM reference values).
    Profile,
}

impl PartnerModel {
    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TradeDesk => "trade_desk",
            Self::Collector => "collector",
            Self::Flipper => "flipper",
            Self::Sniper => "sniper",
            Self::Whale => "whale",
            Self::FairValue => "fair_value",
            Self::Generic => "generic",
            Self::Profile => "profile",
        }
    }

    /// Minimum margin over partner-given value required to auto-accept (bps).
    #[must_use]
    pub const fn margin_bps(self) -> i64 {
        match self {
            Self::TradeDesk | Self::Whale | Self::FairValue => 100,
            Self::Collector | Self::Profile => 0,
            Self::Flipper => 300,
            Self::Sniper => 400,
            Self::Generic => 200,
        }
    }

    /// Maximum shortfall relative to partner-given value that triggers a
    /// counteroffer instead of a decline (bps of partner-given value).
    #[must_use]
    pub const fn counter_max_shortfall_bps(self) -> i64 {
        match self {
            Self::TradeDesk | Self::FairValue => 2_500,
            Self::Collector => 3_500,
            Self::Flipper => 1_500,
            Self::Sniper => 1_000,
            Self::Whale | Self::Generic => 2_000,
            Self::Profile => 0,
        }
    }
}

/// Parsed partner reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerRef {
    /// Canonical partner id (`trade_desk`, `contact_<id>`, `bot_<name>`,
    /// `profile_<id>`).
    pub id: String,
    /// Inventory owner and tape actor id.
    pub actor_id: String,
    /// Partner kind key.
    pub kind: String,
    /// Valuation model.
    pub model: PartnerModel,
    /// Contact id for contact partners.
    pub contact: Option<domain::enums::ContactId>,
    /// Profile id for profile partners.
    pub profile_id: Option<String>,
    /// Whether the partner is available to the viewer.
    pub unlocked: bool,
}

impl PartnerRef {
    /// Whether this partner is a local profile handled manually.
    #[must_use]
    pub fn is_profile(&self) -> bool {
        self.profile_id.is_some()
    }
}

/// Who initiated an Exchange offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferInitiator {
    /// The profile built and sent the offer.
    Profile,
    /// The partner contacted the profile.
    Partner,
}

/// Offer lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferStatus {
    /// Waiting for the counterparty.
    Pending,
    /// Partner requests an adjusted profile top-up.
    Countered,
    /// Accepted and settled atomically.
    Accepted,
    /// Declined with a reason.
    Declined,
    /// Cancelled by the profile before acceptance.
    Cancelled,
    /// Expired after the 12 game-hour window.
    Expired,
}

impl OfferStatus {
    /// Whether the offer is still actionable.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Pending | Self::Countered)
    }
}

/// Partner automatic decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartnerDecision {
    /// Accepts and settles immediately.
    Accept,
    /// Requests an adjusted top-up.
    Counter,
    /// Declines the offer.
    Decline,
    /// Manual partner (local profile).
    Manual,
}

/// One Exchange offer stored in the world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeOffer {
    /// Stable offer id (`xoff_000001`).
    pub id: String,
    /// Profile on the player side of the offer.
    pub profile_id: String,
    /// Canonical partner id.
    pub partner_id: String,
    /// Partner inventory/tape actor id.
    pub partner_actor: String,
    /// Partner valuation model.
    pub model: PartnerModel,
    /// Initiator.
    pub initiator: OfferInitiator,
    /// Status.
    pub status: OfferStatus,
    /// Unique instances the profile gives.
    #[serde(default)]
    pub profile_gives_instances: Vec<String>,
    /// Stack lines the profile gives.
    #[serde(default)]
    pub profile_gives_stacks: Vec<StackLine>,
    /// Unique instances the profile receives.
    #[serde(default)]
    pub profile_receives_instances: Vec<String>,
    /// Stack lines the profile receives.
    #[serde(default)]
    pub profile_receives_stacks: Vec<StackLine>,
    /// Vault Balance paid by the profile to the partner.
    #[serde(default)]
    pub profile_topup_cents: i64,
    /// Vault Balance paid by the partner to the profile.
    #[serde(default)]
    pub partner_topup_cents: i64,
    /// Commission rate in bps at creation.
    pub commission_bps: i64,
    /// Commission in cents at creation.
    pub commission_cents: i64,
    /// Partner valuation of profile-given items.
    pub profile_gives_value_cents: i64,
    /// Partner valuation of partner-given items.
    pub partner_gives_value_cents: i64,
    /// Optional message.
    #[serde(default)]
    pub message: String,
    /// Decline reason when declined.
    #[serde(default)]
    pub decline_reason: Option<String>,
    /// Countered profile top-up requested by the partner.
    #[serde(default)]
    pub counter_profile_topup_cents: Option<i64>,
    /// Original offer id for explicit counter offers.
    #[serde(default)]
    pub counter_of: Option<String>,
    /// Creation game time.
    pub created_at_ms: i64,
    /// Expiry game time.
    pub expires_at_ms: i64,
    /// Settlement details when accepted.
    #[serde(default)]
    pub settlement: Option<ExchangeSettlement>,
}

impl ExchangeOffer {
    /// Whether `profile_id` is either side of this offer.
    #[must_use]
    pub fn involves_profile(&self, profile_id: &str) -> bool {
        self.profile_id == profile_id
            || self
                .partner_id
                .strip_prefix(crate::venues::PROFILE_PREFIX)
                .is_some_and(|id| id == profile_id)
    }

    /// Effective profile top-up (counter amount when countered).
    #[must_use]
    pub fn effective_profile_topup_cents(&self) -> i64 {
        match self.status {
            OfferStatus::Countered => self
                .counter_profile_topup_cents
                .unwrap_or(self.profile_topup_cents),
            _ => self.profile_topup_cents,
        }
    }
}

/// Settlement details of an accepted Exchange offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeSettlement {
    /// Offer id.
    pub offer_id: String,
    /// Partner-valuation value of profile-given items.
    pub given_value_cents: i64,
    /// Partner-valuation value of partner-given items.
    pub partner_gives_value_cents: i64,
    /// Exchange commission charged to the profile.
    pub commission_cents: i64,
    /// Profile top-up paid.
    pub profile_topup_cents: i64,
    /// Partner top-up paid to the profile.
    pub partner_topup_cents: i64,
    /// Realized P&L on profile-given items (`Vg − cost basis`).
    pub realized_pnl_cents: i64,
    /// Excess cash income when partner top-up exceeded cost.
    pub cash_income_cents: i64,
    /// Allocated cost basis of received items.
    pub received_cost_basis_cents: i64,
    /// Global Tape print ids produced (one per public item leg).
    pub tape_ids: Vec<u64>,
    /// Ledger entry ids produced.
    pub ledger_ids: Vec<u64>,
    /// Resolved public label of the offer profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_label: Option<String>,
    /// Resolved public label of the counterparty account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
    /// Signed Vault Balance change for the profile from settlement cash legs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the counterparty from settlement cash
    /// legs (items are not included).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_balance_delta_cents: Option<i64>,
    /// Settlement game time.
    pub settled_at_ms: i64,
}

/// Exchange offer create/preview/counter request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeOfferRequest {
    /// Target partner id.
    #[serde(default)]
    pub partner_id: String,
    /// Unique instances the profile gives.
    #[serde(default)]
    pub give_instances: Vec<String>,
    /// Stack lines the profile gives.
    #[serde(default)]
    pub give_stacks: Vec<StackLine>,
    /// Unique instances from the partner inventory the profile receives.
    #[serde(default)]
    pub receive_instances: Vec<String>,
    /// Stack lines from the partner inventory the profile receives.
    #[serde(default)]
    pub receive_stacks: Vec<StackLine>,
    /// Profile Vault top-up to the partner.
    #[serde(default)]
    pub profile_topup_cents: i64,
    /// Partner Vault top-up to the profile.
    #[serde(default)]
    pub partner_topup_cents: i64,
    /// Optional message.
    #[serde(default)]
    pub message: String,
}

/// One quoted item line in an Exchange preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeLineQuote {
    /// `give` or `receive`.
    pub side: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Units.
    pub qty: u64,
    /// Base FVM in cents for the line.
    pub fvm_cents: i64,
    /// Partner valuation of the line in cents.
    pub partner_value_cents: i64,
}

/// Offer preview with partner valuation and decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangePreview {
    /// Target partner descriptor.
    pub partner: PartnerRef,
    /// Quoted lines for profile-given items.
    pub give_lines: Vec<ExchangeLineQuote>,
    /// Quoted lines for profile-received items.
    pub receive_lines: Vec<ExchangeLineQuote>,
    /// Partner valuation of profile-given items.
    pub profile_gives_value_cents: i64,
    /// Partner valuation of profile-received items.
    pub partner_gives_value_cents: i64,
    /// Commission bps.
    pub commission_bps: i64,
    /// Commission cents.
    pub commission_cents: i64,
    /// Profile top-up.
    pub profile_topup_cents: i64,
    /// Partner top-up.
    pub partner_topup_cents: i64,
    /// Profile Vault Balance required (top-up + commission).
    pub profile_required_vault_cents: i64,
    /// Partner Vault Balance required (partner top-up).
    pub partner_required_vault_cents: i64,
    /// Profile available Vault Balance.
    pub profile_vault_balance_cents: i64,
    /// Partner available Vault Balance.
    pub partner_vault_balance_cents: i64,
    /// Whether the profile can afford the offer.
    pub profile_can_afford: bool,
    /// Whether the partner can afford the offer.
    pub partner_can_afford: bool,
    /// Whether all items are owned, unlocked and not escrowed.
    pub items_valid: bool,
    /// Partner auto decision.
    pub decision: PartnerDecision,
    /// Counter top-up requested (when decision is `counter`).
    #[serde(default)]
    pub counter_profile_topup_cents: Option<i64>,
    /// Human-readable reason/validation note.
    #[serde(default)]
    pub reason: Option<String>,
    /// Resolved public label of the counterparty account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
    /// Signed Vault Balance change for the profile if accepted on these terms
    /// (excludes item values).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the counterparty if accepted on these
    /// terms (excludes item values).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_balance_delta_cents: Option<i64>,
    /// Preview expiry timestamp.
    pub expires_at_ms: i64,
}

/// Exchange subsystem state stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExchangeState {
    /// Offers by id.
    #[serde(default)]
    pub offers: BTreeMap<String, ExchangeOffer>,
    /// Next offer serial.
    #[serde(default = "one")]
    pub next_offer_serial: u64,
    /// Last processed venues tick index.
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    /// Last midday tick index processed by the autonomous incoming-offer hook.
    #[serde(default)]
    pub last_incoming_offer_tick_index: Option<u64>,
}

const fn one() -> u64 {
    1
}

/// One executed OTC block trade record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtcTradeRecord {
    /// Trade id (`otc_000001`).
    pub id: String,
    /// Acting profile.
    pub profile_id: String,
    /// Desk key (`liquidity` or `whale`).
    pub desk: String,
    /// Desk contact actor.
    pub desk_actor: String,
    /// Profile side (`buy` or `sell`).
    pub side: String,
    /// SKU traded.
    pub sku: String,
    /// Units.
    pub qty: u64,
    /// Negotiated unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Commission bps.
    pub fee_bps: i64,
    /// Commission cents.
    pub fee_cents: i64,
    /// Settlement wallet (`market` or `vault`).
    pub wallet: String,
    /// Global Tape print ids.
    pub tape_ids: Vec<u64>,
    /// Execution game time.
    pub at_ms: i64,
}

/// OTC subsystem state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OtcState {
    /// Bounded recent OTC trades (oldest first).
    #[serde(default)]
    pub trades: Vec<OtcTradeRecord>,
    /// Next trade serial.
    #[serde(default = "one")]
    pub next_trade_serial: u64,
}
