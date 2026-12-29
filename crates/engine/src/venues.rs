//! Shared secondary-venue infrastructure: finite actor accounts, Vault
//! escrow helpers, FVM value helpers and proportional allocation.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use domain::enums::{ContactId, LockKind, LockScope, Wallet};

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::vault::state::HOUSE_TRADE_DESK_ACTOR;
use crate::vault::{instance_cashout_value_cents, stack_unit_value_cents};

/// Partner id of the VAULT730 Trade Desk.
pub const TRADE_DESK_PARTNER_ID: &str = "trade_desk";
/// Partner id prefix for contact partners.
pub const CONTACT_PREFIX: &str = "contact_";
/// Partner id prefix for bot partners.
pub const BOT_PREFIX: &str = "bot_";
/// Generic legacy venue seed actors. They remain standalone venue
/// participants and are never aliases/accounts of named simulation firms.
pub const LEGACY_VENUE_BOT_ACTORS: [&str; 4] =
    ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"];
/// Partner id prefix for other local profiles.
pub const PROFILE_PREFIX: &str = "profile_";

/// Whether `actor_id` is one of the generic legacy venue seed bots.
#[must_use]
pub fn is_legacy_venue_seed_actor(actor_id: &str) -> bool {
    LEGACY_VENUE_BOT_ACTORS.contains(&actor_id)
}

/// Public display label for one generic legacy venue seed bot actor.
#[must_use]
pub fn legacy_venue_bot_label(actor_id: &str) -> Option<&'static str> {
    match actor_id {
        "bot_collector" => Some("Collector Fund Bot"),
        "bot_flipper" => Some("Flipper Bot"),
        "bot_whale" => Some("Whale Bot"),
        "bot_sniper" => Some("Sniper Bot"),
        _ => None,
    }
}

/// Deterministic actor id for a contact (inventory owner, partner, desk).
#[must_use]
pub fn contact_actor(id: ContactId) -> String {
    format!("{CONTACT_PREFIX}{}", id.as_str())
}

/// Deterministic actor id for a bot partner.
#[must_use]
pub fn bot_actor(name: &str) -> String {
    format!("{BOT_PREFIX}{name}")
}

/// Stable actor id of the Exchange Trade Desk.
#[must_use]
pub const fn trade_desk_actor() -> &'static str {
    HOUSE_TRADE_DESK_ACTOR
}

/// Transient prefix cursors for venue expiry/alert scanners. Venue ids are
/// serial-ordered, so after the terminal prefix these cursors keep per-tick
/// expiry work proportional to the live window instead of total history.
#[derive(Clone, Default)]
pub(crate) struct VenueExpiryCursors {
    pub(crate) exchange_offers: Option<String>,
    pub(crate) wanted_ads: Option<String>,
    pub(crate) quiet_deals: Option<String>,
    pub(crate) lots_live: Option<String>,
}

impl fmt::Debug for VenueExpiryCursors {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("VenueExpiryCursors")
    }
}

impl PartialEq for VenueExpiryCursors {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for VenueExpiryCursors {}

/// Non-profile finite Vault/Market account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActorVenueAccount {
    /// Market Balance in cents.
    #[serde(default)]
    pub market_cents: i64,
    /// Vault Balance in cents.
    #[serde(default)]
    pub vault_cents: i64,
}

/// Finite non-profile actor accounts (contacts, bot partners, quiet
/// counterparties, desks). Profiles keep their balances in [`crate::profile`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VenueAccountsState {
    /// Actor accounts keyed by actor id.
    #[serde(default)]
    pub accounts: BTreeMap<String, ActorVenueAccount>,
    /// Whether deterministic partner/desk inventory and accounts were seeded.
    #[serde(default)]
    pub secondary_seeded: bool,
    /// Whether the deterministic Trade Desk assortment/backfill ran.
    #[serde(default)]
    pub trade_desk_assortment_seeded: bool,
    /// Whether the deterministic bot/contact partner assortment backfill ran.
    #[serde(default)]
    pub partner_bots_assortment_seeded: bool,
}

/// One line of stackable items drawn from a wallet inventory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackLine {
    /// Stackable SKU id.
    pub sku: String,
    /// Units requested.
    pub qty: u64,
}

/// One detached stack lot with its SKU and cost basis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasisStackLot {
    /// SKU id.
    pub sku: String,
    /// Units.
    pub qty: u64,
    /// Total cost basis in cents.
    pub cost_basis_cents: i64,
    /// Preserved provenance origin source.
    #[serde(default)]
    pub origin_source: String,
    /// Promo-purchase marker preserved on quiet escrow returns.
    #[serde(default)]
    pub promo_purchase: bool,
    /// Trade-lock expiry preserved on Quiet escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock_at_ms: Option<i64>,
    /// Trade-lock kind preserved on Quiet escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_kind: Option<LockKind>,
    /// Trade-lock platform scope preserved on Quiet escrow returns (`Both`
    /// legacy default omitted on serialize to preserve snapshot bytes).
    #[serde(default, skip_serializing_if = "LockScope::is_both")]
    pub lock_scope: LockScope,
    /// Current acquisition source label preserved on Quiet escrow returns.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Locker assignment preserved on Quiet escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locker_id: Option<String>,
    /// Credit collateral marker preserved on Quiet escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collateral_id: Option<String>,
    /// Original acquisition timestamp preserved on Quiet escrow returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquired_at_ms: Option<i64>,
}

pub use crate::venues_alloc::allocate_proportional;

impl crate::world::World {
    /// Trust level of `contact` for `profile_id` (0 when unknown/locked).
    #[must_use]
    pub fn contact_level(&self, profile_id: &str, contact: ContactId) -> (u8, bool) {
        self.profile(profile_id)
            .and_then(|profile| profile.contacts.get(&contact).copied())
            .map_or((0, false), |state| (state.level, state.unlocked))
    }

    /// Whether `contact` is unlocked for `profile_id`.
    #[must_use]
    pub fn contact_unlocked(&self, profile_id: &str, contact: ContactId) -> bool {
        self.contact_level(profile_id, contact).1
    }

    /// Current trust level of `contact` for `profile_id` (0 when locked/unknown).
    #[must_use]
    pub fn trust_level(&self, profile_id: &str, contact: ContactId) -> u8 {
        self.contact_level(profile_id, contact).0
    }

    /// Effective unlocked trust level (`Some(level)` only when unlocked).
    #[must_use]
    pub fn unlocked_trust_level(&self, profile_id: &str, contact: ContactId) -> Option<u8> {
        let (level, unlocked) = self.contact_level(profile_id, contact);
        unlocked.then_some(level.max(1))
    }

    /// Requires `profile_id` to have `contact` unlocked and at the service
    /// perk level declared in `contacts.json`.
    ///
    /// # Errors
    ///
    /// Returns structured `contact_locked` or `trust_too_low` errors.
    pub fn require_contact_service(
        &self,
        profile_id: &str,
        contact: ContactId,
        perk_name: &str,
    ) -> Result<u8, WorldError> {
        let (level, unlocked) = self.contact_level(profile_id, contact);
        if !unlocked {
            return Err(WorldError::ContactLocked {
                contact: contact.as_str().to_string(),
            });
        }
        let required = self
            .contacts
            .get(&contact)
            .and_then(|definition| definition.service_level(perk_name))
            .unwrap_or(1);
        if level < required {
            return Err(WorldError::TrustTooLow {
                contact: contact.as_str().to_string(),
                required,
                current: level,
            });
        }
        Ok(level)
    }

    /// Best numeric perk parameter unlocked at or below `trust_level`.
    /// When several perks declare the same parameter the highest level wins.
    #[must_use]
    pub fn contact_perk_param(
        &self,
        contact: ContactId,
        trust_level: u8,
        param: &str,
    ) -> Option<i64> {
        let definition = self.contacts.get(&contact)?;
        let mut best: Option<(u8, i64)> = None;
        for (name, level) in &definition.perk_levels {
            if *level > trust_level {
                continue;
            }
            let Some(value) = definition
                .perk_params
                .get(name)
                .and_then(|params| params.get(param).copied())
            else {
                continue;
            };
            if best.is_none_or(|(best_level, _)| *level >= best_level) {
                best = Some((*level, value));
            }
        }
        best.map(|(_, value)| value)
    }

    /// Service perk unlock level declared in `contacts.json` (fallback 1).
    #[must_use]
    pub fn contact_service_requirement(&self, contact: ContactId, perk_name: &str) -> u8 {
        self.contacts
            .get(&contact)
            .and_then(|definition| definition.service_level(perk_name))
            .unwrap_or(1)
    }

    /// Returns an existing finite non-profile actor account. Never
    /// auto-provisions or funds unknown actors: callers must explicitly open a
    /// zero account and fund it through the tracked external ledger.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] when `actor_id` has no explicit
    /// venue account.
    pub fn ensure_venue_account(
        &mut self,
        actor_id: &str,
    ) -> Result<ActorVenueAccount, WorldError> {
        self.venue_accounts
            .accounts
            .get(actor_id)
            .copied()
            .ok_or(WorldError::ProfileNotFound)
    }

    /// Whether `actor_id` already owns `wallet` (profiles, built-in house
    /// accounts or a finite non-profile venue account). Transfer helpers use
    /// this to refuse auto-creating/funding missing accounts.
    #[must_use]
    pub fn venue_account_exists(&self, actor_id: &str, wallet: Wallet) -> bool {
        if self.profile(actor_id).is_some() {
            return true;
        }
        if wallet == Wallet::Vault
            && matches!(
                actor_id,
                crate::vault::state::HOUSE_RETAIL_ACTOR
                    | crate::vault::state::HOUSE_TRADE_DESK_ACTOR
                    | crate::vault::state::HOUSE_TREASURY_ACTOR
            )
        {
            return true;
        }
        self.venue_accounts.accounts.contains_key(actor_id)
    }

    /// Balance of `actor_id` in `wallet` (profiles, house books or finite
    /// non-profile account).
    #[must_use]
    pub fn venue_balance(&self, actor_id: &str, wallet: Wallet) -> i64 {
        if let Some(profile) = self.profile(actor_id) {
            return profile.balance(wallet);
        }
        if wallet == Wallet::Vault {
            match actor_id {
                crate::vault::state::HOUSE_TRADE_DESK_ACTOR => {
                    return self.vault.house.trade_desk.cash_cents;
                }
                crate::vault::state::HOUSE_RETAIL_ACTOR => {
                    return self.vault.house.retail.cash_cents;
                }
                crate::vault::state::HOUSE_TREASURY_ACTOR => {
                    return self.vault.house.treasury.reserve_cents;
                }
                _ => {}
            }
        }
        self.venue_accounts
            .accounts
            .get(actor_id)
            .map_or(0, |account| match wallet {
                Wallet::Market => account.market_cents,
                Wallet::Vault => account.vault_cents,
            })
    }

    fn mutate_venue_balance(
        &mut self,
        actor_id: &str,
        wallet: Wallet,
        delta: i64,
    ) -> Result<i64, WorldError> {
        if let Some(profile) = self.profile_mut(actor_id) {
            let slot = profile.balances.get_mut(wallet);
            let next = slot.saturating_add(delta);
            if next < 0 {
                return Err(WorldError::InsufficientFunds {
                    required_cents: delta.saturating_abs(),
                    available_cents: *slot,
                });
            }
            *slot = next;
            return Ok(next);
        }
        if wallet == Wallet::Vault {
            let slot_balance = match actor_id {
                crate::vault::state::HOUSE_TRADE_DESK_ACTOR => {
                    Some(self.vault.house.trade_desk.cash_cents)
                }
                crate::vault::state::HOUSE_RETAIL_ACTOR => Some(self.vault.house.retail.cash_cents),
                crate::vault::state::HOUSE_TREASURY_ACTOR => {
                    Some(self.vault.house.treasury.reserve_cents)
                }
                _ => None,
            };
            if let Some(cash) = slot_balance {
                let next = cash.saturating_add(delta);
                if next < 0 {
                    return Err(WorldError::InsufficientFunds {
                        required_cents: delta.saturating_abs(),
                        available_cents: cash,
                    });
                }
                match actor_id {
                    crate::vault::state::HOUSE_TRADE_DESK_ACTOR => {
                        self.vault.house.trade_desk.cash_cents = next;
                    }
                    crate::vault::state::HOUSE_RETAIL_ACTOR => {
                        self.vault.house.retail.cash_cents = next;
                    }
                    crate::vault::state::HOUSE_TREASURY_ACTOR => {
                        self.vault.house.treasury.reserve_cents = next;
                    }
                    _ => {}
                }
                return Ok(next);
            }
        }
        let Some(account) = self.venue_accounts.accounts.get_mut(actor_id) else {
            return Err(WorldError::ProfileNotFound);
        };
        let slot = match wallet {
            Wallet::Market => &mut account.market_cents,
            Wallet::Vault => &mut account.vault_cents,
        };
        let next = slot.saturating_add(delta);
        if next < 0 {
            return Err(WorldError::InsufficientFunds {
                required_cents: delta.saturating_abs(),
                available_cents: *slot,
            });
        }
        *slot = next;
        if wallet == Wallet::Market {
            self.market.actor_cash.insert(actor_id.to_string(), next);
        }
        Ok(next)
    }

    /// Debits a profile or finite actor account, never going negative.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InsufficientFunds`] when the balance is short.
    #[allow(clippy::too_many_arguments)]
    pub fn debit_venue_wallet(
        &mut self,
        actor_id: &str,
        wallet: Wallet,
        amount_cents: i64,
        kind: LedgerKind,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) -> Result<i64, WorldError> {
        if amount_cents <= 0 {
            return Ok(self.venue_balance(actor_id, wallet));
        }
        let is_profile = self.profile(actor_id).is_some();
        let after = self.mutate_venue_balance(actor_id, wallet, -amount_cents)?;
        if is_profile {
            self.push_ledger(
                actor_id,
                wallet,
                -amount_cents,
                after,
                kind,
                reference,
                note,
                now_ms,
            );
        } else {
            self.refresh_agent_accounting_if_bot(actor_id);
        }
        Ok(after)
    }

    /// Same as [`Self::debit_venue_wallet`] but skips the immediate bot
    /// accounting refresh; callers must refresh each affected bot once after
    /// the batch.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn debit_venue_wallet_deferred(
        &mut self,
        actor_id: &str,
        wallet: Wallet,
        amount_cents: i64,
        kind: LedgerKind,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) -> Result<i64, WorldError> {
        if amount_cents <= 0 {
            return Ok(self.venue_balance(actor_id, wallet));
        }
        let is_profile = self.profile(actor_id).is_some();
        let after = self.mutate_venue_balance(actor_id, wallet, -amount_cents)?;
        if is_profile {
            self.push_ledger(
                actor_id,
                wallet,
                -amount_cents,
                after,
                kind,
                reference,
                note,
                now_ms,
            );
        }
        Ok(after)
    }

    /// Same as [`Self::credit_venue_wallet`] but skips the immediate bot
    /// accounting refresh; callers that credit the same bot actor in a batch
    /// must call `refresh_agent_accounting_if_bot` once per unique actor after
    /// the batch.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn credit_venue_wallet_deferred(
        &mut self,
        actor_id: &str,
        wallet: Wallet,
        amount_cents: i64,
        kind: LedgerKind,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) -> i64 {
        if amount_cents <= 0 {
            return self.venue_balance(actor_id, wallet);
        }
        let is_profile = self.profile(actor_id).is_some();
        let Ok(after) = self.mutate_venue_balance(actor_id, wallet, amount_cents) else {
            return self.venue_balance(actor_id, wallet);
        };
        if is_profile {
            self.push_ledger(
                actor_id,
                wallet,
                amount_cents,
                after,
                kind,
                reference,
                note,
                now_ms,
            );
        }
        after
    }

    /// Credits an existing account without an immediate bot accounting refresh.
    /// Returns `true` when the credit succeeded and a deferred bot refresh
    /// should be scheduled by the caller.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn credit_existing_account_deferred(
        &mut self,
        actor_id: &str,
        wallet: Wallet,
        amount_cents: i64,
        kind: LedgerKind,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) -> bool {
        if amount_cents < 0 || !self.venue_account_exists(actor_id, wallet) {
            return false;
        }
        if amount_cents == 0 {
            return true;
        }
        self.credit_venue_wallet_deferred(
            actor_id,
            wallet,
            amount_cents,
            kind,
            reference,
            note,
            now_ms,
        );
        true
    }

    /// Credits a profile or finite actor account.
    #[allow(clippy::too_many_arguments)]
    pub fn credit_venue_wallet(
        &mut self,
        actor_id: &str,
        wallet: Wallet,
        amount_cents: i64,
        kind: LedgerKind,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) -> i64 {
        if amount_cents <= 0 {
            return self.venue_balance(actor_id, wallet);
        }
        let is_profile = self.profile(actor_id).is_some();
        let Ok(after) = self.mutate_venue_balance(actor_id, wallet, amount_cents) else {
            return self.venue_balance(actor_id, wallet);
        };
        if is_profile {
            self.push_ledger(
                actor_id,
                wallet,
                amount_cents,
                after,
                kind,
                reference,
                note,
                now_ms,
            );
        } else {
            self.refresh_agent_accounting_if_bot(actor_id);
        }
        after
    }

    /// Locks profile Vault Balance into `profile.escrow.vault_cents`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InsufficientFunds`] when the profile is short.
    pub fn lock_profile_vault_escrow(
        &mut self,
        profile_id: &str,
        amount_cents: i64,
        kind: LedgerKind,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        if amount_cents <= 0 {
            return Ok(());
        }
        let available = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .balances
            .vault_cents;
        if available < amount_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount_cents,
                available_cents: available,
            });
        }
        let after = {
            let profile = self
                .profile_mut(profile_id)
                .ok_or(WorldError::ProfileNotFound)?;
            profile.balances.vault_cents -= amount_cents;
            profile.escrow.vault_cents = profile.escrow.vault_cents.saturating_add(amount_cents);
            profile.balances.vault_cents
        };
        self.push_ledger(
            profile_id,
            Wallet::Vault,
            -amount_cents,
            after,
            kind,
            reference,
            note,
            now_ms,
        );
        Ok(())
    }

    /// Releases locked profile Vault escrow back to available balance.
    pub fn release_profile_vault_escrow(
        &mut self,
        profile_id: &str,
        amount_cents: i64,
        kind: LedgerKind,
        reference: Option<String>,
        note: &str,
        now_ms: i64,
    ) {
        if amount_cents <= 0 {
            return;
        }
        let profile = self.profile_mut(profile_id);
        let Some(profile) = profile else {
            return;
        };
        let release = amount_cents.min(profile.escrow.vault_cents);
        if release <= 0 {
            return;
        }
        profile.escrow.vault_cents -= release;
        profile.balances.vault_cents = profile.balances.vault_cents.saturating_add(release);
        let after = profile.balances.vault_cents;
        self.push_ledger(
            profile_id,
            Wallet::Vault,
            release,
            after,
            kind,
            reference,
            note,
            now_ms,
        );
    }

    /// Consumes locked profile Vault escrow (payout to a seller/counterparty).
    /// Returns the amount actually consumed.
    pub fn consume_profile_vault_escrow(&mut self, profile_id: &str, amount_cents: i64) -> i64 {
        if amount_cents <= 0 {
            return 0;
        }
        let Some(profile) = self.profile_mut(profile_id) else {
            return 0;
        };
        let consumed = amount_cents.min(profile.escrow.vault_cents);
        profile.escrow.vault_cents -= consumed;
        consumed
    }

    /// Fair value of one unique instance or one unit of `sku`.
    #[must_use]
    pub fn venue_unit_fvm_cents(&self, sku: &str, instance_id: Option<&str>) -> i64 {
        if let Some(id) = instance_id
            && let Some(instance) = self.inventory.instances.get(id)
        {
            return instance_cashout_value_cents(self, instance).max(1);
        }
        stack_unit_value_cents(self, sku).max(1)
    }

    /// Sums FVM for a list of instances plus stack lines belonging to
    /// `owner_id`, validating ownership/locks are checked by callers.
    #[must_use]
    pub fn venue_fvm_for_lines(&self, instance_ids: &[String], stacks: &[StackLine]) -> i64 {
        let mut total = 0i64;
        for id in instance_ids {
            if let Some(instance) = self.inventory.instances.get(id) {
                total = total.saturating_add(instance_cashout_value_cents(self, instance).max(1));
            }
        }
        for line in stacks {
            let unit = stack_unit_value_cents(self, &line.sku).max(1);
            total = total
                .saturating_add(unit.saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX)));
        }
        total
    }
}

impl crate::world::World {
    /// Deterministic secondary-venue tick hook. Task 11 calls this from the
    /// fixed tick pipeline before vault/market ticks (and `sim::advance_ticks`
    /// already wires it that way):
    /// - Exchange offer expiry + Trade Desk recap from House Treasury;
    /// - Wanted ad expiry with escrow refunds;
    /// - Quiet Desk deal expiry, exposure decay/cooling-off recovery and
    ///   deterministic high-exposure leak checks (leak MIB signals are
    ///   consumed by the following market tick);
    /// - Lot House bundle expiry, auction/liquidation settlement and
    ///   anti-snipe end times (extended when bids arrive).
    pub fn on_venues_tick(&mut self, tick_end_ms: i64) {
        self.expire_exchange_offers(tick_end_ms);
        self.expire_wanted_ads(tick_end_ms);
        self.tick_quiet(tick_end_ms);
        self.tick_lots(tick_end_ms);
        self.sweep_trade_lock_notifications(tick_end_ms);
        self.autonomous_incoming_offers_tick(tick_end_ms);
    }
}
