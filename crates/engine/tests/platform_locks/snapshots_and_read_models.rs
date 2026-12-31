//! Snapshot lock-scope roundtrips/validation and platform-aware read models.

use domain::enums::{LockKind, LockScope};
use engine::exchange::{TradeQuery, partner_inventory, query_trade_inventory, resolve_partner};
use engine::world::World;

use super::support::{OTHER_STICKER, STICKER, T0, TARGET_STACK, profile, sell_order, setup};

#[test]
fn snapshot_lock_scopes_default_legacy_roundtrip_and_validate() {
    let mut world = setup();
    let owner = profile(&mut world, "Snapshotter");
    let unlock = T0 + 600_000;
    let legacy_id = world
        .mint_stack(
            &owner,
            STICKER,
            1,
            100,
            "test",
            Some(unlock),
            Some(LockKind::Purchase),
        )
        .expect("legacy lock");
    let scoped_id = world
        .mint_stack_scoped(
            &owner,
            STICKER,
            1,
            100,
            "test",
            Some(unlock),
            Some(LockKind::Purchase),
            LockScope::Market,
        )
        .expect("scoped lock");
    let value = world.to_snapshot_value().expect("snapshot");
    assert_eq!(
        value["inventory"]["stacks"][&legacy_id]["lock_scope"],
        serde_json::Value::Null,
        "legacy Both scope is omitted to preserve snapshot compatibility"
    );
    assert_eq!(
        value["inventory"]["stacks"][&scoped_id]["lock_scope"],
        serde_json::json!("market")
    );
    let decoded = World::from_snapshot_value(value).expect("decode snapshot");
    assert_eq!(
        decoded.inventory.stacks[&legacy_id].lock_scope,
        LockScope::Both
    );
    assert_eq!(
        decoded.inventory.stacks[&scoped_id].lock_scope,
        LockScope::Market
    );
    decoded.validate_invariants().expect("valid snapshot");

    // Malformed concrete scope without a complete lock record is rejected.
    let mut malformed = decoded.to_snapshot_value().expect("snapshot");
    malformed["inventory"]["stacks"][&legacy_id]["lock_scope"] = serde_json::json!("non_market");
    malformed["inventory"]["stacks"][&legacy_id]["unlock_at_ms"] = serde_json::Value::Null;
    malformed["inventory"]["stacks"][&legacy_id]["lock_kind"] = serde_json::Value::Null;
    let err = World::from_snapshot_value(malformed).expect_err("invalid lock scope");
    assert!(
        err.to_string().contains("lock_scope"),
        "unexpected error: {err}"
    );

    // Legacy snapshot keys are still recognized and no duplicate expiry
    // notification is emitted when scope-aware state already covers them.
    let mut notify_world = setup();
    let owner = profile(&mut notify_world, "Notifier");
    let stack_id = notify_world
        .mint_stack_scoped(
            &owner,
            STICKER,
            1,
            100,
            "test",
            Some(T0 + 10),
            Some(LockKind::Purchase),
            LockScope::NonMarket,
        )
        .expect("locked stack");
    let legacy_key = format!("stack:{stack_id}:{}", T0 + 10);
    notify_world.trade_lock_notified.insert(legacy_key);
    assert_eq!(notify_world.sweep_trade_lock_notifications(T0 + 11), 0);
    let scoped_key = format!("stack:{stack_id}:{}:non_market", T0 + 10);
    assert!(!notify_world.trade_lock_notified.contains(&scoped_key));
    notify_world.trade_lock_notified.clear();
    assert_eq!(notify_world.sweep_trade_lock_notifications(T0 + 11), 1);
    assert!(notify_world.trade_lock_notified.contains(&scoped_key));
    assert_eq!(notify_world.sweep_trade_lock_notifications(T0 + 12), 0);
}

#[test]
fn snapshot_validation_rejects_malformed_order_escrow_stack_lot_locks() {
    let mut world = setup();
    let owner = profile(&mut world, "OrderEscrowSnapshot");
    let unlock = T0 + 600_000;
    let _stack_id = world
        .mint_stack_scoped(
            &owner,
            STICKER,
            2,
            200,
            "market",
            Some(unlock),
            Some(LockKind::Purchase),
            LockScope::NonMarket,
        )
        .expect("market locked stack");
    let placed = world
        .place_order(&owner, &sell_order(STICKER, 999_999, 1), T0)
        .expect("resting sell escrow");
    let order_id = placed.order.id.clone();
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let lot = &snapshot["market"]["orders"][&order_id]["escrow"]["stack_lots"][0];
    assert_eq!(lot["lock_scope"], "non_market");
    assert_eq!(lot["unlock_at_ms"], serde_json::json!(unlock));
    assert_eq!(lot["lock_kind"], "purchase");
    let mut malformed = snapshot;
    malformed["market"]["orders"][&order_id]["escrow"]["stack_lots"][0]["lock_scope"] =
        serde_json::json!("market");
    malformed["market"]["orders"][&order_id]["escrow"]["stack_lots"][0]["unlock_at_ms"] =
        serde_json::Value::Null;
    malformed["market"]["orders"][&order_id]["escrow"]["stack_lots"][0]["lock_kind"] =
        serde_json::Value::Null;
    let err = World::from_snapshot_value(malformed)
        .expect_err("malformed order escrow StackLot lock record");
    assert!(
        err.to_string().contains("lock_scope"),
        "unexpected error: {err}"
    );
}

#[test]
fn trade_and_partner_read_models_expose_per_platform_lock_fields() {
    let mut world = setup();
    let owner = profile(&mut world, "BookOwner");
    let viewer = profile(&mut world, "BookViewer");
    let unlock = T0 + 600_000;
    // Market acquisition: visible in Platform 2 books, blocked only on Market.
    world
        .mint_stack_scoped(
            &owner,
            STICKER,
            2,
            200,
            "vault",
            Some(unlock),
            Some(LockKind::Purchase),
            LockScope::Market,
        )
        .expect("market-locked stack");
    // Platform 2 acquisition lock: hidden from Platform 2 trade books.
    world
        .mint_stack_scoped(
            &owner,
            OTHER_STICKER,
            1,
            100,
            "market",
            Some(unlock),
            Some(LockKind::Purchase),
            LockScope::NonMarket,
        )
        .expect("platform2-locked stack");
    let partner_id = format!("profile_{owner}");
    let partner = resolve_partner(&world, &partner_id, Some(&viewer)).expect("profile partner");
    let page = query_trade_inventory(&world, &partner, Some(&viewer), &TradeQuery::default());
    let visible = page
        .items
        .iter()
        .find(|item| item.sku == STICKER)
        .expect("market-locked position visible on Platform 2");
    assert_eq!(visible.lock_scope, LockScope::Market);
    assert!(visible.locked_market);
    assert!(!visible.locked_non_market);
    assert!(!visible.locked, "legacy trade flag is Platform 2");
    assert_eq!(visible.lock_kind, Some(LockKind::Purchase));
    assert_eq!(visible.unlock_at_ms, Some(unlock));
    assert!(
        page.items.iter().all(|item| item.sku != OTHER_STICKER),
        "NonMarket-locked positions stay hidden from Platform 2 trade books"
    );
    let partner_rows = partner_inventory(&world, &partner);
    let partner_visible = partner_rows
        .iter()
        .find(|item| item.sku == STICKER)
        .expect("market-locked partner row");
    assert_eq!(partner_visible.lock_scope, LockScope::Market);
    assert!(partner_visible.locked_market);
    assert!(!partner_visible.locked_non_market);
    assert_eq!(partner_visible.lock_kind, Some(LockKind::Purchase));
    assert_eq!(partner_visible.unlock_at_ms, Some(unlock));
    assert!(
        partner_rows.iter().all(|item| item.sku != OTHER_STICKER),
        "NonMarket-locked partner rows stay hidden"
    );
}

#[test]
fn lock_expiry_notifications_are_platform_aware_and_scoped() {
    let mut world = setup();
    let owner = profile(&mut world, "ScopeNotify");
    let unlock = T0 + 5;
    for (sku, scope) in [
        (STICKER, LockScope::Market),
        (OTHER_STICKER, LockScope::NonMarket),
        (TARGET_STACK, LockScope::Both),
    ] {
        world
            .mint_stack_scoped(
                &owner,
                sku,
                1,
                100,
                "test",
                Some(unlock),
                Some(LockKind::Purchase),
                scope,
            )
            .expect("mint scoped stack");
    }
    assert_eq!(world.sweep_trade_lock_notifications(T0 + 10), 3);
    let notifications = world
        .profile(&owner)
        .expect("profile")
        .notifications
        .clone();
    for (sku, scope, title, destination) in [
        (
            STICKER,
            LockScope::Market,
            "Market lock expired",
            "available on Market.",
        ),
        (
            OTHER_STICKER,
            LockScope::NonMarket,
            "Vault/Trade lock expired",
            "available on Vault/Trade.",
        ),
        (
            TARGET_STACK,
            LockScope::Both,
            "Trade lock expired",
            "available on Market and Vault/Trade.",
        ),
    ] {
        let note = notifications
            .iter()
            .find(|note| note.kind == "trade_lock_expired" && note.message.contains(sku))
            .unwrap_or_else(|| panic!("missing notification for {sku}"));
        assert_eq!(note.lock_scope, Some(scope));
        assert_eq!(note.title, title);
        assert!(
            note.message.contains(destination),
            "unexpected message for {sku}: {}",
            note.message
        );
    }
    // Idempotent and no duplicate notifications for the same scoped keys.
    assert_eq!(world.sweep_trade_lock_notifications(T0 + 10), 0);
}
