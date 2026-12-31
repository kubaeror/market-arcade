//! Shared fixtures and helpers for retirement/purge/delete integration tests.

use domain::enums::{ContactId, Difficulty};
use engine::quiet::{QuietDealRequest, QuietDealStatus};
use engine::venues::StackLine;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const DAY: i64 = 86_400_000;

pub(super) fn setup() -> (World, String, String) {
    let (mut world, _) = common::market_world(T0);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("alice")
        .id;
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    (world, alice, bob)
}

pub(super) fn unlock(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
}

pub(super) fn skus(world: &World) -> (String, String) {
    let mut stackable = None;
    let mut unique = None;
    for (id, meta) in &world.catalog.skus {
        if meta.stackable && stackable.is_none() {
            stackable = Some(id.clone());
        }
        if !meta.stackable && unique.is_none() {
            unique = Some(id.clone());
        }
    }
    (stackable.expect("stack"), unique.expect("unique"))
}

pub(super) fn quiet_open_deal(world: &mut World, profile: &str) -> String {
    unlock(world, profile, ContactId::CipherNowak, 1);
    let cp = world.quiet.counterparties.get("qc_1").expect("cp").clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (sku, _) = holdings
        .iter()
        .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 2)
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("counterparty stack");
    let receive_fvm = world.venue_unit_fvm_cents(&sku, None);
    let receive_value =
        engine::valuation::mul_div_sat(receive_fvm, cp.archetype.default_receive_pct_bps(), 10_000);
    let required =
        engine::valuation::mul_div_sat(receive_value, 10_000 + cp.archetype.margin_bps(), 10_000);
    let request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine { sku, qty: 1 }],
        profile_topup_cents: required * 80 / 100,
        ..QuietDealRequest::default()
    };
    let deal = world
        .create_quiet_deal(profile, &request, T0)
        .expect("countered quiet deal");
    assert_eq!(deal.status, QuietDealStatus::Countered);
    assert!(deal.escrow.is_some());
    deal.id
}
