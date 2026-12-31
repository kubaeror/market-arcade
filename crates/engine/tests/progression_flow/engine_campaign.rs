//! End-to-end campaign chapters one through eleven against the real engine.

use domain::enums::{ContactId, Difficulty};
use engine::progression::armory;
use engine::progression::contacts as contacts_api;
use engine::progression::paths;
use engine::world::World;

use super::support::*;

fn vault_stack_sku(world: &World, index: usize) -> String {
    let mut skus: Vec<String> = world
        .vault
        .skus
        .keys()
        .filter(|sku| {
            world.vault_stock_units(sku) > 0
                && world
                    .catalog
                    .sku(sku)
                    .is_some_and(|meta| meta.stackable && meta.seed_price_cents <= 5_000)
        })
        .cloned()
        .collect();
    skus.sort();
    skus[index % skus.len()].clone()
}

fn vault_purchase(world: &mut World, alice: &str, sku: &str, qty: u64, now: i64) {
    world
        .execute_checkout(
            alice,
            &engine::vault::CheckoutRequest {
                items: vec![engine::vault::CheckoutLineRequest {
                    instance_id: None,
                    sku: Some(sku.to_string()),
                    qty: Some(qty),
                    expected_unit_price_cents: None,
                }],
                expected_total_cents: None,
                accept_changed: true,
            },
            now,
        )
        .unwrap_or_else(|err| panic!("vault purchase {sku}: {err:?}"));
}

fn vault_promo_purchase(world: &mut World, alice: &str, sku: &str, now: i64) {
    world
        .create_vault_promo(sku, "clearance", 3_000, 1, now, now + 3_600_000)
        .expect("promo");
    vault_purchase(world, alice, sku, 1, now);
}

fn buyback_unique_profitable(world: &mut World, alice: &str, sku: &str, min_profit: i64, now: i64) {
    let id = mint_unique_item(world, alice, sku, 100);
    let request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: Some(id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    boost_until_profit(world, alice, &request, 100, min_profit, 60);
    let preview = world
        .preview_buyback(alice, &request)
        .unwrap_or_else(|err| panic!("buyback preview {sku}: {err:?}"));
    assert!(
        preview.total_cents - 100 >= min_profit,
        "buyback {sku} profit {} < {min_profit}",
        preview.total_cents - 100
    );
    world
        .execute_buyback(alice, &request, now)
        .unwrap_or_else(|err| panic!("buyback {sku}: {err:?}"));
}

fn exchange_trade_with(world: &mut World, alice: &str, partner_id: &str, now: i64) {
    use engine::exchange::{
        ExchangeOfferRequest, PartnerItemSide, StackLine, partner_inventory,
        partner_line_value_cents, resolve_partner,
    };
    let partner = resolve_partner(world, partner_id, Some(alice)).expect("partner");
    let mut inventory = partner_inventory(world, &partner);
    if inventory.is_empty() {
        world
            .mint_stack(
                &partner.actor_id,
                "sticker-34_stack",
                2,
                100,
                "seed",
                None,
                None,
            )
            .expect("seed partner stack");
        inventory = partner_inventory(world, &partner);
    }
    let sku = inventory
        .into_iter()
        .find(|item| item.kind == "stack" && item.qty > 0)
        .expect("partner stack")
        .sku;
    let unit_value = partner_line_value_cents(
        world,
        partner.model,
        &sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let topup =
        engine::valuation::mul_div_sat(unit_value, 10_000 + partner.model.margin_bps(), 10_000);
    let request = ExchangeOfferRequest {
        partner_id: partner_id.to_string(),
        receive_stacks: vec![StackLine { sku, qty: 1 }],
        profile_topup_cents: topup,
        ..ExchangeOfferRequest::default()
    };
    let offer = world
        .create_exchange_offer(alice, &request, now)
        .unwrap_or_else(|err| panic!("exchange offer {partner_id}: {err:?}"));
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
}

fn post_and_fulfill_wanted(world: &mut World, poster: &str, fulfiller: &str, sku: &str, now: i64) {
    let ad = world
        .create_wanted_ad(
            poster,
            &engine::wanted::WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(sku.to_string()),
                    ..engine::wanted::WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Need item".to_string(),
            },
            now,
        )
        .expect("wanted ad");
    world
        .mint_stack(fulfiller, sku, 1, 50, "test", None, None)
        .expect("mint fulfill");
    world
        .fulfill_wanted_ad(
            fulfiller,
            &ad.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![engine::wanted::stack_line(sku, 1)],
            },
            now,
        )
        .expect("wanted fulfill");
}

fn post_wanted_ad(world: &mut World, poster: &str, sku: &str, now: i64) {
    world
        .create_wanted_ad(
            poster,
            &engine::wanted::WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(sku.to_string()),
                    ..engine::wanted::WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Wanted item".to_string(),
            },
            now,
        )
        .expect("wanted post");
}

fn quiet_bid_trades(world: &mut World, alice: &str, count: usize, now: i64) {
    use engine::quiet::{QuietIndicationRequest, QuietIndicationSide};
    contacts_api::unlock_contact(world, alice, ContactId::CipherNowak, "test", now);
    let indications = world.quiet_indications(alice).expect("indications");
    let bid = indications
        .iter()
        .find(|indication| {
            indication.side == QuietIndicationSide::Bid
                && indication.stackable
                && indication.qty_remaining >= count as u64
        })
        .cloned()
        .expect("bid indication");
    world
        .mint_stack(alice, &bid.sku, count as u64, 100, "test", None, None)
        .expect("mint quiet stack");
    for _ in 0..count {
        let request = QuietIndicationRequest {
            indication_id: bid.id.clone(),
            qty: 1,
            give_instances: Vec::new(),
            give_stacks: vec![engine::venues::StackLine {
                sku: bid.sku.clone(),
                qty: 1,
            }],
        };
        world
            .preview_quiet_indication(alice, &request)
            .expect("quiet preview");
        world
            .execute_quiet_indication(alice, &request, now)
            .expect("quiet trade");
    }
}

fn fulfill_and_claim_quest(world: &mut World, alice: &str, quest_id: &str, now: i64) {
    let view = world
        .quest_view(alice, quest_id)
        .unwrap_or_else(|| panic!("missing quest {quest_id}"));
    if view.status == "choice_required" {
        let choice_id = world
            .progression
            .content
            .quests
            .get(quest_id)
            .expect("quest def")
            .choices
            .first()
            .expect("choice")
            .id
            .clone();
        world
            .choose_quest(alice, quest_id, &choice_id, now)
            .expect("choose quest");
    }
    let view = world.quest_view(alice, quest_id).expect("quest view");
    assert_eq!(
        view.status,
        "completed",
        "quest {quest_id} not complete: {:?}",
        view.objectives
            .iter()
            .map(|o| (&o.kind, o.current_count, o.target_count, o.completed))
            .collect::<Vec<_>>()
    );
    let claim = world
        .claim_quest(alice, quest_id, now)
        .unwrap_or_else(|err| panic!("claim {quest_id}: {err:?}"));
    assert_eq!(claim.quest.status, "claimed");
}

fn claim_chapter(world: &mut World, alice: &str, chapter: u8, now: i64) {
    engine::progression::quests::ensure_auto_quests(world, alice, now);
    let mut ids: Vec<String> = world
        .progression
        .content
        .quests
        .values()
        .filter(|quest| quest.category == "campaign" && quest.chapter == Some(chapter))
        .map(|quest| quest.id.clone())
        .collect();
    ids.sort();
    for id in ids {
        fulfill_and_claim_quest(world, alice, &id, now);
    }
    engine::progression::quests::ensure_auto_quests(world, alice, now);
}

#[test]
fn real_engine_campaign_chapters_one_through_eleven() {
    let mut world = new_world();
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("alice")
        .id;
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    let mut now = T0;
    engine::progression::quests::ensure_auto_quests(&mut world, &alice, now);

    // Chapter 1.
    real_market_trade(&mut world, &alice, now);
    let sku0 = vault_stack_sku(&world, 0);
    vault_purchase(&mut world, &alice, &sku0, 1, now);
    let rest = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "buy".into(),
        sku: "sticker-34_stack".into(),
        price_cents: Some(10),
        qty: 1,
        ..Default::default()
    };
    world
        .place_order(&alice, &rest, now)
        .expect("resting order");
    world.record_article_read(&alice, "newsroom_headlines", false);
    world.record_article_read(&alice, "newsroom_headlines", false);
    claim_chapter(&mut world, &alice, 1, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 2);

    // Chapter 2.
    let sku1 = vault_stack_sku(&world, 1);
    vault_promo_purchase(&mut world, &alice, &sku1, now);
    real_market_trade(&mut world, &alice, now);
    real_market_trade(&mut world, &alice, now);
    for index in 1..=3 {
        let sku = high_value_sku(&world, index);
        buyback_unique_profitable(&mut world, &alice, &sku, 600, now);
    }
    claim_chapter(&mut world, &alice, 2, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 3);

    // Chapter 3.
    world
        .mint_stack(&alice, "crate-4090_stack", 1, 100, "test", None, None)
        .expect("capsule");
    world
        .open_containers(
            &alice,
            &engine::items::ContainerOpenRequest {
                sku: "crate-4090_stack".into(),
                qty: Some(1),
                all_possible: None,
            },
            now,
        )
        .expect("open capsule");
    world
        .mint_stack(&alice, "crate-4669_stack", 1, 100, "test", None, None)
        .expect("case");
    world
        .mint_stack(&alice, "key-1385_stack", 1, 50, "test", None, None)
        .expect("key");
    world
        .open_containers(
            &alice,
            &engine::items::ContainerOpenRequest {
                sku: "crate-4669_stack".into(),
                qty: Some(1),
                all_possible: None,
            },
            now,
        )
        .expect("open case");
    let tu_inputs: Vec<String> = (0..10)
        .map(|_| mint_unique_item(&mut world, &alice, "skin-93c8e6d94f2a_fn_normal", 100))
        .collect();
    world
        .execute_trade_up(
            &alice,
            &engine::items::TradeUpRequest {
                instance_ids: tu_inputs,
            },
            now,
        )
        .expect("trade up");
    apply_stickers_to_new_skin(&mut world, &alice, 2, now);
    claim_chapter(&mut world, &alice, 3, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 4);

    // Chapter 4.
    exchange_trade_with(&mut world, &alice, "trade_desk", now);
    post_and_fulfill_wanted(&mut world, &bob, &alice, "sticker-34_stack", now);
    post_wanted_ad(&mut world, &alice, "sticker-34_stack", now);
    let nw_sku = high_value_sku(&world, 10);
    mint_unique_item(&mut world, &alice, &nw_sku, 100);
    world
        .refresh_profile_inventory_fvm(&alice)
        .expect("refresh fvm");
    engine::progression::quests::refresh_live_quests(&mut world, &alice, now);
    claim_chapter(&mut world, &alice, 4, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 5);

    // Chapter 5: large market trade for volume + trade counts + buybacks + exchange.
    let big_sku = high_value_sku(&world, 0);
    let big_id = mint_unique_item(&mut world, &alice, &big_sku, 100);
    let bob_buy = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "buy".into(),
        sku: big_sku.clone(),
        price_cents: Some(30_000),
        qty: 1,
        ..Default::default()
    };
    world.place_order(&bob, &bob_buy, now).expect("bob bid");
    let alice_sell = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "sell".into(),
        sku: big_sku.clone(),
        price_cents: Some(30_000),
        qty: 1,
        instance_ids: Some(vec![big_id]),
        ..Default::default()
    };
    let fill = world
        .place_order(&alice, &alice_sell, now)
        .expect("big sale");
    assert_eq!(fill.trades.len(), 1);
    for _ in 0..4 {
        real_market_trade(&mut world, &alice, now);
    }
    for index in 4..=5 {
        let sku = high_value_sku(&world, index);
        buyback_unique_profitable(&mut world, &alice, &sku, 600, now);
    }
    exchange_trade_with(&mut world, &alice, "trade_desk", now);
    claim_chapter(&mut world, &alice, 5, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 6);

    // Chapter 6: article, active world event trades, prediction hook, daily quest.
    world.record_article_read(&alice, "newsroom_headlines", false);
    world.set_active_event_kinds(&["major".to_string()]);
    real_market_trade(&mut world, &alice, now);
    real_market_trade(&mut world, &alice, now);
    world.clear_active_event_kinds();
    world.record_prediction_trade(&alice, 2);
    let daily9 = world
        .quest_views(&alice)
        .into_iter()
        .find(|quest| quest.id == "daily_9")
        .expect("daily_9 offered");
    assert_eq!(daily9.status, "available");
    world
        .accept_quest(&alice, "daily_9", now)
        .expect("accept daily_9");
    let sku2 = vault_stack_sku(&world, 2);
    vault_promo_purchase(&mut world, &alice, &sku2, now);
    assert_eq!(
        world.quest_view(&alice, "daily_9").map(|q| q.status),
        Some("completed".to_string())
    );
    let daily_claim = world
        .claim_quest(&alice, "daily_9", now)
        .expect("claim daily_9");
    assert_eq!(daily_claim.quest.status, "claimed");
    claim_chapter(&mut world, &alice, 6, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 7);

    // Chapter 7: cipher exchange + quiet trades.
    contacts_api::unlock_contact(&mut world, &alice, ContactId::CipherNowak, "test", now);
    exchange_trade_with(&mut world, &alice, "contact_cipher_nowak", now);
    quiet_bid_trades(&mut world, &alice, 3, now);
    claim_chapter(&mut world, &alice, 7, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 8);

    // Chapter 8: float share holdings + realized profit.
    for _ in 0..25 {
        let sku = "skin-93c8e6d94f2a_fn_normal";
        mint_unique_item(&mut world, &alice, sku, 100);
    }
    world
        .refresh_profile_inventory_fvm(&alice)
        .expect("refresh fvm");
    engine::progression::quests::refresh_live_quests(&mut world, &alice, now);
    let sku8 = high_value_sku(&world, 6);
    buyback_unique_profitable(&mut world, &alice, &sku8, 3_500, now);
    claim_chapter(&mut world, &alice, 8, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 9);

    // Reset daily intake quotas before the Armory and liquidation chapter.
    let day28 = T0 + 28 * DAY;
    jump_to_boundary_and_tick(&mut world, day28);
    now = world.world_time_ms;
    engine::progression::quests::ensure_auto_quests(&mut world, &alice, now);

    // Chapter 9: real Armory pass/XP/redemption and armory-sourced profit.
    // Five passes (the max active) fund multiple copies of one stackable offer
    // within its per-profile limit; the merged stack is boosted and sold once
    // so realized profit clears the $20 objective.
    for _ in 0..5 {
        armory::buy_armory_pass(&mut world, &alice, now).expect("armory pass");
    }
    armory::earn_profile_xp(&mut world, &alice, "quest", 5_000, now);
    let rotation = armory::current_rotation_index(&world);
    let offer = armory::armory_offers(&world, rotation)
        .into_iter()
        .filter(|offer| offer.stackable && offer.cost_credits <= 40)
        .max_by_key(|offer| world.sku_fvm_cents(&offer.sku))
        .expect("affordable stackable armory offer");
    let credits = world.armory_credits_for(&alice);
    let copies = u64::try_from(credits)
        .unwrap_or(0)
        .checked_div(offer.cost_credits.max(1))
        .unwrap_or(0)
        .clamp(1, offer.profile_limit.max(1));
    assert!(
        copies >= 6,
        "amortized chapter fixture needs enough armory copies: {copies} (credits {credits}, cost {}, limit {})",
        offer.cost_credits,
        offer.profile_limit
    );
    let mut redeemed = None;
    for _ in 0..copies {
        redeemed = Some(
            armory::redeem_armory_offer(&mut world, &alice, &offer.id, now).expect("armory redeem"),
        );
    }
    let redeemed = redeemed.expect("armory redemptions");
    world.advance_ticks(80);
    now = world.world_time_ms;
    let stack = world
        .inventory
        .stacks
        .get(
            redeemed
                .redemption
                .stack_id
                .as_deref()
                .expect("armory stack"),
        )
        .cloned()
        .expect("armory stack");
    assert_eq!(
        stack.qty, copies,
        "repeated redemptions merge into one stack"
    );
    assert_eq!(stack.effective_origin_source(), "armory");
    let armory_basis = stack.cost_basis_total_cents;
    let armory_request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: None,
            sku: Some(stack.sku.clone()),
            qty: Some(stack.qty),
            stack_id: None,
        }],
    };
    boost_until_profit(&mut world, &alice, &armory_request, armory_basis, 2_000, 60);
    let armory_sale = world
        .preview_buyback(&alice, &armory_request)
        .expect("armory buyback preview");
    assert!(
        armory_sale.total_cents - armory_basis >= 2_000,
        "armory sale profit {} < 2000 (basis {}, sale {})",
        armory_sale.total_cents - armory_basis,
        armory_basis,
        armory_sale.total_cents
    );
    world
        .execute_buyback(&alice, &armory_request, now)
        .expect("armory buyback");
    claim_chapter(&mut world, &alice, 9, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 10);

    // Chapter 10: containers, four stickers, sticker trades, legendary sticker.
    for i in 0..3 {
        if i == 0 {
            world
                .mint_stack(&alice, "crate-4090_stack", 3, 100, "test", None, None)
                .expect("capsules");
        }
        world
            .open_containers(
                &alice,
                &engine::items::ContainerOpenRequest {
                    sku: "crate-4090_stack".into(),
                    qty: Some(1),
                    all_possible: None,
                },
                now,
            )
            .expect("open capsule");
    }
    apply_stickers_to_new_skin(&mut world, &alice, 4, now);
    for _ in 0..3 {
        real_market_trade(&mut world, &alice, now);
    }
    world
        .mint_stack(&alice, "sticker-357_stack", 1, 50, "test", None, None)
        .expect("legendary sticker");
    world
        .refresh_profile_inventory_fvm(&alice)
        .expect("refresh fvm");
    engine::progression::quests::refresh_live_quests(&mut world, &alice, now);
    claim_chapter(&mut world, &alice, 10, now);
    assert_eq!(paths::campaign_progress(&world, &alice).current_chapter, 11);

    // Chapter 11: witnessed bankruptcy, liquidation lot buys and profit.
    contacts_api::unlock_contact(&mut world, &alice, ContactId::EliasWard, "test", now);
    contacts_api::grant_trust_xp(&mut world, &alice, ContactId::EliasWard, 1_000, "test", now);
    assert_eq!(world.contact_level(&alice, ContactId::EliasWard).0, 2);
    world.record_event_witness(&alice, "bankruptcy_wave");
    let firm = "bot_failed_firm";
    let liq_sku1 = high_value_sku(&world, 8);
    let first_id = buy_liquidation_lot(&mut world, firm, &alice, &liq_sku1, now);
    world.advance_ticks(10);
    now = world.world_time_ms;
    let first_basis = world
        .inventory
        .instances
        .get(&first_id)
        .expect("liquidation item")
        .cost_basis_cents;
    let liq_request = engine::vault::BuybackRequest {
        items: vec![engine::vault::BuybackLineRequest {
            instance_id: Some(first_id),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    boost_until_profit(&mut world, &alice, &liq_request, first_basis, 2_500, 60);
    let liq_preview = world
        .preview_buyback(&alice, &liq_request)
        .expect("liquidation buyback preview");
    assert!(liq_preview.total_cents - first_basis >= 2_500);
    world
        .execute_buyback(&alice, &liq_request, now)
        .expect("liquidation buyback");
    let liq_sku2 = high_value_sku(&world, 9);
    buy_liquidation_lot(&mut world, firm, &alice, &liq_sku2, now);
    claim_chapter(&mut world, &alice, 11, now);
    let progress = paths::campaign_progress(&world, &alice);
    assert_eq!(progress.current_chapter, 12);
    assert!(progress.paths_unlocked);
}
