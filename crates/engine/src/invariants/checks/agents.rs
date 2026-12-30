//! Agent account isolation and eligibility invariant check.

use std::collections::{BTreeMap, BTreeSet};

use crate::invariants::{InvariantOutcome, InvariantScope, InvariantViolation, fail};
use crate::world::World;

#[allow(clippy::too_many_lines)]
pub(crate) fn check_account_isolation(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    let mut active_actor_owner: BTreeMap<&str, &str> = BTreeMap::new();
    for (key, bot) in &world.bots.bots {
        if bot.id != *key || key.trim().is_empty() {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("bot map key `{key}` disagrees with bot id `{}`", bot.id),
            ));
        }
        if bot.actor_id.trim().is_empty() {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("bot `{key}` has an empty actor id"),
            ));
        }
        if bot.is_active() {
            if let Some(previous) = active_actor_owner.insert(bot.actor_id.as_str(), key.as_str()) {
                return Err(fail(
                    "account_isolation_and_eligibility",
                    format!(
                        "active bots `{previous}` and `{key}` share actor `{}`",
                        bot.actor_id
                    ),
                ));
            }
            if !world.venue_accounts.accounts.contains_key(&bot.actor_id) {
                return Err(fail(
                    "account_isolation_and_eligibility",
                    format!(
                        "active bot `{key}` actor `{}` lacks an isolated venue account",
                        bot.actor_id
                    ),
                ));
            }
            let Some(account) = world.agent_account(key) else {
                return Err(fail(
                    "account_isolation_and_eligibility",
                    format!("active bot `{key}` lacks an agent account"),
                ));
            };
            if account.actor_id != bot.actor_id || account.status != bot.agent_status() {
                return Err(fail(
                    "account_isolation_and_eligibility",
                    format!("active bot `{key}` agent account mapping mismatch"),
                ));
            }
        }
        samples = samples.saturating_add(1);
    }
    let mut account_ids = BTreeSet::new();
    let mut account_actors = BTreeSet::new();
    for account in world.agent_accounts() {
        if account.id.trim().is_empty() || account.actor_id.trim().is_empty() {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("agent account `{}` has an empty id/actor", account.id),
            ));
        }
        if !account_ids.insert(account.id.clone()) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("duplicate agent account id `{}`", account.id),
            ));
        }
        if !account_actors.insert(account.actor_id.clone()) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("duplicate agent account actor `{}`", account.actor_id),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for order in world
        .market
        .orders
        .values()
        .filter(|order| order.status.is_open())
    {
        if world.firm_actor_is_inactive(&order.owner_id) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!(
                    "open order `{}` is owned by inactive actor `{}`",
                    order.id, order.owner_id
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, iceberg) in world
        .market
        .icebergs
        .iter()
        .filter(|(_, iceberg)| iceberg.status == crate::market::IcebergStatus::Open)
    {
        if world.firm_actor_is_inactive(&iceberg.owner_id) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!(
                    "open iceberg `{id}` is owned by inactive actor `{}`",
                    iceberg.owner_id
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for ad in world
        .wanted
        .ads
        .values()
        .filter(|ad| ad.status == crate::wanted::WantedStatus::Open)
    {
        if ad.poster_profile_id.is_none() && world.firm_actor_is_inactive(&ad.poster_id) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!(
                    "open wanted ad `{}` is owned by inactive actor `{}`",
                    ad.id, ad.poster_id
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (actor, account) in &world.credit.accounts {
        if account.loan.is_some() && world.firm_actor_is_inactive(actor) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("inactive actor `{actor}` still has an open credit loan"),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}
