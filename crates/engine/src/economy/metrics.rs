//! Money-supply snapshot and conservation metrics (Task T11).

use serde::{Deserialize, Serialize};

use domain::enums::Wallet;

use crate::world::World;

/// Cash totals split by wallet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MoneyByWallet {
    /// Total Market Balance cash across profiles, agents and escrow.
    pub market_cents: i64,
    /// Total Vault Balance cash across profiles, agents, escrow and house.
    pub vault_cents: i64,
}

/// Read-only world money-supply snapshot with explicit macro ledger counters.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MoneySupplySnapshot {
    /// Total cash in all wallets and escrow ledgers (excludes external sector).
    pub total_cents: i64,
    /// Split of `total_cents` by wallet.
    pub by_wallet: MoneyByWallet,
    /// Profile wallet + profile escrow cash.
    pub profiles_cents: i64,
    /// Non-profile venue accounts + actor escrow (orders/wanted/lots) +
    /// prediction AMM pool cash.
    pub agents_cents: i64,
    /// Prediction market AMM pool cash held on behalf of open positions plus
    /// escrowed house bankroll reserved at market creation.
    pub prediction_pools_cents: i64,
    /// Derivative instrument escrow (issuer collateral + pool cash, T45).
    #[serde(default)]
    pub instrument_pools_cents: i64,
    /// House Treasury reserve + Retail Book + Trade Desk cash.
    pub house_cents: i64,
    /// Cash held in escrow (profile + actor escrow), informational subset of
    /// the buckets above.
    pub escrow_cents: i64,
    /// Net external inflow into the world.
    pub external_net_inflow_cents: i64,
    /// Gross external issuance into wallets.
    pub external_issuance_cents: i64,
    /// Gross remittances back to the external sector.
    pub external_remittance_cents: i64,
    /// External-sector macro balance mirror (negative for net issuance).
    pub external_sector_balance_cents: i64,
    /// Cumulative house fees booked in the Treasury.
    pub house_fees_cents: i64,
    /// Cumulative autonomous-agent cash capital funded externally.
    pub minted_entrant_capital_cents: i64,
    /// Cumulative inventory basis imported externally for new entrants.
    pub minted_entrant_inventory_basis_cents: i64,
    /// Cumulative player/profile starting capital funded externally.
    pub minted_player_capital_cents: i64,
    /// Cumulative contact/bot/desk/venue seed account funding.
    pub minted_venue_seed_capital_cents: i64,
    /// Cumulative House Treasury/Retail/Trade Desk initial capital funding.
    pub minted_house_capital_cents: i64,
    /// Net outstanding credit/liquidation external issuance currently tracked
    /// in the external-sector ledger (reduced on principal repayment).
    pub credit_net_issuance_cents: i64,
    /// Cumulative external investor capital contributed into agents (T14).
    pub minted_investor_capital_cents: i64,
    /// Cumulative external investor capital returned via buybacks (T14).
    pub investor_buybacks_cents: i64,
    /// Cumulative tracked external sponsorship/ownership/league-prize funding
    /// (T56).
    #[serde(default)]
    pub minted_sponsorship_cents: i64,
    /// `total_cents - external_net_inflow_cents` (zero when conserved).
    pub conservation_residual_cents: i64,
    /// Number of wallets/books counted.
    pub wallet_count: usize,
    /// Number of active autonomous agent firms.
    pub active_agent_count: usize,
}

/// Computes the live world money-supply snapshot.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn money_supply(world: &World) -> MoneySupplySnapshot {
    let mut market_cents = 0i64;
    let mut vault_cents = 0i64;
    let mut profiles_cents = 0i64;
    let mut agents_cents = 0i64;
    let mut house_cents = 0i64;
    let mut escrow_cents = 0i64;
    let mut wallet_count = 0usize;

    for profile in &world.profiles {
        let available = profile
            .balances
            .market_cents
            .saturating_add(profile.balances.vault_cents);
        let escrow = profile
            .escrow
            .market_cents
            .saturating_add(profile.escrow.vault_cents);
        market_cents = market_cents
            .saturating_add(profile.balances.market_cents)
            .saturating_add(profile.escrow.market_cents);
        vault_cents = vault_cents
            .saturating_add(profile.balances.vault_cents)
            .saturating_add(profile.escrow.vault_cents);
        profiles_cents = profiles_cents
            .saturating_add(available)
            .saturating_add(escrow);
        escrow_cents = escrow_cents.saturating_add(escrow);
        wallet_count = wallet_count.saturating_add(1);
    }

    for account in world.venue_accounts.accounts.values() {
        let market = account.market_cents.max(0);
        let vault = account.vault_cents.max(0);
        market_cents = market_cents.saturating_add(market);
        vault_cents = vault_cents.saturating_add(vault);
        agents_cents = agents_cents.saturating_add(market).saturating_add(vault);
        wallet_count = wallet_count.saturating_add(1);
    }
    for (actor_id, cash) in &world.market.actor_cash {
        if !world.venue_accounts.accounts.contains_key(actor_id) && *cash > 0 {
            market_cents = market_cents.saturating_add(*cash);
            agents_cents = agents_cents.saturating_add(*cash);
            wallet_count = wallet_count.saturating_add(1);
        }
    }
    // Non-profile actor escrow: pending Market buy orders (open orders and
    // hidden iceberg reserves), actor wanted ads, and active non-profile lot
    // bids.
    for (owner_id, cash) in world.market.book_index.owners_with_escrow_cash() {
        if world.profile(owner_id).is_none() && cash > 0 {
            market_cents = market_cents.saturating_add(cash);
            agents_cents = agents_cents.saturating_add(cash);
            escrow_cents = escrow_cents.saturating_add(cash);
        }
    }
    for iceberg in world.market.icebergs.values() {
        let cash = iceberg.hidden_escrow.cash_cents;
        if world.profile(&iceberg.owner_id).is_none() && cash > 0 {
            market_cents = market_cents.saturating_add(cash);
            agents_cents = agents_cents.saturating_add(cash);
            escrow_cents = escrow_cents.saturating_add(cash);
        }
    }
    for ad in world.wanted.ads.values() {
        if ad.poster_profile_id.is_none() && ad.escrow_remaining_cents > 0 {
            let cash = ad.escrow_remaining_cents;
            vault_cents = vault_cents.saturating_add(cash);
            agents_cents = agents_cents.saturating_add(cash);
            escrow_cents = escrow_cents.saturating_add(cash);
        }
    }
    for lot in world.lots.lots.values() {
        for bid in &lot.bids {
            if bid.status == crate::lots::LotBidStatus::Active
                && world.profile(&bid.bidder_id).is_none()
                && bid.amount_cents > 0
            {
                let cash = bid.amount_cents;
                vault_cents = vault_cents.saturating_add(cash);
                agents_cents = agents_cents.saturating_add(cash);
                escrow_cents = escrow_cents.saturating_add(cash);
            }
        }
    }

    // Non-profile Quiet Desk escrow cash is debited from the finite venue
    // account while the deal is open; count it as held escrow so money supply
    // remains conserved before release/settlement.
    for deal in world.quiet.deals.values() {
        if world.profile(&deal.profile_id).is_some() {
            continue;
        }
        if let Some(escrow) = &deal.escrow {
            let cash = escrow.locked_cash_cents.max(0);
            if cash > 0 {
                vault_cents = vault_cents.saturating_add(cash);
                agents_cents = agents_cents.saturating_add(cash);
                escrow_cents = escrow_cents.saturating_add(cash);
            }
        }
    }

    // Non-profile RFQ buy-quote cash is debited from the finite actor/venue
    // wallet and held in quote escrow until cancel/expiry/execution.
    for quote in world.rfq.quotes.values() {
        if quote.status == "open"
            && quote.escrow.cash_cents > 0
            && world.profile(&quote.provider_id).is_none()
        {
            let cash = quote.escrow.cash_cents;
            market_cents = market_cents.saturating_add(cash);
            agents_cents = agents_cents.saturating_add(cash);
            escrow_cents = escrow_cents.saturating_add(cash);
        }
    }

    let mut prediction_pools_cents = 0i64;
    for market in world.predictions.markets.values() {
        // Include the market's escrowed house bankroll (debited from Treasury
        // at creation) alongside open-position pool cash.
        let pool = market
            .pool_cash_cents
            .max(0)
            .saturating_add(market.house_bankroll_cents.max(0));
        if pool > 0 {
            prediction_pools_cents = prediction_pools_cents.saturating_add(pool);
            vault_cents = vault_cents.saturating_add(pool);
            agents_cents = agents_cents.saturating_add(pool);
            escrow_cents = escrow_cents.saturating_add(pool);
        }
    }

    let mut instrument_pools_cents = 0i64;
    for instrument in world.instruments.instruments.values() {
        let escrow = instrument
            .pool_cash_cents
            .max(0)
            .saturating_add(instrument.collateral_cents.max(0));
        if escrow > 0 {
            instrument_pools_cents = instrument_pools_cents.saturating_add(escrow);
            vault_cents = vault_cents.saturating_add(escrow);
            agents_cents = agents_cents.saturating_add(escrow);
            escrow_cents = escrow_cents.saturating_add(escrow);
        }
    }

    let treasury = world.vault.house.treasury.reserve_cents.max(0);
    let retail = world.vault.house.retail.cash_cents.max(0);
    let trade_desk = world.vault.house.trade_desk.cash_cents.max(0);
    let house_total = treasury.saturating_add(retail).saturating_add(trade_desk);
    vault_cents = vault_cents.saturating_add(house_total);
    house_cents = house_cents.saturating_add(house_total);
    if house_total > 0 {
        wallet_count = wallet_count.saturating_add(3);
    }

    let total_cents = market_cents.saturating_add(vault_cents);
    let economy = &world.economy;
    let external_net_inflow_cents = economy.external_net_inflow_cents;
    let conservation_residual_cents = total_cents.saturating_sub(external_net_inflow_cents);

    MoneySupplySnapshot {
        total_cents,
        by_wallet: MoneyByWallet {
            market_cents,
            vault_cents,
        },
        profiles_cents,
        agents_cents,
        prediction_pools_cents,
        instrument_pools_cents,
        house_cents,
        escrow_cents,
        external_net_inflow_cents,
        external_issuance_cents: economy.external_issuance_cents,
        external_remittance_cents: economy.external_remittance_cents,
        external_sector_balance_cents: economy.external_sector_balance_cents,
        house_fees_cents: world.vault.house.treasury.fees_cents,
        minted_entrant_capital_cents: economy.minted_entrant_capital_cents,
        minted_entrant_inventory_basis_cents: economy.minted_entrant_inventory_basis_cents,
        minted_player_capital_cents: economy.minted_player_capital_cents,
        minted_venue_seed_capital_cents: economy.minted_venue_seed_capital_cents,
        minted_house_capital_cents: economy.minted_house_capital_cents,
        credit_net_issuance_cents: economy.credit_net_issuance_cents,
        minted_investor_capital_cents: economy.minted_investor_capital_cents,
        investor_buybacks_cents: economy.investor_buybacks_cents,
        minted_sponsorship_cents: economy.minted_sponsorship_cents,
        conservation_residual_cents,
        wallet_count,
        active_agent_count: world.bots.active_count(),
    }
}

impl World {
    /// Live world money-supply snapshot.
    #[must_use]
    pub fn money_supply_snapshot(&self) -> MoneySupplySnapshot {
        money_supply(self)
    }

    /// Wallet balance lookup helper by wallet.
    #[must_use]
    pub fn total_wallet_balance(&self, wallet: Wallet) -> i64 {
        let snapshot = money_supply(self);
        match wallet {
            Wallet::Market => snapshot.by_wallet.market_cents,
            Wallet::Vault => snapshot.by_wallet.vault_cents,
        }
    }
}
