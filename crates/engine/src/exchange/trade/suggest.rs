//! Server-authoritative Trade upgrade suggestions ("What you can get" /
//! "Trade up to") for a selected give basket + Vault top-up budget.

use domain::enums::TradePlatform;
use std::collections::BTreeSet;

use domain::enums::Wallet;
use serde::{Deserialize, Serialize};

use super::budget::actor_trade_items;
use super::types::TradeInventoryItem;
use crate::error::WorldError;
use crate::exchange::partners::{
    PartnerItemSide, partner_line_value_cents, partner_line_value_cents_for_owner, resolve_partner,
};
use crate::exchange::state::{ExchangeLineQuote, PartnerDecision, PartnerModel, PartnerRef};
use crate::valuation::mul_div_sat;
use crate::venues::StackLine;

/// Request for `POST /api/exchange/trade/suggest`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeSuggestRequest {
    /// Partner id (default `trade_desk`).
    #[serde(default, alias = "partner_id")]
    pub partner: Option<String>,
    /// Unique instances the profile gives.
    #[serde(default)]
    pub give_instances: Vec<String>,
    /// Stack lines the profile gives.
    #[serde(default)]
    pub give_stacks: Vec<StackLine>,
    /// Optional max Vault top-up budget in cents (defaults to viewer Vault balance).
    #[serde(default)]
    pub budget_cents: Option<i64>,
    /// Whether top-up suggestions are allowed (default true).
    #[serde(default)]
    pub include_topup: Option<bool>,
    /// Maximum suggestions per list (default 6, clamped 1..=20).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// One server-ranked receive combination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeSuggestion {
    /// `single`, `bundle` or `upgrade`.
    pub kind: String,
    /// Receive instance ids.
    pub receive_instances: Vec<String>,
    /// Receive stack lines.
    pub receive_stacks: Vec<StackLine>,
    /// Receive lines quoted by the partner valuation model.
    pub receive_lines: Vec<ExchangeLineQuote>,
    /// Full card rows for the receive items.
    pub receive_items: Vec<TradeInventoryItem>,
    /// Partner valuation of the receive side in cents.
    pub partner_value_cents: i64,
    /// Partner valuation of the give side in cents.
    pub give_value_cents: i64,
    /// Exchange commission in cents at the current rate.
    pub commission_cents: i64,
    /// Minimal profile Vault top-up the partner requires for auto-accept.
    pub profile_topup_cents: i64,
    /// Profile Vault required (top-up + commission).
    pub profile_required_vault_cents: i64,
    /// Viewer Vault Balance after settling the offer.
    pub vault_balance_after_cents: i64,
    /// Partner decision (`accept` or `manual`).
    pub decision: PartnerDecision,
    /// Share of `give value + top-up budget` consumed by the receive value (bps).
    pub fit_bps: i64,
    /// Value gain versus the give side in bps.
    pub score: i64,
    /// Whether a positive top-up is needed.
    pub topup_needed: bool,
}

/// Response of `POST /api/exchange/trade/suggest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeSuggestResponse {
    /// Resolved partner descriptor.
    pub partner: PartnerRef,
    /// Partner valuation of the give side in cents.
    pub give_value_cents: i64,
    /// Exchange commission rate in bps.
    pub commission_bps: i64,
    /// Effective budget balance in cents (viewer Vault Balance for profiles,
    /// top-up budget for anonymous callers).
    pub vault_balance_cents: i64,
    /// Effective top-up budget in cents.
    pub topup_budget_cents: i64,
    /// Give value plus top-up budget in cents.
    pub total_budget_cents: i64,
    /// Whether top-ups were allowed.
    pub include_topup: bool,
    /// Ranked affordable receive combinations.
    pub suggestions: Vec<TradeSuggestion>,
    /// Ranked strict upgrades (`partner_value_cents > give_value_cents`).
    pub upgrade_targets: Vec<TradeSuggestion>,
}

struct Candidate {
    item: TradeInventoryItem,
    value: i64,
}

fn validate_give(
    world: &crate::world::World,
    viewer: Option<&str>,
    partner: &PartnerRef,
    request: &TradeSuggestRequest,
) -> Result<i64, WorldError> {
    if request.give_instances.is_empty() && request.give_stacks.is_empty() {
        return Err(WorldError::InvalidOffer(
            "select at least one give item to generate suggestions".to_string(),
        ));
    }
    let now = world.world_time_ms;
    let mut seen = BTreeSet::new();
    let mut total = 0i64;
    for id in &request.give_instances {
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
        if let Some(owner) = viewer {
            if instance.owner_id != owner || instance.is_escrowed() {
                return Err(WorldError::InsufficientItems {
                    sku: instance.sku.clone(),
                    requested: 1,
                    available: 0,
                });
            }
            if instance.is_collateral() {
                return Err(WorldError::CollateralLocked {
                    item_id: id.clone(),
                });
            }
        } else if instance.is_escrowed() {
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
        world.ensure_sku_tradable(&instance.sku)?;
        total = total.saturating_add(partner_line_value_cents(
            world,
            partner.model,
            &instance.sku,
            Some(id),
            1,
            PartnerItemSide::PartnerReceives,
        ));
    }
    let mut stack_totals = std::collections::BTreeMap::<String, u64>::new();
    for line in &request.give_stacks {
        if line.qty == 0 {
            return Err(WorldError::InvalidQty(
                "stack line quantity must be positive".to_string(),
            ));
        }
        let Some(meta) = world.catalog.sku(&line.sku) else {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        };
        world.ensure_sku_tradable(&line.sku)?;
        if !meta.stackable {
            return Err(WorldError::InvalidOffer(format!(
                "`{}` is not stackable",
                line.sku
            )));
        }
        *stack_totals.entry(line.sku.clone()).or_insert(0) += line.qty;
        let owner = viewer.unwrap_or_default();
        total = total.saturating_add(partner_line_value_cents_for_owner(
            world,
            partner.model,
            owner,
            &line.sku,
            None,
            line.qty,
            PartnerItemSide::PartnerReceives,
        ));
    }
    if let Some(owner) = viewer {
        for (sku, qty) in stack_totals {
            let plan =
                world.plan_sell_for(TradePlatform::NonMarket, owner, &sku, true, qty, None)?;
            if plan.qty() != qty {
                return Err(WorldError::InsufficientItems {
                    sku,
                    requested: qty,
                    available: 0,
                });
            }
        }
    }
    Ok(total)
}

fn lines_for(
    item: &TradeInventoryItem,
    qty: u64,
) -> (Vec<String>, Vec<StackLine>, Vec<ExchangeLineQuote>) {
    if item.kind == "stack" {
        (
            Vec::new(),
            vec![StackLine {
                sku: item.sku.clone(),
                qty,
            }],
            vec![ExchangeLineQuote {
                side: "receive".to_string(),
                instance_id: None,
                sku: item.sku.clone(),
                display_name: (!item.name.trim().is_empty() && item.name.trim() != item.sku)
                    .then(|| item.name.clone()),
                qty,
                fvm_cents: item
                    .fvm_cents
                    .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
                partner_value_cents: item
                    .partner_value_cents
                    .saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
            }],
        )
    } else {
        (
            item.instance_id.iter().cloned().collect(),
            Vec::new(),
            vec![ExchangeLineQuote {
                side: "receive".to_string(),
                instance_id: item.instance_id.clone(),
                sku: item.sku.clone(),
                display_name: (!item.name.trim().is_empty() && item.name.trim() != item.sku)
                    .then(|| item.name.clone()),
                qty: 1,
                fvm_cents: item.fvm_cents,
                partner_value_cents: item.partner_value_cents,
            }],
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn build_suggestion(
    kind: &str,
    chosen: &[(&Candidate, u64)],
    partner_model: PartnerModel,
    commission_bps: i64,
    give_value_cents: i64,
    vault_balance_cents: i64,
    topup_budget_cents: i64,
    include_topup: bool,
) -> Option<TradeSuggestion> {
    let partner_value_cents = chosen
        .iter()
        .map(|(candidate, qty)| {
            candidate
                .value
                .saturating_mul(i64::try_from(*qty).unwrap_or(i64::MAX))
        })
        .fold(0i64, i64::saturating_add);
    if partner_value_cents <= 0 {
        return None;
    }
    // Suggestions only receive partner items (no partner cash top-up leg);
    // use the shared Exchange commission helper so the base rule stays in one
    // place.
    let commission_cents = crate::exchange::offer_quote::exchange_commission_cents(
        partner_value_cents,
        0,
        commission_bps,
    );
    let (profile_topup_cents, decision) = if partner_model == PartnerModel::Profile {
        (0i64, PartnerDecision::Manual)
    } else {
        let margin = partner_model.margin_bps().max(0);
        let required = mul_div_sat(partner_value_cents, 10_000 + margin, 10_000);
        (
            required.saturating_sub(give_value_cents).max(0),
            PartnerDecision::Accept,
        )
    };
    if !include_topup && profile_topup_cents > 0 {
        return None;
    }
    if profile_topup_cents > topup_budget_cents {
        return None;
    }
    let required_vault = profile_topup_cents.saturating_add(commission_cents);
    if required_vault > vault_balance_cents {
        return None;
    }
    let total_budget = give_value_cents.saturating_add(topup_budget_cents).max(1);
    let fit_bps = mul_div_sat(partner_value_cents, 10_000, total_budget).clamp(0, 10_000);
    let score = if give_value_cents > 0 {
        mul_div_sat(
            partner_value_cents.saturating_sub(give_value_cents),
            10_000,
            give_value_cents,
        )
    } else {
        i64::from(partner_value_cents > 0) * 10_000
    };
    let mut receive_instances = Vec::new();
    let mut receive_stacks = Vec::new();
    let mut receive_lines = Vec::new();
    let mut receive_items = Vec::new();
    for (candidate, qty) in chosen {
        let (instances, stacks, lines) = lines_for(&candidate.item, *qty);
        receive_instances.extend(instances);
        receive_stacks.extend(stacks);
        receive_lines.extend(lines);
        let mut row = candidate.item.clone();
        if row.kind == "stack" {
            row.qty = *qty;
        }
        receive_items.push(row);
    }
    Some(TradeSuggestion {
        kind: kind.to_string(),
        receive_instances,
        receive_stacks,
        receive_lines,
        receive_items,
        partner_value_cents,
        give_value_cents,
        commission_cents,
        profile_topup_cents,
        profile_required_vault_cents: required_vault,
        vault_balance_after_cents: vault_balance_cents.saturating_sub(required_vault),
        decision,
        fit_bps,
        score,
        topup_needed: profile_topup_cents > 0,
    })
}

fn signature(suggestion: &TradeSuggestion) -> String {
    let instances = suggestion.receive_instances.join(",");
    let stacks: Vec<String> = suggestion
        .receive_stacks
        .iter()
        .map(|line| format!("{}x{}", line.sku, line.qty))
        .collect();
    format!("{instances}|{}", stacks.join(","))
}

/// Computes deterministic, server-priced receive suggestions for a give
/// basket and optional topled budget. Never trusts client totals.
///
/// # Errors
///
/// Returns structured partner/profile/item/validation errors.
#[allow(clippy::too_many_lines)]
pub fn suggest_trade_offers(
    world: &crate::world::World,
    viewer: Option<&str>,
    request: &TradeSuggestRequest,
) -> Result<TradeSuggestResponse, WorldError> {
    if let Some(budget) = request.budget_cents
        && budget < 0
    {
        return Err(WorldError::InvalidAmount(
            "budget_cents must not be negative".to_string(),
        ));
    }
    let partner_id = request
        .partner
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("trade_desk");
    let partner = resolve_partner(world, partner_id, viewer)?;
    if !partner.unlocked {
        return Err(WorldError::PartnerNotFound(partner_id.to_string()));
    }
    let give_value_cents = validate_give(world, viewer, &partner, request)?;
    let vault_balance_cents = viewer.map_or(0, |profile| {
        world.venue_balance(profile, Wallet::Vault).max(0)
    });
    let include_topup = request.include_topup.unwrap_or(true);
    let topup_budget_cents = if !include_topup {
        0
    } else if let Some(budget) = request.budget_cents {
        if viewer.is_some() {
            budget.min(vault_balance_cents)
        } else {
            budget
        }
    } else {
        vault_balance_cents
    };
    let effective_balance = if viewer.is_some() {
        vault_balance_cents
    } else {
        topup_budget_cents
    };
    let limit = request.limit.unwrap_or(6).clamp(1, 20);
    let commission_bps = world.exchange_commission_bps();

    let raw_items = actor_trade_items(
        world,
        &partner,
        &partner.actor_id,
        PartnerItemSide::PartnerGives,
        viewer,
        false,
    );
    let mut candidates: Vec<Candidate> = raw_items
        .into_iter()
        .filter(|item| !item.locked && item.partner_value_cents > 0)
        .map(|item| Candidate {
            value: item.partner_value_cents,
            item,
        })
        .collect();
    candidates.sort_by(|a, b| {
        b.value
            .cmp(&a.value)
            .then_with(|| a.item.kind.cmp(&b.item.kind))
            .then_with(|| a.item.sku.cmp(&b.item.sku))
            .then_with(|| a.item.instance_id.cmp(&b.item.instance_id))
    });

    let mut all: Vec<TradeSuggestion> = Vec::new();
    let mut seen = BTreeSet::new();
    for candidate in &candidates {
        if let Some(suggestion) = build_suggestion(
            "single",
            &[(candidate, 1)],
            partner.model,
            commission_bps,
            give_value_cents,
            effective_balance,
            topup_budget_cents,
            include_topup,
        ) && seen.insert(signature(&suggestion))
        {
            all.push(suggestion);
        }
    }
    // Deterministic two-item bundles: pair each of the top expensive singles
    // with the cheapest complementary item that still fits the budget.
    let mut by_value_asc: Vec<&Candidate> = candidates.iter().collect();
    by_value_asc.sort_by(|a, b| {
        a.value
            .cmp(&b.value)
            .then_with(|| a.item.sku.cmp(&b.item.sku))
            .then_with(|| a.item.instance_id.cmp(&b.item.instance_id))
    });
    let mut top_for_bundles: Vec<&Candidate> = candidates.iter().take(24).collect();
    top_for_bundles.sort_by(|a, b| {
        b.value
            .cmp(&a.value)
            .then_with(|| a.item.sku.cmp(&b.item.sku))
            .then_with(|| a.item.instance_id.cmp(&b.item.instance_id))
    });
    for first in top_for_bundles.iter().take(12) {
        for second in &by_value_asc {
            if first.item.kind == "instance"
                && second.item.kind == "instance"
                && first.item.instance_id == second.item.instance_id
            {
                continue;
            }
            if first.item.kind == "stack"
                && second.item.kind == "stack"
                && first.item.sku == second.item.sku
            {
                continue;
            }
            if let Some(suggestion) = build_suggestion(
                "bundle",
                &[(first, 1), (second, 1)],
                partner.model,
                commission_bps,
                give_value_cents,
                effective_balance,
                topup_budget_cents,
                include_topup,
            ) {
                if seen.insert(signature(&suggestion)) {
                    all.push(suggestion);
                }
                break;
            }
        }
    }
    all.sort_by(|a, b| {
        b.fit_bps
            .cmp(&a.fit_bps)
            .then_with(|| a.profile_topup_cents.cmp(&b.profile_topup_cents))
            .then_with(|| b.partner_value_cents.cmp(&a.partner_value_cents))
            .then_with(|| signature(a).cmp(&signature(b)))
    });
    let mut upgrade_targets: Vec<TradeSuggestion> = all
        .iter()
        .filter(|suggestion| suggestion.partner_value_cents > give_value_cents)
        .take(limit)
        .cloned()
        .collect();
    for target in &mut upgrade_targets {
        target.kind = "upgrade".to_string();
    }
    upgrade_targets.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.profile_topup_cents.cmp(&b.profile_topup_cents))
            .then_with(|| signature(a).cmp(&signature(b)))
    });
    all.truncate(limit);
    Ok(TradeSuggestResponse {
        partner,
        give_value_cents,
        commission_bps,
        vault_balance_cents: effective_balance,
        topup_budget_cents,
        total_budget_cents: give_value_cents.saturating_add(topup_budget_cents),
        include_topup,
        suggestions: all,
        upgrade_targets,
    })
}
