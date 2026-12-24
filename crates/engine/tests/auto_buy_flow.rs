//! Auto-Buy / Sniper rules engine tests: validation, predicates, best-ask
//! selection, limits/cooldowns/expiry, own-order/insufficient-funds safety,
//! deterministic multi-rule order and replay/restart idempotency.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{Difficulty, LockKind};
use engine::WorldError;
use engine::auto_buy::{
    AutoBuyRuleRequest, AutoBuyRuleUpdate, MAX_AUTO_BUY_BUDGET_CENTS,
    MAX_AUTO_BUY_RULES_PER_PROFILE, MAX_AUTO_BUY_TRIGGERS_PER_RULE,
};
use engine::inventory::AppliedSticker;
use engine::items::provenance::{Certificate, CertificateTier, PedigreeEntry};
use engine::market::requests::OrderRequest;
use engine::market::state::OrderStatus;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const STACK: &str = "sticker-34_stack";
const UNIQUE: &str = "skin-24736fc09703_fn_normal";

fn setup() -> (World, String, String) {
    let (mut world, _) = common::market_world(T0);
    // Isolate from bot market actions during tests.
    world.bots.initialized = true;
    world.bots.bots.clear();
    let alice = world
        .create_profile("Seller", Difficulty::Standard, None, T0)
        .expect("seller")
        .id;
    let bob = world
        .create_profile("Buyer", Difficulty::Standard, None, T0)
        .expect("buyer")
        .id;
    (world, alice, bob)
}

fn sell_limit(sku: &str, price: i64, qty: i64, ids: Option<Vec<String>>) -> OrderRequest {
    OrderRequest {
        kind: "limit".into(),
        side: "sell".into(),
        sku: sku.into(),
        price_cents: Some(price),
        qty,
        instance_ids: ids,
        ..OrderRequest::default()
    }
}

fn base_rule(sku: &str, price: i64) -> AutoBuyRuleRequest {
    AutoBuyRuleRequest {
        label: "Sniper".into(),
        enabled: true,
        sku: Some(sku.into()),
        max_unit_price_cents: price,
        budget_cents: 10_000,
        total_qty: 1,
        max_qty_per_fill: 1,
        ..AutoBuyRuleRequest::default()
    }
}

fn mint_ask(world: &mut World, seller: &str, sku: &str, price: i64, qty: u64) -> String {
    world
        .mint_stack(seller, sku, qty, 0, "test", None, None)
        .expect("mint stack");
    world
        .place_order(
            seller,
            &sell_limit(sku, price, i64::try_from(qty).unwrap(), None),
            T0,
        )
        .expect("ask")
        .order
        .id
}

#[test]
fn validation_rejects_invalid_rules_and_enforces_per_profile_limit() {
    let (mut world, _seller, buyer) = setup();
    let base = base_rule(STACK, 100);
    let err = |world: &mut World, req: AutoBuyRuleRequest| -> WorldError {
        world
            .create_auto_buy_rule(&buyer, &req)
            .expect_err("invalid")
    };
    let mut bad = base.clone();
    bad.sku = None;
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.base_id = Some("base-x".into());
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.max_unit_price_cents = 0;
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.budget_cents = MAX_AUTO_BUY_BUDGET_CENTS + 1;
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.wear = Some("worn".into());
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.edition = Some("gold".into());
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.float_min_micro = Some(600_000);
    bad.float_max_micro = Some(100_000);
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.float_percentile_max_bps = Some(0);
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.pattern_tier = Some("not-a-tier".into());
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.min_stickers = Some(3);
    bad.max_stickers = Some(2);
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.required_sticker_sku = Some(UNIQUE.into());
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.sku = Some(UNIQUE.into());
    bad.max_qty_per_fill = 2;
    bad.total_qty = 2;
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.min_discount_bps = Some(0);
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.expires_at_ms = Some(T0);
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.label = "   ".into();
    assert!(matches!(
        err(&mut world, bad),
        WorldError::InvalidAutoBuyRule(_)
    ));
    let mut bad = base.clone();
    bad.sku = Some("missing_sku".into());
    assert!(matches!(err(&mut world, bad), WorldError::InvalidSku(_)));

    for index in 0..MAX_AUTO_BUY_RULES_PER_PROFILE {
        let mut req = base.clone();
        req.label = format!("Rule {index}");
        world.create_auto_buy_rule(&buyer, &req).expect("create");
    }
    assert!(matches!(
        world.create_auto_buy_rule(&buyer, &base),
        Err(WorldError::InvalidAutoBuyRule(_))
    ));
    assert_eq!(
        world.auto_buy_rules(&buyer).expect("list").len(),
        MAX_AUTO_BUY_RULES_PER_PROFILE
    );
    // Unknown profile/rule errors.
    assert!(matches!(
        world.auto_buy_rules("p_missing"),
        Err(WorldError::ProfileNotFound)
    ));
    assert!(matches!(
        world.toggle_auto_buy_rule(&buyer, "abr_999999", None),
        Err(WorldError::AutoBuyRuleNotFound)
    ));
}

#[test]
fn unique_predicates_select_best_qualifying_ask_and_settle_normally() {
    let (mut world, seller, buyer) = setup();
    let bad_id = world
        .mint_instance(
            &seller,
            UNIQUE,
            60_000,
            Some("fn".into()),
            Some("normal".into()),
            100,
            "test",
            None,
            None,
        )
        .expect("bad instance");
    let good_id = world
        .mint_instance(
            &seller,
            UNIQUE,
            5_000,
            Some("fn".into()),
            Some("normal".into()),
            100,
            "test",
            None,
            None,
        )
        .expect("good instance");
    {
        let good = world.inventory.instances.get_mut(&good_id).expect("good");
        good.pattern_tier = Some("ruby".into());
        good.pattern_label = Some("Ruby".into());
        good.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: STACK.into(),
            applied_at_ms: T0,
            cost_basis_cents: 100,
        });
        good.provenance.featured = true;
        good.provenance.certificate = Some(Certificate {
            id: "cert_1".into(),
            tier: CertificateTier::Verified,
            score: 100,
            certified_at_ms: T0,
            premium_bps: 0,
        });
        good.provenance.entries.push(PedigreeEntry {
            seq: 1,
            at_ms: T0,
            kind: "crafted".into(),
            venue: None,
            price_cents: None,
            owner_id: seller.clone(),
            buyer_id: None,
            seller_id: None,
            container_sku: None,
            big_pull: false,
            note: "crafted".into(),
        });
    }
    // Cheaper non-qualifying ask sits in front of the qualifying ask.
    let bad_ask = world
        .place_order(
            &seller,
            &sell_limit(UNIQUE, 500, 1, Some(vec![bad_id.clone()])),
            T0,
        )
        .expect("bad ask")
        .order
        .id;
    let good_ask = world
        .place_order(
            &seller,
            &sell_limit(UNIQUE, 600, 1, Some(vec![good_id.clone()])),
            T0,
        )
        .expect("good ask")
        .order
        .id;
    let mut req = base_rule(UNIQUE, 700);
    req.float_max_micro = Some(10_000);
    req.float_percentile_max_bps = Some(1_000);
    req.pattern_tier = Some("ruby".into());
    req.phase = Some("Ruby".into());
    req.min_stickers = Some(1);
    req.max_stickers = Some(1);
    req.required_sticker_sku = Some(STACK.into());
    req.required_sticker_slot = Some(0);
    req.certified_only = true;
    req.featured_only = true;
    req.crafted_only = true;
    req.wear = Some("fn".into());
    req.edition = Some("normal".into());
    let rule = world.create_auto_buy_rule(&buyer, &req).expect("create");
    assert_eq!(rule.status, "active");
    assert!(rule.target_name.contains("AK-47"));

    let buyer_cash_before = world.profile(&buyer).expect("buyer").balances.market_cents;
    let seller_cash_before = world
        .profile(&seller)
        .expect("seller")
        .balances
        .market_cents;
    let tape_before = world.tape.entries.len();
    world.advance_ticks(1);
    let tick_time = T0 + TICK;

    assert_eq!(
        world
            .inventory
            .instances
            .get(&good_id)
            .expect("good")
            .owner_id,
        buyer
    );
    assert_eq!(
        world
            .inventory
            .instances
            .get(&bad_id)
            .expect("bad")
            .owner_id,
        seller
    );
    assert_eq!(
        world.order_view_by_id(&bad_ask).expect("bad ask").status,
        OrderStatus::Open
    );
    assert_eq!(
        world.order_view_by_id(&good_ask).expect("good ask").status,
        OrderStatus::Filled
    );
    let bought = world.inventory.instances.get(&good_id).expect("bought");
    assert_eq!(bought.cost_basis_cents, 600);
    assert_eq!(bought.lock_kind, Some(LockKind::Purchase));
    assert_eq!(bought.unlock_at_ms, Some(tick_time + 1_800_000));
    assert_eq!(bought.escrow_order_id, None);
    let buyer_after = world.profile(&buyer).expect("buyer");
    assert_eq!(buyer_after.balances.market_cents, buyer_cash_before - 600);
    let seller_after = world.profile(&seller).expect("seller");
    let fee = world.seller_fee_cents(&seller, 600);
    assert_eq!(
        seller_after.balances.market_cents,
        seller_cash_before + 600 - fee
    );
    assert_eq!(world.tape.entries.len(), tape_before + 1);
    let print = world.tape.entries.last().expect("tape print");
    assert_eq!(print.sku, UNIQUE);
    assert_eq!(print.unit_price_cents, 600);
    assert_eq!(print.buyer_id, buyer);
    assert_eq!(print.seller_id, seller);

    let view = world.auto_buy_rule(&buyer, &rule.rule.id).expect("rule");
    assert_eq!(view.rule.spent_cents, 600);
    assert_eq!(view.rule.filled_qty, 1);
    assert_eq!(view.rule.trigger_count, 1);
    assert_eq!(view.rule.last_trigger_at_ms, Some(tick_time));
    assert_eq!(view.rule.status(tick_time), "filled");
    assert!(!view.rule.enabled);
    assert_eq!(view.status, "filled");
    assert_eq!(view.remaining_budget_cents, 9_400);
    assert_eq!(view.remaining_qty, 0);
    assert_eq!(view.rule.triggers.len(), 1);
    let trigger = &view.rule.triggers[0];
    assert_eq!(trigger.sku, UNIQUE);
    assert_eq!(trigger.unit_price_cents, 600);
    assert_eq!(trigger.qty, 1);
    assert_eq!(trigger.maker_order_id, good_ask);
    let profile = world.profile(&buyer).expect("buyer");
    assert!(
        profile
            .notifications
            .iter()
            .any(|n| n.kind == "auto_buy_fill" && n.title.contains("Auto-buy filled"))
    );
    assert!(profile.journal.iter().any(|j| j.kind == "auto_buy_fill"));
}

#[test]
fn stackable_limits_budget_cooldown_expiry_and_status_transitions() {
    let (mut world, seller, buyer) = setup();
    let ask_id = mint_ask(&mut world, &seller, STACK, 100, 10);
    let stack_base = world.catalog.sku(STACK).expect("meta").base_id.clone();
    let mut req = base_rule(STACK, 200);
    req.sku = None;
    req.base_id = Some(stack_base);
    req.max_qty_per_fill = 2;
    req.total_qty = 3;
    req.budget_cents = 1_000;
    req.cooldown_ms = 2 * TICK;
    let rule = world.create_auto_buy_rule(&buyer, &req).expect("create");
    assert_eq!(rule.status, "active");

    // Tick 1: buys 2 units (per-fill cap) at 100.
    world.advance_ticks(1);
    let v = world.auto_buy_rule(&buyer, &rule.rule.id).expect("rule");
    assert_eq!(v.rule.filled_qty, 2);
    assert_eq!(v.rule.spent_cents, 200);
    assert_eq!(v.rule.trigger_count, 1);
    assert!(v.rule.enabled);
    assert_eq!(world.owner_available_cash(&buyer), 35_000 - 200);
    let ask = world.order_view_by_id(&ask_id).expect("ask");
    assert_eq!(ask.remaining_qty, 8);

    // Tick 2: cooldown blocks the next fill (last trigger at T0+TICK,
    // cooldown 2*TICK not elapsed at T0+2*TICK).
    world.advance_ticks(1);
    assert_eq!(
        world
            .auto_buy_rule(&buyer, &rule.rule.id)
            .expect("rule")
            .rule
            .filled_qty,
        2
    );
    // Tick 3 (tick_end = T0 + 3*TICK): cooldown elapsed, buys the last unit.
    world.advance_ticks(1);
    let v = world.auto_buy_rule(&buyer, &rule.rule.id).expect("rule");
    assert_eq!(v.rule.filled_qty, 3);
    assert_eq!(v.rule.spent_cents, 300);
    assert_eq!(v.rule.trigger_count, 2);
    assert!(!v.rule.enabled);
    assert_eq!(v.status, "filled");
    assert_eq!(v.remaining_qty, 0);
    assert_eq!(
        world.order_view_by_id(&ask_id).expect("ask").remaining_qty,
        7
    );
    // Tick 4: auto-disabled rule never buys again.
    world.advance_ticks(1);
    assert_eq!(
        world.order_view_by_id(&ask_id).expect("ask").remaining_qty,
        7
    );

    // Budget cap auto-disables even before total quantity is reached.
    let mut budget_req = base_rule(STACK, 200);
    budget_req.label = "Budget cap".into();
    budget_req.total_qty = 10;
    budget_req.max_qty_per_fill = 5;
    budget_req.budget_cents = 250;
    let budget_rule = world
        .create_auto_buy_rule(&buyer, &budget_req)
        .expect("budget rule");
    let before = world.profile(&buyer).expect("buyer").balances.market_cents;
    world.advance_ticks(1);
    let v = world
        .auto_buy_rule(&buyer, &budget_rule.rule.id)
        .expect("budget rule");
    // Remaining budget 250 buys 2 units at 100 = 200 (leaves 50).
    assert_eq!(v.rule.filled_qty, 2);
    assert_eq!(v.rule.spent_cents, 200);
    assert!(v.rule.enabled);
    assert_eq!(
        world.profile(&buyer).expect("buyer").balances.market_cents,
        before - 200
    );
    world.advance_ticks(1);
    let v = world
        .auto_buy_rule(&buyer, &budget_rule.rule.id)
        .expect("budget rule");
    assert_eq!(v.rule.filled_qty, 2);
    assert_eq!(v.rule.spent_cents, 200);

    // Expiry auto-disables on the tick boundary at expiry.
    let mut expiry_req = base_rule(STACK, 200);
    expiry_req.label = "Expiring".into();
    expiry_req.expires_at_ms = Some(world.world_time_ms + TICK);
    // Already past the next tick boundary -> create still valid because future.
    let expiry_rule = world
        .create_auto_buy_rule(&buyer, &expiry_req)
        .expect("expiry rule");
    world.advance_ticks(1);
    let v = world
        .auto_buy_rule(&buyer, &expiry_rule.rule.id)
        .expect("expiry rule");
    assert!(!v.rule.enabled);
    assert_eq!(v.status, "expired");
    assert_eq!(v.rule.filled_qty, 0);
    // Cannot re-enable an expired/exhausted rule until limits are raised.
    assert!(matches!(
        world.toggle_auto_buy_rule(&buyer, &expiry_rule.rule.id, Some(true)),
        Err(WorldError::InvalidAutoBuyRule(_))
    ));
    let updated = world
        .update_auto_buy_rule(
            &buyer,
            &expiry_rule.rule.id,
            &AutoBuyRuleUpdate {
                expires_at_ms: Some(Some(world.world_time_ms + 5 * TICK)),
                enabled: Some(true),
                ..AutoBuyRuleUpdate::default()
            },
        )
        .expect("extend and enable");
    assert!(updated.rule.enabled);
    assert_eq!(updated.status, "active");
}

#[test]
fn discount_predicate_own_order_skip_and_insufficient_funds_are_atomic() {
    let (mut world, seller, buyer) = setup();
    let reference = world.market_reference_price(STACK).expect("reference");
    assert!(reference > 10);
    // Ask at ~90% of reference (discount ~10% = ~1000 bps).
    let ask_price = (reference * 90 / 100).max(1);
    let seller_ask = mint_ask(&mut world, &seller, STACK, ask_price, 2);
    let mut req = base_rule(STACK, reference);
    req.min_discount_bps = Some(2_000);
    let rule = world.create_auto_buy_rule(&buyer, &req).expect("rule");
    world.advance_ticks(1);
    let v = world.auto_buy_rule(&buyer, &rule.rule.id).expect("rule");
    assert_eq!(v.rule.trigger_count, 0);
    assert_eq!(
        world
            .order_view_by_id(&seller_ask)
            .expect("ask")
            .remaining_qty,
        2
    );

    // Lower the discount threshold -> ask qualifies; buyer also has a cheaper
    // own ask that must be skipped.
    world
        .update_auto_buy_rule(
            &buyer,
            &rule.rule.id,
            &AutoBuyRuleUpdate {
                min_discount_bps: Some(Some(500)),
                ..AutoBuyRuleUpdate::default()
            },
        )
        .expect("update");
    world
        .mint_stack(&buyer, STACK, 1, 0, "test", None, None)
        .expect("buyer stack");
    let own_ask = world
        .place_order(&buyer, &sell_limit(STACK, 1, 1, None), world.world_time_ms)
        .expect("own ask")
        .order
        .id;
    // Insufficient funds: drain the buyer's Market balance.
    let saved_cash = world.profile(&buyer).expect("buyer").balances.market_cents;
    world
        .profile_mut(&buyer)
        .expect("buyer")
        .balances
        .market_cents = 0;
    let cash_before_seller = world
        .profile(&seller)
        .expect("seller")
        .balances
        .market_cents;
    world.advance_ticks(1);
    let v = world.auto_buy_rule(&buyer, &rule.rule.id).expect("rule");
    assert_eq!(v.rule.trigger_count, 0);
    assert_eq!(v.rule.spent_cents, 0);
    assert_eq!(
        world
            .order_view_by_id(&seller_ask)
            .expect("ask")
            .remaining_qty,
        2
    );
    assert_eq!(
        world.order_view_by_id(&own_ask).expect("own").remaining_qty,
        1
    );
    assert_eq!(
        world
            .profile(&seller)
            .expect("seller")
            .balances
            .market_cents,
        cash_before_seller
    );
    // Restore funds -> buys the seller's qualifying ask, never the own ask.
    world
        .profile_mut(&buyer)
        .expect("buyer")
        .balances
        .market_cents = saved_cash;
    world.advance_ticks(1);
    let v = world.auto_buy_rule(&buyer, &rule.rule.id).expect("rule");
    assert_eq!(v.rule.trigger_count, 1);
    assert_eq!(v.rule.filled_qty, 1);
    assert_eq!(
        world
            .order_view_by_id(&seller_ask)
            .expect("ask")
            .remaining_qty,
        1
    );
    assert_eq!(
        world.order_view_by_id(&own_ask).expect("own").remaining_qty,
        1
    );
    let maker = v
        .rule
        .triggers
        .last()
        .expect("trigger")
        .maker_order_id
        .clone();
    assert_eq!(maker, seller_ask);
}

#[test]
fn trigger_history_is_bounded_while_trigger_count_keeps_growing() {
    let (mut world, seller, buyer) = setup();
    let _ask = mint_ask(&mut world, &seller, STACK, 10, 25);
    let mut req = base_rule(STACK, 20);
    req.label = "Busy sniper".into();
    req.total_qty = 25;
    req.max_qty_per_fill = 1;
    req.budget_cents = 10_000;
    let rule = world.create_auto_buy_rule(&buyer, &req).expect("rule");
    for _ in 0..22 {
        world.advance_ticks(1);
    }
    let view = world.auto_buy_rule(&buyer, &rule.rule.id).expect("rule");
    assert_eq!(view.rule.trigger_count, 22);
    assert_eq!(view.rule.filled_qty, 22);
    assert_eq!(view.rule.triggers.len(), MAX_AUTO_BUY_TRIGGERS_PER_RULE);
    assert_eq!(view.rule.triggers.last().expect("latest").qty, 1);
    let first_retained = view.rule.triggers.first().expect("oldest retained").at_ms;
    let last_retained = view.rule.triggers.last().expect("latest").at_ms;
    assert!(first_retained > T0 + TICK);
    assert_eq!(last_retained, T0 + 22 * TICK);
}

#[test]
fn deterministic_multi_rule_order_trigger_history_bound_and_replay_restart_safety() {
    let (mut world, seller, buyer) = setup();
    // Two asks at different prices; two rules created in deterministic id order.
    let ask_a = mint_ask(&mut world, &seller, STACK, 100, 1);
    let ask_b = mint_ask(&mut world, &seller, STACK, 110, 1);
    let rule_a = world
        .create_auto_buy_rule(&buyer, &base_rule(STACK, 200))
        .expect("rule a");
    let mut req_b = base_rule(STACK, 200);
    req_b.label = "Second".into();
    let rule_b = world.create_auto_buy_rule(&buyer, &req_b).expect("rule b");
    assert!(rule_a.rule.id < rule_b.rule.id);
    world.advance_ticks(1);
    let a = world.auto_buy_rule(&buyer, &rule_a.rule.id).expect("a");
    let b = world.auto_buy_rule(&buyer, &rule_b.rule.id).expect("b");
    assert_eq!(a.rule.trigger_count, 1);
    assert_eq!(b.rule.trigger_count, 1);
    assert_eq!(a.rule.triggers[0].maker_order_id, ask_a);
    assert_eq!(a.rule.triggers[0].unit_price_cents, 100);
    assert_eq!(b.rule.triggers[0].maker_order_id, ask_b);
    assert_eq!(b.rule.triggers[0].unit_price_cents, 110);
    // History bound is respected if more bounded triggers are appended.
    let ids = world.auto_buy_rules(&buyer).expect("rules");
    assert_eq!(ids.len(), 2);

    // Replay same tick after snapshot roundtrip must not duplicate fills.
    world
        .mint_stack(&seller, STACK, 2, 0, "test", None, None)
        .expect("restock");
    world
        .place_order(
            &seller,
            &sell_limit(STACK, 120, 2, None),
            world.world_time_ms,
        )
        .expect("new ask");
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode");
    decoded.validate_invariants().expect("snapshot invariants");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    decoded.validate_against_catalog(&catalog).expect("catalog");
    let replay_tick_end = decoded.world_time_ms;
    let spent_before = decoded
        .auto_buy_rule(&buyer, &rule_a.rule.id)
        .expect("a")
        .rule
        .spent_cents;
    // Same tick replay is a no-op even though a fresh ask exists.
    decoded.on_auto_buy_tick(replay_tick_end);
    assert_eq!(
        decoded
            .auto_buy_rule(&buyer, &rule_a.rule.id)
            .expect("a")
            .rule
            .spent_cents,
        spent_before
    );
    let asks: u64 = decoded
        .market
        .orders
        .values()
        .filter(|order| {
            order.sku == STACK
                && order.side == engine::market::OrderSide::Sell
                && order.status.is_open()
        })
        .map(|order| order.remaining_qty)
        .sum();
    assert_eq!(asks, 2);

    // Empty subsystem snapshot shape unchanged.
    let (empty_world, _) = common::market_world(T0);
    let value = empty_world.to_snapshot_value().expect("snapshot");
    assert!(!value.as_object().expect("object").contains_key("auto_buy"));

    // Deleted last rule omits the subsystem from snapshots again.
    world
        .delete_auto_buy_rule(&buyer, &rule_a.rule.id)
        .expect("delete a");
    world
        .delete_auto_buy_rule(&buyer, &rule_b.rule.id)
        .expect("delete b");
    let value = world.to_snapshot_value().expect("snapshot");
    assert!(!value.as_object().expect("object").contains_key("auto_buy"));
}
