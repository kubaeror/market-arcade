//! Venue, partner, Quiet Desk, OTC, Wanted, lots and credit rejection of
//! non-tradable items plus partner inventory blank-row handling.

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::credit::CreditCollateralRequest;
use engine::exchange::{ExchangeOfferRequest, OtcQuoteRequest, partner_inventory, resolve_partner};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest};
use engine::quiet::QuietDealRequest;
use engine::venues::StackLine;
use engine::wanted::{
    WantedAdRequest, WantedCriteria, WantedFulfillRequest, instance_matches_criteria,
    sku_matches_criteria,
};

use super::support::*;

#[test]
fn venues_reject_non_tradables_and_fix_partner_inventory_blank_rows() {
    let (mut world, alice) = non_tradable_unique_world();
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    fund_profile(&mut world, &bob, 50_000_000, 5_000_000);
    world
        .mint_stack(&alice, KEY, 2, 100, "test", None, None)
        .expect("key stack");
    world
        .mint_stack(&bob, KEY, 2, 100, "test", None, None)
        .expect("bob key stack");
    // Exchange: give key stack/instance + partner inventory excludes keys and
    // never emits blank rows.
    let give_key = ExchangeOfferRequest {
        partner_id: "trade_desk".into(),
        give_stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        ..ExchangeOfferRequest::default()
    };
    assert!(matches!(
        world.preview_exchange_offer(&alice, &give_key),
        Err(WorldError::ItemNotTradable { .. })
    ));
    world
        .mint_stack(&partner.actor_id, KEY, 2, 100, "test", None, None)
        .expect("partner key");
    let receive_key = ExchangeOfferRequest {
        partner_id: "trade_desk".into(),
        receive_stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        profile_topup_cents: 1_000,
        ..ExchangeOfferRequest::default()
    };
    assert!(matches!(
        world.preview_exchange_offer(&alice, &receive_key),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let inventory = partner_inventory(&world, &partner);
    assert!(inventory.iter().all(|item| !item.sku.starts_with("key-")));
    assert!(
        inventory
            .iter()
            .all(|item| !item.sku.is_empty() && !item.name.is_empty())
    );
    // Partner inventory skips a corrupted blank item instead of pushing blank.
    let partner_key_instance = world
        .mint_instance(
            &partner.actor_id,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    assert!(
        partner_inventory(&world, &partner)
            .iter()
            .all(|item| item.instance_id.as_deref() != Some(partner_key_instance.as_str()))
    );

    // Quiet Desk: give and receive non-tradables rejected.
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let quiet_give = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        give_stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        counterparty_topup_cents: 1_000,
        ..QuietDealRequest::default()
    };
    assert!(matches!(
        world.preview_quiet_deal(&alice, &quiet_give),
        Err(WorldError::ItemNotTradable { .. })
    ));
    world
        .mint_stack(&cp.actor_id, KEY, 2, 100, "test", None, None)
        .expect("cp key");
    let quiet_receive = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        profile_topup_cents: 1_000,
        ..QuietDealRequest::default()
    };
    assert!(matches!(
        world.preview_quiet_deal(&alice, &quiet_receive),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let key_instance = world
        .mint_instance(
            &alice,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    let quiet_instance = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        give_instances: vec![key_instance.clone()],
        counterparty_topup_cents: 100,
        ..QuietDealRequest::default()
    };
    assert!(matches!(
        world.preview_quiet_deal(&alice, &quiet_instance),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // OTC: quote and execute reject.
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    let otc = OtcQuoteRequest {
        desk: "liquidity".into(),
        side: "sell".into(),
        sku: KEY.into(),
        qty: 1,
        unit_price_cents: None,
    };
    assert!(matches!(
        world.quote_otc(&alice, &otc),
        Err(WorldError::ItemNotTradable { .. })
    ));
    assert!(matches!(
        world.execute_otc(&alice, &otc, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // Wanted: ad criteria and matchers reject non-tradables; fulfillment
    // rejects a non-tradable stack/instance.
    let key_ad = WantedAdRequest {
        criteria: WantedCriteria {
            sku: Some(KEY.into()),
            ..WantedCriteria::default()
        },
        quantity: 1,
        price_per_unit_cents: 100,
        partial_fill: false,
        duration_ms: Some(DAY),
        title: "Key wanted".into(),
    };
    assert!(matches!(
        world.create_wanted_ad(&alice, &key_ad, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let mut key_base_ad = key_ad.clone();
    key_base_ad.criteria = WantedCriteria {
        base_id: Some(KEY_BASE.into()),
        ..WantedCriteria::default()
    };
    assert!(matches!(
        world.create_wanted_ad(&alice, &key_base_ad, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let criteria = WantedCriteria {
        sku: Some(KEY.into()),
        ..WantedCriteria::default()
    };
    assert!(!sku_matches_criteria(&world, KEY, &criteria));
    let key_inst = world.inventory.instances.get(&key_instance).expect("inst");
    assert!(!instance_matches_criteria(&world, key_inst, &criteria));
    // Manually inserted legacy ad must still reject fulfillment.
    let mut legacy_ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.into()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Legacy ad".into(),
            },
            T0,
        )
        .expect("ad");
    legacy_ad.criteria.sku = Some(KEY.into());
    world
        .wanted
        .ads
        .insert(legacy_ad.id.clone(), legacy_ad.clone());
    assert!(matches!(
        world.fulfill_wanted_ad(
            &bob,
            &legacy_ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: KEY.into(),
                    qty: 1,
                }],
            },
            T0,
        ),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let instance_ad = WantedAdRequest {
        criteria: WantedCriteria {
            sku: Some(KEY.into()),
            ..WantedCriteria::default()
        },
        quantity: 1,
        price_per_unit_cents: 100,
        partial_fill: false,
        duration_ms: Some(DAY),
        title: "Key instance ad".into(),
    };
    let mut legacy_instance_ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.into()),
                    ..WantedCriteria::default()
                },
                ..instance_ad
            },
            T0,
        )
        .expect("ad");
    legacy_instance_ad.criteria.sku = Some(KEY.into());
    world
        .wanted
        .ads
        .insert(legacy_instance_ad.id.clone(), legacy_instance_ad.clone());
    let bob_key_instance = world
        .mint_instance(
            &bob,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    assert!(matches!(
        world.fulfill_wanted_ad(
            &bob,
            &legacy_instance_ad.id,
            &WantedFulfillRequest {
                instance_ids: vec![bob_key_instance],
                stacks: Vec::new(),
            },
            T0,
        ),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // Lots: bundle preview/create reject non-tradable stacks/instances.
    let bundle = CreateBundleRequest {
        stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        price_cents: 100,
        duration_days: 1,
        title: "Key bundle".into(),
        ..CreateBundleRequest::default()
    };
    assert!(matches!(
        world.preview_bundle_lot(&bundle),
        Err(WorldError::ItemNotTradable { .. })
    ));
    assert!(matches!(
        world.create_bundle_lot(&alice, &bundle, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let key_bundle_instance = CreateBundleRequest {
        instances: vec![key_instance.clone()],
        price_cents: 100,
        duration_days: 1,
        title: "Key instance bundle".into(),
        ..CreateBundleRequest::default()
    };
    assert!(matches!(
        world.preview_bundle_lot(&key_bundle_instance),
        Err(WorldError::ItemNotTradable { .. })
    ));
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    let duration = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(21_600_000);
    let auction = CreateAuctionRequest {
        title: "Key auction".into(),
        stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        start_price_cents: 100,
        duration_ms: duration,
        ..CreateAuctionRequest::default()
    };
    assert!(matches!(
        world.create_auction_lot(&alice, &auction, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // Credit collateral rejects non-tradable stacks and instances.
    let credit_actor = world
        .create_profile("Credit", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    world
        .mint_stack(&credit_actor, KEY, 2, 100, "test", None, None)
        .expect("key stack");
    let collateral_stack = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
    };
    assert!(matches!(
        world.add_credit_collateral(&credit_actor, &collateral_stack, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let credit_key_instance = world
        .mint_instance(
            &credit_actor,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    let collateral_instance = CreditCollateralRequest {
        instance_ids: vec![credit_key_instance],
        stacks: Vec::new(),
    };
    assert!(matches!(
        world.add_credit_collateral(&credit_actor, &collateral_instance, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
}
