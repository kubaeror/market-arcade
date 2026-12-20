//! Cash escrow, seller fee tiers, actor cash and purchase-lock helpers.

use domain::enums::Wallet;
use domain::money::Bps;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::valuation;

impl crate::world::World {
    /// Effective trade-lock multiplier in bps (macro hook; default 1.0).
    #[must_use]
    pub fn trade_lock_multiplier_bps(&self) -> i64 {
        i64::try_from(
            self.active_trade_lock_multiplier_bps
                .unwrap_or(self.rules.trade_lock_multiplier_default_bps),
        )
        .unwrap_or(10_000)
        .max(0)
    }

    /// Effective purchase lock duration in game milliseconds.
    #[must_use]
    pub fn purchase_lock_ms(&self) -> i64 {
        let base = i64::try_from(self.rules.purchase_lock_ms).unwrap_or(1_800_000);
        valuation::mul_div_sat(base, self.trade_lock_multiplier_bps(), 10_000)
    }

    /// Unlock timestamp for items bought at the current world time.
    #[must_use]
    pub fn purchase_unlock_at_ms(&self) -> i64 {
        self.world_time_ms.saturating_add(self.purchase_lock_ms())
    }

    /// Seller fee rate for `owner_id` at a given gross fill value.
    #[must_use]
    pub fn seller_fee_bps(&self, owner_id: &str, gross_cents: i64) -> Bps {
        let difficulty = self
            .profile(owner_id)
            .map_or("standard", |profile| profile.difficulty.as_str());
        let tiers = self
            .rules
            .seller_fee_tiers
            .get(difficulty)
            .or_else(|| self.rules.seller_fee_tiers.get("standard"));
        let Some(tiers) = tiers else {
            return Bps::from_bps(300);
        };
        let cut = self.market_fee_cut_bps().max(0);
        for tier in tiers {
            if tier
                .below_gross_cents
                .is_none_or(|bound| gross_cents < bound)
            {
                let base = i64::try_from(tier.rate_bps).unwrap_or(10_000);
                return Bps::from_bps(base.saturating_sub(cut).max(0));
            }
        }
        Bps::ZERO
    }

    /// Seller fee in integer cents (half-up) for a gross fill value.
    #[must_use]
    pub fn seller_fee_cents(&self, owner_id: &str, gross_cents: i64) -> i64 {
        self.seller_fee_bps(owner_id, gross_cents)
            .apply_i64(gross_cents)
            .unwrap_or(0)
            .max(0)
    }

    /// Available cash (Market Balance for profiles, actor cash for bots).
    #[must_use]
    pub fn owner_available_cash(&self, owner_id: &str) -> i64 {
        match self.profile(owner_id) {
            Some(profile) => profile.balances.market_cents,
            None => self.actor_cash(owner_id),
        }
    }

    /// Locks `amount_cents` from available cash into order escrow.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InsufficientFunds`] when the owner lacks cash.
    pub fn lock_cash_escrow(
        &mut self,
        owner_id: &str,
        amount_cents: i64,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        if amount_cents <= 0 {
            return Ok(());
        }
        let available = self.owner_available_cash(owner_id);
        if available < amount_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount_cents,
                available_cents: available,
            });
        }
        if self.profile(owner_id).is_some() {
            let balance_after = {
                let profile = self
                    .profile_mut(owner_id)
                    .ok_or(WorldError::ProfileNotFound)?;
                profile.balances.market_cents =
                    profile.balances.market_cents.saturating_sub(amount_cents);
                profile.escrow.market_cents =
                    profile.escrow.market_cents.saturating_add(amount_cents);
                profile.balances.market_cents
            };
            self.push_ledger(
                owner_id,
                Wallet::Market,
                -amount_cents,
                balance_after,
                LedgerKind::MarketSettlement,
                reference,
                note,
                now_ms,
            );
        } else {
            self.adjust_actor_cash(owner_id, -amount_cents);
        }
        Ok(())
    }

    /// Releases `amount_cents` from order escrow back to available cash.
    pub fn release_cash_escrow(
        &mut self,
        owner_id: &str,
        amount_cents: i64,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) {
        if amount_cents <= 0 {
            return;
        }
        if self.profile(owner_id).is_some() {
            let Some(profile) = self.profile_mut(owner_id) else {
                return;
            };
            profile.escrow.market_cents = profile
                .escrow
                .market_cents
                .saturating_sub(amount_cents)
                .max(0);
            profile.balances.market_cents =
                profile.balances.market_cents.saturating_add(amount_cents);
            let balance_after = profile.balances.market_cents;
            self.push_ledger(
                owner_id,
                Wallet::Market,
                amount_cents,
                balance_after,
                LedgerKind::MarketSettlement,
                reference,
                note,
                now_ms,
            );
        } else {
            self.adjust_actor_cash(owner_id, amount_cents);
        }
    }

    pub(crate) fn debit_taker_cash(
        &mut self,
        buyer_id: &str,
        amount_cents: i64,
        reference: Option<String>,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        let available = self.owner_available_cash(buyer_id);
        if available < amount_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount_cents,
                available_cents: available,
            });
        }
        if self.profile(buyer_id).is_some() {
            let balance_after = {
                let profile = self
                    .profile_mut(buyer_id)
                    .ok_or(WorldError::ProfileNotFound)?;
                profile.balances.market_cents =
                    profile.balances.market_cents.saturating_sub(amount_cents);
                profile.balances.market_cents
            };
            self.push_ledger(
                buyer_id,
                Wallet::Market,
                -amount_cents,
                balance_after,
                LedgerKind::MarketSettlement,
                reference,
                "Market buy fill",
                now_ms,
            );
        } else {
            self.adjust_actor_cash(buyer_id, -amount_cents);
        }
        Ok(())
    }

    pub(crate) fn consume_maker_buy_escrow(&mut self, buyer_id: &str, amount_cents: i64) {
        if let Some(profile) = self.profile_mut(buyer_id) {
            profile.escrow.market_cents = profile
                .escrow
                .market_cents
                .saturating_sub(amount_cents)
                .max(0);
        }
    }

    pub(crate) fn credit_seller(
        &mut self,
        seller_id: &str,
        gross_cents: i64,
        fee_cents: i64,
        reference: Option<String>,
        now_ms: i64,
    ) {
        let net = gross_cents.saturating_sub(fee_cents);
        if self.profile(seller_id).is_some() {
            let Some(after_gross) = self.profile_mut(seller_id).map(|profile| {
                profile.balances.market_cents =
                    profile.balances.market_cents.saturating_add(gross_cents);
                profile.balances.market_cents
            }) else {
                return;
            };
            self.push_ledger(
                seller_id,
                Wallet::Market,
                gross_cents,
                after_gross,
                LedgerKind::MarketSettlement,
                reference.clone(),
                "Market sell fill",
                now_ms,
            );
            if fee_cents > 0 {
                let Some(after_fee) = self.profile_mut(seller_id).map(|profile| {
                    profile.balances.market_cents =
                        profile.balances.market_cents.saturating_sub(fee_cents);
                    profile.balances.market_cents
                }) else {
                    return;
                };
                self.push_ledger(
                    seller_id,
                    Wallet::Market,
                    -fee_cents,
                    after_fee,
                    LedgerKind::Fee,
                    reference,
                    "Market seller fee",
                    now_ms,
                );
            }
        } else {
            self.adjust_actor_cash(seller_id, net);
        }
    }
}

/// Helper for tests: fee on a gross amount at `rate_bps` with half-up rounding.
#[must_use]
pub fn fee_for(gross_cents: i64, rate_bps: i64) -> i64 {
    domain::money::mul_div_half_up(gross_cents, rate_bps, 10_000)
        .unwrap_or(0)
        .max(0)
}
