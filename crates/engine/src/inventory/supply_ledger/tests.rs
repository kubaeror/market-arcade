use super::*;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use domain::enums::{Difficulty, LockScope};

use crate::inventory::{ItemInstance, ItemStack, StackLot};
use crate::lots::{Lot, LotItem, LotKind, LotStatus};
use crate::market::rfq::RfqQuote;
use crate::market::{
    Iceberg, IcebergStatus, Order, OrderEscrow, OrderKind, OrderSide, OrderStatus,
};
use crate::quiet::{QuietArchetype, QuietDeal, QuietDealEscrow, QuietDealStatus};
use crate::sim::bots::BotFirm;
use crate::vault::HOUSE_RETAIL_ACTOR;
use crate::venues::BasisStackLot;
use crate::world::World;

use super::world_scan::{ActualSkuSupply, ActualWorldSupply, SupplyStorageSource};

fn base_ledger() -> SupplyLedger {
    let mut ledger = SupplyLedger::default();
    ledger.skus.insert(
        "stack_sku".to_string(),
        SkuSupply {
            minted_units: 10,
            player_units: 4,
            agent_units: 2,
            house_units: 3,
            venue_units: 1,
            ..SkuSupply::default()
        },
    );
    ledger.skus.insert(
        "unique_sku".to_string(),
        SkuSupply {
            minted_units: 2,
            player_units: 1,
            house_units: 1,
            unique_units: 2,
            ..SkuSupply::default()
        },
    );
    ledger.unique_instances.insert(
        "inst_player".to_string(),
        UniqueInstanceRecord {
            sku: "unique_sku".to_string(),
            owner_bucket: SupplyOwnerBucket::Player,
            status: UniqueInstanceStatus::Live,
        },
    );
    ledger.unique_instances.insert(
        "inst_house".to_string(),
        UniqueInstanceRecord {
            sku: "unique_sku".to_string(),
            owner_bucket: SupplyOwnerBucket::House,
            status: UniqueInstanceStatus::Live,
        },
    );
    ledger
}

#[test]
#[allow(clippy::type_complexity)]
fn overlay_matches_full_ledger_for_transfer_sequences() {
    use SupplyOwnerBucket::{Agent, House, Player};

    let base = base_ledger();
    let cases: Vec<
        Vec<(
            &str,
            u64,
            SupplyOwnerBucket,
            SupplyOwnerBucket,
            Option<&str>,
        )>,
    > = vec![
        vec![
            ("stack_sku", 2, Player, House, None),
            ("stack_sku", 1, House, Agent, None),
        ],
        vec![("stack_sku", 5, Player, Agent, None)],
        vec![
            ("unique_sku", 1, Player, House, Some("inst_player")),
            ("unique_sku", 1, Player, Agent, Some("inst_player")),
        ],
        vec![("unique_sku", 1, House, Player, Some("inst_missing"))],
        vec![("unique_sku", 2, House, Player, None)],
        vec![("unique_sku", 1, Player, House, None)],
        vec![
            ("unique_sku", 1, House, Agent, Some("inst_house")),
            ("unique_sku", 1, Agent, Player, Some("inst_house")),
        ],
        vec![("missing_sku", 1, Player, House, None)],
    ];
    for case in cases {
        let mut full = base.clone();
        let mut overlay = base.overlay();
        for (sku, qty, from, to, unique) in case {
            let full_res = full.record_transfer(sku, qty, from, to, unique);
            let overlay_res = overlay.record_transfer(sku, qty, from, to, unique);
            assert_eq!(full_res, overlay_res, "result mismatch for {sku} qty {qty}");
            for key in base.skus.keys().chain(overlay.skus.keys()) {
                assert_eq!(
                    overlay.skus.get(key).or_else(|| base.skus.get(key)),
                    full.skus.get(key),
                    "sku state mismatch for {key}"
                );
            }
            for key in base
                .unique_instances
                .keys()
                .chain(overlay.unique_instances.keys())
            {
                assert_eq!(
                    overlay
                        .unique_instances
                        .get(key)
                        .or_else(|| base.unique_instances.get(key)),
                    full.unique_instances.get(key),
                    "unique state mismatch for {key}"
                );
            }
        }
    }
}

#[test]
fn selected_sku_hasher_mixes_prior_write_state() {
    use std::hash::Hasher;
    let mut first = SelectedSkuHasher::default();
    first.write(b"alpha");
    first.write(b"beta");
    let mut second = SelectedSkuHasher::default();
    second.write(b"gamma");
    second.write(b"beta");
    assert_ne!(first.finish(), second.finish());
    assert_ne!(first.finish(), {
        let mut third = SelectedSkuHasher::default();
        third.write(b"alpha");
        third.write_usize(7);
        third.finish()
    });
    assert_ne!(
        {
            let mut fourth = SelectedSkuHasher::default();
            fourth.write(b"alpha");
            fourth.write_usize(7);
            fourth.finish()
        },
        {
            let mut fifth = SelectedSkuHasher::default();
            fifth.write(b"gamma");
            fifth.write_usize(7);
            fifth.finish()
        }
    );
}

#[test]
fn selected_float_views_match_per_sku_views_with_duplicates_and_zero_flags() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let mut world = crate::world::initialize_new_world(
        &catalog,
        &content,
        &content.config,
        730,
        1_700_006_400_000,
    )
    .expect("world");
    let mut ledger = base_ledger();
    ledger.skus.insert(
        "unit_sku_a".to_string(),
        SkuSupply {
            minted_units: 10,
            player_units: 10,
            ..SkuSupply::default()
        },
    );
    ledger.skus.insert(
        "unit_sku_b".to_string(),
        SkuSupply {
            minted_units: 4,
            player_units: 3,
            house_units: 1,
            ..SkuSupply::default()
        },
    );
    world.supply_ledger = ledger.into();
    let now_ms = world.world_time_ms;
    let unlock_at_ms = now_ms.saturating_add(60_000);
    world.inventory.stacks.insert(
        "stk_unit_test".to_string(),
        crate::inventory::ItemStack {
            id: "stk_unit_test".to_string(),
            owner_id: "p_unit_test".to_string(),
            sku: "unit_sku_a".to_string(),
            qty: 3,
            cost_basis_total_cents: 0,
            acquired_at_ms: now_ms,
            unlock_at_ms: Some(unlock_at_ms),
            lock_kind: Some(domain::enums::LockKind::Purchase),
            lock_scope: domain::enums::LockScope::Both,
            source: "test".to_string(),
            origin_source: "test".to_string(),
            locker_id: None,
            collateral_id: Some("coll_unit_test".to_string()),
            promo_purchase: false,
        },
    );
    let requested = [
        "unit_sku_a",
        "unit_sku_b",
        "unit_sku_a",
        "missing_unit_sku",
        "unit_sku_b",
    ];
    let skus: Vec<String> = requested.iter().map(|sku| (*sku).to_string()).collect();
    let bulk = world.supply_float_views_for_skus(&skus);
    assert_eq!(bulk.len(), 3);
    assert!(bulk.contains_key("missing_unit_sku"));
    let flags = world.supply_storage_flag_map();
    let (escrow, lock, collateral) = flags.get("unit_sku_a").copied().unwrap_or((0, 0, 0));
    assert_eq!((escrow, lock, collateral), (0, 3, 3));
    assert_eq!(flags.get("unit_sku_b").copied(), None);
    assert_eq!(flags.get("missing_unit_sku").copied(), None);
    for sku in ["unit_sku_a", "unit_sku_b", "missing_unit_sku"] {
        let (escrow, lock, collateral) = flags.get(sku).copied().unwrap_or((0, 0, 0));
        let expected = world.supply_float_view(sku);
        assert_eq!(
            expected,
            world.supply_float_view_with_flags(sku, escrow, lock, collateral)
        );
        assert_eq!(
            bulk.get(sku),
            Some(&expected),
            "bulk view mismatch for {sku}"
        );
    }
}

fn empty_fixture_world() -> (World, String) {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let mut world = crate::world::initialize_new_world(
        &catalog,
        &content,
        &content.config,
        730,
        1_700_006_400_000,
    )
    .expect("world");
    let now = world.world_time_ms;
    let profile_id = world
        .create_profile("Visitor Parity", Difficulty::Standard, None, now)
        .expect("profile")
        .id;
    world.inventory.instances.clear();
    world.inventory.stacks.clear();
    world.market.orders.clear();
    world.market.icebergs.clear();
    world.lots.lots.clear();
    world.quiet.deals.clear();
    world.rfq.quotes.clear();
    world.supply_ledger = SupplyLedger::default().into();
    world.venue_expiry_cursors.lots_live = Some("lot_cursor".to_string());
    world.venue_expiry_cursors.quiet_deals = Some("qdeal_cursor".to_string());
    world.bots.bots.insert(
        "firm_registered".to_string(),
        BotFirm {
            id: "firm_registered".to_string(),
            actor_id: "registered_agent_x".to_string(),
            ..BotFirm::default()
        },
    );
    (world, profile_id)
}

fn made_instance(id: &str, sku: &str, owner_id: &str) -> ItemInstance {
    ItemInstance {
        id: id.to_string(),
        sku: sku.to_string(),
        owner_id: owner_id.to_string(),
        float_micro: 0,
        wear: None,
        edition: None,
        pattern_seed: None,
        acquired_at_ms: 1_700_006_400_000,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        cost_basis_cents: 0,
        source: "test".to_string(),
        origin_source: "test".to_string(),
        escrow_order_id: None,
        collateral_id: None,
        pattern_label: None,
        pattern_tier: None,
        stickers: Vec::new(),
        locker_id: None,
        provenance: crate::items::InstanceProvenance::default(),
        promo_purchase: false,
    }
}

fn made_stack(id: &str, sku: &str, owner_id: &str, qty: u64) -> ItemStack {
    ItemStack {
        id: id.to_string(),
        owner_id: owner_id.to_string(),
        sku: sku.to_string(),
        qty,
        cost_basis_total_cents: 0,
        acquired_at_ms: 1_700_006_400_000,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        source: "test".to_string(),
        origin_source: "test".to_string(),
        locker_id: None,
        collateral_id: None,
        promo_purchase: false,
    }
}

fn made_stack_lot(sku: &str, qty: u64) -> StackLot {
    StackLot {
        sku: sku.to_string(),
        qty,
        cost_basis_cents: 0,
        source: "test".to_string(),
        origin_source: "test".to_string(),
        promo_purchase: false,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        locker_id: None,
        collateral_id: None,
        acquired_at_ms: Some(1_700_006_400_000),
    }
}

fn made_basis_lot(sku: &str, qty: u64) -> BasisStackLot {
    BasisStackLot {
        sku: sku.to_string(),
        qty,
        cost_basis_cents: 0,
        origin_source: "test".to_string(),
        promo_purchase: false,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        source: "test".to_string(),
        locker_id: None,
        collateral_id: None,
        acquired_at_ms: Some(1_700_006_400_000),
    }
}

fn made_order(id: &str, owner_id: &str) -> Order {
    Order {
        id: id.to_string(),
        owner_id: owner_id.to_string(),
        sku: "order-sku".to_string(),
        side: OrderSide::Sell,
        kind: OrderKind::Limit,
        price_cents: Some(100),
        qty: 0,
        remaining_qty: 0,
        filled_qty: 0,
        filled_notional_cents: 0,
        status: OrderStatus::Open,
        created_at_ms: 1_700_006_400_000,
        updated_at_ms: 1_700_006_400_000,
        seq: 1,
        ladder_id: None,
        iceberg_id: None,
        escrow: OrderEscrow::default(),
        budget_charged_cents: 0,
        budget_week: 0,
    }
}

fn made_iceberg(id: &str, owner_id: &str) -> Iceberg {
    Iceberg {
        id: id.to_string(),
        owner_id: owner_id.to_string(),
        sku: "ice-sku".to_string(),
        side: OrderSide::Sell,
        price_cents: 100,
        tip_qty: 1,
        total_qty: 0,
        filled_qty: 0,
        hidden_qty: 0,
        current_order_id: None,
        status: IcebergStatus::Open,
        created_at_ms: 1_700_006_400_000,
        cancelled_at_ms: None,
        hidden_escrow: OrderEscrow::default(),
    }
}

fn made_lot_item(kind: &str, sku: &str, qty: u64) -> LotItem {
    LotItem {
        kind: kind.to_string(),
        instance_id: None,
        sku: sku.to_string(),
        qty,
        cost_basis_cents: 0,
        origin_source: "test".to_string(),
        promo_purchase: false,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        source: "test".to_string(),
        locker_id: None,
        collateral_id: None,
        acquired_at_ms: Some(1_700_006_400_000),
    }
}

fn made_lot(id: &str, owner_id: &str, status: LotStatus, items: Vec<LotItem>) -> Lot {
    Lot {
        id: id.to_string(),
        kind: LotKind::BundleBuyNow,
        status,
        owner_id: owner_id.to_string(),
        owner_profile_id: None,
        title: String::new(),
        description: String::new(),
        items,
        price_cents: None,
        start_price_cents: 0,
        reserve_price_cents: None,
        buy_now_cents: None,
        current_price_cents: 0,
        min_increment_cents: 0,
        highest_bid_id: None,
        highest_bidder_id: None,
        highest_bid_cents: None,
        created_at_ms: 1_700_006_400_000,
        end_at_ms: 1_700_006_500_000,
        extensions: 0,
        bids: Vec::new(),
        watchers: BTreeSet::default(),
        listing_fee_cents: 0,
        source: "test".to_string(),
        reason: None,
        settlement: None,
        closed_at_ms: None,
    }
}

fn made_quiet_deal(id: &str, profile_id: &str, escrow: Option<QuietDealEscrow>) -> QuietDeal {
    QuietDeal {
        id: id.to_string(),
        serial: 0,
        profile_id: profile_id.to_string(),
        counterparty_id: "cp".to_string(),
        label: "cp".to_string(),
        archetype: QuietArchetype::ImpatientFund,
        initiator: "profile".to_string(),
        status: QuietDealStatus::PendingPartner,
        indication_id: None,
        give_instances: Vec::new(),
        give_instance_summaries: Vec::new(),
        give_stacks: Vec::new(),
        receive_instances: Vec::new(),
        receive_instance_summaries: Vec::new(),
        receive_stacks: Vec::new(),
        give_pct_bps: 0,
        receive_pct_bps: 0,
        profile_topup_cents: 0,
        counterparty_topup_cents: 0,
        counter_profile_topup_cents: None,
        give_fvm_cents: 0,
        receive_fvm_cents: 0,
        give_value_cents: 0,
        receive_value_cents: 0,
        cut_bps: 0,
        cut_cents: 0,
        expires_at_ms: 1_700_006_500_000,
        created_at_ms: 1_700_006_400_000,
        message: None,
        counter_of: None,
        decline_reason: None,
        escrow,
        settlement: None,
    }
}

fn made_rfq_quote(id: &str, provider_id: &str, lot: StackLot) -> RfqQuote {
    RfqQuote {
        id: id.to_string(),
        request_id: "req_x".to_string(),
        provider_id: provider_id.to_string(),
        sku: "rfq-sku".to_string(),
        side: OrderSide::Sell,
        qty: lot.qty,
        price_cents: 100,
        client_quote_id: None,
        created_at_ms: 1_700_006_400_000,
        expires_at_ms: 1_700_006_500_000,
        status: "open".to_string(),
        escrow: OrderEscrow {
            cash_cents: 0,
            instance_ids: Vec::new(),
            stack_lots: vec![lot],
        },
        executed_trade_id: None,
    }
}

#[allow(clippy::too_many_lines)]
fn all_sources_fixture() -> (World, String) {
    let (mut world, profile_id) = empty_fixture_world();
    let now = world.world_time_ms;
    let future = Some(now.saturating_add(60_000));
    let past = Some(now.saturating_sub(1));

    let mut inst = made_instance("inst_player", "sku_unique_a", &profile_id);
    inst.escrow_order_id = Some("ord_ref".to_string());
    inst.collateral_id = Some("coll_ref".to_string());
    inst.unlock_at_ms = future;
    world.inventory.instances.insert(inst.id.clone(), inst);

    let mut inst = made_instance("inst_agent", "sku_unique_a", "registered_agent_x");
    inst.unlock_at_ms = Some(now);
    world.inventory.instances.insert(inst.id.clone(), inst);

    let mut inst = made_instance("inst_house", "sku_unique_b", HOUSE_RETAIL_ACTOR);
    inst.collateral_id = Some("coll_house".to_string());
    inst.unlock_at_ms = past;
    world.inventory.instances.insert(inst.id.clone(), inst);

    let mut inst = made_instance("inst_venue", "sku_venue", "venue_desk_x");
    inst.escrow_order_id = Some("quiet:qdeal_x".to_string());
    world.inventory.instances.insert(inst.id.clone(), inst);

    let inst = made_instance("inst_no_flags", "sku_no_flags", &profile_id);
    world.inventory.instances.insert(inst.id.clone(), inst);

    let mut stack = made_stack("stk_zero", "sku_zero", &profile_id, 0);
    stack.collateral_id = Some("coll_zero".to_string());
    stack.unlock_at_ms = future;
    world.inventory.stacks.insert(stack.id.clone(), stack);

    let mut stack = made_stack("stk_player", "sku_stack_multi", &profile_id, 3);
    stack.collateral_id = Some("coll_stack".to_string());
    stack.unlock_at_ms = future;
    world.inventory.stacks.insert(stack.id.clone(), stack);

    let mut stack = made_stack("stk_agent", "sku_stack_multi", "bot_visitor_agent", 2);
    stack.unlock_at_ms = past;
    world.inventory.stacks.insert(stack.id.clone(), stack);

    let mut stack = made_stack("stk_house", "sku_stack_house", "house_alias_visitor", 5);
    stack.unlock_at_ms = future;
    world.inventory.stacks.insert(stack.id.clone(), stack);

    let mut stack = made_stack("stk_venue", "sku_venue", "venue_desk_x", 4);
    stack.collateral_id = Some("coll_venue".to_string());
    stack.unlock_at_ms = future;
    world.inventory.stacks.insert(stack.id.clone(), stack);

    let mut order = made_order("ord_player", &profile_id);
    let mut lot = made_stack_lot("sku_order_lot", 2);
    lot.collateral_id = Some("coll_ord_ignored".to_string());
    lot.unlock_at_ms = future;
    let mut zero = made_stack_lot("sku_order_lot", 0);
    zero.collateral_id = Some("coll_zero".to_string());
    zero.unlock_at_ms = future;
    order.escrow.stack_lots = vec![lot, zero];
    world.market.orders.insert(order.id.clone(), order);

    let mut order = made_order("ord_agent", "registered_agent_x");
    let mut lot = made_stack_lot("sku_order_lot", 3);
    lot.collateral_id = Some("coll_ord_ignored_agent".to_string());
    lot.unlock_at_ms = past;
    order.escrow.stack_lots = vec![lot];
    world.market.orders.insert(order.id.clone(), order);

    let mut iceberg = made_iceberg("ice_house", HOUSE_RETAIL_ACTOR);
    let mut lot = made_stack_lot("sku_ice_lot", 4);
    lot.collateral_id = Some("coll_ice_ignored".to_string());
    lot.unlock_at_ms = future;
    iceberg.hidden_escrow.stack_lots = vec![lot];
    world.market.icebergs.insert(iceberg.id.clone(), iceberg);

    let mut iceberg = made_iceberg("ice_venue", "venue_desk_x");
    let mut lot = made_stack_lot("sku_ice_lot", 1);
    lot.unlock_at_ms = past;
    iceberg.hidden_escrow.stack_lots = vec![lot];
    world.market.icebergs.insert(iceberg.id.clone(), iceberg);

    let terminal = made_lot(
        "lot_0_terminal",
        &profile_id,
        LotStatus::Live,
        vec![made_lot_item("stack", "sku_live_lot", 7)],
    );
    world.lots.lots.insert(terminal.id.clone(), terminal);

    let mut stack_item = made_lot_item("stack", "sku_live_lot", 2);
    stack_item.collateral_id = Some("coll_lot".to_string());
    stack_item.unlock_at_ms = future;
    let mut zero_item = made_lot_item("stack", "sku_live_lot", 0);
    zero_item.collateral_id = Some("coll_lot_zero".to_string());
    zero_item.unlock_at_ms = future;
    let live_lot = made_lot(
        "lot_live_1",
        &profile_id,
        LotStatus::Live,
        vec![
            stack_item,
            made_lot_item("instance", "sku_live_lot", 5),
            zero_item,
        ],
    );
    world.lots.lots.insert(live_lot.id.clone(), live_lot);

    let mut stack_item = made_lot_item("stack", "sku_live_lot", 3);
    stack_item.unlock_at_ms = past;
    let live_lot = made_lot(
        "lot_live_2",
        "registered_agent_x",
        LotStatus::Live,
        vec![stack_item],
    );
    world.lots.lots.insert(live_lot.id.clone(), live_lot);

    let settled = made_lot(
        "lot_settled",
        &profile_id,
        LotStatus::Settled,
        vec![made_lot_item("stack", "sku_live_lot", 9)],
    );
    world.lots.lots.insert(settled.id.clone(), settled);

    let terminal = made_quiet_deal(
        "qdeal_0_terminal",
        &profile_id,
        Some(QuietDealEscrow {
            instance_ids: Vec::new(),
            stack_lots: vec![made_basis_lot("sku_quiet_lot", 8)],
            locked_cash_cents: 0,
        }),
    );
    world.quiet.deals.insert(terminal.id.clone(), terminal);

    let no_escrow = made_quiet_deal("qdeal_open_0_no_escrow", &profile_id, None);
    world.quiet.deals.insert(no_escrow.id.clone(), no_escrow);

    let mut lot = made_basis_lot("sku_quiet_lot", 3);
    lot.collateral_id = Some("coll_quiet".to_string());
    lot.unlock_at_ms = future;
    let open = made_quiet_deal(
        "qdeal_open_1",
        &profile_id,
        Some(QuietDealEscrow {
            instance_ids: Vec::new(),
            stack_lots: vec![lot],
            locked_cash_cents: 0,
        }),
    );
    world.quiet.deals.insert(open.id.clone(), open);

    let mut lot = made_basis_lot("sku_quiet_lot", 2);
    lot.unlock_at_ms = past;
    let open = made_quiet_deal(
        "qdeal_open_2",
        "registered_agent_x",
        Some(QuietDealEscrow {
            instance_ids: Vec::new(),
            stack_lots: vec![lot],
            locked_cash_cents: 0,
        }),
    );
    world.quiet.deals.insert(open.id.clone(), open);

    let mut lot = made_stack_lot("sku_rfq_lot", 2);
    lot.collateral_id = Some("coll_rfq_ignored".to_string());
    lot.unlock_at_ms = future;
    let quote = made_rfq_quote("rfq_house", HOUSE_RETAIL_ACTOR, lot);
    world.rfq.quotes.insert(quote.id.clone(), quote);

    let mut lot = made_stack_lot("sku_rfq_lot", 4);
    lot.collateral_id = Some("coll_rfq_ignored_venue".to_string());
    lot.unlock_at_ms = past;
    let quote = made_rfq_quote("rfq_venue", "venue_desk_x", lot);
    world.rfq.quotes.insert(quote.id.clone(), quote);

    let mut lot = made_stack_lot("sku_rfq_lot", 0);
    lot.unlock_at_ms = future;
    let quote = made_rfq_quote("rfq_zero", &profile_id, lot);
    world.rfq.quotes.insert(quote.id.clone(), quote);

    (world, profile_id)
}

fn expected_actual_supply() -> BTreeMap<&'static str, (u64, u64, u64, u64, u64)> {
    BTreeMap::from([
        ("sku_ice_lot", (0, 0, 4, 1, 0)),
        ("sku_live_lot", (2, 3, 0, 0, 0)),
        ("sku_no_flags", (1, 0, 0, 0, 1)),
        ("sku_order_lot", (2, 3, 0, 0, 0)),
        ("sku_quiet_lot", (3, 2, 0, 0, 0)),
        ("sku_rfq_lot", (0, 0, 2, 4, 0)),
        ("sku_stack_house", (0, 0, 5, 0, 0)),
        ("sku_stack_multi", (3, 2, 0, 0, 0)),
        ("sku_unique_a", (1, 1, 0, 0, 2)),
        ("sku_unique_b", (0, 0, 1, 0, 1)),
        ("sku_venue", (0, 0, 0, 5, 1)),
    ])
}

fn expected_storage_flags() -> BTreeMap<&'static str, (u64, u64, u64)> {
    BTreeMap::from([
        ("sku_ice_lot", (5, 4, 0)),
        ("sku_live_lot", (5, 2, 2)),
        ("sku_order_lot", (5, 2, 0)),
        ("sku_quiet_lot", (5, 3, 3)),
        ("sku_rfq_lot", (6, 2, 0)),
        ("sku_stack_house", (0, 5, 0)),
        ("sku_stack_multi", (0, 3, 3)),
        ("sku_unique_a", (1, 1, 1)),
        ("sku_unique_b", (0, 0, 1)),
        ("sku_venue", (1, 4, 4)),
    ])
}

fn expected_unique_live() -> BTreeMap<String, (String, SupplyOwnerBucket)> {
    BTreeMap::from([
        (
            "inst_agent".to_string(),
            ("sku_unique_a".to_string(), SupplyOwnerBucket::Agent),
        ),
        (
            "inst_house".to_string(),
            ("sku_unique_b".to_string(), SupplyOwnerBucket::House),
        ),
        (
            "inst_no_flags".to_string(),
            ("sku_no_flags".to_string(), SupplyOwnerBucket::Player),
        ),
        (
            "inst_player".to_string(),
            ("sku_unique_a".to_string(), SupplyOwnerBucket::Player),
        ),
        (
            "inst_venue".to_string(),
            ("sku_venue".to_string(), SupplyOwnerBucket::Venue),
        ),
    ])
}

fn reference_add_stack(
    supply: &mut ActualSkuSupply,
    bucket: SupplyOwnerBucket,
    qty: u64,
) -> Result<(), SupplyLedgerError> {
    let slot = match bucket {
        SupplyOwnerBucket::Player => &mut supply.player_units,
        SupplyOwnerBucket::Agent => &mut supply.agent_units,
        SupplyOwnerBucket::House => &mut supply.house_units,
        SupplyOwnerBucket::Venue => &mut supply.venue_units,
    };
    *slot = slot
        .checked_add(qty)
        .ok_or_else(|| SupplyLedgerError::Overflow("actual owner bucket".to_string()))?;
    Ok(())
}

fn reference_add_unique_instance(
    supply: &mut ActualSkuSupply,
    bucket: SupplyOwnerBucket,
) -> Result<(), SupplyLedgerError> {
    reference_add_stack(supply, bucket, 1)?;
    supply.unique_units = supply
        .unique_units
        .checked_add(1)
        .ok_or_else(|| SupplyLedgerError::Overflow("actual unique units".to_string()))?;
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn reference_derive_supply(world: &World) -> Result<ActualWorldSupply, SupplyLedgerError> {
    let mut actual = ActualWorldSupply::default();
    for (id, instance) in &world.inventory.instances {
        let bucket = world.supply_owner_bucket(&instance.owner_id);
        reference_add_unique_instance(
            actual.skus.entry(instance.sku.clone()).or_default(),
            bucket,
        )?;
        actual
            .unique_live
            .insert(id.clone(), (instance.sku.clone(), bucket));
    }
    for stack in world.inventory.stacks.values() {
        if stack.qty == 0 {
            continue;
        }
        let bucket = world.supply_owner_bucket(&stack.owner_id);
        reference_add_stack(
            actual.skus.entry(stack.sku.clone()).or_default(),
            bucket,
            stack.qty,
        )?;
    }
    for order in world.market.orders.values() {
        let bucket = world.supply_owner_bucket(&order.owner_id);
        for lot in &order.escrow.stack_lots {
            if lot.qty == 0 {
                continue;
            }
            reference_add_stack(
                actual.skus.entry(lot.sku.clone()).or_default(),
                bucket,
                lot.qty,
            )?;
        }
    }
    for iceberg in world.market.icebergs.values() {
        let bucket = world.supply_owner_bucket(&iceberg.owner_id);
        for lot in &iceberg.hidden_escrow.stack_lots {
            if lot.qty == 0 {
                continue;
            }
            reference_add_stack(
                actual.skus.entry(lot.sku.clone()).or_default(),
                bucket,
                lot.qty,
            )?;
        }
    }
    let lots_lower = world
        .venue_expiry_cursors
        .lots_live
        .as_deref()
        .map_or(Bound::Unbounded, Bound::Included);
    for (_, lot) in world
        .lots
        .lots
        .range::<str, _>((lots_lower, Bound::Unbounded))
    {
        if !lot.is_live() {
            continue;
        }
        let bucket = world.supply_owner_bucket(&lot.owner_id);
        for item in &lot.items {
            if item.kind != "stack" || item.qty == 0 {
                continue;
            }
            reference_add_stack(
                actual.skus.entry(item.sku.clone()).or_default(),
                bucket,
                item.qty,
            )?;
        }
    }
    let quiet_lower = world
        .venue_expiry_cursors
        .quiet_deals
        .as_deref()
        .map_or(Bound::Unbounded, Bound::Included);
    for (_, deal) in world
        .quiet
        .deals
        .range::<str, _>((quiet_lower, Bound::Unbounded))
    {
        let Some(escrow) = &deal.escrow else {
            continue;
        };
        let bucket = world.supply_owner_bucket(&deal.profile_id);
        for lot in &escrow.stack_lots {
            if lot.qty == 0 {
                continue;
            }
            reference_add_stack(
                actual.skus.entry(lot.sku.clone()).or_default(),
                bucket,
                lot.qty,
            )?;
        }
    }
    for quote in world.rfq.quotes.values() {
        let bucket = world.supply_owner_bucket(&quote.provider_id);
        for lot in &quote.escrow.stack_lots {
            if lot.qty == 0 {
                continue;
            }
            reference_add_stack(
                actual.skus.entry(lot.sku.clone()).or_default(),
                bucket,
                lot.qty,
            )?;
        }
    }
    Ok(actual)
}

#[allow(clippy::too_many_lines)]
fn reference_single_flags(world: &World, sku: &str) -> (u64, u64, u64) {
    let now = world.world_time_ms;
    let mut escrowed = 0u64;
    let mut locked = 0u64;
    let mut collateral = 0u64;
    for instance in world.inventory.instances.values() {
        if instance.sku != sku {
            continue;
        }
        if instance.escrow_order_id.is_some() {
            escrowed = escrowed.saturating_add(1);
        }
        if instance.collateral_id.is_some() {
            collateral = collateral.saturating_add(1);
        }
        if instance.is_locked_for_optional(now, None) {
            locked = locked.saturating_add(1);
        }
    }
    for stack in world.inventory.stacks.values() {
        if stack.sku != sku || stack.qty == 0 {
            continue;
        }
        if stack.collateral_id.is_some() {
            collateral = collateral.saturating_add(stack.qty);
        }
        if stack.is_locked_for_optional(now, None) {
            locked = locked.saturating_add(stack.qty);
        }
    }
    for order in world.market.orders.values() {
        for lot in &order.escrow.stack_lots {
            if lot.sku != sku || lot.qty == 0 {
                continue;
            }
            escrowed = escrowed.saturating_add(lot.qty);
            if lot.unlock_at_ms.is_some_and(|until| until > now) {
                locked = locked.saturating_add(lot.qty);
            }
        }
    }
    for iceberg in world.market.icebergs.values() {
        for lot in &iceberg.hidden_escrow.stack_lots {
            if lot.sku != sku || lot.qty == 0 {
                continue;
            }
            escrowed = escrowed.saturating_add(lot.qty);
            if lot.unlock_at_ms.is_some_and(|until| until > now) {
                locked = locked.saturating_add(lot.qty);
            }
        }
    }
    let lots_lower = world
        .venue_expiry_cursors
        .lots_live
        .as_deref()
        .map_or(Bound::Unbounded, Bound::Included);
    for (_, lot) in world
        .lots
        .lots
        .range::<str, _>((lots_lower, Bound::Unbounded))
    {
        if !lot.is_live() {
            continue;
        }
        for item in &lot.items {
            if item.kind != "stack" || item.sku != sku || item.qty == 0 {
                continue;
            }
            escrowed = escrowed.saturating_add(item.qty);
            if item.collateral_id.is_some() {
                collateral = collateral.saturating_add(item.qty);
            }
            if item.unlock_at_ms.is_some_and(|until| until > now) {
                locked = locked.saturating_add(item.qty);
            }
        }
    }
    let quiet_lower = world
        .venue_expiry_cursors
        .quiet_deals
        .as_deref()
        .map_or(Bound::Unbounded, Bound::Included);
    for (_, deal) in world
        .quiet
        .deals
        .range::<str, _>((quiet_lower, Bound::Unbounded))
    {
        let Some(escrow) = &deal.escrow else {
            continue;
        };
        for lot in &escrow.stack_lots {
            if lot.sku != sku || lot.qty == 0 {
                continue;
            }
            escrowed = escrowed.saturating_add(lot.qty);
            if lot.collateral_id.is_some() {
                collateral = collateral.saturating_add(lot.qty);
            }
            if lot.unlock_at_ms.is_some_and(|until| until > now) {
                locked = locked.saturating_add(lot.qty);
            }
        }
    }
    for quote in world.rfq.quotes.values() {
        for lot in &quote.escrow.stack_lots {
            if lot.sku != sku || lot.qty == 0 {
                continue;
            }
            escrowed = escrowed.saturating_add(lot.qty);
            if lot.unlock_at_ms.is_some_and(|until| until > now) {
                locked = locked.saturating_add(lot.qty);
            }
        }
    }
    (escrowed, locked, collateral)
}

#[allow(clippy::too_many_lines)]
fn reference_scan_flags(world: &World, mut add: impl FnMut(&str, u64, u64, u64)) {
    let now = world.world_time_ms;
    for instance in world.inventory.instances.values() {
        let escrow = u64::from(instance.escrow_order_id.is_some());
        let coll = u64::from(instance.collateral_id.is_some());
        let lock = u64::from(instance.unlock_at_ms.is_some_and(|until| until > now));
        if escrow > 0 || coll > 0 || lock > 0 {
            add(&instance.sku, escrow, lock, coll);
        }
    }
    for stack in world.inventory.stacks.values() {
        if stack.qty == 0 {
            continue;
        }
        let coll = u64::from(stack.collateral_id.is_some()).saturating_mul(stack.qty);
        let lock = u64::from(stack.unlock_at_ms.is_some_and(|until| until > now))
            .saturating_mul(stack.qty);
        if coll > 0 || lock > 0 {
            add(&stack.sku, 0, lock, coll);
        }
    }
    for order in world.market.orders.values() {
        if order.escrow.stack_lots.is_empty() {
            continue;
        }
        for lot in &order.escrow.stack_lots {
            if lot.qty == 0 {
                continue;
            }
            let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                .saturating_mul(lot.qty);
            add(&lot.sku, lot.qty, lock, 0);
        }
    }
    for iceberg in world.market.icebergs.values() {
        for lot in &iceberg.hidden_escrow.stack_lots {
            if lot.qty == 0 {
                continue;
            }
            let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                .saturating_mul(lot.qty);
            add(&lot.sku, lot.qty, lock, 0);
        }
    }
    let lots_lower = world
        .venue_expiry_cursors
        .lots_live
        .as_deref()
        .map_or(Bound::Unbounded, Bound::Included);
    for (_, lot) in world
        .lots
        .lots
        .range::<str, _>((lots_lower, Bound::Unbounded))
    {
        if !lot.is_live() {
            continue;
        }
        for item in &lot.items {
            if item.kind != "stack" || item.qty == 0 {
                continue;
            }
            let coll = u64::from(item.collateral_id.is_some()).saturating_mul(item.qty);
            let lock = u64::from(item.unlock_at_ms.is_some_and(|until| until > now))
                .saturating_mul(item.qty);
            add(&item.sku, item.qty, lock, coll);
        }
    }
    let quiet_lower = world
        .venue_expiry_cursors
        .quiet_deals
        .as_deref()
        .map_or(Bound::Unbounded, Bound::Included);
    for (_, deal) in world
        .quiet
        .deals
        .range::<str, _>((quiet_lower, Bound::Unbounded))
    {
        let Some(escrow) = &deal.escrow else {
            continue;
        };
        for lot in &escrow.stack_lots {
            if lot.qty == 0 {
                continue;
            }
            let coll = u64::from(lot.collateral_id.is_some()).saturating_mul(lot.qty);
            let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                .saturating_mul(lot.qty);
            add(&lot.sku, lot.qty, lock, coll);
        }
    }
    for quote in world.rfq.quotes.values() {
        for lot in &quote.escrow.stack_lots {
            if lot.qty == 0 {
                continue;
            }
            let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                .saturating_mul(lot.qty);
            add(&lot.sku, lot.qty, lock, 0);
        }
    }
}

fn compare_actual_supply(left: &ActualWorldSupply, right: &ActualWorldSupply) {
    assert_eq!(left.unique_live, right.unique_live);
    assert_eq!(left.skus.len(), right.skus.len());
    for (sku, left) in &left.skus {
        let right = right.skus.get(sku).expect("reference sku");
        assert_eq!(
            (
                left.player_units,
                left.agent_units,
                left.house_units,
                left.venue_units,
                left.unique_units
            ),
            (
                right.player_units,
                right.agent_units,
                right.house_units,
                right.venue_units,
                right.unique_units
            ),
            "supply mismatch for {sku}"
        );
    }
}

fn reference_scan_map(world: &World) -> BTreeMap<String, (u64, u64, u64)> {
    let mut flags: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();
    reference_scan_flags(world, |sku, escrow, lock, coll| {
        let entry = flags.entry(sku.to_string()).or_insert((0, 0, 0));
        entry.0 = entry.0.saturating_add(escrow);
        entry.1 = entry.1.saturating_add(lock);
        entry.2 = entry.2.saturating_add(coll);
    });
    flags
}

#[test]
#[allow(clippy::too_many_lines)]
fn storage_visitor_parity_matches_reference_and_pins_all_sources() {
    let (world, _profile) = all_sources_fixture();
    let actual = world.derive_supply_from_storage().expect("derive actual");
    let reference = reference_derive_supply(&world).expect("derive reference");
    compare_actual_supply(&actual, &reference);

    let expected = expected_actual_supply();
    assert_eq!(actual.skus.len(), expected.len());
    for (sku, (player, agent, house, venue, unique)) in &expected {
        let supply = actual.skus.get(*sku).expect("actual sku");
        assert_eq!(
            (
                supply.player_units,
                supply.agent_units,
                supply.house_units,
                supply.venue_units,
                supply.unique_units
            ),
            (*player, *agent, *house, *venue, *unique),
            "pinned supply mismatch for {sku}"
        );
    }
    assert_eq!(actual.unique_live, expected_unique_live());

    let mut seen_sources = std::collections::BTreeSet::new();
    world
        .visit_supply_storage(|entry| {
            seen_sources.insert(entry.source);
            Ok::<(), SupplyLedgerError>(())
        })
        .expect("visit");
    assert_eq!(
        seen_sources,
        std::collections::BTreeSet::from([
            SupplyStorageSource::InventoryInstance,
            SupplyStorageSource::InventoryStack,
            SupplyStorageSource::MarketOrderEscrow,
            SupplyStorageSource::MarketIcebergEscrow,
            SupplyStorageSource::LiveLotHouseStack,
            SupplyStorageSource::QuietDealEscrow,
            SupplyStorageSource::RfqQuoteEscrow,
        ])
    );

    let actual_flags = world.supply_storage_flag_map();
    let reference_flags = reference_scan_map(&world);
    assert_eq!(actual_flags, reference_flags);
    let expected_flags: BTreeMap<String, (u64, u64, u64)> = expected_storage_flags()
        .into_iter()
        .map(|(sku, flags)| (sku.to_string(), flags))
        .collect();
    assert_eq!(actual_flags, expected_flags);
    assert!(!actual_flags.contains_key("sku_no_flags"));
    assert!(!actual_flags.contains_key("sku_zero"));

    let all_skus: Vec<String> = expected
        .keys()
        .map(|sku| (*sku).to_string())
        .chain(["missing_sku".to_string()])
        .collect();
    let bulk = world.supply_float_views_for_skus(&all_skus);
    for sku in &all_skus {
        let (ref_escrow, ref_lock, ref_coll) = reference_single_flags(&world, sku);
        let (map_escrow, map_lock, map_coll) = actual_flags.get(sku).copied().unwrap_or((0, 0, 0));
        assert_eq!(
            (ref_escrow, ref_lock, ref_coll),
            (map_escrow, map_lock, map_coll),
            "flag mismatch for {sku}"
        );
        let view = world.supply_float_view(sku);
        assert_eq!(
            (
                view.escrowed_units,
                view.locked_units,
                view.collateral_units
            ),
            (map_escrow, map_lock, map_coll),
            "single view flags mismatch for {sku}"
        );
        assert_eq!(bulk.get(sku), Some(&view), "bulk view mismatch for {sku}");
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn supply_ledger_views_reconcile_and_validate_match_visitor_storage() {
    let (mut world, _profile) = all_sources_fixture();
    let report = world
        .reconcile_supply_ledger_from_world()
        .expect("reconcile");
    assert!(report.changed);
    assert_eq!(report.skus_checked, 11);
    let expected_skus = expected_actual_supply()
        .keys()
        .map(|sku| (*sku).to_string())
        .collect::<Vec<_>>();
    assert_eq!(report.adjusted_skus, expected_skus);
    assert_eq!(report.minted_delta_units, 45);
    assert_eq!(report.burned_delta_units, 0);
    assert_eq!(report.unique_added, 5);
    assert_eq!(report.unique_revived, 0);
    assert_eq!(report.unique_marked_burned, 0);
    assert_eq!(report.unique_updated, 0);
    assert_eq!(report.live_units_after, 45);
    world
        .validate_supply_ledger()
        .expect("valid after reconcile");

    let expected = expected_actual_supply();
    let expected_flags = expected_storage_flags();
    for (sku, (player, agent, house, venue, unique)) in &expected {
        let supply = world
            .supply_ledger
            .sku_supply(sku)
            .expect("reconciled ledger sku");
        assert_eq!(supply.player_units, *player);
        assert_eq!(supply.agent_units, *agent);
        assert_eq!(supply.house_units, *house);
        assert_eq!(supply.venue_units, *venue);
        assert_eq!(supply.unique_units, *unique);
        let live = player + agent + house + venue;
        assert_eq!(supply.minted_units, live);
        assert_eq!(supply.burned_units, 0);
        let (escrow, lock, coll) = expected_flags.get(sku).copied().unwrap_or((0, 0, 0));
        assert_eq!(
            world.supply_float_view(sku),
            SkuSupplyFloatView {
                sku: (*sku).to_string(),
                minted_units: live,
                burned_units: 0,
                live_units: live,
                player_units: *player,
                agent_units: *agent,
                house_units: *house,
                venue_units: *venue,
                unique_units: *unique,
                escrowed_units: escrow,
                locked_units: lock,
                collateral_units: coll,
                float_units: live - *house,
                lazy_baseline_units: 0,
            },
            "pinned view mismatch for {sku}"
        );
    }

    let registry = expected_unique_live();
    assert_eq!(world.supply_ledger.unique_instances.len(), registry.len());
    for (id, (sku, bucket)) in &registry {
        let record = world
            .supply_ledger
            .unique_instance(id)
            .expect("reconciled registry record");
        assert_eq!(record.sku, *sku);
        assert_eq!(record.owner_bucket, *bucket);
        assert_eq!(record.status, UniqueInstanceStatus::Live);
    }

    let all_skus: Vec<String> = expected
        .keys()
        .map(|sku| (*sku).to_string())
        .chain(["missing_sku".to_string()])
        .collect();
    let bulk = world.supply_float_views_for_skus(&all_skus);
    for sku in &all_skus {
        assert_eq!(bulk.get(sku), Some(&world.supply_float_view(sku)));
    }
    assert_eq!(
        world.supply_ledger_summary(),
        SupplyLedgerSummary {
            skus: 11,
            minted_units: 45,
            burned_units: 0,
            live_units: 45,
            player_units: 12,
            agent_units: 11,
            house_units: 12,
            venue_units: 10,
            unique_units: 5,
            escrowed_units: 28,
            locked_units: 26,
            collateral_units: 14,
            float_units: 33,
        }
    );

    let second = world
        .reconcile_supply_ledger_from_world()
        .expect("idempotent reconcile");
    assert!(!second.changed);
    assert_eq!(second.skus_checked, 11);
    assert!(second.adjusted_skus.is_empty());
    assert_eq!(second.minted_delta_units, 0);
    assert_eq!(second.burned_delta_units, 0);
    assert_eq!(second.unique_added, 0);
    assert_eq!(second.unique_revived, 0);
    assert_eq!(second.unique_marked_burned, 0);
    assert_eq!(second.unique_updated, 0);
    assert_eq!(second.live_units_after, 45);
    world
        .validate_supply_ledger()
        .expect("valid after second reconcile");
}

#[test]
#[allow(clippy::too_many_lines)]
fn storage_visitor_overflow_and_saturating_flags_match_reference() {
    let (mut world, profile_id) = empty_fixture_world();
    let now = world.world_time_ms;
    let future = Some(now.saturating_add(60_000));

    let mut stack = made_stack("stk_sat_a", "sku_sat_stack", &profile_id, u64::MAX);
    stack.collateral_id = Some("coll_sat".to_string());
    stack.unlock_at_ms = future;
    world.inventory.stacks.insert(stack.id.clone(), stack);
    let mut stack = made_stack("stk_sat_b", "sku_sat_stack", &profile_id, 5);
    stack.collateral_id = Some("coll_sat".to_string());
    stack.unlock_at_ms = future;
    world.inventory.stacks.insert(stack.id.clone(), stack);

    let mut order = made_order("ord_sat_a", "venue_sat");
    let mut lot = made_stack_lot("sku_sat_escrow", u64::MAX);
    lot.collateral_id = Some("coll_sat_ignored".to_string());
    lot.unlock_at_ms = future;
    order.escrow.stack_lots = vec![lot];
    world.market.orders.insert(order.id.clone(), order);
    let mut order = made_order("ord_sat_b", "venue_sat");
    let mut lot = made_stack_lot("sku_sat_escrow", 5);
    lot.collateral_id = Some("coll_sat_ignored".to_string());
    lot.unlock_at_ms = future;
    order.escrow.stack_lots = vec![lot];
    world.market.orders.insert(order.id.clone(), order);

    let expected = BTreeMap::from([
        ("sku_sat_escrow", (u64::MAX, u64::MAX, 0)),
        ("sku_sat_stack", (0, u64::MAX, u64::MAX)),
    ]);
    let actual_flags = world.supply_storage_flag_map();
    let expected_flags: BTreeMap<String, (u64, u64, u64)> = expected
        .into_iter()
        .map(|(sku, flags)| (sku.to_string(), flags))
        .collect();
    assert_eq!(actual_flags, expected_flags);
    assert_eq!(actual_flags, reference_scan_map(&world));
    for (sku, flags) in &expected_flags {
        assert_eq!(reference_single_flags(&world, sku), *flags);
        let view = world.supply_float_view(sku);
        assert_eq!(
            (
                view.escrowed_units,
                view.locked_units,
                view.collateral_units
            ),
            *flags
        );
    }
    assert_eq!(
        world.supply_float_views_for_skus(&expected_flags.keys().cloned().collect::<Vec<_>>()),
        expected_flags
            .keys()
            .map(|sku| (sku.clone(), world.supply_float_view(sku)))
            .collect()
    );

    let actual_err = world
        .derive_supply_from_storage()
        .expect_err("overflow rejected");
    let reference_err = reference_derive_supply(&world).expect_err("reference overflow rejected");
    assert_eq!(actual_err, reference_err);
    assert_eq!(
        actual_err,
        SupplyLedgerError::Overflow("actual owner bucket".to_string())
    );
}
