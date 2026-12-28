//! Explicit external-sector and treasury funding (Task T11).
//!
//! Every unit of money entering the simulated world is recorded against the
//! external sector macro account. There is no implicit faucet: unknown actors
//! must be explicitly opened (zero balance) and funded through a tracked
//! external contribution. Remittances back to the external sector (for
//! example in-kind inventory purchased for seeded entrants) are tracked as
//! well, so `money_supply.total_cents == external_net_inflow_cents` for fresh
//! and conservatively mutated worlds.

use serde::{Deserialize, Serialize};

use domain::enums::Wallet;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::vault::state::HOUSE_TREASURY_ACTOR;
use crate::venues::{ActorVenueAccount, CONTACT_PREFIX};
use crate::world::World;

/// Public identifier of the external-sector macro account. Never a wallet
/// within the money supply; it mirrors external issuance with a negative
/// balance.
pub const EXTERNAL_SECTOR_ACTOR: &str = "external_sector";

/// Purpose of a tracked external contribution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalFundingKind {
    /// Starting player/profile balance.
    PlayerCapital,
    /// Explicit player/agent external top-up.
    ExternalTopUp,
    /// Initial autonomous agent capital.
    EntrantCapital,
    /// Contact/bot/desk/quiet/venue seed account funding.
    VenueSeed,
    /// House Treasury/Retail/Trade Desk initial capital.
    HouseSeed,
    /// External recapitalization of the House Treasury.
    HouseRecap,
    /// External investor capital contribution into an agent (Task T14).
    InvestorContribution,
    /// External sponsor/ownership/league-prize contract funding (Task T56).
    Sponsorship,
    /// Any other tracked external contribution.
    Other,
}

/// Persisted macro ledger for the world economy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomyState {
    /// Explicit identifier of the external macro account.
    #[serde(default = "default_external_sector_actor")]
    pub external_sector_actor_id: String,
    /// Mirror of external funding held outside the world (negative when the
    /// external sector has supplied net money).
    #[serde(default)]
    pub external_sector_balance_cents: i64,
    /// Gross cumulative external contributions into wallets.
    #[serde(default)]
    pub external_issuance_cents: i64,
    /// Gross cumulative remittances back to the external sector (in-kind
    /// inventory basis paid out of wallet money).
    #[serde(default)]
    pub external_remittance_cents: i64,
    /// Net external inflow currently represented in world wallets.
    #[serde(default)]
    pub external_net_inflow_cents: i64,
    /// Cumulative player/profile starting capital funded externally.
    #[serde(default)]
    pub minted_player_capital_cents: i64,
    /// Cumulative autonomous-agent cash capital funded externally.
    #[serde(default)]
    pub minted_entrant_capital_cents: i64,
    /// Inventory basis imported from the external sector for new entrants.
    #[serde(default)]
    pub minted_entrant_inventory_basis_cents: i64,
    /// Cumulative contact/bot/desk/venue seed account funding.
    #[serde(default)]
    pub minted_venue_seed_capital_cents: i64,
    /// Cumulative House Treasury/Retail/Trade Desk initial capital funding.
    #[serde(default)]
    pub minted_house_capital_cents: i64,
    /// Net outstanding credit/liquidation external issuance tracked against
    /// investor capital (increased on disbursement/proceeds, reduced on
    /// principal repayment).
    #[serde(default)]
    pub credit_net_issuance_cents: i64,
    /// Cumulative external investor capital contributed into agents (T14).
    #[serde(default)]
    pub minted_investor_capital_cents: i64,
    /// Cumulative external investor capital buybacks returned out (T14).
    #[serde(default)]
    pub investor_buybacks_cents: i64,
    /// Cumulative tracked external sponsorship/ownership/league-prize funding
    /// (T56).
    #[serde(default)]
    pub minted_sponsorship_cents: i64,
    /// Agent business costs, dividends, ownership and investor ledger (T14).
    #[serde(
        default,
        skip_serializing_if = "super::business::BusinessState::is_empty"
    )]
    pub business: super::business::BusinessState,
}

fn default_external_sector_actor() -> String {
    EXTERNAL_SECTOR_ACTOR.to_string()
}

impl Default for EconomyState {
    fn default() -> Self {
        Self {
            external_sector_actor_id: EXTERNAL_SECTOR_ACTOR.to_string(),
            external_sector_balance_cents: 0,
            external_issuance_cents: 0,
            external_remittance_cents: 0,
            external_net_inflow_cents: 0,
            minted_player_capital_cents: 0,
            minted_entrant_capital_cents: 0,
            minted_entrant_inventory_basis_cents: 0,
            minted_venue_seed_capital_cents: 0,
            minted_house_capital_cents: 0,
            credit_net_issuance_cents: 0,
            minted_investor_capital_cents: 0,
            investor_buybacks_cents: 0,
            minted_sponsorship_cents: 0,
            business: super::business::BusinessState::default(),
        }
    }
}

impl EconomyState {
    /// Whether the macro ledger is at its default (uninitialized/legacy) state.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.external_sector_balance_cents == 0
            && self.external_issuance_cents == 0
            && self.external_remittance_cents == 0
            && self.external_net_inflow_cents == 0
            && self.minted_player_capital_cents == 0
            && self.minted_entrant_capital_cents == 0
            && self.minted_entrant_inventory_basis_cents == 0
            && self.minted_venue_seed_capital_cents == 0
            && self.minted_house_capital_cents == 0
            && self.credit_net_issuance_cents == 0
            && self.minted_investor_capital_cents == 0
            && self.investor_buybacks_cents == 0
            && self.minted_sponsorship_cents == 0
            && self.business.is_empty()
            && (self.external_sector_actor_id.is_empty()
                || self.external_sector_actor_id == EXTERNAL_SECTOR_ACTOR)
    }

    /// Human-readable macro account balances (external sector + house
    /// treasury reserve) for operator diagnostics.
    #[must_use]
    pub fn macro_accounts(
        &self,
        house_treasury_reserve_cents: i64,
    ) -> std::collections::BTreeMap<String, i64> {
        let mut map = std::collections::BTreeMap::new();
        map.insert(
            EXTERNAL_SECTOR_ACTOR.to_string(),
            self.external_sector_balance_cents,
        );
        map.insert(
            HOUSE_TREASURY_ACTOR.to_string(),
            house_treasury_reserve_cents,
        );
        map
    }
}

fn apply_funding_kind(economy: &mut EconomyState, kind: ExternalFundingKind, amount: i64) {
    match kind {
        ExternalFundingKind::PlayerCapital => {
            economy.minted_player_capital_cents =
                economy.minted_player_capital_cents.saturating_add(amount);
        }
        ExternalFundingKind::ExternalTopUp | ExternalFundingKind::Other => {}
        ExternalFundingKind::EntrantCapital => {
            economy.minted_entrant_capital_cents =
                economy.minted_entrant_capital_cents.saturating_add(amount);
        }
        ExternalFundingKind::VenueSeed => {
            economy.minted_venue_seed_capital_cents = economy
                .minted_venue_seed_capital_cents
                .saturating_add(amount);
        }
        ExternalFundingKind::HouseSeed | ExternalFundingKind::HouseRecap => {
            economy.minted_house_capital_cents =
                economy.minted_house_capital_cents.saturating_add(amount);
        }
        ExternalFundingKind::InvestorContribution => {
            economy.minted_investor_capital_cents =
                economy.minted_investor_capital_cents.saturating_add(amount);
        }
        ExternalFundingKind::Sponsorship => {
            economy.minted_sponsorship_cents =
                economy.minted_sponsorship_cents.saturating_add(amount);
        }
    }
}

/// Credits an existing account (profile, house account or explicitly opened
/// non-profile venue account) from the external sector and records the macro
/// ledger entry. Never creates missing accounts.
///
/// # Errors
///
/// Returns [`WorldError::InvalidAmount`] for negative amounts and
/// [`WorldError::ProfileNotFound`] when the recipient does not exist.
#[allow(clippy::too_many_arguments)]
pub fn fund_external_contribution(
    world: &mut World,
    actor_id: &str,
    wallet: Wallet,
    amount_cents: i64,
    kind: ExternalFundingKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    fund_external_contribution_with_ledger(
        world,
        actor_id,
        wallet,
        amount_cents,
        kind,
        LedgerKind::ExternalFlow,
        reference,
        note,
        now_ms,
    )
    .map(|_| ())
}

/// Same as [`fund_external_contribution`] with an explicit ledger kind and
/// reference, returning the created profile ledger entry id when applicable.
///
/// # Errors
///
/// Returns [`WorldError::InvalidAmount`] for negative amounts and
/// [`WorldError::ProfileNotFound`] when the recipient does not exist.
#[allow(clippy::too_many_arguments)]
pub fn fund_external_contribution_with_ledger(
    world: &mut World,
    actor_id: &str,
    wallet: Wallet,
    amount_cents: i64,
    kind: ExternalFundingKind,
    ledger_kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<Option<u64>, WorldError> {
    if amount_cents < 0 {
        return Err(WorldError::InvalidAmount(
            "external contribution must not be negative".to_string(),
        ));
    }
    if !world.venue_account_exists(actor_id, wallet) {
        return Err(WorldError::ProfileNotFound);
    }
    if amount_cents == 0 {
        return Ok(None);
    }
    // Update agent/profile external inflow tracking before the wallet credit
    // so immediate accounting/ledger views see the new endowment.
    if let Some(bot) = world
        .bots
        .bots
        .values_mut()
        .find(|bot| bot.actor_id == actor_id)
    {
        bot.external_inflow_cents = bot.external_inflow_cents.saturating_add(amount_cents);
    }
    if let Some(profile) = world.profile_mut(actor_id) {
        profile.external_inflow_cents = profile.external_inflow_cents.saturating_add(amount_cents);
    }
    {
        let economy = &mut world.economy;
        economy.external_sector_balance_cents = economy
            .external_sector_balance_cents
            .saturating_sub(amount_cents);
        economy.external_issuance_cents =
            economy.external_issuance_cents.saturating_add(amount_cents);
        economy.external_net_inflow_cents = economy
            .external_net_inflow_cents
            .saturating_add(amount_cents);
        apply_funding_kind(economy, kind, amount_cents);
    }
    let is_profile = world.profile(actor_id).is_some();
    world.credit_venue_wallet(
        actor_id,
        wallet,
        amount_cents,
        ledger_kind,
        reference,
        note,
        now_ms,
    );
    if is_profile {
        world.set_latest_ledger_counterparty(actor_id, "External sector");
    }
    let ledger_id = if is_profile {
        Some(world.next_ledger_id.saturating_sub(1))
    } else {
        None
    };
    Ok(ledger_id)
}

/// Credits an existing wallet from tracked external investor/credit issuance
/// (loan principal disbursement or House Liquidation Desk proceeds) without
/// changing the actor's `external_inflow_cents` (credit is not trading
/// external inflow). Must be reduced by
/// [`repay_external_credit_principal`] when principal is repaid.
///
/// # Errors
///
/// Returns [`WorldError::InvalidAmount`] for negative amounts and
/// [`WorldError::ProfileNotFound`] when the recipient does not exist.
#[allow(clippy::too_many_arguments)]
pub fn fund_external_credit_issuance(
    world: &mut World,
    actor_id: &str,
    wallet: Wallet,
    amount_cents: i64,
    ledger_kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    if amount_cents < 0 {
        return Err(WorldError::InvalidAmount(
            "credit issuance must not be negative".to_string(),
        ));
    }
    if !world.venue_account_exists(actor_id, wallet) {
        return Err(WorldError::ProfileNotFound);
    }
    if amount_cents == 0 {
        return Ok(());
    }
    {
        let economy = &mut world.economy;
        economy.external_sector_balance_cents = economy
            .external_sector_balance_cents
            .saturating_sub(amount_cents);
        economy.external_issuance_cents =
            economy.external_issuance_cents.saturating_add(amount_cents);
        economy.external_net_inflow_cents = economy
            .external_net_inflow_cents
            .saturating_add(amount_cents);
        economy.credit_net_issuance_cents = economy
            .credit_net_issuance_cents
            .saturating_add(amount_cents);
    }
    world.credit_venue_wallet(
        actor_id,
        wallet,
        amount_cents,
        ledger_kind,
        reference,
        note,
        now_ms,
    );
    Ok(())
}

/// Returns repaid credit principal to external investors, reducing tracked
/// net external inflow/credit issuance without crediting any wallet.
pub fn repay_external_credit_principal(world: &mut World, amount_cents: i64) {
    if amount_cents <= 0 {
        return;
    }
    let economy = &mut world.economy;
    economy.external_sector_balance_cents = economy
        .external_sector_balance_cents
        .saturating_add(amount_cents);
    economy.external_remittance_cents = economy
        .external_remittance_cents
        .saturating_add(amount_cents);
    economy.external_net_inflow_cents = economy
        .external_net_inflow_cents
        .saturating_sub(amount_cents);
    economy.credit_net_issuance_cents = economy
        .credit_net_issuance_cents
        .saturating_sub(amount_cents);
}

/// Debits an existing wallet back to the external sector (tracked remittance,
/// e.g. buying in-kind inventory from outside the economy). `external_issuance`
/// stays gross; net inflow decreases by the remittance.
///
/// # Errors
///
/// Returns [`WorldError::ProfileNotFound`] for missing accounts and
/// [`WorldError::InsufficientFunds`] when the balance is short.
pub fn remit_to_external(
    world: &mut World,
    actor_id: &str,
    wallet: Wallet,
    amount_cents: i64,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    remit_to_external_with_ledger(
        world,
        actor_id,
        wallet,
        amount_cents,
        LedgerKind::ExternalFlow,
        Some("external_remittance".to_string()),
        note,
        now_ms,
    )
}

/// Same as [`remit_to_external`] with an explicit ledger kind/reference and
/// public counterparty annotation for player-visible local ledgers.
///
/// # Errors
///
/// Returns [`WorldError::InvalidAmount`] for negative amounts,
/// [`WorldError::ProfileNotFound`] for missing accounts and
/// [`WorldError::InsufficientFunds`] when the balance is short.
#[allow(clippy::too_many_arguments)]
pub fn remit_to_external_with_ledger(
    world: &mut World,
    actor_id: &str,
    wallet: Wallet,
    amount_cents: i64,
    kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    if amount_cents < 0 {
        return Err(WorldError::InvalidAmount(
            "external remittance must not be negative".to_string(),
        ));
    }
    if amount_cents == 0 {
        return Ok(());
    }
    if !world.venue_account_exists(actor_id, wallet) {
        return Err(WorldError::ProfileNotFound);
    }
    if world.venue_balance(actor_id, wallet) < amount_cents {
        return Err(WorldError::InsufficientFunds {
            required_cents: amount_cents,
            available_cents: world.venue_balance(actor_id, wallet),
        });
    }
    let is_profile = world.profile(actor_id).is_some();
    world.debit_venue_wallet(
        actor_id,
        wallet,
        amount_cents,
        kind,
        reference,
        note,
        now_ms,
    )?;
    if is_profile {
        world.set_latest_ledger_counterparty(actor_id, "External sector");
    }
    let economy = &mut world.economy;
    economy.external_sector_balance_cents = economy
        .external_sector_balance_cents
        .saturating_add(amount_cents);
    economy.external_remittance_cents = economy
        .external_remittance_cents
        .saturating_add(amount_cents);
    economy.external_net_inflow_cents = economy
        .external_net_inflow_cents
        .saturating_sub(amount_cents);
    Ok(())
}

/// Credits an already-debited fee into the House Treasury reserve and books
/// the house fee accounting. Used by paths that debit the payer directly
/// (games, predictions, credit interest, OTC, certification).
///
/// # Errors
///
/// Returns [`WorldError::ProfileNotFound`] only if the house treasury account
/// is unexpectedly unavailable.
pub fn house_collect_fee(
    world: &mut World,
    amount_cents: i64,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    if amount_cents <= 0 {
        return Ok(());
    }
    if !world.venue_account_exists(HOUSE_TREASURY_ACTOR, Wallet::Vault) {
        return Err(WorldError::ProfileNotFound);
    }
    world.credit_venue_wallet(
        HOUSE_TREASURY_ACTOR,
        Wallet::Vault,
        amount_cents,
        LedgerKind::Fee,
        reference,
        note,
        now_ms,
    );
    world.house_record_fee(amount_cents);
    Ok(())
}

/// Opens (zero-balance, never funds) or returns an existing explicit
/// non-profile venue account and syncs the Market cash mirror.
///
/// # Errors
///
/// Returns [`WorldError::InvalidAmount`] when `actor_id` is a profile or house
/// book account rather than a non-profile venue actor.
pub fn open_venue_account(
    world: &mut World,
    actor_id: &str,
) -> Result<ActorVenueAccount, WorldError> {
    if actor_id.trim().is_empty() {
        return Err(WorldError::InvalidAmount(
            "actor id must not be empty".to_string(),
        ));
    }
    if world.profile(actor_id).is_some()
        || matches!(
            actor_id,
            crate::vault::state::HOUSE_RETAIL_ACTOR
                | crate::vault::state::HOUSE_TRADE_DESK_ACTOR
                | HOUSE_TREASURY_ACTOR
        )
    {
        return Err(WorldError::InvalidAmount(
            "cannot open a non-profile venue account for a profile or house actor".to_string(),
        ));
    }
    if let Some(account) = world.venue_accounts.accounts.get(actor_id) {
        let account = *account;
        world
            .market
            .actor_cash
            .insert(actor_id.to_string(), account.market_cents);
        return Ok(account);
    }
    let account = ActorVenueAccount::default();
    world
        .venue_accounts
        .accounts
        .insert(actor_id.to_string(), account);
    world.market.actor_cash.insert(actor_id.to_string(), 0);
    Ok(account)
}

/// Explicitly opens and externally funds a deterministic seed venue account
/// using the same historical seed amounts that were previously granted
/// silently by `ensure_venue_account`:
/// - `quiet_*`: 0 Market / 750,000 Vault
/// - `contact_*`: 5,000,000 Market / 3,000,000 Vault
/// - `bot_*`: 1,000,000 Market / 1,000,000 Vault
/// - anything else: 500,000 Market / 500,000 Vault
///
/// Existing accounts are returned unchanged (idempotent).
///
/// # Errors
///
/// Returns account/funding errors when the actor is invalid or missing.
pub fn ensure_funded_venue_seed_account(
    world: &mut World,
    actor_id: &str,
    now_ms: i64,
) -> Result<ActorVenueAccount, WorldError> {
    if let Some(account) = world.venue_accounts.accounts.get(actor_id) {
        return Ok(*account);
    }
    let (market_cents, vault_cents) = if actor_id.starts_with("quiet_") {
        (0, 750_000)
    } else if actor_id.starts_with(CONTACT_PREFIX) {
        (5_000_000, 3_000_000)
    } else if actor_id.starts_with(crate::venues::BOT_PREFIX) {
        (1_000_000, 1_000_000)
    } else {
        (500_000, 500_000)
    };
    open_venue_account(world, actor_id)?;
    if market_cents > 0 {
        fund_external_contribution(
            world,
            actor_id,
            Wallet::Market,
            market_cents,
            ExternalFundingKind::VenueSeed,
            Some(format!("venue_seed:{actor_id}:market")),
            "Venue seed Market Balance",
            now_ms,
        )?;
    }
    if vault_cents > 0 {
        fund_external_contribution(
            world,
            actor_id,
            Wallet::Vault,
            vault_cents,
            ExternalFundingKind::VenueSeed,
            Some(format!("venue_seed:{actor_id}:vault")),
            "Venue seed Vault Balance",
            now_ms,
        )?;
    }
    Ok(world
        .venue_accounts
        .accounts
        .get(actor_id)
        .copied()
        .unwrap_or_default())
}
