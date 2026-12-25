//! Phase E1 platform-scoped trade-lock matrix tests.
//!
//! Platform 1 = Market only; Platform 2 = Vault + every other venue. Locks
//! only block cross-platform actions, legacy/generic locks default to Both,
//! acquisitions write a concrete opposite-platform scope, same-platform
//! trades stay unlocked, expired locks are inert and non-tradables remain
//! blocked regardless of lock state.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{ContactId, Difficulty, LockKind, LockScope, TradePlatform};
use engine::WorldError;
use engine::credit::CreditCollateralRequest;
use engine::exchange::{
    ExchangeOfferRequest, ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest, TradeQuery,
    partner_inventory, query_trade_inventory, resolve_partner,
};
use engine::games::{
    GameResultItemKind, GameResultItemRef, GameResultSellRequest, UpgradeRequest, UpgradeStackInput,
};
use engine::inventory::MoveInventoryRequest;
use engine::items::stickers::{StickerCraftRequest, StickerLineRequest};
use engine::items::{ContainerOpenRequest, StickerScrapeRequest};
use engine::lots::{CreateBundleRequest, LotStatus};
use engine::market::requests::{BasketLegRequest, BasketRequest, OrderRequest};
use engine::quiet::{QuietDealRequest, QuietDealStatus, QuietDecision};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, IntakeState,
    sku_quote,
};
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const OTHER_STICKER: &str = "sticker-103_stack";
const UNIQUE: &str = "skin-24736fc09703_fn_normal";
const TARGET_STACK: &str = "keychain-5_stack";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";

fn setup() -> World {
    let (mut world, _) = common::market_world(T0);
    world.bots.initialized = true;
    world.bots.bots.clear();
    world.vault.promos.clear();
    world.vault.promo_campaigns.clear();
    world
}

fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

fn fund(world: &mut World, profile: &str, market_cents: i64, vault_cents: i64) {
    let profile = world.profile_mut(profile).expect("profile");
    profile.balances.market_cents = market_cents;
    profile.balances.vault_cents = vault_cents;
}

fn unlock_contact(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let entry = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    entry.unlocked = true;
    entry.level = level;
}

fn sell_order(sku: &str, price: i64, qty: i64) -> OrderRequest {
    OrderRequest {
        kind: "limit".to_string(),
        side: "sell".to_string(),
        sku: sku.to_string(),
        price_cents: Some(price),
        qty,
        ..OrderRequest::default()
    }
}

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

fn assert_locked_for<T: std::fmt::Debug>(result: Result<T, WorldError>, expected_unlock: i64) {
    match result {
        Err(WorldError::ItemLocked { unlock_at_ms, .. }) => {
            assert_eq!(unlock_at_ms, expected_unlock);
        }
        Err(other) => panic!("expected ItemLocked, got {other:?}"),
        Ok(ok) => panic!("expected ItemLocked, got {ok:?}"),
    }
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
fn internal_moves_stickers_and_certification_preserve_locks() {
    let mut world = setup();
    let owner = profile(&mut world, "Collector");
    fund(&mut world, &owner, 1_000_000, 100_000_000);
    let unlock = T0 + 600_000;
    let stack_id = world
        .mint_stack_scoped(
            &owner,
            STICKER,
            3,
            300,
            "vault",
            Some(unlock),
            Some(LockKind::Reward),
            LockScope::Market,
        )
        .expect("stack");
    // Locker partial move preserves scope/expiry/kind on both parts.
    world
        .profile_mut(&owner)
        .expect("profile")
        .lockers
        .push(engine::profile::Locker {
            id: "locker_test".to_string(),
            name: "Test".to_string(),
            icon: "locker".to_string(),
            color: "#fff".to_string(),
        });
    world
        .move_inventory(
            &owner,
            &MoveInventoryRequest {
                instance_ids: Vec::new(),
                stacks: vec![engine::inventory::StackMoveRequest {
                    stack_id: stack_id.clone(),
                    qty: Some(1),
                }],
                locker_id: Some("locker_test".to_string()),
            },
        )
        .expect("locker move");
    let moved = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == owner && stack.locker_id.as_deref() == Some("locker_test"))
        .expect("moved stack");
    assert_eq!(moved.unlock_at_ms, Some(unlock));
    assert_eq!(moved.lock_kind, Some(LockKind::Reward));
    assert_eq!(moved.lock_scope, LockScope::Market);
    let original = world
        .inventory
        .stacks
        .get(&stack_id)
        .expect("remaining stack");
    assert_eq!(original.lock_scope, LockScope::Market);

    // Sticker craft is a Platform 2 inventory operation: Market-scoped lock
    // allows it and the instance lock fields are preserved unchanged.
    let skin_id = world
        .mint_instance_scoped(
            &owner,
            UNIQUE,
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            300,
            "vault",
            Some(unlock),
            Some(LockKind::Purchase),
            LockScope::Market,
        )
        .expect("skin");
    world
        .mint_stack(&owner, STICKER, 2, 200, "test", None, None)
        .expect("sticker stack");
    let craft = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER.to_string(),
            qty: 1,
        }],
    };
    world
        .apply_sticker_craft(&owner, &skin_id, &craft, T0)
        .expect("sticker craft allowed within Platform 2");
    let after = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    assert_eq!(after.unlock_at_ms, Some(unlock));
    assert_eq!(after.lock_kind, Some(LockKind::Purchase));
    assert_eq!(after.lock_scope, LockScope::Market);
    // Scrape preserves locks too.
    world
        .scrape_sticker(&owner, &skin_id, &StickerScrapeRequest { slot: 0 }, T0)
        .expect("scrape");
    let scraped = world
        .inventory
        .instances
        .get(&skin_id)
        .expect("skin")
        .clone();
    assert_eq!(scraped.lock_scope, LockScope::Market);

    // A Market-scoped lock does not block Platform 2; a NonMarket-scoped
    // lock blocks sticker craft (same-platform Market item cannot use
    // Platform 2 inventory tools until expiry).
    let blocked_skin = world
        .mint_instance_scoped(
            &owner,
            UNIQUE,
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            300,
            "market",
            Some(unlock),
            Some(LockKind::Purchase),
            LockScope::NonMarket,
        )
        .expect("blocked skin");
    world
        .mint_stack(&owner, STICKER, 1, 100, "test", None, None)
        .expect("sticker stack");
    assert_eq!(
        world
            .preview_sticker_craft(&owner, &blocked_skin, &craft)
            .expect_err("blocked")
            .code(),
        "item_locked"
    );

    // Curator certification preserves the instance's lock record.
    unlock_contact(&mut world, &owner, ContactId::IrisChen, 5);
    let cert_skin = world
        .mint_instance_scoped(
            &owner,
            KNIFE,
            100_000,
            Some("fn".into()),
            Some("normal".into()),
            1_000,
            "vault",
            Some(unlock),
            Some(LockKind::Reward),
            LockScope::Market,
        )
        .expect("cert skin");
    world
        .record_creation_provenance(&cert_skin, "unboxed", None, false, "test", &owner)
        .expect("provenance");
    world
        .curator_certify(&owner, &cert_skin, T0)
        .expect("certify");
    let certified = world
        .inventory
        .instances
        .get(&cert_skin)
        .expect("cert skin")
        .clone();
    assert!(certified.provenance.certificate.is_some());
    assert_eq!(certified.unlock_at_ms, Some(unlock));
    assert_eq!(certified.lock_kind, Some(LockKind::Reward));
    assert_eq!(certified.lock_scope, LockScope::Market);
}

#[test]
fn legacy_both_locks_non_tradables_and_expiry_are_enforced() {
    let mut world = setup();
    let owner = profile(&mut world, "Legacy");
    let unlock = T0 + 600_000;
    let legacy_stack = world
        .mint_stack(
            &owner,
            STICKER,
            2,
            200,
            "test",
            Some(unlock),
            Some(LockKind::Purchase),
        )
        .expect("legacy lock defaults to Both");
    let legacy = world
        .inventory
        .stacks
        .get(&legacy_stack)
        .expect("stack")
        .clone();
    assert_eq!(legacy.lock_scope, LockScope::Both);
    assert!(legacy.is_locked_for(T0, TradePlatform::Market));
    assert!(legacy.is_locked_for(T0, TradePlatform::NonMarket));
    assert_locked_for(
        world.plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 1, None),
        unlock,
    );
    assert_locked_for(
        world.plan_sell_for(TradePlatform::NonMarket, &owner, STICKER, true, 1, None),
        unlock,
    );
    // Expired lock is inert on both platforms.
    world.world_time_ms = unlock;
    assert!(!legacy.is_locked_for(unlock, TradePlatform::Market));
    assert!(!legacy.is_locked_for(unlock, TradePlatform::NonMarket));
    assert!(
        world
            .plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 1, None)
            .is_ok()
    );
    assert!(
        world
            .plan_sell_for(TradePlatform::NonMarket, &owner, STICKER, true, 1, None)
            .is_ok()
    );
    world.world_time_ms = T0;

    // Non-tradables remain rejected regardless of lock state or platform.
    let key_stack = world
        .mint_stack(&owner, "key-1385_stack", 1, 100, "test", None, None)
        .expect("key");
    let key = world.inventory.stacks.get(&key_stack).expect("key").clone();
    assert!(!key.is_locked_for(T0, TradePlatform::Market));
    assert_eq!(
        world
            .plan_sell_for(
                TradePlatform::Market,
                &owner,
                "key-1385_stack",
                true,
                1,
                None
            )
            .expect_err("non-tradable")
            .code(),
        "item_not_tradable"
    );
    assert_eq!(
        world
            .plan_sell_for(
                TradePlatform::NonMarket,
                &owner,
                "key-1385_stack",
                true,
                1,
                None,
            )
            .expect_err("non-tradable")
            .code(),
        "item_not_tradable"
    );
}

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
fn available_units_and_sell_planning_use_platform_scoped_locks() {
    let mut world = setup();
    let owner = profile(&mut world, "MakerView");
    // A Market-acquired stack (NonMarket lock) is available to Market actors.
    let market_locked = world
        .mint_stack_scoped(
            &owner,
            STICKER,
            2,
            200,
            "market",
            Some(T0 + 1_000_000),
            Some(LockKind::Purchase),
            LockScope::NonMarket,
        )
        .expect("market stack");
    // A Platform2-acquired stack (Market lock) is not.
    let platform_locked = world
        .mint_stack_scoped(
            &owner,
            STICKER,
            3,
            300,
            "vault",
            Some(T0 + 1_000_000),
            Some(LockKind::Purchase),
            LockScope::Market,
        )
        .expect("vault stack");
    assert_eq!(
        world.available_units_for(TradePlatform::Market, &owner, STICKER, true),
        2
    );
    assert_eq!(
        world.available_units_for(TradePlatform::NonMarket, &owner, STICKER, true),
        3
    );
    // Market sell plans consume only the Market-available stack.
    let plan = world
        .plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 2, None)
        .expect("market plan");
    match plan {
        engine::inventory::SellPlan::Stacks(takes) => {
            assert_eq!(takes.len(), 1);
            assert_eq!(takes[0].stack_id, market_locked);
            assert_eq!(takes[0].qty, 2);
        }
        engine::inventory::SellPlan::Instances(_) => panic!("unexpected instance plan"),
    }
    // NonMarket plan consumes the Platform2-available stack first.
    let plan = world
        .plan_sell_for(TradePlatform::NonMarket, &owner, STICKER, true, 2, None)
        .expect("nonmarket plan");
    match plan {
        engine::inventory::SellPlan::Stacks(takes) => {
            assert_eq!(takes.len(), 1);
            assert_eq!(takes[0].stack_id, platform_locked);
            assert_eq!(takes[0].qty, 2);
        }
        engine::inventory::SellPlan::Instances(_) => panic!("unexpected instance plan"),
    }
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
fn lot_cancel_and_expiry_preserve_stack_lock_metadata_and_validate_snapshot() {
    let mut world = setup();
    let owner = profile(&mut world, "LotLockOwner");
    let unlock = T0 + 10 * 86_400_000;
    let _stack_id = world
        .mint_stack_scoped(
            &owner,
            STICKER,
            3,
            300,
            "vault",
            Some(unlock),
            Some(LockKind::Reward),
            LockScope::Market,
        )
        .expect("platform2 locked lot stack");
    assert_locked_for(
        world.plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 1, None),
        unlock,
    );
    let cancel_lot = world
        .create_bundle_lot(
            &owner,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
                price_cents: 1_000,
                duration_days: 1,
                title: "Cancel lock lot".to_string(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle lot allowed within Platform 2");
    let lot_item = &world.lot_snapshot(&cancel_lot.id).expect("lot").items[0];
    assert_eq!(lot_item.qty, 1);
    assert_eq!(lot_item.unlock_at_ms, Some(unlock));
    assert_eq!(lot_item.lock_kind, Some(LockKind::Reward));
    assert_eq!(lot_item.lock_scope, LockScope::Market);

    // Snapshot validation covers escrow LotItem lock records.
    let mut malformed = world.to_snapshot_value().expect("snapshot");
    malformed["lots"]["lots"][&cancel_lot.id]["items"][0]["lock_scope"] =
        serde_json::json!("non_market");
    malformed["lots"]["lots"][&cancel_lot.id]["items"][0]["unlock_at_ms"] = serde_json::Value::Null;
    malformed["lots"]["lots"][&cancel_lot.id]["items"][0]["lock_kind"] = serde_json::Value::Null;
    let err = World::from_snapshot_value(malformed).expect_err("malformed LotItem lock record");
    assert!(
        err.to_string().contains("lock_scope"),
        "unexpected error: {err}"
    );

    let cancelled = world
        .cancel_lot(&owner, &cancel_lot.id, T0)
        .expect("cancel lot");
    assert_eq!(cancelled.status, LotStatus::Cancelled);
    let returned = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == owner && stack.sku == STICKER && stack.qty == 1)
        .cloned()
        .expect("cancelled stack returned");
    assert_eq!(returned.unlock_at_ms, Some(unlock));
    assert_eq!(returned.lock_kind, Some(LockKind::Reward));
    assert_eq!(returned.lock_scope, LockScope::Market);
    assert_locked_for(
        world.plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 1, None),
        unlock,
    );

    // Expiry/unsold path preserves the exact same lock metadata.
    let expiry_lot = world
        .create_bundle_lot(
            &owner,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
                price_cents: 1_000,
                duration_days: 1,
                title: "Expire lock lot".to_string(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle lot for expiry");
    let tick_ms = world.rules.tick_ms.max(1);
    let day_ticks = u64::try_from(86_400_000 / tick_ms).unwrap_or(288) + 1;
    world.advance_ticks(day_ticks);
    assert_eq!(
        world
            .lot_snapshot(&expiry_lot.id)
            .expect("expired lot")
            .status,
        LotStatus::Unsold
    );
    let owner_stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == owner && stack.sku == STICKER)
        .collect();
    assert_eq!(owner_stacks.iter().map(|stack| stack.qty).sum::<u64>(), 3);
    for stack in owner_stacks {
        assert_eq!(stack.unlock_at_ms, Some(unlock));
        assert_eq!(stack.lock_kind, Some(LockKind::Reward));
        assert_eq!(stack.lock_scope, LockScope::Market);
    }
    assert_locked_for(
        world.plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 1, None),
        unlock,
    );
}

#[test]
fn quiet_cancel_and_expiry_preserve_stack_lock_metadata_and_validate_snapshot() {
    let mut world = setup();
    let owner = profile(&mut world, "QuietLockOwner");
    fund(&mut world, &owner, 1_000_000, 1_000_000_000);
    unlock_contact(&mut world, &owner, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&owner).expect("seed quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .cloned()
        .expect("quiet counterparty");
    let receive_sku = world
        .quiet_counterparty_holdings(&cp.id)
        .iter()
        .find(|(sku, qty)| **qty >= 2 && sku.ends_with("_stack") && sku.as_str() != STICKER)
        .map(|(sku, _)| sku.clone())
        .or_else(|| {
            world
                .quiet_counterparty_holdings(&cp.id)
                .iter()
                .find(|(_, qty)| **qty >= 2)
                .map(|(sku, _)| sku.clone())
        })
        .expect("counterparty stack holding");
    let own_unlock = T0 + 10 * 86_400_000;
    let _own_stack = world
        .mint_stack_scoped(
            &owner,
            STICKER,
            3,
            300,
            "vault",
            Some(own_unlock),
            Some(LockKind::Reward),
            LockScope::Market,
        )
        .expect("quiet locked stack");
    let base_request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        give_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_stacks: vec![StackLine {
            sku: receive_sku,
            qty: 1,
        }],
        ..QuietDealRequest::default()
    };
    let probe = world
        .preview_quiet_deal(&owner, &base_request)
        .expect("quiet probe");
    let required = engine::valuation::mul_div_sat(
        probe.receive_value_cents,
        10_000 + cp.archetype.margin_bps(),
        10_000,
    );
    let topup = (required * 80 / 100)
        .saturating_sub(probe.give_value_cents)
        .max(0);
    let request = QuietDealRequest {
        profile_topup_cents: topup,
        ..base_request
    };
    let preview = world
        .preview_quiet_deal(&owner, &request)
        .expect("quiet preview");
    assert_eq!(preview.decision, QuietDecision::Counter);
    let deal = world
        .create_quiet_deal(&owner, &request, T0)
        .expect("countered quiet deal");
    assert_eq!(deal.status, QuietDealStatus::Countered);
    let escrow = deal.escrow.as_ref().expect("quiet escrow");
    assert_eq!(escrow.stack_lots.len(), 1);
    let escrow_lot = &escrow.stack_lots[0];
    assert_eq!(escrow_lot.unlock_at_ms, Some(own_unlock));
    assert_eq!(escrow_lot.lock_kind, Some(LockKind::Reward));
    assert_eq!(escrow_lot.lock_scope, LockScope::Market);

    // Snapshot validation covers Quiet escrow BasisStackLot lock records.
    let mut malformed = world.to_snapshot_value().expect("snapshot");
    malformed["quiet"]["deals"][&deal.id]["escrow"]["stack_lots"][0]["lock_scope"] =
        serde_json::json!("non_market");
    malformed["quiet"]["deals"][&deal.id]["escrow"]["stack_lots"][0]["unlock_at_ms"] =
        serde_json::Value::Null;
    malformed["quiet"]["deals"][&deal.id]["escrow"]["stack_lots"][0]["lock_kind"] =
        serde_json::Value::Null;
    let err =
        World::from_snapshot_value(malformed).expect_err("malformed Quiet stack lot lock record");
    assert!(
        err.to_string().contains("lock_scope"),
        "unexpected error: {err}"
    );

    let cancelled = world
        .cancel_quiet_deal(&owner, &deal.id, T0)
        .expect("cancel quiet deal");
    assert_eq!(cancelled.status, QuietDealStatus::Cancelled);
    let check_owner_stacks = |world: &World| {
        let stacks: Vec<_> = world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == owner && stack.sku == STICKER)
            .collect();
        assert_eq!(stacks.iter().map(|stack| stack.qty).sum::<u64>(), 3);
        for stack in stacks {
            assert_eq!(stack.unlock_at_ms, Some(own_unlock));
            assert_eq!(stack.lock_kind, Some(LockKind::Reward));
            assert_eq!(stack.lock_scope, LockScope::Market);
        }
    };
    check_owner_stacks(&world);
    assert_locked_for(
        world.plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 1, None),
        own_unlock,
    );

    // Tick expiry path releases the escrow through `release_quiet_escrow`
    // and preserves the same lock metadata.
    let expiry_deal = world
        .create_quiet_deal(&owner, &request, T0)
        .expect("second countered quiet deal");
    let tick_ms = world.rules.tick_ms.max(1);
    let remaining_ms = expiry_deal
        .expires_at_ms
        .saturating_sub(world.world_time_ms);
    let ticks = u64::try_from(remaining_ms.div_euclid(tick_ms).saturating_add(2)).unwrap_or(1);
    world.advance_ticks(ticks);
    assert_eq!(
        world
            .quiet_deal(&owner, &expiry_deal.id)
            .expect("expired deal")
            .status,
        QuietDealStatus::Expired
    );
    check_owner_stacks(&world);
    assert_locked_for(
        world.plan_sell_for(TradePlatform::Market, &owner, STICKER, true, 1, None),
        own_unlock,
    );
}

#[test]
fn container_open_ignores_input_nonmarket_lock_but_outputs_block_market() {
    let mut world = setup();
    let owner = profile(&mut world, "ContainerLocks");
    let container = world
        .catalog
        .containers_by_sku
        .values()
        .find(|container| container.requires_key && container.key_sku.is_some())
        .cloned()
        .expect("keyed container");
    let key_sku = container.key_sku.clone().expect("key sku");
    let unlock = T0 + 600_000;
    let container_id = world
        .mint_stack_scoped(
            &owner,
            &container.sku,
            1,
            100,
            "vault",
            Some(unlock),
            Some(LockKind::Purchase),
            LockScope::NonMarket,
        )
        .expect("locked container input");
    let _key_id = world
        .mint_stack_scoped(
            &owner,
            &key_sku,
            1,
            100,
            "vault",
            Some(unlock),
            Some(LockKind::Purchase),
            LockScope::NonMarket,
        )
        .expect("locked key input");
    let container_stack = world
        .inventory
        .stacks
        .get(&container_id)
        .expect("container stack");
    assert!(container_stack.is_locked_for(T0, TradePlatform::NonMarket));
    let preview = world
        .preview_container_open(
            &owner,
            &ContainerOpenRequest {
                sku: container.sku.clone(),
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("preview works");
    assert_eq!(preview.lock_scope, LockScope::Market);
    let result = world
        .open_containers(
            &owner,
            &ContainerOpenRequest {
                sku: container.sku.clone(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect("locked inputs remain openable by documented product behavior");
    assert_eq!(result.lock_scope, LockScope::Market);
    assert_eq!(result.opened_qty, 1);
    assert_eq!(result.consumed_containers, 1);
    assert_eq!(result.consumed_keys, 1);
    assert!(!result.results.is_empty());
    let mut outputs_checked = 0usize;
    for outcome in &result.results {
        if let Some(instance_id) = &outcome.instance_id {
            let instance = world
                .inventory
                .instances
                .get(instance_id)
                .expect("instance output");
            assert_eq!(instance.lock_kind, Some(LockKind::Container));
            assert_eq!(instance.lock_scope, LockScope::Market);
            assert_eq!(instance.unlock_at_ms, Some(result.lock_until_ms));
            assert!(instance.is_locked_for(T0, TradePlatform::Market));
            assert!(!instance.is_locked_for(T0, TradePlatform::NonMarket));
            outputs_checked += 1;
        }
        if let Some(stack_id) = &outcome.stack_id {
            let stack = world.inventory.stacks.get(stack_id).expect("stack output");
            assert_eq!(stack.lock_kind, Some(LockKind::Container));
            assert_eq!(stack.lock_scope, LockScope::Market);
            assert_eq!(stack.unlock_at_ms, Some(result.lock_until_ms));
            assert!(stack.is_locked_for(T0, TradePlatform::Market));
            assert!(!stack.is_locked_for(T0, TradePlatform::NonMarket));
            outputs_checked += 1;
        }
    }
    assert!(outputs_checked >= 1, "container should mint output items");
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == owner && stack.sku == container.sku)
            .map(|stack| stack.qty)
            .sum::<u64>(),
        0
    );
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == owner && stack.sku == key_sku)
            .map(|stack| stack.qty)
            .sum::<u64>(),
        0
    );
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
