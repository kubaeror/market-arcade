//! Collateral blocking across inventory paths and mixed-lock collateral metadata/liquidation.

use domain::enums::{LockKind, LockScope, TradePlatform, Venue};
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, HOUSE_LIQUIDATION_ACTOR};
use engine::inventory::{MoveInventoryRequest, StackMoveRequest};
use engine::items::stickers::{StickerCraftRequest, StickerLineRequest};
use engine::items::tradeup::TradeUpRequest;
use engine::lots::CreateBundleRequest;
use engine::quiet::QuietDealRequest;
use engine::venues::StackLine;
use engine::wanted::WantedAdRequest;

use super::support::*;

#[test]
fn collateral_blocked_in_all_requested_paths_with_specific_errors() {
    use domain::enums::ContactId;
    use domain::enums::Difficulty;

    let mut world = load_world();
    let alice = world
        .create_profile("Blocked Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    if let Some(profile) = world.profile_mut(&alice) {
        profile.balances.vault_cents = 200_000;
        profile.balances.market_cents = 200_000;
        let cipher = profile
            .contacts
            .get_mut(&ContactId::CipherNowak)
            .expect("cipher");
        cipher.unlocked = true;
        cipher.level = 1;
    }
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let container = world
        .catalog
        .skus
        .keys()
        .find(|sku| world.catalog.container_by_sku(sku).is_some())
        .cloned()
        .expect("container");
    let (instance, _) = mint_collateral(&mut world, &alice, &unique, &stack_sku);
    let container_stack = world
        .mint_stack(&alice, &container, 2, 100, "test", None, None)
        .expect("container stack");
    world
        .add_credit_collateral(
            &alice,
            &CreditCollateralRequest {
                instance_ids: vec![instance.clone()],
                stacks: vec![
                    StackLine {
                        sku: stack_sku.clone(),
                        qty: 10,
                    },
                    StackLine {
                        sku: container.clone(),
                        qty: 2,
                    },
                ],
            },
            T0,
        )
        .expect("collateral");

    // Containers: preview reason + execution CollateralLocked.
    let container_request = engine::items::containers::ContainerOpenRequest {
        sku: container.clone(),
        qty: Some(1),
        all_possible: None,
    };
    let preview = world
        .preview_container_open(&alice, &container_request)
        .expect("preview");
    assert!(!preview.can_open);
    assert_eq!(preview.reason.as_deref(), Some("collateral_locked"));
    let err = world
        .open_containers(&alice, &container_request, T0)
        .expect_err("container blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );

    // Exchange instances + stacks.
    for request in [
        engine::exchange::ExchangeOfferRequest {
            partner_id: "trade_desk".to_string(),
            give_instances: vec![instance.clone()],
            ..Default::default()
        },
        engine::exchange::ExchangeOfferRequest {
            partner_id: "trade_desk".to_string(),
            give_stacks: vec![StackLine {
                sku: stack_sku.clone(),
                qty: 1,
            }],
            ..Default::default()
        },
    ] {
        let err = world
            .create_exchange_offer(&alice, &request, T0)
            .expect_err("exchange blocked");
        assert!(
            matches!(err, WorldError::CollateralLocked { .. }),
            "{err:?}"
        );
    }

    // Quiet Desk instances + stacks.
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .id
        .clone();
    for request in [
        QuietDealRequest {
            counterparty_id: Some(cp.clone()),
            give_instances: vec![instance.clone()],
            ..Default::default()
        },
        QuietDealRequest {
            counterparty_id: Some(cp),
            give_stacks: vec![StackLine {
                sku: stack_sku.clone(),
                qty: 1,
            }],
            ..Default::default()
        },
    ] {
        let err = world
            .preview_quiet_deal(&alice, &request)
            .expect_err("quiet blocked");
        assert!(
            matches!(err, WorldError::CollateralLocked { .. }),
            "{err:?}"
        );
    }

    // Lockers (instances and stacks).
    let collateral_stack_id = world
        .credit
        .accounts
        .get(&alice)
        .and_then(|account| account.collateral_stacks.first().cloned())
        .expect("collateral stack id");
    let err = world
        .move_inventory(
            &alice,
            &MoveInventoryRequest {
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
                locker_id: Some("locker_1".to_string()),
            },
        )
        .expect_err("instance locker blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );
    let err = world
        .move_inventory(
            &alice,
            &MoveInventoryRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackMoveRequest {
                    stack_id: collateral_stack_id,
                    qty: Some(1),
                }],
                locker_id: Some("locker_1".to_string()),
            },
        )
        .expect_err("stack locker blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );

    // Wanted Board fulfillment (instance + stack).
    setup_actor(&mut world, "blocked_buyer", 500_000);
    let wanted_instance = world
        .create_actor_wanted_ad(
            "blocked_buyer",
            &WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(unique.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 50_000,
                partial_fill: false,
                duration_ms: None,
                title: String::new(),
            },
            T0,
        )
        .expect("wanted instance");
    let err = world
        .fulfill_wanted_ad_as(
            &alice,
            &wanted_instance.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect_err("wanted instance blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );
    let wanted_stack = world
        .create_actor_wanted_ad(
            "blocked_buyer",
            &WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 500,
                partial_fill: false,
                duration_ms: None,
                title: String::new(),
            },
            T0,
        )
        .expect("wanted stack");
    let err = world
        .fulfill_wanted_ad_as(
            &alice,
            &wanted_stack.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect_err("wanted stack blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );

    // Lot House bundle creation (instance + stack).
    for request in [
        CreateBundleRequest {
            title: "blocked".to_string(),
            description: "blocked".to_string(),
            instances: vec![instance.clone()],
            stacks: Vec::new(),
            price_cents: 1_000,
            duration_days: 1,
        },
        CreateBundleRequest {
            title: "blocked".to_string(),
            description: "blocked".to_string(),
            instances: Vec::new(),
            stacks: vec![StackLine {
                sku: stack_sku.clone(),
                qty: 1,
            }],
            price_cents: 1_000,
            duration_days: 1,
        },
    ] {
        let err = world
            .create_bundle_lot(&alice, &request, T0)
            .expect_err("lot blocked");
        assert!(
            matches!(err, WorldError::CollateralLocked { .. }),
            "{err:?}"
        );
    }

    // Trade-up + sticker craft.
    let err = world
        .preview_trade_up(
            &alice,
            &TradeUpRequest {
                instance_ids: vec![instance.clone()],
            },
        )
        .expect_err("tradeup blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );
    let err = world
        .preview_sticker_craft(
            &alice,
            &instance,
            &StickerCraftRequest {
                stickers: vec![StickerLineRequest {
                    sku: stack_sku,
                    qty: 1,
                }],
            },
        )
        .expect_err("sticker blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );
    let _ = container_stack;
}

#[test]
fn mixed_lock_same_sku_collateral_preserves_per_lot_metadata_through_pledge_remove_release() {
    let mut world = load_world();
    let actor = "mixed_lock_actor";
    setup_actor(&mut world, actor, 100_000);
    let stack_sku = cheap_stack(&world);
    let unlock = T0 + 10 * DAY;
    // First stack is unlocked (and gets the lower id, so the pledge planner
    // takes it first); second stack carries a Platform2 Market-blocking lock.
    let first_id = world
        .mint_stack(actor, &stack_sku, 2, 200, "test", None, None)
        .expect("first stack");
    let second_id = world
        .mint_stack_scoped(
            actor,
            &stack_sku,
            3,
            300,
            "vault",
            Some(unlock),
            Some(LockKind::Reward),
            LockScope::Market,
        )
        .expect("market locked stack");
    assert!(first_id < second_id);
    let request = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 5,
        }],
    };
    world
        .add_credit_collateral(actor, &request, T0)
        .expect("mixed pledge");
    let collateral_ids = world
        .credit
        .accounts
        .get(actor)
        .expect("credit account")
        .collateral_stacks
        .clone();
    assert_eq!(collateral_ids.len(), 2);
    let mut saw_unlocked_lot = false;
    let mut saw_market_lot = false;
    for id in &collateral_ids {
        let stack = world.inventory.stacks.get(id).expect("collateral stack");
        assert!(stack.is_collateral());
        if stack.qty == 2 {
            assert_eq!(stack.unlock_at_ms, None);
            assert_eq!(stack.lock_kind, None);
            assert_eq!(stack.lock_scope, LockScope::Both);
            saw_unlocked_lot = true;
        } else {
            assert_eq!(stack.qty, 3);
            assert_eq!(stack.unlock_at_ms, Some(unlock));
            assert_eq!(stack.lock_kind, Some(LockKind::Reward));
            assert_eq!(stack.lock_scope, LockScope::Market);
            saw_market_lot = true;
        }
    }
    assert!(saw_unlocked_lot && saw_market_lot);

    // Partial collateral removal splits the first (unlocked) lot and must
    // preserve each lot's own metadata.
    let removed = world
        .remove_credit_collateral(
            actor,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect("partial remove");
    assert_eq!(removed.added_or_removed_stacks.len(), 1);
    let freed = world
        .inventory
        .stacks
        .get(&removed.added_or_removed_stacks[0])
        .expect("freed stack");
    assert!(!freed.is_collateral());
    assert_eq!(freed.qty, 1);
    assert_eq!(freed.unlock_at_ms, None);
    assert_eq!(freed.lock_kind, None);
    assert_eq!(freed.lock_scope, LockScope::Both);
    let remaining_market_lot = collateral_ids
        .iter()
        .map(|id| world.inventory.stacks.get(id).expect("collateral"))
        .find(|stack| stack.qty == 3)
        .expect("market locked collateral lot");
    assert_eq!(remaining_market_lot.unlock_at_ms, Some(unlock));
    assert_eq!(remaining_market_lot.lock_kind, Some(LockKind::Reward));
    assert_eq!(remaining_market_lot.lock_scope, LockScope::Market);

    // Release all remaining collateral; the exact lock records survive.
    world
        .remove_credit_collateral(
            actor,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 4,
                }],
            },
            T0,
        )
        .expect("release remaining collateral");
    let free_stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && stack.sku == stack_sku)
        .collect();
    let unlocked_qty: u64 = free_stacks
        .iter()
        .filter(|stack| {
            stack.lock_scope == LockScope::Both
                && stack.lock_kind.is_none()
                && stack.unlock_at_ms.is_none()
        })
        .map(|stack| stack.qty)
        .sum();
    let market_locked_qty: u64 = free_stacks
        .iter()
        .filter(|stack| {
            stack.lock_scope == LockScope::Market
                && stack.lock_kind == Some(LockKind::Reward)
                && stack.unlock_at_ms == Some(unlock)
        })
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(unlocked_qty, 2);
    assert_eq!(market_locked_qty, 3);
    assert_eq!(free_stacks.iter().map(|stack| stack.qty).sum::<u64>(), 5);
    assert!(free_stacks.iter().all(|stack| !stack.is_collateral()));
    // Market planning can only consume the 2 unlocked units; trying to sell 3
    // would select the locked lot and must report ItemLocked, never bypass.
    match world
        .plan_sell_for(TradePlatform::Market, actor, &stack_sku, true, 3, None)
        .expect_err("market lock preserved after collateral release")
    {
        WorldError::ItemLocked { unlock_at_ms, .. } => assert_eq!(unlock_at_ms, unlock),
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(
        world
            .plan_sell_for(TradePlatform::Market, actor, &stack_sku, true, 2, None)
            .is_ok()
    );
}

#[test]
fn mixed_lock_collateral_liquidation_preserves_remaining_locks_and_house_acquisition_scope() {
    let mut world = load_world();
    let actor = "mixed_liq_actor";
    setup_actor(&mut world, actor, 100_000);
    let stack_sku = cheap_stack(&world);
    let unlock = T0 + 10 * DAY;
    let first_id = world
        .mint_stack(actor, &stack_sku, 10, 1_000, "test", None, None)
        .expect("unlocked stack");
    let second_id = world
        .mint_stack_scoped(
            actor,
            &stack_sku,
            10,
            1_000,
            "vault",
            Some(unlock),
            Some(LockKind::Reward),
            LockScope::Market,
        )
        .expect("market locked stack");
    assert!(first_id < second_id);
    world
        .add_credit_collateral(
            actor,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 20,
                }],
            },
            T0,
        )
        .expect("pledge mixed stacks");
    let summary = world.credit_summary(actor);
    let principal = (summary.credit_limit_cents / 2).max(1_000);
    world
        .borrow_credit(
            actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    world.market.ensure_state(&stack_sku).expect("market state");
    let collateral_now = world.credit_account_collateral_values(actor).0;
    let factor = engine::valuation::mul_div_sat(principal * 10_000 / 9_000, 10_000, collateral_now)
        .clamp(1, 9_999);
    crash_fvm(&mut world, &stack_sku, factor);
    world.on_credit_tick(T0 + 300_000);
    assert!(world.credit_summary(actor).loan.is_none());
    assert_eq!(world.credit_account_collateral_values(actor).0, 0);
    assert!(
        world
            .tape
            .entries
            .iter()
            .any(|entry| entry.venue == Venue::Liquidation && entry.seller_id == actor)
    );
    // Any remaining self-owned collateral stacks must still carry the
    // Platform2 acquisition scope/kind/expiry, never stripped to unlocked.
    let remaining: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && stack.sku == stack_sku)
        .collect();
    let remaining_qty: u64 = remaining.iter().map(|stack| stack.qty).sum();
    assert!(
        remaining_qty > 0,
        "expected partially liquidated locked lot to remain"
    );
    for stack in &remaining {
        assert!(!stack.is_collateral());
        assert_eq!(stack.lock_scope, LockScope::Market);
        assert_eq!(stack.lock_kind, Some(LockKind::Reward));
        assert_eq!(stack.unlock_at_ms, Some(unlock));
    }
    assert!(matches!(
        world.plan_sell_for(TradePlatform::Market, actor, &stack_sku, true, remaining_qty, None),
        Err(WorldError::ItemLocked { unlock_at_ms, .. }) if unlock_at_ms == unlock
    ));
    // Liquidation proceeds into the House Liquidation actor carry a fresh
    // Platform2 acquisition (Market-blocking Purchase) lock.
    let house_stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == HOUSE_LIQUIDATION_ACTOR && stack.sku == stack_sku)
        .collect();
    assert!(house_stacks.iter().map(|stack| stack.qty).sum::<u64>() > 0);
    for stack in house_stacks {
        assert_eq!(stack.source, "liquidation");
        assert_eq!(stack.lock_scope, LockScope::Market);
        assert_eq!(stack.lock_kind, Some(LockKind::Purchase));
        assert!(
            stack
                .unlock_at_ms
                .is_some_and(|until| until > world.world_time_ms)
        );
        assert!(stack.is_locked_for(world.world_time_ms, TradePlatform::Market));
        assert!(!stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket));
    }
}
