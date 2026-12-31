//! Market/Platform-2 acquisition locks and cross-venue enforcement.

use domain::enums::{ContactId, LockKind, LockScope, TradePlatform};

use crate::common;
use engine::WorldError;
use engine::credit::CreditCollateralRequest;
use engine::exchange::{
    ExchangeOfferRequest, ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest, partner_inventory,
    resolve_partner,
};
use engine::games::{
    GameResultItemKind, GameResultItemRef, GameResultSellRequest, UpgradeRequest, UpgradeStackInput,
};
use engine::lots::CreateBundleRequest;
use engine::market::requests::{BasketLegRequest, BasketRequest, OrderRequest};
use engine::quiet::QuietDealRequest;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, IntakeState,
    sku_quote,
};
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest};
use engine::world::World;

use super::support::{
    OTHER_STICKER, STICKER, T0, TARGET_STACK, assert_locked_for, fund, profile, sell_order, setup,
    unlock_contact,
};

fn buy_order(sku: &str, price: i64, qty: i64) -> OrderRequest {
    OrderRequest {
        kind: "limit".to_string(),
        side: "buy".to_string(),
        sku: sku.to_string(),
        price_cents: Some(price),
        qty,
        ..OrderRequest::default()
    }
}

fn open_buyback_capacity(world: &mut World, sku: &str) {
    world.vault.stock_units.insert(sku.to_string(), 0);
    if let Some(state) = world.vault.skus.get_mut(sku) {
        state.intake_state = IntakeState::Open;
        state.state_since_ms = world.world_time_ms;
    }
    let category = world
        .catalog
        .sku(sku)
        .map(|meta| meta.category.clone())
        .unwrap_or_default();
    let _ = world.refresh_vault_category_state(&category);
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents;
}

/// Buys one `STICKER` on Market for `buyer` from a fresh `seller` profile.
/// Returns the buyer's received stack id and the seller id.
fn market_acquired_stack(world: &mut World) -> (String, String, String) {
    let seller = profile(world, "Seller");
    let buyer = profile(world, "Buyer");
    fund(world, &seller, 1_000_000, 1_000_000);
    fund(world, &buyer, 1_000_000, 1_000_000);
    world
        .mint_stack(&seller, STICKER, 2, 200, "test", None, None)
        .expect("mint seller stack");
    world
        .place_order(&seller, &sell_order(STICKER, 100, 1), T0)
        .expect("ask");
    world
        .place_order(&buyer, &buy_order(STICKER, 100, 1), T0)
        .expect("market buy");
    let stack_id = world
        .owned_stacks(&buyer)
        .into_iter()
        .find(|stack| stack.sku == STICKER)
        .map(|stack| stack.id.clone())
        .expect("buyer stack");
    (buyer, seller, stack_id)
}

#[test]
fn market_acquisition_lock_matrix_and_platform2_venue_enforcement() {
    let mut world = setup();
    world
        .attach_games_catalog(common::games_artifact::valid_artifact())
        .expect("games catalog");
    world
        .market
        .pricebook_references
        .insert(STICKER.to_string(), 1_000);
    world
        .market
        .pricebook_references
        .insert(TARGET_STACK.to_string(), 100_000);
    let (buyer, seller, stack_id) = market_acquired_stack(&mut world);
    let stack = world
        .inventory
        .stacks
        .get(&stack_id)
        .expect("bought stack")
        .clone();
    let unlock = T0 + world.purchase_lock_ms();
    assert_eq!(stack.lock_scope, LockScope::NonMarket);
    assert_eq!(stack.lock_kind, Some(LockKind::Purchase));
    assert_eq!(stack.unlock_at_ms, Some(unlock));
    assert!(!stack.is_locked_for(T0, TradePlatform::Market));
    assert!(stack.is_locked_for(T0, TradePlatform::NonMarket));
    assert_eq!(
        world.available_units_for(TradePlatform::Market, &buyer, STICKER, true),
        1,
        "same-platform Market trading is unlocked immediately"
    );
    assert_eq!(
        world.available_units_for(TradePlatform::NonMarket, &buyer, STICKER, true),
        0
    );
    assert_eq!(
        world.available_units(&buyer, STICKER, true),
        0,
        "legacy helper still excludes any active lock"
    );
    assert!(
        world
            .plan_sell_for(TradePlatform::Market, &buyer, STICKER, true, 1, None)
            .is_ok()
    );
    assert_locked_for(
        world.plan_sell_for(TradePlatform::NonMarket, &buyer, STICKER, true, 1, None),
        unlock,
    );

    // Same-platform Market relist is allowed immediately.
    let relist = world
        .place_order(&buyer, &sell_order(STICKER, 150, 1), T0)
        .expect("same-platform market sell");
    assert!(relist.order.status.is_open());
    world
        .cancel_order(&buyer, &relist.order.id, T0)
        .expect("cancel relist");

    // Vault buyback (Platform 2) rejects the locked item.
    open_buyback_capacity(&mut world, STICKER);
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    assert!(matches!(
        world.preview_buyback(&buyer, &buyback),
        Err(WorldError::ItemLocked { .. })
    ));

    // Shop trade give side (Platform 2) rejects the locked item.
    let shop = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(OTHER_STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    assert!(matches!(
        world.preview_shop_trade(&buyer, &shop),
        Err(WorldError::ItemLocked { .. })
    ));

    // Exchange give side (Platform 2) rejects the locked item.
    let exchange = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        give_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        profile_topup_cents: 100_000,
        ..ExchangeOfferRequest::default()
    };
    assert!(matches!(
        world.preview_exchange_offer(&buyer, &exchange),
        Err(WorldError::ItemLocked { .. })
    ));

    // Quiet Desk (Platform 2) rejects the locked stack.
    unlock_contact(&mut world, &buyer, ContactId::CipherNowak, 1);
    let counterparty_id = world
        .quiet
        .counterparties
        .keys()
        .next()
        .cloned()
        .expect("quiet counterparty");
    let quiet = QuietDealRequest {
        counterparty_id: Some(counterparty_id),
        give_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        ..QuietDealRequest::default()
    };
    assert!(matches!(
        world.preview_quiet_deal(&buyer, &quiet),
        Err(WorldError::ItemLocked { .. })
    ));

    // Lot House creation (Platform 2) rejects the locked stack.
    let lot = CreateBundleRequest {
        stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        price_cents: 500,
        duration_days: 1,
        title: "Locked lot".to_string(),
        ..CreateBundleRequest::default()
    };
    assert!(matches!(
        world.create_bundle_lot(&buyer, &lot, T0),
        Err(WorldError::ItemLocked { .. })
    ));

    // Wanted fulfillment (Platform 2) rejects the locked stack.
    let ad = world
        .create_wanted_ad(
            &seller,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.to_string()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Need sticker".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    assert!(matches!(
        world.fulfill_wanted_ad(
            &buyer,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
            },
            T0,
        ),
        Err(WorldError::ItemLocked { .. })
    ));

    // Credit collateral (Platform 2) rejects the locked stack.
    let collateral = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
    };
    assert!(matches!(
        world.preview_credit_collateral_add(&buyer, &collateral),
        Err(WorldError::ItemLocked { .. })
    ));

    // Upgrader stake (Platform 2) rejects the locked stack.
    let upgrade = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        target_sku: Some(TARGET_STACK.to_string()),
        steps: None,
    };
    let preview = world
        .preview_upgrade(&buyer, &upgrade)
        .expect("preview returns validation result");
    assert!(!preview.valid);
    assert!(
        preview
            .errors
            .iter()
            .any(|issue| issue.code == "upgrade_item_unavailable")
    );

    // Game result sell-to-Vault action (Platform 2) rejects a game-origin
    // stack whose active lock blocks Platform 2 (scope NonMarket).
    let game_stack_id = world
        .mint_stack_scoped(
            &buyer,
            OTHER_STICKER,
            1,
            100,
            "game_case",
            Some(unlock),
            Some(LockKind::Reward),
            LockScope::NonMarket,
        )
        .expect("game stack");
    let result_preview = world
        .sell_game_results_preview(
            &buyer,
            &GameResultSellRequest {
                items: vec![GameResultItemRef {
                    kind: GameResultItemKind::Stack,
                    item_id: game_stack_id,
                    qty: Some(1),
                }],
                threshold_cents: Some(1_000_000),
            },
        )
        .expect("result preview");
    assert_eq!(
        result_preview.lines[0]
            .error
            .as_ref()
            .map(|error| error.code.as_str()),
        Some("item_locked")
    );

    // Once the Market purchase lock expires, Platform 2 becomes available.
    world.world_time_ms = unlock;
    assert!(!stack.is_locked_for(unlock, TradePlatform::NonMarket));
    assert!(
        world
            .plan_sell_for(TradePlatform::NonMarket, &buyer, STICKER, true, 1, None)
            .is_ok()
    );
    open_buyback_capacity(&mut world, STICKER);
    assert!(world.preview_buyback(&buyer, &buyback).is_ok());
}

#[test]
fn platform2_checkout_blocks_market_until_expiry_and_applies_multiplier() {
    let mut world = setup();
    let buyer = profile(&mut world, "VaultBuyer");
    fund(&mut world, &buyer, 1_000_000, 100_000_000);
    world.active_trade_lock_multiplier_bps = Some(20_000);
    let quote = sku_quote(&world, STICKER, Some(&buyer)).expect("quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: true,
    };
    world
        .execute_checkout(&buyer, &request, T0)
        .expect("checkout");
    let stack = world
        .owned_stacks(&buyer)
        .into_iter()
        .find(|stack| stack.sku == STICKER)
        .expect("vault stack")
        .clone();
    let unlock = T0 + world.purchase_lock_ms();
    assert_eq!(world.purchase_lock_ms(), 3_600_000);
    assert_eq!(stack.unlock_at_ms, Some(unlock));
    assert_eq!(stack.lock_scope, LockScope::Market);
    assert_eq!(stack.lock_kind, Some(LockKind::Purchase));
    assert!(stack.is_locked_for(T0, TradePlatform::Market));
    assert!(!stack.is_locked_for(T0, TradePlatform::NonMarket));
    assert_eq!(
        world.available_units_for(TradePlatform::NonMarket, &buyer, STICKER, true),
        1
    );
    assert_eq!(
        world.available_units_for(TradePlatform::Market, &buyer, STICKER, true),
        0
    );

    // Same-platform Vault buyback works immediately.
    open_buyback_capacity(&mut world, STICKER);
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    assert!(world.preview_buyback(&buyer, &buyback).is_ok());
    assert!(
        world
            .plan_sell_for(TradePlatform::NonMarket, &buyer, STICKER, true, 1, None)
            .is_ok()
    );

    // Market orders, previews, baskets and ladders are blocked until expiry.
    assert_locked_for(
        world.place_order(&buyer, &sell_order(STICKER, 200, 1), T0),
        unlock,
    );
    assert!(matches!(
        world.preview_order(&buyer, &sell_order(STICKER, 200, 1)),
        Err(WorldError::ItemLocked { .. })
    ));
    let basket = BasketRequest {
        stop_on_failure: false,
        legs: vec![BasketLegRequest {
            kind: "limit".to_string(),
            side: "sell".to_string(),
            sku: STICKER.to_string(),
            price_cents: Some(200),
            qty: 1,
            ..BasketLegRequest::default()
        }],
    };
    let basket_preview = world.preview_basket(&buyer, &basket, T0).expect("basket");
    assert!(!basket_preview.legs[0].ok);
    assert_eq!(
        basket_preview.legs[0].error.as_ref().expect("err").code,
        "item_locked"
    );
    let mut platform2_trial = world.clone();
    platform2_trial
        .create_bundle_lot(
            &buyer,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
                price_cents: 500,
                duration_days: 1,
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("Platform 2 lot creation is allowed while Market is locked");

    // After the (multiplied) lock expires, Market selling is allowed again.
    world.world_time_ms = unlock;
    let listed = world
        .place_order(&buyer, &sell_order(STICKER, 200, 1), unlock)
        .expect("market unlocked after expiry");
    assert!(listed.order.status.is_open());
}

#[test]
fn platform2_acquired_item_is_blocked_on_market_and_relocks_on_same_platform_transfer() {
    let mut world = setup();
    let buyer = profile(&mut world, "VaultBuyer");
    fund(&mut world, &buyer, 1_000_000, 100_000_000);
    // Mint a stack already carrying a Platform 2 acquisition lock (blocks Market).
    let stack_id = world
        .mint_stack_scoped(
            &buyer,
            STICKER,
            2,
            200,
            "vault",
            Some(T0 + 3_600_000),
            Some(LockKind::Purchase),
            LockScope::Market,
        )
        .expect("locked stack");
    let stack = world
        .inventory
        .stacks
        .get(&stack_id)
        .expect("stack")
        .clone();
    assert!(stack.is_locked_for(T0, TradePlatform::Market));
    assert!(!stack.is_locked_for(T0, TradePlatform::NonMarket));
    assert_locked_for(
        world.place_order(&buyer, &sell_order(STICKER, 100, 1), T0),
        T0 + 3_600_000,
    );

    // Seller's own Market-only lock must not block giving the item inside
    // Platform 2 (Exchange), and the receiver is re-locked for the opposite
    // platform (Market) rather than inheriting the seller's scope.
    let partner = resolve_partner(&world, "trade_desk", Some(&buyer)).expect("partner");
    let receive_sku = partner_inventory(&world, &partner)
        .into_iter()
        .find(|item| item.kind == "stack" && item.qty > 0)
        .map(|item| item.sku)
        .expect("desk stack");
    let exchange_request = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        give_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_stacks: vec![StackLine {
            sku: receive_sku,
            qty: 1,
        }],
        profile_topup_cents: 1_000_000,
        ..ExchangeOfferRequest::default()
    };
    let offer = world
        .preview_exchange_offer(&buyer, &exchange_request)
        .expect("platform2 give allowed despite Market-only lock");
    assert!(!offer.give_lines.is_empty());
    let settled = world
        .create_exchange_offer(&buyer, &exchange_request, T0)
        .expect("exchange offer");
    assert!(settled.settlement.is_some());
    let partner_received = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == partner.actor_id && stack.sku == STICKER && stack.source == "exchange"
        })
        .cloned()
        .expect("partner received exchange stack");
    assert_eq!(partner_received.lock_scope, LockScope::Market);
    assert_eq!(partner_received.lock_kind, Some(LockKind::Purchase));
    assert_eq!(partner_received.unlock_at_ms, Some(T0 + 1_800_000));
    // Usable within Platform 2 immediately (visible in partner book).
    assert!(
        partner_inventory(&world, &partner)
            .iter()
            .any(|item| item.sku == STICKER && item.kind == "stack")
    );
}

#[test]
fn exchange_and_wanted_receiver_scopes_and_seller_same_platform_lock() {
    let mut world = setup();
    let seller = profile(&mut world, "Seller");
    let buyer = profile(&mut world, "Buyer");
    fund(&mut world, &seller, 1_000_000, 1_000_000);
    fund(&mut world, &buyer, 1_000_000, 1_000_000);
    // A Platform2-locked seller item can still fulfill a Wanted ad on
    // Platform2; buyer receives a Market-blocking purchase lock.
    let lock_until = T0 + 600_000;
    world
        .mint_stack_scoped(
            &seller,
            STICKER,
            1,
            100,
            "vault",
            Some(lock_until),
            Some(LockKind::Purchase),
            LockScope::Market,
        )
        .expect("seller stack");
    let ad = world
        .create_wanted_ad(
            &buyer,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.to_string()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Buy sticker".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    let fill = world
        .fulfill_wanted_ad(
            &seller,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect("wanted fill allowed within Platform2");
    assert_eq!(fill.qty, 1);
    let received = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == buyer && stack.sku == STICKER)
        .cloned()
        .expect("received wanted stack");
    assert_eq!(received.lock_scope, LockScope::Market);
    assert_eq!(received.lock_kind, Some(LockKind::Purchase));
    assert_eq!(
        received.unlock_at_ms,
        Some(T0 + world.purchase_lock_ms()),
        "receiver gets a fresh Platform2 acquisition purchase lock, not the seller's old expiry"
    );
}

#[test]
fn macro_multiplier_scales_reward_lock_duration_and_scope() {
    let mut world = setup();
    let owner = profile(&mut world, "Rewarded");
    world.active_trade_lock_multiplier_bps = Some(20_000);
    let spec = domain::content::LootSpec {
        sku: Some(STICKER.to_string()),
        quantity: 2,
        ..Default::default()
    };
    let grant = engine::progression::quests::mint_loot(
        &mut world,
        &owner,
        &spec,
        "macro_test",
        1,
        "quest_reward",
        T0,
    )
    .expect("loot");
    assert_eq!(grant.unlock_at_ms, T0 + 43_200_000);
    let stack = world
        .inventory
        .stacks
        .get(grant.stack_id.as_deref().expect("stack id"))
        .expect("stack");
    assert_eq!(stack.unlock_at_ms, Some(T0 + 43_200_000));
    assert_eq!(stack.lock_kind, Some(LockKind::Reward));
    assert_eq!(stack.lock_scope, LockScope::Market);
    assert!(stack.is_locked_for(T0, TradePlatform::Market));
    assert!(!stack.is_locked_for(T0, TradePlatform::NonMarket));
    // The same reward item works within Platform 2 immediately.
    assert!(
        world
            .plan_sell_for(TradePlatform::NonMarket, &owner, STICKER, true, 1, None)
            .is_ok()
    );
    assert_locked_for(
        world.plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 1, None),
        T0 + 43_200_000,
    );
}

#[test]
fn item_locked_errors_carry_lock_scope() {
    let mut world = setup();
    let (buyer, _seller, _stack_id) = market_acquired_stack(&mut world);
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    match world.preview_buyback(&buyer, &buyback) {
        Err(WorldError::ItemLocked {
            unlock_at_ms,
            lock_scope,
            ..
        }) => {
            assert_eq!(unlock_at_ms, T0 + world.purchase_lock_ms());
            assert_eq!(lock_scope, LockScope::NonMarket);
        }
        other => panic!("expected ItemLocked, got {other:?}"),
    }
}
