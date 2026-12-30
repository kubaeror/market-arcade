//! Exchange offer builder, partner auto-decision, inbox lifecycle and expiry.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{TradePlatform, Wallet};

use super::partners::{
    PartnerItemSide, partner_line_value_cents, partner_line_value_cents_for_owner, resolve_partner,
};
use super::state::{ExchangeLineQuote, ExchangeOfferRequest, ExchangePreview, PartnerDecision};
use crate::error::WorldError;
use crate::venues::StackLine;

pub(super) struct ValidatedRequest {
    pub preview: ExchangePreview,
    pub give_instance_value: Vec<i64>,
    pub give_stack_values: Vec<i64>,
    pub receive_instance_value: Vec<i64>,
    pub receive_stack_values: Vec<i64>,
}

fn check_stack_availability(
    world: &crate::world::World,
    owner_id: &str,
    stacks: &[StackLine],
) -> Result<(), WorldError> {
    let mut totals = BTreeMap::<String, u64>::new();
    for line in stacks {
        if line.qty == 0 {
            return Err(WorldError::InvalidQty(
                "stack line quantity must be positive".to_string(),
            ));
        }
        let Some(meta) = world.catalog.sku(&line.sku) else {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        };
        if !meta.stackable {
            return Err(WorldError::InvalidOffer(format!(
                "`{}` is not stackable",
                line.sku
            )));
        }
        world.ensure_sku_tradable(&line.sku)?;
        *totals.entry(line.sku.clone()).or_insert(0) += line.qty;
    }
    for (sku, qty) in totals {
        let plan =
            world.plan_sell_for(TradePlatform::NonMarket, owner_id, &sku, true, qty, None)?;
        if plan.qty() != qty {
            return Err(WorldError::InsufficientItems {
                sku,
                requested: qty,
                available: 0,
            });
        }
    }
    Ok(())
}

fn check_instance_availability(
    world: &crate::world::World,
    owner_id: &str,
    ids: &[String],
) -> Result<(), WorldError> {
    let now = world.world_time_ms;
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            return Err(WorldError::InvalidOffer(format!(
                "duplicate instance id `{id}`"
            )));
        }
        let Some(instance) = world.inventory.instances.get(id) else {
            return Err(WorldError::InstanceNotFound {
                instance_id: id.clone(),
            });
        };
        if instance.owner_id == owner_id {
            world.ensure_sku_tradable(&instance.sku)?;
        }
        if instance.owner_id == owner_id && instance.is_collateral() {
            return Err(WorldError::CollateralLocked {
                item_id: id.clone(),
            });
        }
        if instance.owner_id != owner_id || instance.is_escrowed() {
            return Err(WorldError::InsufficientItems {
                sku: instance.sku.clone(),
                requested: 1,
                available: 0,
            });
        }
        if instance.is_locked_for(now, TradePlatform::NonMarket) {
            return Err(WorldError::ItemLocked {
                item_id: id.clone(),
                unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                lock_scope: instance.lock_scope,
            });
        }
    }
    Ok(())
}

/// Exchange commission base: total value the partner gives, consisting of
/// partner-given items plus any partner cash top-up. Charging the same
/// `exchange_commission_bps` on both legs closes the fee-free item→cash exit
/// (including Vault-vs-partner-cash arbitrage) while staying symmetric with
/// cash-funded item purchases.
pub(crate) fn exchange_commission_cents(
    partner_gives_items_value_cents: i64,
    partner_topup_cents: i64,
    commission_bps: i64,
) -> i64 {
    let base = partner_gives_items_value_cents
        .max(0)
        .saturating_add(partner_topup_cents.max(0));
    crate::valuation::mul_div_sat(base, commission_bps, 10_000).max(0)
}

fn partner_decision(
    model: super::state::PartnerModel,
    has_items: bool,
    partner_receives_cents: i64,
    partner_gives_cents: i64,
    profile_topup_cents: i64,
    partner_topup_cents: i64,
) -> (PartnerDecision, Option<i64>, Option<String>) {
    if !has_items {
        return (
            PartnerDecision::Decline,
            None,
            Some("Partner declines: top-up-only offers are not accepted".to_string()),
        );
    }
    let receives = partner_receives_cents.saturating_add(profile_topup_cents);
    let gives = partner_gives_cents.saturating_add(partner_topup_cents);
    if receives <= 0 || gives <= 0 {
        return (
            PartnerDecision::Decline,
            None,
            Some("Partner declines: both sides must have positive value".to_string()),
        );
    }
    if model == super::state::PartnerModel::Profile {
        return (PartnerDecision::Manual, None, None);
    }
    let margin = model.margin_bps().max(0);
    let required = crate::valuation::mul_div_sat(gives, 10_000 + margin, 10_000);
    if receives >= required {
        return (PartnerDecision::Accept, None, None);
    }
    let shortfall = required.saturating_sub(receives);
    let max_shortfall =
        crate::valuation::mul_div_sat(gives, model.counter_max_shortfall_bps(), 10_000);
    if gives > 0 && shortfall <= max_shortfall {
        let extra = shortfall;
        return (
            PartnerDecision::Counter,
            Some(profile_topup_cents.saturating_add(extra)),
            Some(format!(
                "Partner counters: add {} Vault Balance to close the gap",
                domain::format_usd_cents(extra)
            )),
        );
    }
    (
        PartnerDecision::Decline,
        None,
        Some("Partner declines: the offer is below their valuation".to_string()),
    )
}

/// Validates an offer request and computes partner valuations + decision.
#[allow(clippy::too_many_lines)]
pub(super) fn validate_and_quote(
    world: &crate::world::World,
    profile_id: &str,
    request: &ExchangeOfferRequest,
) -> Result<ValidatedRequest, WorldError> {
    validate_and_quote_inner(world, profile_id, request, false)
}

/// Bot/actor variant: validates against a finite venue account instead of a
/// profile, skipping contact-unlock gates while still enforcing finite cash,
/// item locks/ownership, commission and partner auto-decisions.
#[allow(clippy::too_many_lines)]
pub(super) fn validate_and_quote_actor(
    world: &crate::world::World,
    actor_id: &str,
    request: &ExchangeOfferRequest,
) -> Result<ValidatedRequest, WorldError> {
    validate_and_quote_inner(world, actor_id, request, true)
}

#[allow(clippy::too_many_lines)]
fn validate_and_quote_inner(
    world: &crate::world::World,
    profile_id: &str,
    request: &ExchangeOfferRequest,
    actor_mode: bool,
) -> Result<ValidatedRequest, WorldError> {
    if actor_mode {
        if world.profile(profile_id).is_some() {
            let profile = world
                .profile(profile_id)
                .ok_or(WorldError::ProfileNotFound)?;
            if profile.retired {
                return Err(WorldError::ProfileRetired);
            }
        } else if profile_id.trim().is_empty()
            || !world.venue_accounts.accounts.contains_key(profile_id)
        {
            return Err(WorldError::ProfileNotFound);
        }
    } else {
        let profile = world
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
    }
    if request.profile_topup_cents < 0 || request.partner_topup_cents < 0 {
        return Err(WorldError::InvalidAmount(
            "top-up amounts must not be negative".to_string(),
        ));
    }
    let has_give = !request.give_instances.is_empty()
        || !request.give_stacks.is_empty()
        || request.profile_topup_cents > 0;
    let has_receive = !request.receive_instances.is_empty()
        || !request.receive_stacks.is_empty()
        || request.partner_topup_cents > 0;
    if !has_give && !has_receive {
        return Err(WorldError::InvalidOffer(
            "offer must include items or a top-up on at least one side".to_string(),
        ));
    }
    let partner = resolve_partner(world, &request.partner_id, Some(profile_id))?;
    if !actor_mode
        && let Some(contact) = partner.contact
        && !world.contact_level(profile_id, contact).1
    {
        return Err(WorldError::ContactLocked {
            contact: contact.as_str().to_string(),
        });
    }
    if !partner.unlocked {
        return Err(WorldError::PartnerNotFound(request.partner_id.clone()));
    }
    check_instance_availability(world, profile_id, &request.give_instances)?;
    check_stack_availability(world, profile_id, &request.give_stacks)?;
    check_instance_availability(world, &partner.actor_id, &request.receive_instances)?;
    check_stack_availability(world, &partner.actor_id, &request.receive_stacks)?;

    let mut give_lines = Vec::new();
    let mut give_instance_value = Vec::new();
    for id in &request.give_instances {
        let instance =
            world
                .inventory
                .instances
                .get(id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                })?;
        let fvm = world.venue_unit_fvm_cents(&instance.sku, Some(id));
        let value = partner_line_value_cents(
            world,
            partner.model,
            &instance.sku,
            Some(id),
            1,
            PartnerItemSide::PartnerReceives,
        );
        give_instance_value.push(value);
        give_lines.push(ExchangeLineQuote {
            side: "give".to_string(),
            instance_id: Some(id.clone()),
            sku: instance.sku.clone(),
            display_name: world.catalog.display_name_for_sku(&instance.sku),
            qty: 1,
            fvm_cents: fvm,
            partner_value_cents: value,
        });
    }
    let mut give_stack_values = Vec::new();
    for line in &request.give_stacks {
        let fvm = world
            .venue_unit_fvm_cents(&line.sku, None)
            .saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX));
        let value = partner_line_value_cents_for_owner(
            world,
            partner.model,
            profile_id,
            &line.sku,
            None,
            line.qty,
            PartnerItemSide::PartnerReceives,
        );
        give_stack_values.push(value);
        give_lines.push(ExchangeLineQuote {
            side: "give".to_string(),
            instance_id: None,
            sku: line.sku.clone(),
            display_name: world.catalog.display_name_for_sku(&line.sku),
            qty: line.qty,
            fvm_cents: fvm,
            partner_value_cents: value,
        });
    }
    let mut receive_lines = Vec::new();
    let mut receive_instance_value = Vec::new();
    for id in &request.receive_instances {
        let instance =
            world
                .inventory
                .instances
                .get(id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                })?;
        let fvm = world.venue_unit_fvm_cents(&instance.sku, Some(id));
        let value = partner_line_value_cents(
            world,
            partner.model,
            &instance.sku,
            Some(id),
            1,
            PartnerItemSide::PartnerGives,
        );
        receive_instance_value.push(value);
        receive_lines.push(ExchangeLineQuote {
            side: "receive".to_string(),
            instance_id: Some(id.clone()),
            sku: instance.sku.clone(),
            display_name: world.catalog.display_name_for_sku(&instance.sku),
            qty: 1,
            fvm_cents: fvm,
            partner_value_cents: value,
        });
    }
    let mut receive_stack_values = Vec::new();
    for line in &request.receive_stacks {
        let fvm = world
            .venue_unit_fvm_cents(&line.sku, None)
            .saturating_mul(i64::try_from(line.qty).unwrap_or(i64::MAX));
        let value = partner_line_value_cents(
            world,
            partner.model,
            &line.sku,
            None,
            line.qty,
            PartnerItemSide::PartnerGives,
        );
        receive_stack_values.push(value);
        receive_lines.push(ExchangeLineQuote {
            side: "receive".to_string(),
            instance_id: None,
            sku: line.sku.clone(),
            display_name: world.catalog.display_name_for_sku(&line.sku),
            qty: line.qty,
            fvm_cents: fvm,
            partner_value_cents: value,
        });
    }
    let profile_gives_value_cents = give_instance_value
        .iter()
        .chain(give_stack_values.iter())
        .fold(0i64, |acc, value| acc.saturating_add(*value));
    let partner_gives_value_cents = receive_instance_value
        .iter()
        .chain(receive_stack_values.iter())
        .fold(0i64, |acc, value| acc.saturating_add(*value));
    let commission_bps = world.exchange_commission_bps();
    let commission_cents = exchange_commission_cents(
        partner_gives_value_cents,
        request.partner_topup_cents,
        commission_bps,
    );
    let has_items = !request.give_instances.is_empty()
        || !request.give_stacks.is_empty()
        || !request.receive_instances.is_empty()
        || !request.receive_stacks.is_empty();
    let (decision, counter_profile_topup_cents, reason) = partner_decision(
        partner.model,
        has_items,
        profile_gives_value_cents,
        partner_gives_value_cents,
        request.profile_topup_cents,
        request.partner_topup_cents,
    );
    let profile_required = request
        .profile_topup_cents
        .saturating_add(commission_cents)
        .saturating_sub(request.partner_topup_cents)
        .max(0);
    let profile_balance = world.venue_balance(profile_id, Wallet::Vault);
    let partner_balance = world.venue_balance(&partner.actor_id, Wallet::Vault);
    let expires_at_ms = world
        .world_time_ms
        .saturating_add(i64::try_from(world.rules.offer_expiry_ms).unwrap_or(43_200_000));
    let effective_preview_topup = if decision == super::state::PartnerDecision::Counter {
        counter_profile_topup_cents.unwrap_or(request.profile_topup_cents)
    } else {
        request.profile_topup_cents
    };
    let counterparty_label = crate::economy::public_actor_label(world, &partner.actor_id);
    let profile_balance_delta_cents = request
        .partner_topup_cents
        .saturating_sub(effective_preview_topup)
        .saturating_sub(commission_cents);
    let counterparty_balance_delta_cents =
        effective_preview_topup.saturating_sub(request.partner_topup_cents);
    let preview = ExchangePreview {
        partner,
        give_lines,
        receive_lines,
        profile_gives_value_cents,
        partner_gives_value_cents,
        commission_bps,
        commission_cents,
        profile_topup_cents: request.profile_topup_cents,
        partner_topup_cents: request.partner_topup_cents,
        profile_required_vault_cents: profile_required,
        partner_required_vault_cents: request.partner_topup_cents,
        profile_vault_balance_cents: profile_balance,
        partner_vault_balance_cents: partner_balance,
        profile_can_afford: profile_balance >= profile_required,
        partner_can_afford: partner_balance >= request.partner_topup_cents,
        items_valid: true,
        decision,
        counter_profile_topup_cents,
        reason,
        counterparty_label: Some(counterparty_label),
        profile_balance_delta_cents: Some(profile_balance_delta_cents),
        counterparty_balance_delta_cents: Some(counterparty_balance_delta_cents),
        expires_at_ms,
    };
    Ok(ValidatedRequest {
        preview,
        give_instance_value,
        give_stack_values,
        receive_instance_value,
        receive_stack_values,
    })
}
