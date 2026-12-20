//! Task 10 Office/HQ tests: catalog hydration, unlock validation, layout
//! persistence across snapshots, display-slot clearing when items leave,
//! zero economic/MIB/league side effects, bounded deterministic guestbook and
//! public privacy.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::office::{OfficeDisplayItem, OfficeLayoutRequest};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn load_world() -> World {
    let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    world.bots.initialized = true;
    world.bots.bots.clear();
    world
}

fn default_request(world: &World, profile: &str) -> OfficeLayoutRequest {
    let view = world.office_view(profile).expect("view");
    OfficeLayoutRequest {
        theme: view.theme,
        furniture: view.furniture,
        wall: view.wall,
        floor: view.floor,
        trophies: view.trophies,
        display: view.display,
    }
}

#[test]
fn default_office_unlock_validation_and_snapshot_persistence() {
    let mut world = load_world();
    let profile = world
        .create_profile("Curator", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let view = world.office_view(&profile).expect("office");
    assert_eq!(view.theme, "theme_default");
    assert!(!view.catalog.themes.is_empty());
    assert!(!view.catalog.furniture.is_empty());
    assert!(!view.catalog.decor.is_empty());
    assert!(
        view.catalog
            .themes
            .iter()
            .find(|theme| theme.id == "theme_architect")
            .is_some_and(|theme| !theme.unlocked)
    );
    let mut request = default_request(&world, &profile);
    // Locked theme rejected.
    request.theme = "theme_architect".to_string();
    let err = world
        .update_office_layout(&profile, &request, T0)
        .expect_err("locked theme");
    assert!(matches!(err, WorldError::OfficeItemLocked { .. }));
    // Declaring the path unlocks it (cosmetic only).
    world
        .ensure_progression_mut(&profile)
        .expect("progression")
        .active_path = Some("architect".to_string());
    let updated = world
        .update_office_layout(&profile, &request, T0 + 1)
        .expect("unlock path");
    assert_eq!(updated.theme, "theme_architect");
    // Unknown / wrong-slot furniture rejected.
    let mut bad = request.clone();
    bad.furniture
        .insert("desk".to_string(), "chair_leather".to_string());
    let err = world
        .update_office_layout(&profile, &bad, T0 + 2)
        .expect_err("wrong slot");
    assert!(matches!(err, WorldError::InvalidOfficeLayout(_)));
    // Locked contact-trust furniture rejected until trust is unlocked.
    let mut locked_window = default_request(&world, &profile);
    locked_window
        .furniture
        .insert("window".to_string(), "window_blinds".to_string());
    let err = world
        .update_office_layout(&profile, &locked_window, T0 + 3)
        .expect_err("contact locked");
    assert!(matches!(err, WorldError::OfficeItemLocked { .. }));
    let state = world
        .profile_mut(&profile)
        .expect("profile")
        .contacts
        .get_mut(&ContactId::CipherNowak)
        .expect("cipher");
    state.unlocked = true;
    state.level = 3;
    world
        .update_office_layout(&profile, &locked_window, T0 + 4)
        .expect("contact trust unlock");
    // Achievement/title unlock (theme_champion) and campaign unlock.
    let mut champion = default_request(&world, &profile);
    champion.theme = "theme_champion".to_string();
    let err = world
        .update_office_layout(&profile, &champion, T0 + 5)
        .expect_err("achievement locked");
    assert!(matches!(err, WorldError::OfficeItemLocked { .. }));
    if let Some(profile_mut) = world.profile_mut(&profile) {
        profile_mut.titles.push("title_vault_champion".to_string());
        profile_mut
            .achievements
            .insert("title_vault_champion".to_string());
    }
    world
        .update_office_layout(&profile, &champion, T0 + 6)
        .expect("achievement unlock");
    // Persistence across snapshot roundtrip.
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let restored = World::from_snapshot_value(snapshot).expect("restore");
    let restored_view = restored.office_view(&profile).expect("restored view");
    assert_eq!(restored_view.theme, "theme_champion");
}

#[test]
fn display_slots_validate_ownership_clear_automatically_and_do_not_lock() {
    let mut world = load_world();
    let profile = world
        .create_profile("Exhibitor", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let other = world
        .create_profile("Other", Difficulty::Standard, None, T0)
        .expect("other")
        .id;
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let instance = world
        .mint_instance(
            &profile, &sku, 100_000, None, None, 5_000, "test", None, None,
        )
        .expect("instance");
    let stack_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("stack sku");
    let stack = world
        .mint_stack(&profile, &stack_sku, 3, 300, "test", None, None)
        .expect("stack");
    let other_instance = world
        .mint_instance(&other, &sku, 100_000, None, None, 5_000, "test", None, None)
        .expect("other instance");
    let mut request = default_request(&world, &profile);
    request.display[0] = Some(OfficeDisplayItem {
        kind: "instance".to_string(),
        id: instance.clone(),
        sku: String::new(),
    });
    request.display[1] = Some(OfficeDisplayItem {
        kind: "stack".to_string(),
        id: stack.clone(),
        sku: String::new(),
    });
    let layout = world
        .update_office_layout(&profile, &request, T0)
        .expect("display");
    assert!(layout.display[0].is_some());
    let view = world.office_view(&profile).expect("view");
    assert_eq!(view.display_items.len(), 2);
    assert!(view.display_items.iter().any(|item| !item.name.is_empty()));
    // Not owned rejected.
    let mut bad = request.clone();
    bad.display[2] = Some(OfficeDisplayItem {
        kind: "instance".to_string(),
        id: other_instance.clone(),
        sku: String::new(),
    });
    let err = world
        .update_office_layout(&profile, &bad, T0 + 1)
        .expect_err("not owned");
    assert!(matches!(err, WorldError::OfficeItemNotOwned { .. }));
    // Duplicate display rejected.
    let mut duplicate = request.clone();
    duplicate.display[2] = duplicate.display[0].clone();
    let err = world
        .update_office_layout(&profile, &duplicate, T0 + 2)
        .expect_err("duplicate");
    assert!(matches!(err, WorldError::InvalidOfficeLayout(_)));
    // Displaying does not lock the item: it can still be listed on Market.
    let order = world
        .place_order(
            &profile,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(100_000),
                qty: 1,
                instance_ids: Some(vec![instance.clone()]),
                ..Default::default()
            },
            T0 + 3,
        )
        .expect("listed despite display");
    let _ = order;
    world
        .cancel_order(&profile, &order.order.id, T0 + 4)
        .expect("cancel");
    // Item leaves inventory (sold/transferred): view hides it immediately and
    // the tick hook clears the persisted slot.
    if let Some(item) = world.inventory.instances.get_mut(&instance) {
        item.owner_id = other.clone();
    }
    if let Some(item) = world.inventory.stacks.get_mut(&stack) {
        item.qty = 0;
    }
    let filtered = world.office_view(&profile).expect("filtered view");
    assert!(filtered.display_items.is_empty());
    world.on_office_tick(T0 + 5);
    let view = world.office_view(&profile).expect("cleared view");
    assert!(view.display.iter().all(Option::is_none));
}

#[test]
fn office_actions_have_zero_economic_mib_or_league_side_effects() {
    let mut world = load_world();
    let profile = world
        .create_profile("Cosmetic", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.join_league(&profile, T0).expect("league");
    let other = world
        .create_profile("Visitor", Difficulty::Standard, None, T0)
        .expect("other")
        .id;
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    let instance = world
        .mint_instance(
            &profile, &sku, 100_000, None, None, 5_000, "test", None, None,
        )
        .expect("instance");
    let _ = world.refresh_profile_inventory_fvm(&profile);
    let before = {
        let profile = world.profile(&profile).expect("profile").clone();
        (
            world.tape.entries.clone(),
            world.ledger.clone(),
            world.mib.total_emitted,
            world.mib.pending.len(),
            profile.inventory_fvm_cents,
            profile.net_worth_cents(),
            profile.external_inflow_cents,
            world.leagues.league.memberships[&profile.id]
                .current
                .clone(),
        )
    };
    let mut request = default_request(&world, &profile);
    request.display[0] = Some(OfficeDisplayItem {
        kind: "instance".to_string(),
        id: instance.clone(),
        sku: String::new(),
    });
    world
        .update_office_layout(&profile, &request, T0 + 1)
        .expect("layout");
    let notes = world
        .refresh_office_guestbook(&profile, T0 + 2)
        .expect("guestbook");
    assert!(!notes.is_empty());
    world.visit_office(&other, &profile, T0 + 3).expect("visit");
    world.on_office_tick(T0 + 4);
    let after_profile = world.profile(&profile).expect("profile").clone();
    assert_eq!(world.tape.entries, before.0);
    assert_eq!(world.ledger, before.1);
    assert_eq!(world.mib.total_emitted, before.2);
    assert_eq!(world.mib.pending.len(), before.3);
    assert_eq!(after_profile.inventory_fvm_cents, before.4);
    assert_eq!(after_profile.net_worth_cents(), before.5);
    assert_eq!(after_profile.external_inflow_cents, before.6);
    assert_eq!(world.leagues.league.memberships[&profile].current, before.7);
    // Guestbook bounded and deterministic for same state/serial.
    let mut w2 = load_world();
    let p2 = w2
        .create_profile("Cosmetic", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    w2.join_league(&p2, T0).expect("league");
    let sku2 = w2
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    let i2 = w2
        .mint_instance(&p2, &sku2, 100_000, None, None, 5_000, "test", None, None)
        .expect("instance");
    let mut req2 = default_request(&w2, &p2);
    req2.display[0] = Some(OfficeDisplayItem {
        kind: "instance".to_string(),
        id: i2,
        sku: String::new(),
    });
    w2.update_office_layout(&p2, &req2, T0 + 1).expect("layout");
    let notes2 = w2.refresh_office_guestbook(&p2, T0 + 2).expect("notes");
    assert_eq!(
        notes.iter().map(|n| n.text.clone()).collect::<Vec<_>>(),
        notes2.iter().map(|n| n.text.clone()).collect::<Vec<_>>()
    );
    for _ in 0..10 {
        world
            .refresh_office_guestbook(&profile, T0 + 10)
            .expect("refresh");
    }
    let view = world.office_view(&profile).expect("view");
    assert!(view.guestbook.len() <= engine::office::MAX_OFFICE_NOTES);
    assert!(view.visits >= 1);
}

#[test]
fn public_office_view_exposes_only_cosmetic_contents() {
    let mut world = load_world();
    let profile = world
        .create_profile("Public Office", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    let instance = world
        .mint_instance(
            &profile, &sku, 100_000, None, None, 5_000, "test", None, None,
        )
        .expect("instance");
    let mut request = default_request(&world, &profile);
    request.display[0] = Some(OfficeDisplayItem {
        kind: "instance".to_string(),
        id: instance.clone(),
        sku: String::new(),
    });
    world
        .update_office_layout(&profile, &request, T0)
        .expect("layout");
    world
        .refresh_office_guestbook(&profile, T0 + 1)
        .expect("notes");
    let public = world.office_public_view(&profile).expect("public");
    assert_eq!(public.profile_id, profile);
    assert_eq!(public.display_items.len(), 1);
    let json = serde_json::to_string(&public).expect("json");
    for forbidden in ["balances", "market_cents", "vault_cents", "quiet", "ledger"] {
        assert!(
            !json.contains(forbidden),
            "public office leaked `{forbidden}`"
        );
    }
    let missing = world.office_public_view("p_missing");
    assert!(matches!(missing, Err(WorldError::ProfileNotFound)));
}
