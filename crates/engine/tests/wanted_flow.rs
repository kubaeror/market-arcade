//! Task 7 Wanted Board engine tests: escrow, partial fills, criteria,
//! cancel/expiry refunds, 30m buyer locks, basis = price and tape prints.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{Difficulty, LockScope, Venue};
use engine::WorldError;
use engine::tape::TapeFilter;
use engine::wanted::{
    WantedAdRequest, WantedCriteria, WantedFilter, WantedFulfillRequest, WantedStatus, stack_line,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn first_skus(world: &World) -> (String, String, String) {
    let mut stackable = None;
    let mut unique = None;
    for (id, meta) in &world.catalog.skus {
        if meta.stackable && stackable.is_none() {
            stackable = Some((id.clone(), meta.base_id.clone()));
        }
        if !meta.stackable && unique.is_none() {
            unique = Some((id.clone(), meta.base_id.clone()));
        }
    }
    let (stack_sku, stack_base) = stackable.expect("stackable sku");
    let (unique_sku, _unique_base) = unique.expect("unique sku");
    (stack_sku, stack_base, unique_sku)
}

#[test]
fn wanted_ad_escrow_partial_fill_cancel_expiry_and_no_fee() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    let (stack_sku, _, _) = first_skus(&world);
    let alice_balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 3,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Need stickers".to_string(),
            },
            T0,
        )
        .expect("ad");
    assert_eq!(ad.escrow_remaining_cents, 300);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        alice_balance_before - 300
    );
    assert_eq!(
        world.profile(&alice).expect("alice").escrow.vault_cents,
        300
    );
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        engine::mib::MibSignal::DemandSignal { source, .. } if source == "wanted_ad"
    )));

    world
        .mint_stack(&bob, &stack_sku, 5, 250, "test", None, None)
        .expect("mint");
    // Matches endpoint shows matching stacks.
    let matches = world.wanted_matches(&bob, &ad.id).expect("matches");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].qty, 5);
    assert_eq!(matches[0].kind, "stack");

    let bob_balance_before = world.profile(&bob).expect("bob").balances.vault_cents;
    let fill = world
        .fulfill_wanted_ad(
            &bob,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![stack_line(&stack_sku, 2)],
            },
            T0,
        )
        .expect("partial fill");
    assert_eq!(fill.qty, 2);
    assert_eq!(fill.payout_cents, 200);
    assert_eq!(fill.commission_cents, 0);
    assert_eq!(fill.realized_pnl_cents, 200 - 100);
    assert_eq!(fill.remaining_units, 1);
    assert_eq!(fill.status, WantedStatus::Open);
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_balance_before + 200
    );
    let alice_stack = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.sku == stack_sku)
        .expect("alice stack");
    assert_eq!(alice_stack.qty, 2);
    assert_eq!(alice_stack.cost_basis_total_cents, 200);
    assert!(alice_stack.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
    assert_eq!(
        alice_stack.lock_kind,
        Some(domain::enums::LockKind::Purchase)
    );
    assert_eq!(alice_stack.lock_scope, LockScope::Market);
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::Wanted),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    assert_eq!(tape.items[0].gross_cents, 200);
    assert_eq!(tape.items[0].buyer_id, alice);
    assert_eq!(tape.items[0].seller_id, bob);
    let ad_view = world.wanted_ad(Some(&alice), &ad.id).expect("view");
    assert_eq!(ad_view.ad.remaining, 1);
    assert_eq!(ad_view.ad.escrow_remaining_cents, 100);

    // Cancel refunds the remaining escrow.
    let cancelled = world.cancel_wanted_ad(&alice, &ad.id, T0).expect("cancel");
    assert_eq!(cancelled.status, WantedStatus::Cancelled);
    assert_eq!(cancelled.escrow_remaining_cents, 0);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        alice_balance_before - 200
    );
    assert_eq!(world.profile(&alice).expect("alice").escrow.vault_cents, 0);

    // Full-fill-only ad rejects partial deliveries.
    let ad2 = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 2,
                price_per_unit_cents: 50,
                partial_fill: false,
                duration_ms: Some(86_400_000),
                title: String::new(),
            },
            T0,
        )
        .expect("ad2");
    let err = world
        .fulfill_wanted_ad(
            &bob,
            &ad2.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![stack_line(&stack_sku, 1)],
            },
            T0,
        )
        .expect_err("full fill required");
    assert!(matches!(err, WorldError::InvalidWantedAd(_)));
    // Self-fulfill is rejected.
    world
        .mint_stack(&alice, &stack_sku, 2, 0, "test", None, None)
        .expect("mint alice");
    let err = world
        .fulfill_wanted_ad(
            &alice,
            &ad2.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![stack_line(&stack_sku, 2)],
            },
            T0,
        )
        .expect_err("self fill");
    assert!(matches!(err, WorldError::InvalidWantedAd(_)));
    let full = world
        .fulfill_wanted_ad(
            &bob,
            &ad2.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![stack_line(&stack_sku, 2)],
            },
            T0,
        )
        .expect("full fill");
    assert_eq!(full.status, WantedStatus::Filled);
    assert_eq!(full.remaining_units, 0);

    // Expiry tick refunds remaining escrow.
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let expiring = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 500,
                partial_fill: true,
                duration_ms: Some(600_000),
                title: String::new(),
            },
            T0,
        )
        .expect("expiring");
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before - 500
    );
    world.advance_ticks(3);
    let expired = world.wanted_ad(Some(&alice), &expiring.id).expect("view");
    assert_eq!(expired.ad.status, WantedStatus::Expired);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before
    );
}

#[test]
fn wanted_unique_criteria_matching_and_for_you_filters() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    let (_stack_sku, _, unique_sku) = first_skus(&world);
    let base_id = world
        .catalog
        .sku(&unique_sku)
        .expect("meta")
        .base_id
        .clone();
    let ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    base_id: Some(base_id),
                    float_max_micro: Some(200_000),
                    pattern_tier: Some("ruby".to_string()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 2_000,
                partial_fill: false,
                duration_ms: Some(86_400_000),
                title: "Low float ruby".to_string(),
            },
            T0,
        )
        .expect("ad");
    let bad_id = world
        .mint_instance(
            &bob,
            &unique_sku,
            500_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("bad");
    let good_id = world
        .mint_instance(
            &bob,
            &unique_sku,
            120_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("good");
    if let Some(instance) = world.inventory.instances.get_mut(&good_id) {
        instance.pattern_tier = Some("ruby".to_string());
    }
    // For you filter matches only matching inventory.
    let for_you = world
        .wanted_ads(
            Some(&bob),
            &WantedFilter {
                status: Some("open".to_string()),
                for_you: true,
                ..WantedFilter::default()
            },
        )
        .expect("filter");
    assert_eq!(for_you.len(), 1);
    assert_eq!(for_you[0].ad.id, ad.id);
    assert_eq!(for_you[0].match_units, 1);
    assert!(
        !world
            .wanted_ads(
                Some(&alice),
                &WantedFilter {
                    status: Some("open".to_string()),
                    for_you: true,
                    ..WantedFilter::default()
                },
            )
            .expect("alice for you")
            .iter()
            .any(|view| view.ad.id == ad.id)
    );
    // Wrong float/pattern rejected.
    let err = world
        .fulfill_wanted_ad(
            &bob,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: vec![bad_id.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect_err("mismatch");
    assert!(matches!(err, WorldError::WantedCriteriaMismatch(_)));
    let result = world
        .fulfill_wanted_ad(
            &bob,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: vec![good_id.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("fulfill unique");
    assert_eq!(result.qty, 1);
    let instance = world.instance(&good_id).expect("instance");
    assert_eq!(instance.owner_id, alice);
    assert_eq!(instance.cost_basis_cents, 2_000);
    assert!(instance.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
    assert_eq!(instance.lock_kind, Some(domain::enums::LockKind::Purchase));
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::Wanted),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    assert_eq!(tape.items[0].sku, unique_sku);
    assert_eq!(tape.items[0].gross_cents, 2_000);
    let mine = world
        .wanted_ads(
            Some(&alice),
            &WantedFilter {
                mine: true,
                ..WantedFilter::default()
            },
        )
        .expect("mine");
    assert_eq!(mine.len(), 1);
}

#[test]
fn wanted_actor_ads_bot_fulfill_hook_and_provenance_criteria() {
    let (mut world, alice) = setup("Alice");
    let _ = alice;
    let (stack_sku, _, unique_sku) = first_skus(&world);
    let poster = "bot_contact_poster";
    engine::economy::open_venue_account(&mut world, poster).expect("open poster");
    engine::economy::fund_external_contribution(
        &mut world,
        poster,
        domain::enums::Wallet::Vault,
        5_000,
        engine::economy::ExternalFundingKind::VenueSeed,
        None,
        "explicit wanted poster fixture funding",
        T0,
    )
    .expect("fund poster");
    let ad = world
        .create_actor_wanted_ad(
            poster,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 2,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Bot ad".to_string(),
            },
            T0,
        )
        .expect("actor ad");
    assert_eq!(ad.poster_kind, "bot");
    assert_eq!(
        world.venue_balance(poster, domain::enums::Wallet::Vault),
        4_800
    );
    let seller = "bot_wanted_seller";
    engine::economy::open_venue_account(&mut world, seller).expect("open seller");
    world
        .mint_stack(seller, &stack_sku, 3, 30, "test", None, None)
        .expect("mint");
    let result = world
        .bot_fulfill_wanted_ad(&ad.id, seller, T0)
        .expect("bot fulfill");
    assert_eq!(result.qty, 2);
    assert_eq!(result.payout_cents, 200);
    assert_eq!(
        world.venue_balance(seller, domain::enums::Wallet::Vault),
        200
    );
    assert_eq!(
        world.venue_balance(poster, domain::enums::Wallet::Vault),
        4_800
    );
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::Wanted),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    assert_eq!(tape.items[0].buyer_id, poster);
    assert_eq!(tape.items[0].seller_id, seller);
    // Provenance criteria: certified-only rejects uncertified instance.
    let instance_id = world
        .mint_instance(
            seller,
            &unique_sku,
            100_000,
            None,
            None,
            50,
            "test",
            None,
            None,
        )
        .expect("inst");
    let cert_ad = world
        .create_actor_wanted_ad(
            poster,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(unique_sku.clone()),
                    certified_only: true,
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 50,
                partial_fill: false,
                duration_ms: Some(86_400_000),
                title: String::new(),
            },
            T0,
        )
        .expect("cert ad");
    let err = world
        .fulfill_wanted_ad_as(
            seller,
            &cert_ad.id,
            &WantedFulfillRequest {
                instance_ids: vec![instance_id],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect_err("uncertified");
    assert!(matches!(err, WorldError::WantedCriteriaMismatch(_)));
}

#[test]
fn wanted_fulfillment_is_atomic_on_late_print_failure() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    let (stack_sku, _, _) = first_skus(&world);
    let ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: false,
                duration_ms: Some(86_400_000),
                title: String::new(),
            },
            T0,
        )
        .expect("ad");
    world
        .mint_stack(&bob, &stack_sku, 1, 10, "test", None, None)
        .expect("mint");
    world.market.seeds.remove(&stack_sku);
    let alice_before = world.profile(&alice).expect("alice").balances;
    let alice_escrow_before = world.profile(&alice).expect("alice").escrow;
    let bob_before = world.profile(&bob).expect("bob").balances;
    let bob_stack_before = world.available_units(&bob, &stack_sku, true);
    let tape_before = world.tape.entries.len();
    let err = world
        .fulfill_wanted_ad(
            &bob,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![stack_line(&stack_sku, 1)],
            },
            T0,
        )
        .expect_err("late print failure");
    assert!(matches!(err, WorldError::InvalidSku(_)));
    assert_eq!(world.profile(&alice).expect("alice").balances, alice_before);
    assert_eq!(
        world.profile(&alice).expect("alice").escrow,
        alice_escrow_before
    );
    assert_eq!(world.profile(&bob).expect("bob").balances, bob_before);
    assert_eq!(
        world.available_units(&bob, &stack_sku, true),
        bob_stack_before
    );
    let ad_view = world.wanted_ad(Some(&alice), &ad.id).expect("view");
    assert_eq!(ad_view.ad.status, WantedStatus::Open);
    assert_eq!(ad_view.ad.remaining, 1);
    assert_eq!(ad_view.ad.escrow_remaining_cents, 100);
    assert_eq!(world.tape.entries.len(), tape_before);
}
