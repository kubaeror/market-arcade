//! House Treasury, Retail Book and Trade Desk Book accounting plus external
//! recapitalization and liquidity hooks (design §7.6).

use crate::mib::MibSignal;

impl crate::world::World {
    /// Returns the recapitalization cadence for the canonical (Standard)
    /// difficulty key, falling back to the first configured interval.
    #[must_use]
    pub fn vault_house_recap_interval_ms(&self) -> i64 {
        let intervals = &self.rules.vault.house.recap_interval_ms;
        intervals
            .get("standard")
            .or_else(|| intervals.values().next())
            .copied()
            .map_or(43_200_000, |value| {
                i64::try_from(value).unwrap_or(43_200_000)
            })
            .max(1)
    }

    /// Records a retail sale in the Retail Book/Treasury stats; cash itself is
    /// moved by settlement transfers into the Treasury reserve.
    pub fn house_record_sale(&mut self, gross_cents: i64, cost_basis_cents: i64, units: u64) {
        let gross = gross_cents.max(0);
        let basis = cost_basis_cents.max(0);
        let retail = &mut self.vault.house.retail;
        retail.revenue_cents = retail.revenue_cents.saturating_add(gross);
        retail.cost_cents = retail.cost_cents.saturating_add(basis);
        retail.pnl_cents = retail.pnl_cents.saturating_add(gross.saturating_sub(basis));
        retail.units_sold = retail.units_sold.saturating_add(units);
        let treasury = &mut self.vault.house.treasury;
        treasury.sales_cents = treasury.sales_cents.saturating_add(gross);
        treasury.realized_pnl_cents = treasury
            .realized_pnl_cents
            .saturating_add(gross.saturating_sub(basis));
    }

    /// Records a buyback paid from the Treasury reserve into the Retail Book.
    pub fn house_record_buyback(&mut self, amount_cents: i64, units: u64) {
        let amount = amount_cents.max(0);
        let treasury = &mut self.vault.house.treasury;
        treasury.buybacks_cents = treasury.buybacks_cents.saturating_add(amount);
        let retail = &mut self.vault.house.retail;
        retail.cost_cents = retail.cost_cents.saturating_add(amount);
        retail.units_bought = retail.units_bought.saturating_add(units);
    }

    /// Adds fee income/sink accounting to the house treasury.
    pub fn house_record_fee(&mut self, fee_cents: i64) {
        let fee = fee_cents.max(0);
        let treasury = &mut self.vault.house.treasury;
        treasury.fees_cents = treasury.fees_cents.saturating_add(fee);
        treasury.realized_pnl_cents = treasury.realized_pnl_cents.saturating_add(fee);
    }

    /// Removes a house-funded maker rebate from net fee/PNL accounting. The
    /// cash leg is moved separately from the Treasury reserve to the maker.
    pub fn house_record_rebate(&mut self, rebate_cents: i64) {
        let rebate = rebate_cents.max(0);
        let treasury = &mut self.vault.house.treasury;
        treasury.fees_cents = treasury.fees_cents.saturating_sub(rebate).max(0);
        treasury.realized_pnl_cents = treasury.realized_pnl_cents.saturating_sub(rebate);
    }

    /// Credits the Trade Desk Book loop back from its working cash (used by
    /// Task 7 settlement hooks); never goes negative.
    pub fn trade_desk_credit(&mut self, amount_cents: i64) {
        let amount = amount_cents.max(0);
        self.vault.house.trade_desk.cash_cents = self
            .vault
            .house
            .trade_desk
            .cash_cents
            .saturating_add(amount);
    }

    /// Debits the Trade Desk Book working cash; returns `false` when short.
    pub fn trade_desk_debit(&mut self, amount_cents: i64) -> bool {
        let amount = amount_cents.max(0);
        let cash = self.vault.house.trade_desk.cash_cents;
        if cash < amount {
            return false;
        }
        self.vault.house.trade_desk.cash_cents = cash - amount;
        true
    }

    /// Liquid Treasury reserve plus escrowed bankroll held by active
    /// prediction markets (funded out of the reserve at creation).
    #[must_use]
    fn house_effective_reserve_cents(&self) -> i64 {
        let escrowed = self
            .predictions
            .markets
            .values()
            .filter(|market| {
                matches!(
                    market.status,
                    crate::predictions::PredictionMarketStatus::Open
                        | crate::predictions::PredictionMarketStatus::Closed
                )
            })
            .map(|market| market.house_bankroll_cents.max(0))
            .fold(0_i64, i64::saturating_add);
        self.vault
            .house
            .treasury
            .reserve_cents
            .saturating_add(escrowed)
    }

    /// External recapitalization: refills the Treasury reserve to the
    /// configured share of the target, or at least to the liquid operating
    /// floor, as an explicit external inflow. Returns the amount injected in
    /// cents.
    pub fn recap_vault_house(&mut self, now_ms: i64) -> i64 {
        let treasury = &self.vault.house.treasury;
        let target = treasury.target_cents.max(0);
        let min_operating = treasury.min_operating_cents.max(0);
        let liquid = treasury.reserve_cents;
        let share_bps = i64::try_from(self.rules.vault.house.recap_target_share_bps)
            .unwrap_or(10_000)
            .clamp(0, 10_000);
        let desired = crate::valuation::mul_div_sat(target, share_bps, 10_000);
        let target_shortfall = desired
            .saturating_sub(self.house_effective_reserve_cents())
            .max(0);
        let floor_shortfall = min_operating.saturating_sub(liquid).max(0);
        let shortfall = target_shortfall.max(floor_shortfall);
        if shortfall <= 0 {
            return 0;
        }
        crate::economy::fund_external_contribution(
            self,
            crate::vault::state::HOUSE_TREASURY_ACTOR,
            domain::Wallet::Vault,
            shortfall,
            crate::economy::ExternalFundingKind::HouseRecap,
            Some("house_recap".to_string()),
            "House Treasury external recapitalization",
            now_ms,
        )
        .ok();
        let treasury = &mut self.vault.house.treasury;
        treasury.external_inflows_cents = treasury.external_inflows_cents.saturating_add(shortfall);
        treasury.last_recap_at_ms = now_ms;
        self.emit_mib(MibSignal::ExternalFlow {
            profile_id: None,
            sku: None,
            amount_cents: shortfall,
            delta_bps: 0,
            source: "house_recap".to_string(),
        });
        self.emit_mib(MibSignal::CapitalFlow {
            profile_id: None,
            wallet: domain::Wallet::Vault,
            amount_cents: shortfall,
            direction: "inflow".to_string(),
            source: "house_recap".to_string(),
        });
        shortfall
    }

    /// Tick hook: repairs a liquid operating-floor breach immediately,
    /// otherwise runs external recapitalization when the configured cadence
    /// elapsed and the reserve is below target.
    pub fn update_vault_house_tick(&mut self, now_ms: i64) -> i64 {
        let treasury = &self.vault.house.treasury;
        let liquid = treasury.reserve_cents;
        let min_operating = treasury.min_operating_cents.max(0);
        if liquid < min_operating {
            return self.recap_vault_house(now_ms);
        }
        let target = treasury.target_cents;
        let interval = self.vault_house_recap_interval_ms();
        let last = treasury.last_recap_at_ms;
        if self.house_effective_reserve_cents() >= target {
            return 0;
        }
        if last != 0 && now_ms.saturating_sub(last) < interval {
            return 0;
        }
        self.recap_vault_house(now_ms)
    }
}
