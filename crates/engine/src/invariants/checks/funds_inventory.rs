//! Funds, inventory, supply-ledger and money-conservation invariant checks.

use crate::invariants::{InvariantOutcome, InvariantScope, InvariantViolation, fail};
use crate::world::World;

pub(crate) fn check_non_negative_balances(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for profile in &world.profiles {
        if profile.balances.market_cents < 0
            || profile.balances.vault_cents < 0
            || profile.escrow.market_cents < 0
            || profile.escrow.vault_cents < 0
        {
            return Err(fail(
                "non_negative_balances",
                format!(
                    "profile `{}` has a negative wallet/escrow balance",
                    profile.id
                ),
            ));
        }
        if profile.debt_cents < 0 {
            return Err(fail(
                "non_negative_balances",
                format!("profile `{}` has negative debt", profile.id),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (actor, account) in &world.venue_accounts.accounts {
        if account.market_cents < 0 || account.vault_cents < 0 {
            return Err(fail(
                "non_negative_balances",
                format!("venue account `{actor}` has a negative balance"),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (actor, cash) in &world.market.actor_cash {
        if *cash < 0 && !world.venue_accounts.accounts.contains_key(actor) {
            return Err(fail(
                "non_negative_balances",
                format!("actor cash mirror `{actor}` is negative ({cash})"),
            ));
        }
    }
    let house = &world.vault.house;
    for (label, value) in [
        ("treasury reserve", house.treasury.reserve_cents),
        ("retail cash", house.retail.cash_cents),
        ("trade desk cash", house.trade_desk.cash_cents),
    ] {
        if value < 0 {
            return Err(fail(
                "non_negative_balances",
                format!("house {label} is negative ({value})"),
            ));
        }
    }
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        if market < 0 || vault < 0 {
            return Err(fail(
                "non_negative_balances",
                format!("bot `{}` has negative balances ({market}/{vault})", bot.id),
            ));
        }
        if bot.weekly_spent_cents > bot.weekly_budget_cents {
            return Err(fail(
                "non_negative_balances",
                format!(
                    "bot `{}` weekly spend {} exceeds budget {}",
                    bot.id, bot.weekly_spent_cents, bot.weekly_budget_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

#[allow(clippy::too_many_lines)]
pub(crate) fn check_non_negative_inventory(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for (id, instance) in &world.inventory.instances {
        if instance.id != *id || id.trim().is_empty() {
            return Err(fail(
                "non_negative_inventory",
                format!("instance map key/id mismatch (`{id}` vs `{}`)", instance.id),
            ));
        }
        if instance.owner_id.trim().is_empty() {
            return Err(fail(
                "non_negative_inventory",
                format!("instance `{id}` has an empty owner"),
            ));
        }
        if instance.cost_basis_cents < 0 {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "instance `{id}` has negative cost basis {}",
                    instance.cost_basis_cents
                ),
            ));
        }
        if !(0..=1_000_000).contains(&instance.float_micro) {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "instance `{id}` has out-of-range float {}",
                    instance.float_micro
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, stack) in &world.inventory.stacks {
        if stack.id != *id || id.trim().is_empty() {
            return Err(fail(
                "non_negative_inventory",
                format!("stack map key/id mismatch (`{id}` vs `{}`)", stack.id),
            ));
        }
        if stack.owner_id.trim().is_empty() || stack.qty == 0 {
            return Err(fail(
                "non_negative_inventory",
                format!("stack `{id}` has empty owner or zero quantity"),
            ));
        }
        if stack.cost_basis_total_cents < 0 {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "stack `{id}` has negative cost basis {}",
                    stack.cost_basis_total_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for order in world.market.orders.values() {
        if order.escrow.cash_cents < 0 {
            return Err(fail(
                "non_negative_inventory",
                format!("order `{}` has negative escrow cash", order.id),
            ));
        }
        if order
            .escrow
            .stack_lots
            .iter()
            .any(|lot| lot.qty == 0 || lot.cost_basis_cents < 0)
        {
            return Err(fail(
                "non_negative_inventory",
                format!("order `{}` has invalid escrowed stack lot", order.id),
            ));
        }
        if order.filled_qty.saturating_add(order.remaining_qty) > order.qty {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "order `{}` overfills: filled {} + remaining {} > qty {}",
                    order.id, order.filled_qty, order.remaining_qty, order.qty
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, iceberg) in &world.market.icebergs {
        if iceberg.hidden_escrow.cash_cents < 0
            || iceberg
                .hidden_escrow
                .stack_lots
                .iter()
                .any(|lot| lot.qty == 0 || lot.cost_basis_cents < 0)
        {
            return Err(fail(
                "non_negative_inventory",
                format!("iceberg `{id}` has invalid hidden escrow"),
            ));
        }
        if iceberg.filled_qty.saturating_add(iceberg.hidden_qty) > iceberg.total_qty {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "iceberg `{id}` overfills: filled {} + hidden {} > total {}",
                    iceberg.filled_qty, iceberg.hidden_qty, iceberg.total_qty
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, lot) in &world.lots.lots {
        if lot
            .items
            .iter()
            .any(|item| item.qty == 0 || item.cost_basis_cents < 0)
        {
            return Err(fail(
                "non_negative_inventory",
                format!("lot `{id}` contains an invalid zero/negative item"),
            ));
        }
        for bid in &lot.bids {
            if bid.amount_cents < 0 {
                return Err(fail(
                    "non_negative_inventory",
                    format!("lot `{id}` bid `{}` has negative amount", bid.id),
                ));
            }
        }
        samples = samples.saturating_add(1);
    }
    for ad in world.wanted.ads.values() {
        if ad.price_per_unit_cents <= 0 || ad.escrow_remaining_cents < 0 {
            return Err(fail(
                "non_negative_inventory",
                format!("wanted ad `{}` has invalid price/escrow", ad.id),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for deal in world.quiet.deals.values() {
        if let Some(escrow) = &deal.escrow
            && (escrow.locked_cash_cents < 0
                || escrow
                    .stack_lots
                    .iter()
                    .any(|lot| lot.qty == 0 || lot.cost_basis_cents < 0))
        {
            return Err(fail(
                "non_negative_inventory",
                format!("quiet deal `{}` has invalid escrow", deal.id),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

pub(crate) fn check_supply_ledger(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    world.supply_ledger.validate().map_err(|err| {
        fail(
            "supply_ledger_consistency",
            format!("ledger invalid: {err}"),
        )
    })?;
    if scope.check_ledger_storage {
        world
            .validate_supply_ledger()
            .map_err(|err| fail("supply_ledger_consistency", err.to_string()))?;
    }
    let samples = world
        .supply_ledger
        .skus
        .len()
        .saturating_add(world.supply_ledger.unique_instances.len())
        .saturating_add(world.inventory.instances.len())
        .saturating_add(world.inventory.stacks.len()) as u64;
    Ok(InvariantOutcome { samples })
}

pub(crate) fn check_money_conservation(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let supply = crate::economy::money_supply(world);
    if supply.conservation_residual_cents != 0 {
        return Err(fail(
            "money_conservation",
            format!(
                "money supply residual {} (world {} vs external net inflow {})",
                supply.conservation_residual_cents,
                supply.total_cents,
                supply.external_net_inflow_cents
            ),
        ));
    }
    let economy = &world.economy;
    if economy.external_sector_balance_cents != -economy.external_net_inflow_cents {
        return Err(fail(
            "money_conservation",
            format!(
                "external mirror {} != -net inflow {}",
                economy.external_sector_balance_cents, economy.external_net_inflow_cents
            ),
        ));
    }
    if economy.external_net_inflow_cents
        != economy
            .external_issuance_cents
            .saturating_sub(economy.external_remittance_cents)
    {
        return Err(fail(
            "money_conservation",
            "external net inflow != issuance - remittance".to_string(),
        ));
    }
    if supply.house_fees_cents < 0 || economy.credit_net_issuance_cents < 0 {
        return Err(fail(
            "money_conservation",
            "negative fee/credit issuance counters".to_string(),
        ));
    }
    Ok(InvariantOutcome {
        samples: supply.wallet_count as u64 + 1,
    })
}
