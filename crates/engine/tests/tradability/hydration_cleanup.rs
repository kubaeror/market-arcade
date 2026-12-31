//! Legacy snapshot pruning and non-tradable state cleanup/hydration
//! idempotency, escrow refunds and category-state preservation.

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::auto_buy::AutoBuyRuleRequest;
use engine::exchange::{ExchangeOfferRequest, OfferStatus};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotBidStatus, LotStatus};
use engine::market::requests::{LadderRequest, OrderRequest};
use engine::quiet::{QuietDealEscrow, QuietDealStatus};
use engine::quiet::{QuietDealRequest, QuietIndication, QuietIndicationSide};
use engine::vault::PromoCampaign;
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::World;

use crate::common;

use super::support::*;

#[test]
fn legacy_snapshot_auto_buy_rules_on_non_tradables_are_pruned_on_hydration() {
    let (mut world, alice) = setup("Alice");
    world.bots.initialized = true;
    world.bots.bots.clear();
    let buy_rule = |sku: Option<&str>, base: Option<&str>| AutoBuyRuleRequest {
        label: "Legacy rule".into(),
        enabled: true,
        sku: sku.map(str::to_string),
        base_id: base.map(str::to_string),
        max_unit_price_cents: 100,
        budget_cents: 10_000,
        total_qty: 1,
        max_qty_per_fill: 1,
        ..AutoBuyRuleRequest::default()
    };
    let rule1 = world
        .create_auto_buy_rule(&alice, &buy_rule(Some(STICKER), None))
        .expect("rule1");
    let rule2 = world
        .create_auto_buy_rule(&alice, &buy_rule(Some(STICKER), None))
        .expect("rule2");
    // Fresh create on non-tradable still rejects (already covered elsewhere).
    assert!(matches!(
        world.create_auto_buy_rule(&alice, &buy_rule(Some(KEY), None)),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let mut snapshot = world.to_snapshot_value().expect("snapshot");
    {
        let rule = &mut snapshot["auto_buy"]["profiles"][&alice][&rule1.rule.id];
        rule["sku"] = serde_json::json!(KEY);
        rule["base_id"] = serde_json::Value::Null;
    }
    {
        let rule = &mut snapshot["auto_buy"]["profiles"][&alice][&rule2.rule.id];
        rule["sku"] = serde_json::Value::Null;
        rule["base_id"] = serde_json::json!(KEY_BASE);
    }
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut decoded = World::from_snapshot_value(snapshot).expect("legacy snapshot decodes");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("legacy snapshot hydrates");
    decoded
        .validate_against_catalog(&catalog)
        .expect("legacy non-tradable auto-buy rules must validate without failing load");
    assert!(
        decoded.auto_buy_rules(&alice).expect("rules").is_empty(),
        "legacy non-tradable auto-buy rules are pruned on hydration"
    );
    // Idempotent second hydration pass keeps the world clean.
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("second hydration");
    assert_eq!(decoded.auto_buy_rules(&alice).expect("rules").len(), 0);
    assert!(!decoded.auto_buy.has_rules());
}

#[test]
#[allow(clippy::too_many_lines)]
fn hydration_cleanup_cancels_legacy_non_tradable_state_with_refunds_and_is_idempotent() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &alice, 50_000_000, 50_000_000);
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    world
        .mint_stack(&alice, STICKER, 100, 1_000, "test", None, None)
        .expect("stack");

    // Open buy order (cash escrow) moved onto a non-tradable SKU.
    let buy = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "buy".into(),
                sku: STICKER.into(),
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("buy order");
    let buy_id = buy.order.id.clone();
    world.market.orders.get_mut(&buy_id).expect("order").sku = KEY.into();
    world.market.rebuild_book_index();

    // Open sell order (stack escrow) on a non-tradable SKU.
    let sell = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "sell".into(),
                sku: STICKER.into(),
                price_cents: Some(10_000_000),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("sell order");
    let sell_id = sell.order.id.clone();
    {
        let order = world.market.orders.get_mut(&sell_id).expect("order");
        order.sku = KEY.into();
        for lot in &mut order.escrow.stack_lots {
            lot.sku = KEY.into();
        }
    }
    world.market.rebuild_book_index();

    // Open iceberg (hidden reserve escrow) on a non-tradable SKU.
    let ice = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "iceberg".into(),
                side: "sell".into(),
                sku: STICKER.into(),
                price_cents: Some(20_000_000),
                qty: 4,
                tip_qty: Some(1),
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("iceberg");
    let iceberg_id = ice.iceberg.as_ref().expect("iceberg group").id.clone();
    let tip_id = ice.order.id.clone();
    {
        let group = world
            .market
            .icebergs
            .get_mut(&iceberg_id)
            .expect("iceberg group");
        group.sku = KEY.into();
        for lot in &mut group.hidden_escrow.stack_lots {
            lot.sku = KEY.into();
        }
        let order = world.market.orders.get_mut(&tip_id).expect("tip order");
        order.sku = KEY.into();
        for lot in &mut order.escrow.stack_lots {
            lot.sku = KEY.into();
        }
    }
    world.market.rebuild_book_index();

    // Ladder buy with cash escrow moved onto a non-tradable SKU.
    let ladder = world
        .create_ladder(
            &alice,
            &LadderRequest {
                side: "buy".into(),
                sku: STICKER.into(),
                total_qty: 2,
                start_price_cents: Some(1),
                end_price_cents: Some(2),
                steps: 2,
                distribution: "equal".into(),
                ..LadderRequest::default()
            },
            T0,
        )
        .expect("ladder");
    let ladder_id = ladder.ladder.id.clone();
    {
        let stored = world.market.ladders.get_mut(&ladder_id).expect("ladder");
        stored.sku = KEY.into();
        let child_ids = stored.child_order_ids.clone();
        for id in child_ids {
            world.market.orders.get_mut(&id).expect("child").sku = KEY.into();
        }
    }
    world.market.rebuild_book_index();

    // Auto-buy rules targeting non-tradables.
    let buy_rule = |sku: Option<&str>, base: Option<&str>| AutoBuyRuleRequest {
        label: "Legacy rule".into(),
        enabled: true,
        sku: sku.map(str::to_string),
        base_id: base.map(str::to_string),
        max_unit_price_cents: 100,
        budget_cents: 10_000,
        total_qty: 1,
        max_qty_per_fill: 1,
        ..AutoBuyRuleRequest::default()
    };
    let r1 = world
        .create_auto_buy_rule(&alice, &buy_rule(Some(STICKER), None))
        .expect("rule1");
    let r2 = world
        .create_auto_buy_rule(&alice, &buy_rule(Some(STICKER), None))
        .expect("rule2");
    {
        let rules = world.auto_buy.profiles.get_mut(&alice).expect("rules map");
        rules.get_mut(&r1.rule.id).expect("r1").sku = Some(KEY.into());
        let rule2 = rules.get_mut(&r2.rule.id).expect("r2");
        rule2.sku = None;
        rule2.base_id = Some(KEY_BASE.into());
    }

    // Legacy promos, overhang, and campaigns.
    world.vault.promos.push(legacy_promo(KEY, T0));
    let mut keep_promo = legacy_promo(STICKER, T0);
    keep_promo.id = "promo_keep_sticker".into();
    world.vault.promos.push(keep_promo);
    world.vault.promo_campaigns.push(PromoCampaign {
        id: "camp_legacy_mixed".into(),
        featured_skus: vec![KEY.into(), STICKER.into()],
        ..PromoCampaign::default()
    });
    world.vault.promo_campaigns.push(PromoCampaign {
        id: "camp_legacy_drop".into(),
        featured_skus: vec![KEY.into()],
        ..PromoCampaign::default()
    });

    // Pending Exchange offer with a non-tradable give stack.
    let offer = world
        .create_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: format!("{}{}", engine::venues::PROFILE_PREFIX, bob),
                give_stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                partner_topup_cents: 1_000,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("exchange offer");
    assert_eq!(
        world.exchange.offers[&offer.id].status,
        OfferStatus::Pending
    );
    world
        .exchange
        .offers
        .get_mut(&offer.id)
        .expect("offer")
        .profile_gives_stacks[0]
        .sku = KEY.into();

    // Quiet indication + open Quiet deal with escrowed cash.
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let (catalog, _content) = common::load_catalog_and_content(&common::curated_data_dir());
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .clone();
    world.quiet.indications.insert(
        "qind_legacy_key".into(),
        QuietIndication {
            id: "qind_legacy_key".into(),
            counterparty_id: cp.id.clone(),
            label: cp.label.clone(),
            side: QuietIndicationSide::Bid,
            sku: KEY.into(),
            display_name: None,
            stackable: true,
            qty_total: 2,
            qty_remaining: 2,
            pct_bps: 10_000,
            created_at_ms: T0,
            expires_at_ms: T0 + DAY,
        },
    );
    let incoming = world
        .create_incoming_quiet_offer(
            &alice,
            &QuietDealRequest {
                counterparty_id: Some(cp.id.clone()),
                give_stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                counterparty_topup_cents: 1_000,
                ..QuietDealRequest::default()
            },
            T0,
        )
        .expect("quiet deal");
    let quiet_cash = 500i64;
    world
        .lock_profile_vault_escrow(
            &alice,
            quiet_cash,
            engine::ledger::LedgerKind::QuietSettlement,
            Some(incoming.id.clone()),
            "legacy quiet escrow",
            T0,
        )
        .expect("lock quiet escrow");
    {
        let stored = world.quiet.deals.get_mut(&incoming.id).expect("deal");
        stored.escrow = Some(QuietDealEscrow {
            instance_ids: Vec::new(),
            stack_lots: Vec::new(),
            locked_cash_cents: quiet_cash,
        });
        stored.give_stacks[0].sku = KEY.into();
    }

    // Open Wanted ad targeting a non-tradable (escrowed Vault Balance).
    let wanted = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.into()),
                    ..WantedCriteria::default()
                },
                quantity: 2,
                price_per_unit_cents: 100,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Legacy wanted".into(),
            },
            T0,
        )
        .expect("wanted ad");
    world
        .wanted
        .ads
        .get_mut(&wanted.id)
        .expect("ad")
        .criteria
        .sku = Some(KEY.into());
    assert!(
        matches!(
            world.wanted_ad(Some(&alice), &wanted.id),
            Err(WorldError::WantedAdNotFound)
        ),
        "open legacy non-tradable Wanted ad is hidden"
    );

    // Live bundle lot escrowing one unit whose recorded SKU becomes a key.
    let bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                price_cents: 10_000,
                duration_days: 7,
                title: "Legacy bundle".into(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle lot");
    world.lots.lots.get_mut(&bundle.id).expect("lot").items[0].sku = KEY.into();

    let revision_before = world.revision;
    let (market_before, market_escrow_before, vault_before, vault_escrow_before) = {
        let profile = world.profile(&alice).expect("profile");
        (
            profile.balances.market_cents,
            profile.escrow.market_cents,
            profile.balances.vault_cents,
            profile.escrow.vault_cents,
        )
    };
    assert!(market_escrow_before > 0, "legacy cash escrow seeded");
    assert!(vault_escrow_before >= quiet_cash + 200);

    let stats = world.sanitize_non_tradable_state();
    assert_eq!(
        world.revision, revision_before,
        "cleanup is revision-neutral"
    );
    assert_eq!(stats.cancelled_icebergs, 1);
    assert_eq!(stats.cancelled_ladders, 1);
    assert_eq!(stats.cancelled_orders, 2);
    assert_eq!(stats.removed_auto_buy_rules, 2);
    assert!(stats.removed_promos >= 1);
    assert_eq!(stats.pruned_campaign_skus, 2);
    assert_eq!(stats.dropped_campaigns, 1);
    assert_eq!(stats.cancelled_exchange_offers, 1);
    assert_eq!(stats.removed_quiet_indications, 1);
    assert_eq!(stats.cancelled_quiet_deals, 1);
    assert_eq!(stats.cancelled_wanted_ads, 1);
    assert_eq!(stats.cancelled_lots, 1);
    assert_eq!(stats.failed_market_cancels, 0);

    // Escrow refunds and item returns.
    let profile = world.profile(&alice).expect("profile");
    assert_eq!(profile.escrow.market_cents, 0);
    assert_eq!(profile.escrow.vault_cents, 0);
    assert_eq!(
        profile.balances.market_cents,
        market_before + market_escrow_before
    );
    assert_eq!(
        profile.balances.vault_cents,
        vault_before + vault_escrow_before
    );
    let key_units: u64 = world
        .owned_stacks(&alice)
        .into_iter()
        .filter(|stack| stack.sku == KEY)
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(key_units, 2 + 4 + 1, "returned sell/iceberg/lot units");

    // State cleaned and history preserved.
    assert_eq!(
        world.market.orders[&buy_id].status,
        engine::market::OrderStatus::Cancelled
    );
    assert_eq!(
        world.market.orders[&sell_id].status,
        engine::market::OrderStatus::Cancelled
    );
    assert_eq!(
        world.market.icebergs[&iceberg_id].status,
        engine::market::IcebergStatus::Cancelled
    );
    assert!(world.market.ladders[&ladder_id].cancelled);
    assert_eq!(world.auto_buy_rules(&alice).expect("rules").len(), 0);
    assert!(!world.vault.promos.iter().any(|promo| promo.sku == KEY));
    assert!(
        world
            .vault
            .promos
            .iter()
            .any(|promo| promo.id == "promo_keep_sticker")
    );
    let mixed = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| campaign.id == "camp_legacy_mixed")
        .expect("mixed campaign kept");
    assert_eq!(mixed.featured_skus, vec![STICKER.to_string()]);
    assert!(
        !world
            .vault
            .promo_campaigns
            .iter()
            .any(|campaign| campaign.id == "camp_legacy_drop")
    );
    assert_eq!(
        world.exchange.offers[&offer.id].status,
        OfferStatus::Cancelled
    );
    assert!(!world.quiet.indications.contains_key("qind_legacy_key"));
    let deal = &world.quiet.deals[&incoming.id];
    assert_eq!(deal.status, QuietDealStatus::Cancelled);
    assert!(deal.escrow.is_none());
    assert_eq!(world.wanted.ads[&wanted.id].status, WantedStatus::Cancelled);
    assert_eq!(world.wanted.ads[&wanted.id].escrow_remaining_cents, 0);
    assert_eq!(world.lots.lots[&bundle.id].status, LotStatus::Cancelled);

    // Open legacy Wanted ads hide; terminal cancelled history stays visible.
    let visible_wanted = world
        .wanted_ad(Some(&alice), &wanted.id)
        .expect("terminal Wanted history visible");
    assert_eq!(visible_wanted.ad.status, WantedStatus::Cancelled);
    assert!(world.profile(&alice).is_some());
    assert!(
        world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == alice && stack.sku == KEY)
    );

    // Idempotent second pass mutates nothing.
    let snapshot_once = world.to_snapshot_value().expect("snapshot");
    let second = world.sanitize_non_tradable_state();
    assert_eq!(second, engine::world::NonTradableCleanup::default());
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot_once,
        "second cleanup pass is a no-op"
    );
    world
        .validate_against_catalog(&catalog)
        .expect("cleaned world validates");
}

#[test]
fn cleanup_noop_preserves_empty_campaign_and_auto_buy_cursor() {
    let (mut world, _alice) = setup("Clean");
    world.auto_buy.last_tick_index = Some(77);
    world.vault.promo_campaigns.push(PromoCampaign {
        id: "camp_empty_existing".into(),
        featured_skus: Vec::new(),
        ..PromoCampaign::default()
    });
    let before = world.to_snapshot_value().expect("snapshot before");
    let stats = world.sanitize_non_tradable_state();
    assert_eq!(stats, engine::world::NonTradableCleanup::default());
    assert_eq!(
        world.to_snapshot_value().expect("snapshot after"),
        before,
        "clean world with pre-existing empty campaign/cursor is byte-identical"
    );
    assert_eq!(world.auto_buy.last_tick_index, Some(77));
    assert!(
        world
            .vault
            .promo_campaigns
            .iter()
            .any(|campaign| campaign.id == "camp_empty_existing")
    );
}

#[test]
fn cleanup_returns_unique_order_escrow_quiet_stack_and_auction_bid() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &alice, 50_000_000, 50_000_000);
    fund_profile(&mut world, &bob, 50_000_000, 50_000_000);
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    world
        .mint_stack(&alice, STICKER, 5, 500, "test", None, None)
        .expect("sticker stack");
    let unique_id = world
        .mint_instance(
            &alice, UNIQUE, 100_000, None, None, 1_000, "test", None, None,
        )
        .expect("unique instance");

    // Unique-instance sell order escrow moved onto a non-tradable order SKU.
    let sell = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "sell".into(),
                sku: UNIQUE.into(),
                price_cents: Some(10_000_000),
                qty: 1,
                instance_ids: Some(vec![unique_id.clone()]),
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("unique sell order");
    let sell_id = sell.order.id.clone();
    assert_eq!(
        world.inventory.instances[&unique_id]
            .escrow_order_id
            .as_deref(),
        Some(sell_id.as_str())
    );
    world.market.orders.get_mut(&sell_id).expect("order").sku = KEY.into();
    world.market.rebuild_book_index();

    // Profile-initiated Quiet deal escrowing a stack, with give side moved to
    // a non-tradable SKU so cleanup must release the real escrow.
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .clone();
    let give_fvm = world.venue_unit_fvm_cents(STICKER, None).max(1);
    let quiet_deal = world
        .create_quiet_deal(
            &alice,
            &QuietDealRequest {
                counterparty_id: Some(cp.id.clone()),
                give_stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                counterparty_topup_cents: give_fvm,
                ..QuietDealRequest::default()
            },
            T0,
        )
        .expect("quiet deal");
    assert!(quiet_deal.status.is_open(), "{:?}", quiet_deal.status);
    assert!(
        quiet_deal
            .escrow
            .as_ref()
            .is_some_and(|escrow| !escrow.stack_lots.is_empty()),
        "quiet stack escrow expected"
    );
    world
        .quiet
        .deals
        .get_mut(&quiet_deal.id)
        .expect("deal")
        .give_stacks[0]
        .sku = KEY.into();

    // Live auction with a standing highest bid that must be refunded.
    let duration_ms = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|value| i64::try_from(value).ok())
        .unwrap_or(21_600_000);
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Legacy key auction".into(),
                stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                start_price_cents: 100,
                duration_ms,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("auction");
    let bob_vault_before = world.profile(&bob).expect("bob").balances.vault_cents;
    let bid = world
        .place_lot_bid(&bob, &auction.id, 100, T0)
        .expect("bid");
    assert_eq!(bid.highest_bid_cents, Some(100));
    assert!(
        world.profile(&bob).expect("bob").escrow.vault_cents > 0,
        "bid escrow expected"
    );
    world
        .lots
        .lots
        .get_mut(&auction.id)
        .expect("auction lot")
        .items[0]
        .sku = KEY.into();

    let stats = world.sanitize_non_tradable_state();
    assert_eq!(stats.cancelled_orders, 1);
    assert_eq!(stats.cancelled_quiet_deals, 1);
    assert_eq!(stats.cancelled_lots, 1);
    assert_eq!(stats.failed_market_cancels, 0);

    // Unique instance escrow released and still owned.
    assert_eq!(
        world.market.orders[&sell_id].status,
        engine::market::OrderStatus::Cancelled
    );
    let instance = &world.inventory.instances[&unique_id];
    assert_eq!(instance.owner_id, alice);
    assert!(instance.escrow_order_id.is_none());

    // Quiet escrow returned stack lots; terminal deal history remains.
    let deal = &world.quiet.deals[&quiet_deal.id];
    assert_eq!(deal.status, QuietDealStatus::Cancelled);
    assert!(deal.escrow.is_none());

    // Auction bid refunded and items returned to owner.
    let lot = &world.lots.lots[&auction.id];
    assert_eq!(lot.status, LotStatus::Cancelled);
    assert_eq!(lot.highest_bid_cents, None);
    assert_eq!(
        lot.bids.first().map(|bid| bid.status),
        Some(LotBidStatus::Refunded)
    );
    let bob_after = world.profile(&bob).expect("bob");
    assert_eq!(bob_after.balances.vault_cents, bob_vault_before);
    assert_eq!(bob_after.escrow.vault_cents, 0);
    let alice_sticker_units: u64 = world
        .owned_stacks(&alice)
        .into_iter()
        .filter(|stack| stack.sku == STICKER)
        .map(|stack| stack.qty)
        .sum();
    let alice_key_units: u64 = world
        .owned_stacks(&alice)
        .into_iter()
        .filter(|stack| stack.sku == KEY)
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(alice_sticker_units, 4, "quiet escrow returned one sticker");
    assert_eq!(alice_key_units, 1, "auction returned recorded key item");
}

#[test]
fn hydration_preserves_persisted_category_states_on_clean_world() {
    let (world, _alice) = setup("Clean");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(snapshot).expect("decoded snapshot");
    let persisted_states = decoded.vault.category_states.clone();
    assert!(
        !persisted_states.is_empty(),
        "clean world seeds category states"
    );
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("snapshot hydrates");
    assert_eq!(
        decoded.vault.category_states, persisted_states,
        "snapshot hydration must preserve persisted category states"
    );
}

#[test]
fn hydration_cleans_legacy_non_tradable_state_roundtrip_and_validation() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world
        .mint_stack(&alice, STICKER, 10, 100, "test", None, None)
        .expect("stack");
    let buy = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "buy".into(),
                sku: STICKER.into(),
                price_cents: Some(1),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("buy order");
    let order_id = buy.order.id.clone();
    world.vault.promos.push(legacy_promo(KEY, T0));
    let mut snapshot = world.to_snapshot_value().expect("snapshot");
    snapshot["market"]["orders"][&order_id]["sku"] = serde_json::json!(KEY);
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode legacy snapshot");
    let revision_before = decoded.revision;
    let balance_before = decoded
        .profile(&alice)
        .expect("profile")
        .balances
        .market_cents;
    let escrow_before = decoded
        .profile(&alice)
        .expect("profile")
        .escrow
        .market_cents;
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate legacy snapshot");
    assert_eq!(decoded.revision, revision_before);
    assert_eq!(
        decoded.market.orders[&order_id].status,
        engine::market::OrderStatus::Cancelled
    );
    assert!(!decoded.vault.promos.iter().any(|promo| promo.sku == KEY));
    let profile = decoded.profile(&alice).expect("profile");
    assert_eq!(profile.escrow.market_cents, 0);
    assert_eq!(
        profile.balances.market_cents,
        balance_before + escrow_before
    );
    decoded
        .validate_against_catalog(&catalog)
        .expect("hydrated world validates");
    let once = decoded.to_snapshot_value().expect("snapshot");
    let roundtripped = World::from_snapshot_value(once.clone()).expect("roundtrip decode");
    roundtripped
        .validate_invariants()
        .expect("roundtrip validates");
    let mut hydrated_again = decoded.clone();
    hydrated_again
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("second hydration idempotent");
    assert_eq!(hydrated_again, decoded);
}
