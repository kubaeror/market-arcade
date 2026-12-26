//! Atomic Vault Shop trade execution with Vault-only top-up debit, house
//! accounting, stock/promo consumption, received-item acquisition metadata,
//! given-item Retail Book intake, ledger/tape/MIB/progress/notification hooks.

use std::collections::BTreeSet;

use domain::enums::{LockKind, TradePlatform, Venue, Wallet};
use domain::format_usd_cents;

use crate::error::WorldError;
use crate::inventory::{ItemInstance, SellPlan, StackTake};
use crate::ledger::LedgerKind;
use crate::market::OrderSide;
use crate::mib::MibSignal;
use crate::vault::state::HOUSE_RETAIL_ACTOR;

use super::plan::{GiveExec, PlannedShopTrade, plan_shop_trade};
use super::types::{
    ShopGivenStackResult, ShopReceiveLineView, ShopReceivedLineResult, ShopTradeRequest,
    ShopTradeResult, ShopTradeStackResult,
};

struct ReceiveInstancePlan {
    instance_id: String,
    sku: String,
    virtual_slot: Option<u32>,
    offer: Option<ItemInstance>,
    house_basis_cents: i64,
    unit_price_cents: i64,
    line_total_cents: i64,
    promo_id: Option<String>,
    normal_unit_price_cents: i64,
    promo_savings_cents: i64,
}

struct ReceiveStackPlan {
    sku: String,
    qty: u64,
    takes: Vec<StackTake>,
    virtual_qty: u64,
    house_basis_cents: i64,
    origin: String,
    unit_price_cents: i64,
    line_total_cents: i64,
    promo_id: Option<String>,
    normal_unit_price_cents: i64,
    promo_savings_cents: i64,
}

struct ReceiveBulkPlan {
    sku: String,
    qty: u64,
    offers: Vec<ItemInstance>,
    house_basis_cents: i64,
    unit_price_cents: i64,
    line_total_cents: i64,
    promo_id: Option<String>,
    normal_unit_price_cents: i64,
    promo_savings_cents: i64,
}

enum ReceiveExecPlan {
    Instance(Box<ReceiveInstancePlan>),
    Stack(ReceiveStackPlan),
    Bulk(ReceiveBulkPlan),
}

fn print_unit_price(line_value_cents: i64, qty: u64) -> i64 {
    if qty == 0 {
        return line_value_cents.max(1);
    }
    let qty_i = i64::try_from(qty).unwrap_or(i64::MAX).max(1);
    let value = line_value_cents.max(0);
    // Half-up division for display/tape per-unit valuation.
    value
        .saturating_add(qty_i / 2)
        .checked_div(qty_i)
        .unwrap_or(0)
        .max(1)
}

#[allow(clippy::too_many_lines)]
fn build_receive_plans(
    world: &crate::world::World,
    lines: &[ShopReceiveLineView],
) -> Result<Vec<ReceiveExecPlan>, WorldError> {
    let mut plans = Vec::with_capacity(lines.len());
    let reserved_instance_ids: BTreeSet<String> = lines
        .iter()
        .filter(|line| line.kind == "instance")
        .filter_map(|line| line.instance_id.clone())
        .collect();
    let mut used_offer_ids: BTreeSet<String> = BTreeSet::new();
    for line in lines {
        if line.kind == "instance" {
            let instance_id = line
                .instance_id
                .clone()
                .ok_or_else(|| WorldError::InvalidQty("missing receive instance id".to_string()))?;
            let lookup = world
                .vault_lookup_offer_instance(&instance_id)
                .ok_or_else(|| WorldError::VaultOutOfStock {
                    sku: line.sku.clone(),
                    requested: 1,
                    available: 0,
                })?;
            let is_virtual = !world.inventory.instances.contains_key(&instance_id);
            let (virtual_slot, offer, house_basis_cents) = if is_virtual {
                let (_, slot) =
                    crate::vault::virtual_stock::parse_virtual_instance_id(&instance_id)
                        .ok_or_else(|| WorldError::InstanceNotFound {
                            instance_id: instance_id.clone(),
                        })?;
                (
                    Some(slot),
                    Some(lookup.clone()),
                    lookup.cost_basis_cents.max(0),
                )
            } else {
                let owned_by_house = lookup.owner_id == HOUSE_RETAIL_ACTOR
                    && !lookup.is_escrowed()
                    && !lookup.is_collateral()
                    && !lookup.is_locked_for(world.world_time_ms, TradePlatform::NonMarket);
                if !owned_by_house {
                    return Err(WorldError::VaultOutOfStock {
                        sku: line.sku.clone(),
                        requested: 1,
                        available: 0,
                    });
                }
                (None, None, lookup.cost_basis_cents.max(0))
            };
            plans.push(ReceiveExecPlan::Instance(Box::new(ReceiveInstancePlan {
                instance_id,
                sku: line.sku.clone(),
                virtual_slot,
                offer,
                house_basis_cents,
                unit_price_cents: line.unit_price_cents,
                line_total_cents: line.line_total_cents,
                promo_id: line.promo_id.clone(),
                normal_unit_price_cents: line.normal_unit_price_cents,
                promo_savings_cents: line.promo_savings_cents,
            })));
        } else if line.kind == "bulk" {
            let offers: Vec<ItemInstance> = world
                .vault_available_offer_instances_at(&line.sku, world.world_time_ms)
                .into_iter()
                .filter(|offer| {
                    !reserved_instance_ids.contains(&offer.id)
                        && !used_offer_ids.contains(&offer.id)
                })
                .collect();
            let available = u64::try_from(offers.len()).unwrap_or(u64::MAX);
            if available < line.qty {
                return Err(WorldError::VaultOutOfStock {
                    sku: line.sku.clone(),
                    requested: line.qty,
                    available,
                });
            }
            let take = usize::try_from(line.qty).unwrap_or(usize::MAX);
            let selected: Vec<ItemInstance> = offers.into_iter().take(take).collect();
            for offer in &selected {
                used_offer_ids.insert(offer.id.clone());
            }
            let house_basis_cents = selected
                .iter()
                .map(|offer| offer.cost_basis_cents.max(0))
                .fold(0i64, i64::saturating_add);
            plans.push(ReceiveExecPlan::Bulk(ReceiveBulkPlan {
                sku: line.sku.clone(),
                qty: line.qty,
                offers: selected,
                house_basis_cents,
                unit_price_cents: line.unit_price_cents,
                line_total_cents: line.line_total_cents,
                promo_id: line.promo_id.clone(),
                normal_unit_price_cents: line.normal_unit_price_cents,
                promo_savings_cents: line.promo_savings_cents,
            }));
        } else {
            let (takes, virtual_qty) = if world.vault_virtual_stock_enabled() {
                world.vault_stack_supply_plan(&line.sku, line.qty)?
            } else {
                let takes = match world.plan_sell_house(
                    HOUSE_RETAIL_ACTOR,
                    &line.sku,
                    true,
                    line.qty,
                    None,
                )? {
                    SellPlan::Stacks(takes) => takes,
                    SellPlan::Instances(_) => Vec::new(),
                };
                (takes, 0)
            };
            let seed_price = world
                .catalog
                .sku(&line.sku)
                .map_or(1, |meta| meta.seed_price_cents.max(1));
            let house_basis_cents = takes
                .iter()
                .map(|take| take.cost_basis_cents)
                .fold(0i64, i64::saturating_add)
                .saturating_add(
                    i64::try_from(virtual_qty)
                        .unwrap_or(i64::MAX)
                        .saturating_mul(seed_price),
                );
            let take_origin = takes
                .first()
                .and_then(|take| world.inventory.stacks.get(&take.stack_id))
                .map(|stack| stack.effective_origin_source().to_string());
            let origin = match take_origin {
                Some(origin) if !origin.is_empty() => origin,
                _ if virtual_qty > 0 => "vault_initial".to_string(),
                _ => "vault".to_string(),
            };
            plans.push(ReceiveExecPlan::Stack(ReceiveStackPlan {
                sku: line.sku.clone(),
                qty: line.qty,
                takes,
                virtual_qty,
                house_basis_cents,
                origin,
                unit_price_cents: line.unit_price_cents,
                line_total_cents: line.line_total_cents,
                promo_id: line.promo_id.clone(),
                normal_unit_price_cents: line.normal_unit_price_cents,
                promo_savings_cents: line.promo_savings_cents,
            }));
        }
    }
    Ok(plans)
}

#[allow(clippy::too_many_lines)]
pub(super) fn execute_shop_trade_inner(
    world: &mut crate::world::World,
    profile_id: &str,
    request: &ShopTradeRequest,
    now_ms: i64,
) -> Result<ShopTradeResult, WorldError> {
    world.ensure_actor_can_act(profile_id)?;
    let PlannedShopTrade { preview, give_exec } = plan_shop_trade(world, profile_id, request)?;
    if preview.give_exceeds_receive {
        return Err(WorldError::InsufficientShopValue {
            give_value_cents: preview.give_value_cents,
            receive_value_cents: preview.receive_value_cents,
        });
    }
    if !preview.changed_lines.is_empty() {
        return Err(WorldError::ShopTradeConflict {
            changed_lines: preview.changed_lines,
            new_total_cents: preview.receive_value_cents,
            give_value_cents: preview.give_value_cents,
            required_topup_cents: preview.required_topup_cents,
        });
    }
    if preview.receive_value_cents <= 0 {
        return Err(WorldError::InvalidAmount(
            "shop trade receive total must be positive".to_string(),
        ));
    }
    if !preview.sufficient_balance {
        return Err(WorldError::InsufficientFunds {
            required_cents: preview.required_topup_cents,
            available_cents: preview.wallet_vault_cents,
        });
    }
    let receive_plans = build_receive_plans(world, &preview.receive_lines)?;
    // Preflight every SKU used by a tape print so no fallible print can run
    // after any mutation has started.
    for line in &preview.give_lines {
        if !world.market.seeds.contains_key(&line.sku) {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        }
    }
    for line in &preview.receive_lines {
        if !world.market.seeds.contains_key(&line.sku) {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        }
    }
    let mut mutated_skus = BTreeSet::new();
    let mut tape_entry_ids = Vec::new();
    let mut removed_instances = Vec::new();
    let mut removed_stacks = Vec::new();
    let mut purchased_instances = Vec::new();
    let mut purchased_stacks = Vec::new();
    let mut receive_results: Vec<ShopReceivedLineResult> = Vec::with_capacity(receive_plans.len());
    let mut give_progress: Vec<(String, i64, i64, Vec<String>)> = Vec::new();

    let balance_before_cents = world.venue_balance(profile_id, Wallet::Vault).max(0);
    let lock_until_ms = world.purchase_unlock_at_ms();
    let mut ledger_entry_id = 0u64;
    if preview.required_topup_cents > 0 {
        crate::economy::post_transfer(
            world,
            profile_id,
            crate::vault::state::HOUSE_TREASURY_ACTOR,
            Wallet::Vault,
            preview.required_topup_cents,
            LedgerKind::VaultPurchase,
            Some("vault_shop_trade".to_string()),
            "VAULT730 shop trade top-up",
            now_ms,
        )?;
        ledger_entry_id = world.next_ledger_id.saturating_sub(1);
    }
    let balance_after_cents = world.venue_balance(profile_id, Wallet::Vault);

    // Give side: transfer inventory into the house Retail Book, add retail
    // stock, record buyback-style tape/pedigree/MIB.
    for (view, exec) in preview.give_lines.iter().zip(give_exec) {
        mutated_skus.insert(view.sku.clone());
        match exec {
            GiveExec::Instance(give) => {
                let old_owner = world
                    .inventory
                    .instances
                    .get(&give.instance_id)
                    .map(|instance| instance.owner_id.clone());
                if let Some(old_owner_id) = old_owner.as_deref() {
                    world.record_supply_transfer(
                        &give.sku,
                        1,
                        old_owner_id,
                        HOUSE_RETAIL_ACTOR,
                        Some(&give.instance_id),
                    )?;
                }
                {
                    let instance = world
                        .inventory
                        .instances
                        .get_mut(&give.instance_id)
                        .ok_or_else(|| WorldError::InstanceNotFound {
                            instance_id: give.instance_id.clone(),
                        })?;
                    instance.preserve_origin_before_transfer();
                    instance.owner_id = HOUSE_RETAIL_ACTOR.to_string();
                    instance.escrow_order_id = None;
                    instance.collateral_id = None;
                    instance.acquired_at_ms = world.world_time_ms;
                    instance.apply_trade_lock(
                        Some(lock_until_ms),
                        Some(LockKind::Purchase),
                        TradePlatform::NonMarket.acquisition_lock_scope(),
                    );
                    instance.cost_basis_cents = give.line_value_cents;
                    instance.source = "vault_buyback".to_string();
                    instance.promo_purchase = false;
                    instance.locker_id = None;
                }
                if let Some(old_owner) = old_owner {
                    world
                        .inventory
                        .on_instance_owner_changed(&give.instance_id, &old_owner);
                }
                world.vault_adjust_stock(&give.sku, 1);
                let _ = world.record_public_trade_pedigree(
                    &give.instance_id,
                    Venue::VaultBuyback,
                    give.line_value_cents,
                    HOUSE_RETAIL_ACTOR,
                    profile_id,
                );
                let entry = world.record_venue_print(
                    &give.sku,
                    1,
                    give.line_value_cents,
                    give.line_value_cents,
                    Venue::VaultBuyback,
                    HOUSE_RETAIL_ACTOR,
                    profile_id,
                    OrderSide::Sell,
                    Vec::new(),
                    0,
                    now_ms,
                )?;
                world.add_vault_buyback_pressure(&give.sku, 1);
                tape_entry_ids.push(entry.id);
                world.emit_mib(MibSignal::SupplyChange {
                    sku: give.sku.clone(),
                    delta_qty: 1,
                    source: "vault_shop_trade".to_string(),
                    related_id: Some(give.instance_id.clone()),
                });
                removed_instances.push(give.instance_id.clone());
                let sources = if give.origin_source.is_empty() {
                    Vec::new()
                } else {
                    vec![give.origin_source.clone()]
                };
                give_progress.push((
                    give.sku.clone(),
                    give.line_value_cents,
                    give.cost_basis_cents,
                    sources,
                ));
            }
            GiveExec::Stack(give) => {
                let lots = world.apply_stack_plan(profile_id, &give.sku, &give.takes)?;
                let origin = lots
                    .first()
                    .map(|lot| lot.origin_source.as_str())
                    .filter(|origin| !origin.is_empty())
                    .or_else(|| {
                        give.origin_sources
                            .first()
                            .map(String::as_str)
                            .filter(|origin| !origin.is_empty())
                    })
                    .unwrap_or("vault");
                let house_stack_id = world.transfer_stack_with_metadata(
                    profile_id,
                    crate::inventory::StackMintSpec {
                        owner_id: HOUSE_RETAIL_ACTOR.to_string(),
                        sku: give.sku.clone(),
                        qty: give.qty,
                        cost_basis_total_cents: give.line_value_cents,
                        source: "vault_buyback".to_string(),
                        origin_source: origin.to_string(),
                        unlock_at_ms: Some(lock_until_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                        ..crate::inventory::StackMintSpec::default()
                    },
                )?;
                world.vault_adjust_stock(&give.sku, i64::try_from(give.qty).unwrap_or(i64::MAX));
                let entry = world.record_venue_print(
                    &give.sku,
                    give.qty,
                    print_unit_price(give.line_value_cents, give.qty),
                    give.line_value_cents,
                    Venue::VaultBuyback,
                    HOUSE_RETAIL_ACTOR,
                    profile_id,
                    OrderSide::Sell,
                    Vec::new(),
                    0,
                    now_ms,
                )?;
                world.add_vault_buyback_pressure(&give.sku, give.qty);
                tape_entry_ids.push(entry.id);
                world.emit_mib(MibSignal::SupplyChange {
                    sku: give.sku.clone(),
                    delta_qty: i64::try_from(give.qty).unwrap_or(i64::MAX),
                    source: "vault_shop_trade".to_string(),
                    related_id: Some(house_stack_id.clone()),
                });
                removed_stacks.push(ShopGivenStackResult {
                    sku: give.sku.clone(),
                    qty: give.qty,
                    line_value_cents: give.line_value_cents,
                    house_stack_id,
                });
                give_progress.push((
                    give.sku.clone(),
                    give.line_value_cents,
                    give.cost_basis_cents,
                    give.origin_sources,
                ));
            }
        }
    }

    // Receive side: deliver Vault stock with standard purchase locks, basis,
    // promo marker, auto-file, promo consumption, tape/MIB.
    let mut receive_house_basis_cents = 0i64;
    for (line, plan) in preview.receive_lines.iter().zip(receive_plans) {
        mutated_skus.insert(line.sku.clone());
        let result = match plan {
            ReceiveExecPlan::Instance(plan) => {
                receive_house_basis_cents =
                    receive_house_basis_cents.saturating_add(plan.house_basis_cents);
                let promo_purchase = plan.promo_id.is_some();
                let purchased_id = if let Some(slot) = plan.virtual_slot {
                    let offer =
                        plan.offer
                            .as_ref()
                            .ok_or_else(|| WorldError::InstanceNotFound {
                                instance_id: plan.instance_id.clone(),
                            })?;
                    let new_id = world.mint_virtual_purchase_instance(
                        profile_id,
                        offer,
                        plan.unit_price_cents,
                        lock_until_ms,
                        promo_purchase,
                    )?;
                    world.vault_sell_virtual_slot(&plan.sku, slot);
                    new_id
                } else {
                    let old_owner = world
                        .inventory
                        .instances
                        .get(&plan.instance_id)
                        .map(|instance| instance.owner_id.clone());
                    if let Some(old_owner_id) = old_owner.as_deref() {
                        world.record_supply_transfer(
                            &plan.sku,
                            1,
                            old_owner_id,
                            profile_id,
                            Some(&plan.instance_id),
                        )?;
                    }
                    {
                        let instance = world
                            .inventory
                            .instances
                            .get_mut(&plan.instance_id)
                            .ok_or_else(|| WorldError::InstanceNotFound {
                                instance_id: plan.instance_id.clone(),
                            })?;
                        instance.preserve_origin_before_transfer();
                        instance.owner_id = profile_id.to_string();
                        instance.escrow_order_id = None;
                        instance.collateral_id = None;
                        instance.acquired_at_ms = world.world_time_ms;
                        instance.apply_trade_lock(
                            Some(lock_until_ms),
                            Some(LockKind::Purchase),
                            TradePlatform::NonMarket.acquisition_lock_scope(),
                        );
                        instance.cost_basis_cents = plan.unit_price_cents;
                        instance.source = "vault".to_string();
                        instance.locker_id = None;
                        instance.promo_purchase = promo_purchase;
                    }
                    if let Some(old_owner) = old_owner {
                        world
                            .inventory
                            .on_instance_owner_changed(&plan.instance_id, &old_owner);
                    }
                    world.vault_adjust_stock(&plan.sku, -1);
                    plan.instance_id.clone()
                };
                let _ = world.record_public_trade_pedigree(
                    &purchased_id,
                    Venue::VaultRetail,
                    plan.unit_price_cents,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                );
                world.auto_file_instance(profile_id, &purchased_id);
                if let Some(promo_id) = &plan.promo_id {
                    world.consume_vault_promo(promo_id, 1);
                }
                let related = plan.promo_id.clone().map_or_else(Vec::new, |id| vec![id]);
                let entry = world.record_venue_print(
                    &plan.sku,
                    1,
                    plan.unit_price_cents,
                    plan.line_total_cents,
                    Venue::VaultRetail,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                    OrderSide::Buy,
                    related,
                    0,
                    now_ms,
                )?;
                tape_entry_ids.push(entry.id);
                world.emit_mib(MibSignal::SupplyChange {
                    sku: plan.sku.clone(),
                    delta_qty: -1,
                    source: "vault_retail".to_string(),
                    related_id: Some(purchased_id.clone()),
                });
                world.record_vault_sale_sample(&plan.sku, 1);
                world.record_vault_price_history(
                    &plan.sku,
                    plan.unit_price_cents,
                    None,
                    plan.promo_id.clone(),
                );
                purchased_instances.push(purchased_id.clone());
                let (promo_remaining, promo_limit) =
                    promo_after_state(world, plan.promo_id.as_deref());
                ShopReceivedLineResult {
                    index: line.index,
                    kind: "instance".to_string(),
                    instance_id: Some(purchased_id),
                    stack_id: None,
                    sku: plan.sku,
                    qty: 1,
                    normal_unit_price_cents: plan.normal_unit_price_cents,
                    unit_price_cents: plan.unit_price_cents,
                    promo_savings_cents: plan.promo_savings_cents,
                    line_total_cents: plan.line_total_cents,
                    promo_id: plan.promo_id,
                    promo_discount_bps: line.promo_discount_bps,
                    promo_remaining_qty: promo_remaining,
                    promo_qty_limit: promo_limit,
                }
            }
            ReceiveExecPlan::Bulk(plan) => {
                receive_house_basis_cents =
                    receive_house_basis_cents.saturating_add(plan.house_basis_cents);
                let promo_purchase = plan.promo_id.is_some();
                let mut first_purchased_id: Option<String> = None;
                for offer in &plan.offers {
                    let purchased_id = if world.inventory.instances.contains_key(&offer.id) {
                        let instance_id = offer.id.clone();
                        let old_owner = {
                            let instance =
                                world.inventory.instances.get(&instance_id).ok_or_else(|| {
                                    WorldError::InstanceNotFound {
                                        instance_id: instance_id.clone(),
                                    }
                                })?;
                            if instance.owner_id != HOUSE_RETAIL_ACTOR
                                || instance.is_escrowed()
                                || instance
                                    .is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
                            {
                                return Err(WorldError::VaultOutOfStock {
                                    sku: plan.sku.clone(),
                                    requested: plan.qty,
                                    available: 0,
                                });
                            }
                            instance.owner_id.clone()
                        };
                        world.record_supply_transfer(
                            &plan.sku,
                            1,
                            &old_owner,
                            profile_id,
                            Some(&instance_id),
                        )?;
                        {
                            let instance =
                                world.inventory.instances.get_mut(&instance_id).ok_or_else(
                                    || WorldError::InstanceNotFound {
                                        instance_id: instance_id.clone(),
                                    },
                                )?;
                            instance.preserve_origin_before_transfer();
                            instance.owner_id = profile_id.to_string();
                            instance.escrow_order_id = None;
                            instance.collateral_id = None;
                            instance.acquired_at_ms = world.world_time_ms;
                            instance.apply_trade_lock(
                                Some(lock_until_ms),
                                Some(LockKind::Purchase),
                                TradePlatform::NonMarket.acquisition_lock_scope(),
                            );
                            instance.cost_basis_cents = plan.unit_price_cents;
                            instance.source = "vault".to_string();
                            instance.locker_id = None;
                            instance.promo_purchase = promo_purchase;
                        }
                        world
                            .inventory
                            .on_instance_owner_changed(&instance_id, &old_owner);
                        world.vault_adjust_stock(&plan.sku, -1);
                        instance_id
                    } else {
                        let (_, slot) =
                            crate::vault::virtual_stock::parse_virtual_instance_id(&offer.id)
                                .ok_or_else(|| WorldError::InstanceNotFound {
                                    instance_id: offer.id.clone(),
                                })?;
                        let new_id = world.mint_virtual_purchase_instance(
                            profile_id,
                            offer,
                            plan.unit_price_cents,
                            lock_until_ms,
                            promo_purchase,
                        )?;
                        world.vault_sell_virtual_slot(&plan.sku, slot);
                        new_id
                    };
                    let _ = world.record_public_trade_pedigree(
                        &purchased_id,
                        Venue::VaultRetail,
                        plan.unit_price_cents,
                        profile_id,
                        HOUSE_RETAIL_ACTOR,
                    );
                    world.auto_file_instance(profile_id, &purchased_id);
                    if first_purchased_id.is_none() {
                        first_purchased_id = Some(purchased_id.clone());
                    }
                    purchased_instances.push(purchased_id);
                }
                if let Some(promo_id) = &plan.promo_id {
                    world.consume_vault_promo(promo_id, plan.qty);
                }
                let related = plan.promo_id.clone().map_or_else(Vec::new, |id| vec![id]);
                let entry = world.record_venue_print(
                    &plan.sku,
                    plan.qty,
                    plan.unit_price_cents,
                    plan.line_total_cents,
                    Venue::VaultRetail,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                    OrderSide::Buy,
                    related,
                    0,
                    now_ms,
                )?;
                tape_entry_ids.push(entry.id);
                world.emit_mib(MibSignal::SupplyChange {
                    sku: plan.sku.clone(),
                    delta_qty: -i64::try_from(plan.qty).unwrap_or(i64::MAX),
                    source: "vault_retail".to_string(),
                    related_id: first_purchased_id,
                });
                world.record_vault_sale_sample(&plan.sku, plan.qty);
                world.record_vault_price_history(
                    &plan.sku,
                    plan.unit_price_cents,
                    None,
                    plan.promo_id.clone(),
                );
                let (promo_remaining, promo_limit) =
                    promo_after_state(world, plan.promo_id.as_deref());
                ShopReceivedLineResult {
                    index: line.index,
                    kind: "bulk".to_string(),
                    instance_id: None,
                    stack_id: None,
                    sku: plan.sku,
                    qty: plan.qty,
                    normal_unit_price_cents: plan.normal_unit_price_cents,
                    unit_price_cents: plan.unit_price_cents,
                    promo_savings_cents: plan.promo_savings_cents,
                    line_total_cents: plan.line_total_cents,
                    promo_id: plan.promo_id,
                    promo_discount_bps: line.promo_discount_bps,
                    promo_remaining_qty: promo_remaining,
                    promo_qty_limit: promo_limit,
                }
            }
            ReceiveExecPlan::Stack(plan) => {
                receive_house_basis_cents =
                    receive_house_basis_cents.saturating_add(plan.house_basis_cents);
                let promo_purchase = plan.promo_id.is_some();
                let concrete_qty = plan
                    .takes
                    .iter()
                    .map(|take| take.qty)
                    .fold(0u64, u64::saturating_add);
                world.apply_stack_plan(HOUSE_RETAIL_ACTOR, &plan.sku, &plan.takes)?;
                let locker_id =
                    world.resolve_auto_file_stack_locker(profile_id, &plan.sku, "vault");
                let stack_id = world.deliver_stack_sale_with_metadata(
                    HOUSE_RETAIL_ACTOR,
                    crate::inventory::StackMintSpec {
                        owner_id: profile_id.to_string(),
                        sku: plan.sku.clone(),
                        qty: plan.qty,
                        cost_basis_total_cents: plan.line_total_cents,
                        source: "vault".to_string(),
                        origin_source: plan.origin.clone(),
                        unlock_at_ms: Some(lock_until_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                        locker_id,
                        promo_purchase,
                        ..crate::inventory::StackMintSpec::default()
                    },
                    concrete_qty,
                )?;
                world.vault_record_virtual_stack_sale(&plan.sku, plan.virtual_qty);
                world.vault_adjust_stock(&plan.sku, -i64::try_from(plan.qty).unwrap_or(i64::MAX));
                if let Some(promo_id) = &plan.promo_id {
                    world.consume_vault_promo(promo_id, plan.qty);
                }
                let related = plan.promo_id.clone().map_or_else(Vec::new, |id| vec![id]);
                let entry = world.record_venue_print(
                    &plan.sku,
                    plan.qty,
                    plan.unit_price_cents,
                    plan.line_total_cents,
                    Venue::VaultRetail,
                    profile_id,
                    HOUSE_RETAIL_ACTOR,
                    OrderSide::Buy,
                    related,
                    0,
                    now_ms,
                )?;
                tape_entry_ids.push(entry.id);
                world.emit_mib(MibSignal::SupplyChange {
                    sku: plan.sku.clone(),
                    delta_qty: -i64::try_from(plan.qty).unwrap_or(i64::MAX),
                    source: "vault_retail".to_string(),
                    related_id: Some(stack_id.clone()),
                });
                world.record_vault_sale_sample(&plan.sku, plan.qty);
                world.record_vault_price_history(
                    &plan.sku,
                    plan.unit_price_cents,
                    None,
                    plan.promo_id.clone(),
                );
                purchased_stacks.push(ShopTradeStackResult {
                    stack_id: stack_id.clone(),
                    sku: plan.sku.clone(),
                    qty: plan.qty,
                    unit_price_cents: plan.unit_price_cents,
                    total_cents: plan.line_total_cents,
                });
                let (promo_remaining, promo_limit) =
                    promo_after_state(world, plan.promo_id.as_deref());
                ShopReceivedLineResult {
                    index: line.index,
                    kind: "stack".to_string(),
                    instance_id: None,
                    stack_id: Some(stack_id),
                    sku: plan.sku,
                    qty: plan.qty,
                    normal_unit_price_cents: plan.normal_unit_price_cents,
                    unit_price_cents: plan.unit_price_cents,
                    promo_savings_cents: plan.promo_savings_cents,
                    line_total_cents: plan.line_total_cents,
                    promo_id: plan.promo_id,
                    promo_discount_bps: line.promo_discount_bps,
                    promo_remaining_qty: promo_remaining,
                    promo_qty_limit: promo_limit,
                }
            }
        };
        receive_results.push(result);
    }

    // House accounting: sale credits receive value/cost, in-kind give credit
    // is booked as Retail Book acquisition so net cash/reserve equals top-up.
    world.house_record_sale(
        preview.receive_value_cents,
        receive_house_basis_cents,
        preview.receive_item_count,
    );
    world.house_record_buyback(preview.give_value_cents, preview.give_item_count);
    if preview.required_topup_cents > 0 {
        world.emit_mib(MibSignal::CapitalFlow {
            profile_id: Some(profile_id.to_string()),
            wallet: Wallet::Vault,
            amount_cents: preview.required_topup_cents,
            direction: "outflow".to_string(),
            source: "vault_shop_trade".to_string(),
        });
    }

    // Progression, contact trust and XP (bounded).
    {
        use crate::progression::events::ProgressEvent;
        use domain::enums::ObjectiveKind;
        for line in &preview.receive_lines {
            let mut purchase = ProgressEvent::new(ObjectiveKind::VaultPurchase, line.qty);
            purchase.sku = Some(line.sku.clone());
            purchase.venue = Some("vault_retail".to_string());
            purchase.source = Some("vault".to_string());
            purchase.promo = line.promo_id.is_some();
            purchase.value_cents = line.line_total_cents;
            purchase.at_ms = Some(now_ms);
            world.record_progress_event(profile_id, purchase);
            let mut trade = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
            trade.sku = Some(line.sku.clone());
            trade.venue = Some("vault_retail".to_string());
            trade.source = Some("vault".to_string());
            trade.value_cents = line.line_total_cents;
            trade.at_ms = Some(now_ms);
            world.record_progress_event(profile_id, trade);
            let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
            volume.sku = Some(line.sku.clone());
            volume.venue = Some("vault_retail".to_string());
            volume.source = Some("vault".to_string());
            volume.value_cents = line.line_total_cents;
            volume.at_ms = Some(now_ms);
            world.record_progress_event(profile_id, volume);
        }
        for (sku, line_value, basis, sources) in &give_progress {
            let mut realized = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
            realized.sku = Some(sku.clone());
            realized.venue = Some("vault_buyback".to_string());
            realized.source = sources.first().cloned();
            realized.sources.clone_from(sources);
            realized.realized_cents = line_value.saturating_sub(*basis);
            realized.at_ms = Some(now_ms);
            world.record_progress_event(profile_id, realized);
        }
        let _ = crate::progression::armory::earn_profile_xp(
            world,
            profile_id,
            "trade",
            crate::progression::armory::XP_VAULT_TRADE,
            now_ms,
        );
        crate::progression::contacts::grant_service_trust(
            world,
            profile_id,
            domain::enums::ContactId::MinaPark,
            crate::progression::contacts::TRUST_XP_VAULT_TRADE,
            "vault_shop_trade",
            now_ms,
        );
    }

    let mut mutated_categories = BTreeSet::new();
    for sku in &mutated_skus {
        let _ = world.refresh_vault_intake_sku(sku, world.world_time_ms);
        if let Some(meta) = world.catalog.sku(sku) {
            mutated_categories.insert(meta.category.clone());
        }
    }
    for category in mutated_categories {
        let _ = world.refresh_vault_category_state(&category);
    }
    let _ = world.refresh_profile_inventory_fvm(profile_id);
    {
        let world_time_ms = world.world_time_ms;
        if let Some(profile) = world.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "vault_shop_trade",
                "VAULT730 shop trade complete",
                &format!(
                    "Received {} item(s), gave {} item(s); paid {} top-up; Vault Balance {}.",
                    preview.receive_item_count,
                    preview.give_item_count,
                    format_usd_cents(preview.required_topup_cents),
                    format_usd_cents(balance_after_cents)
                ),
            );
            profile.push_journal(
                now_ms,
                world_time_ms,
                "vault_shop_trade",
                &format!(
                    "VAULT730 shop trade: paid {}, gave {}, received {}",
                    format_usd_cents(preview.required_topup_cents),
                    format_usd_cents(preview.give_value_cents),
                    format_usd_cents(preview.receive_value_cents)
                ),
            );
        }
    }
    world.revision = world.revision.saturating_add(1);
    let counterparty_label =
        crate::economy::public_actor_label(world, crate::vault::state::HOUSE_TREASURY_ACTOR);
    Ok(ShopTradeResult {
        give_lines: preview.give_lines,
        receive_lines: receive_results,
        give_value_cents: preview.give_value_cents,
        receive_value_cents: preview.receive_value_cents,
        promo_savings_cents: preview.promo_savings_cents,
        required_topup_cents: preview.required_topup_cents,
        balance_before_cents,
        balance_after_cents,
        ledger_entry_id,
        lock_until_ms,
        tape_entry_ids,
        purchased_instances,
        purchased_stacks,
        removed_instances,
        removed_stacks,
        give_item_count: preview.give_item_count,
        receive_item_count: preview.receive_item_count,
        message: format!(
            "Traded {} give item(s) for {} receive item(s)",
            preview.give_item_count, preview.receive_item_count
        ),
        counterparty_label: Some(counterparty_label),
        profile_balance_delta_cents: Some(preview.required_topup_cents.saturating_neg()),
        counterparty_balance_delta_cents: Some(preview.required_topup_cents),
    })
}

fn promo_after_state(
    world: &crate::world::World,
    promo_id: Option<&str>,
) -> (Option<u64>, Option<u64>) {
    let Some(id) = promo_id else {
        return (None, None);
    };
    world
        .vault
        .promos
        .iter()
        .find(|promo| promo.id == id)
        .map_or((None, None), |promo| {
            (Some(promo.remaining()), Some(promo.qty_limit))
        })
}

impl crate::world::World {
    /// Executes a Vault Shop trade: revalidates all lines/prices/promos/stock/
    /// balance up front, debits only the Vault Balance top-up, moves given
    /// items into the house Retail Book, delivers received items with Vault
    /// purchase metadata and records accounting/tape/MIB/progress hooks.
    ///
    /// Invalid stock/promo lines are reported as `shop_trade_conflict` with
    /// `changed_lines` (external contract). The atomicity guarantee for the
    /// HTTP API comes from the server running this method on a trial world
    /// clone and committing only on `Ok`; this engine method mutates in place
    /// once the debit/top-up starts, so direct callers that need rollback on a
    /// late failure must likewise execute against a clone/trial.
    ///
    /// # Errors
    ///
    /// Returns validation, `insufficient_shop_value`, `shop_trade_conflict`,
    /// stock/funds/ownership/lock/tradability errors. Failed server calls
    /// leave persisted state unchanged via the trial clone.
    pub fn execute_shop_trade(
        &mut self,
        profile_id: &str,
        request: &ShopTradeRequest,
        now_ms: i64,
    ) -> Result<ShopTradeResult, WorldError> {
        execute_shop_trade_inner(self, profile_id, request, now_ms)
    }
}
