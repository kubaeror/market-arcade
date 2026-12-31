use super::super::super::state::PartnerRef;
use super::super::types::{
    PARTNER_INVENTORY_MAX_ITEMS, PARTNER_PAGE_DEFAULT_LIMIT, PartnerItemSide,
};
use super::super::valuation::partner_line_value_cents;
use super::descriptors::partner_candidates;
use super::*;
use crate::exchange::PartnerModel;
use crate::inventory::{ItemInstance, ItemStack};
use crate::items::provenance::InstanceProvenance;
use crate::venues::{PROFILE_PREFIX, TRADE_DESK_PARTNER_ID, contact_actor};
use crate::world::{World, initialize_new_world};
use domain::enums::{ContactId, Difficulty, LockKind, LockScope};

const T0: i64 = 1_700_006_400_000;

fn test_world() -> World {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

fn test_partner(actor_id: &str, model: PartnerModel) -> PartnerRef {
    PartnerRef {
        id: format!("partner_{actor_id}"),
        actor_id: actor_id.to_string(),
        kind: "bot".to_string(),
        model,
        contact: None,
        profile_id: None,
        unlocked: true,
    }
}

fn make_stack(id: &str, owner_id: &str, sku: &str, qty: u64) -> ItemStack {
    ItemStack {
        id: id.to_string(),
        owner_id: owner_id.to_string(),
        sku: sku.to_string(),
        qty,
        cost_basis_total_cents: 0,
        acquired_at_ms: 0,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        source: String::new(),
        origin_source: String::new(),
        locker_id: None,
        collateral_id: None,
        promo_purchase: false,
    }
}

fn make_instance(id: &str, owner_id: &str, sku: &str) -> ItemInstance {
    ItemInstance {
        id: id.to_string(),
        sku: sku.to_string(),
        owner_id: owner_id.to_string(),
        float_micro: 0,
        wear: None,
        edition: None,
        pattern_seed: None,
        acquired_at_ms: 0,
        unlock_at_ms: None,
        lock_kind: None,
        lock_scope: LockScope::Both,
        cost_basis_cents: 0,
        source: String::new(),
        origin_source: String::new(),
        escrow_order_id: None,
        collateral_id: None,
        pattern_label: None,
        pattern_tier: None,
        stickers: Vec::new(),
        locker_id: None,
        provenance: InstanceProvenance::default(),
        promo_purchase: false,
    }
}

fn expected_stack_values(world: &World, partner: &PartnerRef) -> Vec<(String, i64)> {
    partner_inventory(world, partner)
        .into_iter()
        .filter(|item| item.kind == "stack" && item.qty > 0)
        .map(|item| {
            let unit_value = partner_line_value_cents(
                world,
                partner.model,
                &item.sku,
                None,
                1,
                PartnerItemSide::PartnerGives,
            )
            .max(1);
            (item.sku, unit_value)
        })
        .collect()
}

#[test]
fn partner_stack_offer_values_match_partner_inventory_filter() {
    let mut world = test_world();
    let actor = "actor_offer_parity";
    let partner = test_partner(actor, PartnerModel::Collector);
    let stack_skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .collect();
    assert!(stack_skus.len() >= 4, "needs representative stack SKUs");
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("tradable unique SKU");
    let now = world.world_time_ms;

    world.inventory.instances.insert(
        "inst_offer_ok".to_string(),
        make_instance("inst_offer_ok", actor, &unique_sku),
    );
    let mut escrowed = make_instance("inst_offer_escrow", actor, &unique_sku);
    escrowed.escrow_order_id = Some("ord_1".to_string());
    world
        .inventory
        .instances
        .insert(escrowed.id.clone(), escrowed);
    let mut collateral = make_instance("inst_offer_collateral", actor, &unique_sku);
    collateral.collateral_id = Some("loan_1".to_string());
    world
        .inventory
        .instances
        .insert(collateral.id.clone(), collateral);
    let mut locked = make_instance("inst_offer_locked", actor, &unique_sku);
    locked.unlock_at_ms = Some(now + 60_000);
    locked.lock_kind = Some(LockKind::Purchase);
    locked.lock_scope = LockScope::NonMarket;
    world.inventory.instances.insert(locked.id.clone(), locked);
    world.inventory.instances.insert(
        "inst_offer_unknown".to_string(),
        make_instance("inst_offer_unknown", actor, "unknown_sku"),
    );

    world.inventory.stacks.insert(
        "stk_offer_a1".to_string(),
        make_stack("stk_offer_a1", actor, &stack_skus[0], 3),
    );
    world.inventory.stacks.insert(
        "stk_offer_a2".to_string(),
        make_stack("stk_offer_a2", actor, &stack_skus[0], 2),
    );
    let mut market_locked = make_stack("stk_offer_b", actor, &stack_skus[1], 6);
    market_locked.unlock_at_ms = Some(now + 60_000);
    market_locked.lock_kind = Some(LockKind::Purchase);
    market_locked.lock_scope = LockScope::Market;
    world
        .inventory
        .stacks
        .insert(market_locked.id.clone(), market_locked);
    let mut non_market_locked = make_stack("stk_offer_locked", actor, &stack_skus[2], 4);
    non_market_locked.unlock_at_ms = Some(now + 60_000);
    non_market_locked.lock_kind = Some(LockKind::Purchase);
    non_market_locked.lock_scope = LockScope::NonMarket;
    world
        .inventory
        .stacks
        .insert(non_market_locked.id.clone(), non_market_locked);
    let mut collateral_stack = make_stack("stk_offer_collateral", actor, &stack_skus[3], 5);
    collateral_stack.collateral_id = Some("loan_2".to_string());
    world
        .inventory
        .stacks
        .insert(collateral_stack.id.clone(), collateral_stack);
    world.inventory.stacks.insert(
        "stk_offer_zero".to_string(),
        make_stack("stk_offer_zero", actor, &stack_skus[1], 0),
    );
    world.inventory.stacks.insert(
        "stk_offer_unknown".to_string(),
        make_stack("stk_offer_unknown", actor, "unknown_sku", 9),
    );

    world.inventory.owner_index = None;
    world.inventory.ensure_owner_index();
    let indexed = partner_stack_offer_values(&world, &partner);
    assert_eq!(indexed, expected_stack_values(&world, &partner));
    let expected_skus = vec![stack_skus[0].clone(), stack_skus[1].clone()];
    let mut indexed_skus: Vec<String> = indexed.into_iter().map(|(sku, _)| sku).collect();
    indexed_skus.sort();
    assert_eq!(indexed_skus, expected_skus);

    world.inventory.clear_owner_index_for_test();
    assert_eq!(
        partner_stack_offer_values(&world, &partner),
        expected_stack_values(&world, &partner)
    );
}

#[test]
fn partner_stack_offer_values_match_item_cap_truncation() {
    let mut world = test_world();
    let actor = "actor_offer_cap";
    let partner = test_partner(actor, PartnerModel::TradeDesk);
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("tradable unique SKU");
    let stack_skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .take(3)
        .collect();
    assert_eq!(stack_skus.len(), 3, "needs representative stack SKUs");

    for index in 0..PARTNER_INVENTORY_MAX_ITEMS - 1 {
        let id = format!("inst_cap_{index:04}");
        world
            .inventory
            .instances
            .insert(id.clone(), make_instance(&id, actor, &unique_sku));
    }
    for (index, sku) in stack_skus.iter().enumerate() {
        let id = format!("stk_cap_{index}");
        world
            .inventory
            .stacks
            .insert(id.clone(), make_stack(&id, actor, sku, 1));
    }
    world.inventory.owner_index = None;
    world.inventory.ensure_owner_index();

    let values = partner_stack_offer_values(&world, &partner);
    assert_eq!(values, expected_stack_values(&world, &partner));
    assert_eq!(values.len(), 1);
    assert_eq!(values[0].0, stack_skus[0]);
    world.inventory.clear_owner_index_for_test();
    assert_eq!(
        partner_stack_offer_values(&world, &partner),
        expected_stack_values(&world, &partner)
    );

    let extra_id = format!("inst_cap_{:04}", PARTNER_INVENTORY_MAX_ITEMS - 1);
    world.inventory.instances.insert(
        extra_id.clone(),
        make_instance(&extra_id, actor, &unique_sku),
    );
    world.inventory.owner_index = None;
    world.inventory.ensure_owner_index();
    assert!(partner_stack_offer_values(&world, &partner).is_empty());
    assert!(expected_stack_values(&world, &partner).is_empty());
}

fn expected_offer_partners(world: &World, viewer: Option<&str>) -> Vec<(String, PartnerModel)> {
    list_partners(world, viewer)
        .into_iter()
        .filter(|info| {
            !info.partner.is_profile()
                && info.partner.unlocked
                && info.partner.id != TRADE_DESK_PARTNER_ID
                && info.inventory_positions > 0
        })
        .map(|info| (info.partner.id, info.partner.model))
        .collect()
}

fn actual_offer_partners(world: &World, viewer: Option<&str>) -> Vec<(String, PartnerModel)> {
    list_partners_for_offers(world, viewer)
        .into_iter()
        .map(|partner| (partner.id, partner.model))
        .collect()
}

fn unlock_test_contact(world: &mut World, profile_id: &str, contact: ContactId) {
    let state = world
        .profile_mut(profile_id)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = state.level.max(1);
}

fn clear_owned_inventory(world: &mut World, actor_id: &str) {
    world
        .inventory
        .instances
        .retain(|_, instance| instance.owner_id != actor_id);
    world
        .inventory
        .stacks
        .retain(|_, stack| stack.owner_id != actor_id);
}

fn add_invalid_only_inventory(world: &mut World, actor_id: &str, skus: &[String]) {
    let untradable_sku = skus[0].as_str();
    let tradable_sku = skus[1].as_str();
    let now = world.world_time_ms;
    let escrow_id = format!("inst_invalid_escrow_{actor_id}");
    let mut escrowed = make_instance(&escrow_id, actor_id, tradable_sku);
    escrowed.escrow_order_id = Some("ord_invalid".to_string());
    world
        .inventory
        .instances
        .insert(escrowed.id.clone(), escrowed);
    let lock_id = format!("inst_invalid_lock_{actor_id}");
    let mut locked = make_instance(&lock_id, actor_id, tradable_sku);
    locked.unlock_at_ms = Some(now + 60_000);
    locked.lock_kind = Some(LockKind::Purchase);
    locked.lock_scope = LockScope::NonMarket;
    world.inventory.instances.insert(locked.id.clone(), locked);
    let sku_instance_id = format!("inst_invalid_sku_{actor_id}");
    world.inventory.instances.insert(
        sku_instance_id.clone(),
        make_instance(&sku_instance_id, actor_id, untradable_sku),
    );
    let lock_stack_id = format!("stk_invalid_lock_{actor_id}");
    let mut locked_stack = make_stack(&lock_stack_id, actor_id, tradable_sku, 4);
    locked_stack.unlock_at_ms = Some(now + 60_000);
    locked_stack.lock_kind = Some(LockKind::Purchase);
    locked_stack.lock_scope = LockScope::NonMarket;
    world
        .inventory
        .stacks
        .insert(locked_stack.id.clone(), locked_stack);
    let collateral_stack_id = format!("stk_invalid_collateral_{actor_id}");
    let mut collateral_stack = make_stack(&collateral_stack_id, actor_id, tradable_sku, 5);
    collateral_stack.collateral_id = Some("loan_invalid".to_string());
    world
        .inventory
        .stacks
        .insert(collateral_stack.id.clone(), collateral_stack);
    let sku_stack_id = format!("stk_invalid_sku_{actor_id}");
    world.inventory.stacks.insert(
        sku_stack_id.clone(),
        make_stack(&sku_stack_id, actor_id, untradable_sku, 6),
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn list_partners_for_offers_matches_filtered_partner_listing_with_page_limit() {
    let (catalog, mut content) = crate::test_support::load_curated_catalog_and_content();
    content.config.simulation.population.enabled = true;
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    let viewer = world
        .create_profile("Offer Viewer", Difficulty::Standard, None, T0)
        .expect("viewer")
        .id;
    let valid_profile = world
        .create_profile("Offer Profile Valid", Difficulty::Standard, None, T0)
        .expect("valid profile")
        .id;
    let invalid_profile = world
        .create_profile("Offer Profile Invalid", Difficulty::Standard, None, T0)
        .expect("invalid profile")
        .id;
    let empty_profile = world
        .create_profile("Offer Profile Empty", Difficulty::Standard, None, T0)
        .expect("empty profile")
        .id;
    let tradable_stack_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("tradable stack SKU");
    let tradable_unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("tradable unique SKU");
    let untradable_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, _)| !world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("untradable SKU");
    let invalid_skus = vec![untradable_sku.clone(), tradable_unique_sku.clone()];

    let contact_valid = ContactId::ALL[0];
    let contact_invalid = ContactId::ALL[1];
    unlock_test_contact(&mut world, &viewer, contact_valid);
    unlock_test_contact(&mut world, &viewer, contact_invalid);
    let contact_valid_actor = contact_actor(contact_valid);
    let contact_invalid_actor = contact_actor(contact_invalid);
    clear_owned_inventory(&mut world, &contact_valid_actor);
    clear_owned_inventory(&mut world, &contact_invalid_actor);
    world.inventory.stacks.insert(
        "stk_contact_valid".to_string(),
        make_stack(
            "stk_contact_valid",
            &contact_valid_actor,
            &tradable_stack_sku,
            7,
        ),
    );
    add_invalid_only_inventory(&mut world, &contact_invalid_actor, &invalid_skus);

    let desk_actor = crate::venues::trade_desk_actor();
    world.inventory.stacks.insert(
        "stk_desk_offer".to_string(),
        make_stack("stk_desk_offer", desk_actor, &tradable_stack_sku, 3),
    );

    clear_owned_inventory(&mut world, &valid_profile);
    world.inventory.instances.insert(
        "inst_profile_valid".to_string(),
        make_instance("inst_profile_valid", &valid_profile, &tradable_unique_sku),
    );
    clear_owned_inventory(&mut world, &invalid_profile);
    add_invalid_only_inventory(&mut world, &invalid_profile, &invalid_skus);
    clear_owned_inventory(&mut world, &empty_profile);

    let all_candidates = partner_candidates(&world, Some(&viewer));
    let is_generated_bot = |id: &str| {
        id != TRADE_DESK_PARTNER_ID
            && !id.starts_with(crate::venues::CONTACT_PREFIX)
            && !id.starts_with(PROFILE_PREFIX)
            && !crate::venues::LEGACY_VENUE_BOT_ACTORS.contains(&id)
    };
    let generated_candidates: Vec<String> = all_candidates
        .iter()
        .map(|(id, _)| id.clone())
        .filter(|id| is_generated_bot(id))
        .collect();
    assert!(
        generated_candidates.len() >= 4,
        "needs generated bot candidates in the default page"
    );
    let generated_instance = generated_candidates[0].clone();
    clear_owned_inventory(&mut world, &generated_instance);
    world.inventory.instances.insert(
        "inst_generated_valid".to_string(),
        make_instance(
            "inst_generated_valid",
            &generated_instance,
            &tradable_unique_sku,
        ),
    );
    let generated_stack = generated_candidates[1].clone();
    clear_owned_inventory(&mut world, &generated_stack);
    world.inventory.stacks.insert(
        "stk_generated_valid".to_string(),
        make_stack(
            "stk_generated_valid",
            &generated_stack,
            &tradable_stack_sku,
            2,
        ),
    );
    let generated_invalid = generated_candidates[2].clone();
    clear_owned_inventory(&mut world, &generated_invalid);
    add_invalid_only_inventory(&mut world, &generated_invalid, &invalid_skus);
    let generated_empty = generated_candidates[3].clone();
    clear_owned_inventory(&mut world, &generated_empty);

    let beyond_page = all_candidates
        .iter()
        .skip(PARTNER_PAGE_DEFAULT_LIMIT)
        .map(|(id, _)| id.clone())
        .find(|id| is_generated_bot(id))
        .expect("generated candidate beyond default page");
    clear_owned_inventory(&mut world, &beyond_page);
    world.inventory.stacks.insert(
        "stk_beyond_page".to_string(),
        make_stack("stk_beyond_page", &beyond_page, &tradable_stack_sku, 8),
    );

    world.inventory.owner_index = None;
    world.inventory.ensure_owner_index();
    let mut expected = expected_offer_partners(&world, Some(&viewer));
    let actual = actual_offer_partners(&world, Some(&viewer));
    assert_eq!(actual, expected);
    assert_eq!(
        actual_offer_partners(&world, None),
        expected_offer_partners(&world, None)
    );
    let raw_partners = list_partners(&world, Some(&viewer));
    assert!(
        raw_partners
            .iter()
            .any(|info| info.partner.id == TRADE_DESK_PARTNER_ID && info.inventory_positions > 0),
        "trade desk must remain filtered by the offers selection"
    );
    effective_offers_subset_checks(
        &actual,
        &contact_valid_actor,
        &contact_invalid_actor,
        &generated_instance,
        &generated_stack,
        &generated_invalid,
        &generated_empty,
        &beyond_page,
    );

    world.inventory.clear_owner_index_for_test();
    expected = expected_offer_partners(&world, Some(&viewer));
    assert_eq!(actual_offer_partners(&world, Some(&viewer)), expected);
}

#[allow(clippy::too_many_arguments)]
fn effective_offers_subset_checks(
    actual: &[(String, PartnerModel)],
    contact_valid: &str,
    contact_invalid: &str,
    generated_instance: &str,
    generated_stack: &str,
    generated_invalid: &str,
    generated_empty: &str,
    beyond_page: &str,
) {
    let ids: Vec<&str> = actual.iter().map(|(id, _)| id.as_str()).collect();
    assert!(ids.contains(&contact_valid));
    assert!(!ids.contains(&contact_invalid));
    assert!(ids.contains(&generated_instance));
    assert!(ids.contains(&generated_stack));
    assert!(!ids.contains(&generated_invalid));
    assert!(!ids.contains(&generated_empty));
    assert!(!ids.contains(&beyond_page));
    assert!(!ids.contains(&TRADE_DESK_PARTNER_ID));
}
