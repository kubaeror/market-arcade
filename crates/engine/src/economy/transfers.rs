//! Atomic settlement transfers between existing accounts (Task T10).
//!
//! [`post_transfer`] is the single cash-leg contract used by settlement
//! paths: it verifies both accounts already exist, debits the payer and
//! credits the recipient in the same wallet, and never auto-creates or funds
//! an account. Fees route to the house Treasury explicitly.

use domain::enums::{ContactId, Wallet};
use domain::format_usd_cents;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TRADE_DESK_ACTOR, HOUSE_TREASURY_ACTOR};
use crate::venues::{BOT_PREFIX, CONTACT_PREFIX};

/// Human-readable public label for a profile or actor account.
///
/// Used by receipts, tape prints and ledger notes so player-facing copy never
/// exposes raw actor ids when a public name/alias exists.
#[must_use]
pub fn public_actor_label(world: &crate::world::World, actor_id: &str) -> String {
    if let Some(profile) = world.profile(actor_id) {
        return profile.name.clone();
    }
    // House/platform actors (same public labels as web `actorLabels.ts`,
    // plus the Backed Market Maker and seed liquidity desk aliases).
    match actor_id {
        HOUSE_TRADE_DESK_ACTOR | "trade_desk" => return "VAULT730 Trade Desk".to_string(),
        HOUSE_RETAIL_ACTOR => return "VAULT730 Store".to_string(),
        HOUSE_TREASURY_ACTOR => return "VAULT730 Treasury".to_string(),
        crate::economy::EXTERNAL_SECTOR_ACTOR => return "External sector".to_string(),
        "vault_buyback" => return "VAULT730 Buyback".to_string(),
        "vault_liquidation_desk" | "liquidation" => {
            return "VAULT730 Liquidation Desk".to_string();
        }
        "market_maker" | crate::market::MARKET_MAKER_ACTOR_ID => {
            return "Backed Market Maker".to_string();
        }
        "bot:seed_maker" => return "VAULT730 Liquidity Desk".to_string(),
        "seed" => return "VAULT730".to_string(),
        _ => {}
    }
    if let Some(raw) = actor_id.strip_prefix(CONTACT_PREFIX)
        && let Ok(contact) = ContactId::parse(raw)
        && let Some(definition) = world.contacts.get(&contact)
    {
        return format!("{} — {}", definition.name, definition.nickname);
    }
    if let Some(firm_id) = world.firm_id_for_actor_alias_ref(actor_id) {
        let firm_name = if let Some(bot) = world.bots.bots.get(firm_id) {
            Some(bot.name.as_str())
        } else if let Some(former) = world.bots.former_agents.get(firm_id) {
            Some(former.name.as_str())
        } else if let Some(frozen) = world.bots.frozen_agents.get(firm_id) {
            Some(if frozen.name.trim().is_empty() {
                frozen.id.as_str()
            } else {
                frozen.name.as_str()
            })
        } else {
            world
                .leagues
                .content
                .firm(firm_id)
                .map(|firm| firm.name.as_str())
        };
        if let Some(name) = firm_name
            && !name.trim().is_empty()
        {
            return name.to_string();
        }
    }
    if let Some(counterparty) = world
        .quiet
        .counterparties
        .values()
        .find(|counterparty| counterparty.actor_id == actor_id)
    {
        return counterparty.label.clone();
    }
    if actor_id.starts_with(BOT_PREFIX)
        && let Some(label) = crate::venues::legacy_venue_bot_label(actor_id)
    {
        return label.to_string();
    }
    // Unknown/internal ids must still never surface raw in player-facing copy.
    if actor_id.starts_with("bot_")
        || actor_id.starts_with("bot:")
        || actor_id.starts_with("firm_")
        || actor_id.starts_with("entrant_")
    {
        "Firm desk".to_string()
    } else if actor_id.starts_with(CONTACT_PREFIX) {
        "Contact".to_string()
    } else if actor_id.starts_with("quiet_") {
        "Quiet counterparty".to_string()
    } else if actor_id.starts_with("vault_")
        || actor_id.starts_with("house_")
        || actor_id == "trade_desk"
    {
        "VAULT730".to_string()
    } else {
        "Trader".to_string()
    }
}

/// Builds side-specific ledger notes with counterparty public label and USD
/// amount (never raw cents). Returns `(payer_note, recipient_note)`.
#[must_use]
pub fn transfer_notes(
    world: &crate::world::World,
    from: &str,
    to: &str,
    amount_cents: i64,
    note: &str,
) -> (String, String) {
    let from_label = public_actor_label(world, from);
    let to_label = public_actor_label(world, to);
    let amount = format_usd_cents(amount_cents.max(0));
    (
        format!("{note} (-{amount} to {to_label})"),
        format!("{note} (+{amount} from {from_label})"),
    )
}

/// Atomically moves `amount_cents` between two existing accounts in the same
/// wallet. Never auto-creates an account and never allows a negative balance.
///
/// # Errors
///
/// Returns [`WorldError::InvalidAmount`] for negative amounts,
/// [`WorldError::ProfileNotFound`] when either account does not exist, and
/// [`WorldError::InsufficientFunds`] when the payer cannot cover the amount.
#[allow(clippy::too_many_arguments)]
pub fn post_transfer(
    world: &mut crate::world::World,
    from: &str,
    to: &str,
    wallet: Wallet,
    amount_cents: i64,
    kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    post_transfer_cross(
        world,
        from,
        wallet,
        to,
        wallet,
        amount_cents,
        kind,
        reference,
        note,
        now_ms,
    )
}

/// Same as [`post_transfer`] but defers bot accounting refreshes to the
/// caller, which must refresh each affected bot actor once after the batch.
///
/// # Errors
///
/// Returns the same errors as [`post_transfer`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn post_transfer_deferred(
    world: &mut crate::world::World,
    from: &str,
    to: &str,
    wallet: Wallet,
    amount_cents: i64,
    kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    post_transfer_cross_deferred(
        world,
        from,
        wallet,
        to,
        wallet,
        amount_cents,
        kind,
        reference,
        note,
        now_ms,
    )
}

/// Same as [`post_transfer`] but allows the two legs to use different wallets
/// (used by Market fees settled in Market Balance and credited to the Vault
/// Treasury house cash account).
///
/// # Errors
///
/// Returns the same errors as [`post_transfer`].
#[allow(clippy::too_many_arguments)]
pub fn post_transfer_cross(
    world: &mut crate::world::World,
    from: &str,
    from_wallet: Wallet,
    to: &str,
    to_wallet: Wallet,
    amount_cents: i64,
    kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    post_transfer_cross_impl(
        world,
        from,
        from_wallet,
        to,
        to_wallet,
        amount_cents,
        kind,
        reference,
        note,
        now_ms,
        true,
    )
}

/// Deferred-refresh variant of [`post_transfer_cross`].
///
/// # Errors
///
/// Returns the same errors as [`post_transfer_cross`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn post_transfer_cross_deferred(
    world: &mut crate::world::World,
    from: &str,
    from_wallet: Wallet,
    to: &str,
    to_wallet: Wallet,
    amount_cents: i64,
    kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    post_transfer_cross_impl(
        world,
        from,
        from_wallet,
        to,
        to_wallet,
        amount_cents,
        kind,
        reference,
        note,
        now_ms,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn post_transfer_cross_impl(
    world: &mut crate::world::World,
    from: &str,
    from_wallet: Wallet,
    to: &str,
    to_wallet: Wallet,
    amount_cents: i64,
    kind: LedgerKind,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
    refresh_accounting: bool,
) -> Result<(), WorldError> {
    if amount_cents < 0 {
        return Err(WorldError::InvalidAmount(
            "transfer amount must not be negative".to_string(),
        ));
    }
    if amount_cents == 0 {
        return Ok(());
    }
    if from == to && from_wallet == to_wallet {
        return Ok(());
    }
    if !world.venue_account_exists(from, from_wallet) || !world.venue_account_exists(to, to_wallet)
    {
        return Err(WorldError::ProfileNotFound);
    }
    let available = world.venue_balance(from, from_wallet);
    if available < amount_cents {
        return Err(WorldError::InsufficientFunds {
            required_cents: amount_cents,
            available_cents: available,
        });
    }
    let from_label = public_actor_label(world, from);
    let to_label = public_actor_label(world, to);
    let amount = format_usd_cents(amount_cents.max(0));
    let payer_note = format!("{note} (-{amount} to {to_label})");
    let recipient_note = format!("{note} (+{amount} from {from_label})");
    let from_profile = world.profile(from).is_some();
    let to_profile = world.profile(to).is_some();
    if refresh_accounting {
        world.debit_venue_wallet(
            from,
            from_wallet,
            amount_cents,
            kind,
            reference.clone(),
            &payer_note,
            now_ms,
        )?;
    } else {
        world.debit_venue_wallet_deferred(
            from,
            from_wallet,
            amount_cents,
            kind,
            reference.clone(),
            &payer_note,
            now_ms,
        )?;
    }
    if from_profile {
        world.set_latest_ledger_counterparty(from, &to_label);
    }
    if refresh_accounting {
        world.credit_venue_wallet(
            to,
            to_wallet,
            amount_cents,
            kind,
            reference,
            &recipient_note,
            now_ms,
        );
    } else {
        world.credit_venue_wallet_deferred(
            to,
            to_wallet,
            amount_cents,
            kind,
            reference,
            &recipient_note,
            now_ms,
        );
    }
    if to_profile {
        world.set_latest_ledger_counterparty(to, &from_label);
    }
    Ok(())
}

/// Credits an existing account without debiting another wallet. Used for
/// escrow-funded settlement legs after the payer's escrow was already
/// withheld (or released and re-checked by the caller).
///
/// # Errors
///
/// Returns [`WorldError::ProfileNotFound`] when `actor_id` has no account.
#[allow(clippy::too_many_arguments)]
pub fn credit_existing_account(
    world: &mut crate::world::World,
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
            "credit amount must not be negative".to_string(),
        ));
    }
    if amount_cents == 0 {
        return Ok(());
    }
    if !world.venue_account_exists(actor_id, wallet) {
        return Err(WorldError::ProfileNotFound);
    }
    world.credit_venue_wallet(
        actor_id,
        wallet,
        amount_cents,
        kind,
        reference,
        note,
        now_ms,
    );
    Ok(())
}

/// Routes a fee from an existing payer wallet to the house Treasury and records
/// house fee accounting. Fees are the only transfers allowed to land in the
/// house when the house is not the direct counterparty.
///
/// # Errors
///
/// Returns the same errors as [`post_transfer_cross`].
#[allow(clippy::too_many_arguments)]
pub fn post_fee_to_house(
    world: &mut crate::world::World,
    from: &str,
    from_wallet: Wallet,
    amount_cents: i64,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    if amount_cents <= 0 {
        return Ok(());
    }
    post_transfer_cross(
        world,
        from,
        from_wallet,
        HOUSE_TREASURY_ACTOR,
        Wallet::Vault,
        amount_cents,
        LedgerKind::Fee,
        reference,
        note,
        now_ms,
    )?;
    world.house_record_fee(amount_cents);
    // `post_transfer_cross` already refreshed bot accounting after the cash
    // debit; fee counters do not change net worth or public snapshots, so the
    // persisted counter update does not need a second identical refresh.
    world.record_fee_paid_without_refresh(from, amount_cents);
    Ok(())
}

/// Deferred-refresh variant of [`post_fee_to_house`]; callers must refresh
/// each affected bot actor once after settling the batch.
///
/// # Errors
///
/// Returns the same errors as [`post_fee_to_house`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn post_fee_to_house_deferred(
    world: &mut crate::world::World,
    from: &str,
    from_wallet: Wallet,
    amount_cents: i64,
    reference: Option<String>,
    note: &str,
    now_ms: i64,
) -> Result<(), WorldError> {
    if amount_cents <= 0 {
        return Ok(());
    }
    post_transfer_cross_deferred(
        world,
        from,
        from_wallet,
        HOUSE_TREASURY_ACTOR,
        Wallet::Vault,
        amount_cents,
        LedgerKind::Fee,
        reference,
        note,
        now_ms,
    )?;
    world.house_record_fee(amount_cents);
    world.record_fee_paid_without_refresh(from, amount_cents);
    Ok(())
}

/// Deferred-refresh variant of [`credit_existing_account`].
///
/// # Errors
///
/// Returns the same errors as [`credit_existing_account`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn credit_existing_account_deferred(
    world: &mut crate::world::World,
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
            "credit amount must not be negative".to_string(),
        ));
    }
    if amount_cents == 0 {
        return Ok(());
    }
    if !world.venue_account_exists(actor_id, wallet) {
        return Err(WorldError::ProfileNotFound);
    }
    world.credit_venue_wallet_deferred(
        actor_id,
        wallet,
        amount_cents,
        kind,
        reference,
        note,
        now_ms,
    );
    Ok(())
}
