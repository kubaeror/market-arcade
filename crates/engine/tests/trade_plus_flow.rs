//! Trade+ engine tests: suggestions, budget selection, favorites, lock
//! expiry notifications, bot inventories, lock filters and boom hub data.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::Difficulty;
use engine::WorldError;
use engine::exchange::{
    ExchangeOfferRequest, PartnerDecision, PartnerItemSide, TradeQuery, TradeSelectBudgetRequest,
    TradeSort, TradeSuggestRequest, partner_line_value_cents, query_trade_inventory,
    resolve_partner, select_trade_within_budget, suggest_trade_offers,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn fund(world: &mut World, profile: &str, cents: i64) {
    let profile = world.profile_mut(profile).expect("profile");
    profile.balances.vault_cents = cents;
}

#[test]
fn suggest_trade_offers_matches_server_preview_math_and_validates() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 500_000);
    world
        .mint_stack(&alice, "sticker-34_stack", 5, 500, "test", None, None)
        .expect("mint");
    let request = TradeSuggestRequest {
        partner: Some("trade_desk".to_string()),
        give_stacks: vec![engine::exchange::StackLine {
            sku: "sticker-34_stack".to_string(),
            qty: 2,
        }],
        limit: Some(5),
        ..TradeSuggestRequest::default()
    };
    let response = suggest_trade_offers(&world, Some(&alice), &request).expect("suggest");
    assert!(response.give_value_cents > 0);
    assert!(!response.suggestions.is_empty());
    assert!(response.suggestions.len() <= 5);
    assert!(
        response
            .suggestions
            .windows(2)
            .all(|pair| pair[0].fit_bps >= pair[1].fit_bps)
    );
    for suggestion in &response.suggestions {
        assert!(suggestion.partner_value_cents > 0);
        assert_eq!(suggestion.decision, PartnerDecision::Accept);
        let preview = world
            .preview_exchange_offer(
                &alice,
                &ExchangeOfferRequest {
                    partner_id: "trade_desk".to_string(),
                    give_stacks: request.give_stacks.clone(),
                    receive_instances: suggestion.receive_instances.clone(),
                    receive_stacks: suggestion.receive_stacks.clone(),
                    profile_topup_cents: suggestion.profile_topup_cents,
                    ..ExchangeOfferRequest::default()
                },
            )
            .expect("preview");
        assert_eq!(preview.decision, PartnerDecision::Accept);
        assert_eq!(
            preview.partner_gives_value_cents,
            suggestion.partner_value_cents
        );
        assert_eq!(preview.commission_cents, suggestion.commission_cents);
        assert_eq!(
            preview.profile_required_vault_cents,
            suggestion.profile_required_vault_cents
        );
        assert_eq!(
            preview.profile_vault_balance_cents - preview.profile_required_vault_cents,
            suggestion.vault_balance_after_cents
        );
    }
    let upgrades = &response.upgrade_targets;
    assert!(!upgrades.is_empty());
    assert!(
        upgrades
            .iter()
            .all(|s| s.kind == "upgrade" && s.partner_value_cents > response.give_value_cents)
    );

    // include_topup=false only returns zero-topup offers.
    let no_topup = suggest_trade_offers(
        &world,
        Some(&alice),
        &TradeSuggestRequest {
            include_topup: Some(false),
            ..request.clone()
        },
    )
    .expect("no topup");
    assert!(
        no_topup
            .suggestions
            .iter()
            .all(|s| s.profile_topup_cents == 0)
    );

    // Structured errors.
    let empty = suggest_trade_offers(&world, Some(&alice), &TradeSuggestRequest::default());
    assert!(matches!(empty, Err(WorldError::InvalidOffer(_))));
    let negative = suggest_trade_offers(
        &world,
        Some(&alice),
        &TradeSuggestRequest {
            budget_cents: Some(-1),
            ..request.clone()
        },
    );
    assert!(matches!(negative, Err(WorldError::InvalidAmount(_))));
    let missing_partner = suggest_trade_offers(
        &world,
        Some(&alice),
        &TradeSuggestRequest {
            partner: Some("nope".to_string()),
            ..request
        },
    );
    assert!(matches!(
        missing_partner,
        Err(WorldError::PartnerNotFound(_))
    ));
}

#[test]
fn select_budget_is_deterministic_and_respects_limits_and_categories() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000);
    let request = TradeSelectBudgetRequest {
        partner: Some("trade_desk".to_string()),
        side: Some("receive".to_string()),
        budget_cents: Some(20_000),
        max_per_category: Some(2),
        categories: vec!["stickers".to_string()],
        qty: Some(1),
    };
    let first = select_trade_within_budget(&world, Some(&alice), &request).expect("select");
    let second = select_trade_within_budget(&world, Some(&alice), &request).expect("select again");
    assert_eq!(first, second);
    assert!(first.total_value_cents <= 20_000);
    assert!(!first.selected_instances.is_empty() || !first.selected_stacks.is_empty());
    assert!(first.per_category.values().all(|count| *count <= 2));
    assert!(
        first
            .selected_items
            .iter()
            .all(|item| item.category == "stickers" && !item.locked)
    );
    // Default budget uses the viewer's Vault balance.
    let default_budget = select_trade_within_budget(
        &world,
        Some(&alice),
        &TradeSelectBudgetRequest {
            budget_cents: None,
            categories: vec!["keys".to_string()],
            max_per_category: Some(1),
            ..TradeSelectBudgetRequest::default()
        },
    )
    .expect("default budget");
    assert_eq!(default_budget.budget_cents, 100_000);
    assert!(default_budget.total_value_cents <= 100_000);

    // Give-side selection draws from the profile's own inventory.
    world
        .mint_stack(&alice, "sticker-34_stack", 10, 300, "test", None, None)
        .expect("mint");
    let give = select_trade_within_budget(
        &world,
        Some(&alice),
        &TradeSelectBudgetRequest {
            side: Some("give".to_string()),
            budget_cents: Some(300),
            max_per_category: Some(5),
            qty: Some(3),
            ..TradeSelectBudgetRequest::default()
        },
    )
    .expect("give select");
    assert_eq!(give.side, "give");
    assert!(give.total_value_cents <= 300);
    assert!(give.selected_stacks.iter().all(|line| line.qty <= 3));
    assert!(!give.selected_stacks.is_empty());
}

#[test]
fn trade_favorites_persist_per_profile() {
    let (mut world, alice) = setup("Alice");
    let result = world
        .set_trade_favorite(&alice, "sticker-34_stack", Some(true))
        .expect("favorite");
    assert!(result.favorite);
    assert_eq!(result.items, vec!["sticker-34_stack".to_string()]);
    assert_eq!(
        world.profile_trade_favorites(&alice).expect("favorites"),
        vec!["sticker-34_stack".to_string()]
    );
    let toggled = world
        .set_trade_favorite(&alice, "sticker-34_stack", None)
        .expect("toggle");
    assert!(!toggled.favorite);
    assert!(toggled.items.is_empty());
    let unknown = world.set_trade_favorite(&alice, "does-not-exist", Some(true));
    assert!(matches!(unknown, Err(WorldError::InvalidSku(_))));
}

#[test]
fn lock_expiry_notifications_are_deterministic_and_idempotent() {
    let (mut world, alice) = setup("Alice");
    let unlock_at = T0 + 3_600_000;
    let own = world
        .mint_instance(
            &alice,
            "skin-24736fc09703_fn_normal",
            0,
            None,
            None,
            100,
            "test",
            Some(unlock_at),
            Some(domain::enums::LockKind::Purchase),
        )
        .expect("mint own");
    let desk = world
        .inventory
        .instances
        .values()
        .find(|instance| instance.owner_id == "vault_trade_desk" && instance.is_locked(T0))
        .expect("locked desk item");
    let desk_id = desk.id.clone();
    let desk_unlock = desk.unlock_at_ms.expect("desk unlock");
    assert_ne!(own, desk_id);

    // Before unlock: no notifications, second sweep still empty.
    assert_eq!(world.sweep_trade_lock_notifications(T0), 0);
    assert_eq!(world.sweep_trade_lock_notifications(T0), 0);
    assert!(
        world
            .profile(&alice)
            .expect("profile")
            .notifications
            .is_empty()
    );

    let now = unlock_at + 1;
    world.world_time_ms = now;
    let before = world.revision;
    let created = world.sweep_trade_lock_notifications(now);
    assert!(created >= 1);
    assert!(world.revision > before);
    let notifications = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .clone();
    let own_notifications: Vec<_> = notifications
        .iter()
        .filter(|n| n.kind == "trade_lock_expired" && n.message.starts_with("Your "))
        .collect();
    assert_eq!(own_notifications.len(), 1);
    assert!(
        own_notifications[0]
            .message
            .contains("skin-24736fc09703_fn_normal")
    );
    let count_at_now = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .iter()
        .filter(|n| n.kind == "trade_lock_expired")
        .count();
    // Idempotent on second sweep.
    assert_eq!(world.sweep_trade_lock_notifications(now), 0);
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .notifications
            .iter()
            .filter(|n| n.kind == "trade_lock_expired")
            .count(),
        count_at_now
    );

    if desk_unlock > now {
        let later = desk_unlock + 1;
        world.world_time_ms = later;
        assert!(world.sweep_trade_lock_notifications(later) >= 1);
        let count_later = world
            .profile(&alice)
            .expect("profile")
            .notifications
            .iter()
            .filter(|n| n.kind == "trade_lock_expired")
            .count();
        assert!(count_later > count_at_now);
        assert_eq!(world.sweep_trade_lock_notifications(later), 0);
    }
}

#[test]
fn bot_and_contact_partners_have_substantial_books_and_no_arbitrage() {
    let (mut world, alice) = setup("Alice");
    for partner_id in ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"] {
        let partner = resolve_partner(&world, partner_id, Some(&alice)).expect("partner");
        let inventory = engine::exchange::partner_inventory(&world, &partner);
        assert!(
            inventory.len() >= 30,
            "{partner_id} has only {} positions",
            inventory.len()
        );
        let has_locked = world.inventory.instances.values().any(|instance| {
            instance.owner_id == partner.actor_id && instance.is_locked(world.world_time_ms)
        });
        assert!(
            has_locked,
            "{partner_id} should expose locked showcase stock"
        );
        let categories: std::collections::BTreeSet<String> =
            inventory.iter().map(|item| item.category.clone()).collect();
        assert!(
            categories.len() >= 5,
            "{partner_id} categories {categories:?}"
        );
        let sticker_count = inventory
            .iter()
            .filter(|item| item.sticker_count > 0)
            .count();
        assert!(sticker_count > 0, "{partner_id} has no stickered items");
        // Universal receive cap below desk give multiplier prevents free arb.
        let sample = &inventory[0];
        let fvm = sample.fvm_cents.max(1);
        let receives = partner_line_value_cents(
            &world,
            partner.model,
            &sample.sku,
            sample.instance_id.as_deref(),
            1,
            PartnerItemSide::PartnerReceives,
        );
        let cap =
            engine::valuation::mul_div_sat(fvm, engine::exchange::PARTNER_RECEIVE_CAP_BPS, 10_000)
                .max(1);
        assert!(receives <= cap);
    }
    // Idempotent backfill never mints to profiles and does not duplicate.
    let before_positions: usize = ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"]
        .iter()
        .map(|id| {
            let partner = resolve_partner(&world, id, Some(&alice)).unwrap();
            engine::exchange::partner_inventory(&world, &partner).len()
        })
        .sum();
    let profile_instances_before = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == alice)
        .count();
    engine::exchange::ensure_partner_bot_assortment(&mut world).expect("idempotent");
    let after_positions: usize = ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"]
        .iter()
        .map(|id| {
            let partner = resolve_partner(&world, id, Some(&alice)).unwrap();
            engine::exchange::partner_inventory(&world, &partner).len()
        })
        .sum();
    assert_eq!(before_positions, after_positions);
    let profile_instances_after = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == alice)
        .count();
    assert_eq!(profile_instances_after, profile_instances_before);
}

#[test]
fn partner_bot_assortment_retry_restores_partial_seed_without_duplicates() {
    let (mut world, alice) = setup("Alice");
    let actor = resolve_partner(&world, "bot_collector", Some(&alice))
        .expect("bot partner")
        .actor_id;
    let seeded_stacks = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.source == "partner_bot_assortment")
        .count();
    let seeded_instances = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.source == "partner_bot_assortment")
        .count();
    assert_eq!(
        seeded_stacks, 176,
        "fresh world must contain all 176 planned partner-bot seeded stacks"
    );
    assert_eq!(
        seeded_instances, 176,
        "fresh world must contain all 176 planned partner-bot seeded instances"
    );
    // Partner-bot books keep all planned stacks. Any (owner, SKU) pair already
    // seeded as venue_initial stock must still receive its separate
    // partner_bot_assortment stack rather than being skipped by the dedupe
    // lookup (non-tradables such as collectibles are excluded from both books).
    for owner in ["bot_collector", "contact_mara_voss", "contact_viktor_orlov"] {
        assert!(
            world.inventory.stacks.values().any(|stack| {
                stack.owner_id == owner && stack.source == "partner_bot_assortment"
            }),
            "{owner} should retain partner_bot_assortment stacks"
        );
    }
    let venue_initial: std::collections::BTreeSet<(String, String)> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.source == "venue_initial")
        .map(|stack| (stack.owner_id.clone(), stack.sku.clone()))
        .collect();
    let overlaps = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.source == "partner_bot_assortment")
        .filter(|stack| venue_initial.contains(&(stack.owner_id.clone(), stack.sku.clone())))
        .count();
    assert!(
        overlaps > 0,
        "partner_bot_assortment should retain stacks overlapping venue_initial seeding"
    );
    let stack_before = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == actor && stack.source == "partner_bot_assortment")
        .cloned()
        .expect("seeded stack");
    let instance_before = world
        .inventory
        .instances
        .values()
        .find(|instance| {
            instance.owner_id == actor
                && instance.source == "partner_bot_assortment"
                && !instance.stickers.is_empty()
        })
        .cloned()
        .expect("seeded stickered instance");
    let expected_stickers: Vec<String> = instance_before
        .stickers
        .iter()
        .map(|sticker| sticker.sticker_sku.clone())
        .collect();
    world.inventory.stacks.remove(&stack_before.id);
    world.inventory.instances.remove(&instance_before.id);

    // Simulate a retry after a partial seed failure and a later world time:
    // missing entries are restored by content key and everything else stays.
    world.venue_accounts.partner_bots_assortment_seeded = false;
    world.world_time_ms = world.world_time_ms.saturating_add(86_400_000);
    engine::exchange::ensure_partner_bot_assortment(&mut world).expect("partial retry");
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.source == "partner_bot_assortment")
            .count(),
        seeded_stacks
    );
    assert_eq!(
        world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.source == "partner_bot_assortment")
            .count(),
        seeded_instances
    );
    let restored_stack = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == actor
                && stack.sku == stack_before.sku
                && stack.source == "partner_bot_assortment"
        })
        .expect("restored stack");
    assert_eq!(restored_stack.qty, stack_before.qty);
    assert_eq!(
        restored_stack.cost_basis_total_cents,
        stack_before.cost_basis_total_cents
    );
    let restored_instance = world
        .inventory
        .instances
        .values()
        .find(|instance| {
            instance.owner_id == actor
                && instance.sku == instance_before.sku
                && instance.float_micro == instance_before.float_micro
                && instance.wear == instance_before.wear
                && instance.edition == instance_before.edition
                && instance.pattern_seed == instance_before.pattern_seed
        })
        .expect("restored instance");
    let restored_stickers: Vec<String> = restored_instance
        .stickers
        .iter()
        .map(|sticker| sticker.sticker_sku.clone())
        .collect();
    assert_eq!(restored_stickers, expected_stickers);

    // A clean flag reset at yet another time must be a no-op too.
    world.venue_accounts.partner_bots_assortment_seeded = false;
    world.world_time_ms = world.world_time_ms.saturating_add(86_400_000);
    engine::exchange::ensure_partner_bot_assortment(&mut world).expect("flag-reset retry");
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.source == "partner_bot_assortment")
            .count(),
        seeded_stacks
    );
    assert_eq!(
        world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.source == "partner_bot_assortment")
            .count(),
        seeded_instances
    );
}

#[test]
fn ending_soon_favorites_and_locked_filters_work() {
    let (world, alice) = setup("Alice");
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let ending = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TradeQuery {
            ending_within_ms: Some(86_400_000),
            sort: TradeSort::EndingSoon,
            per_page: 60,
            ..TradeQuery::default()
        },
    );
    assert!(ending.total >= 1);
    let now = world.world_time_ms;
    assert!(ending.items.iter().all(|item| {
        item.locked
            && item
                .unlock_at_ms
                .is_some_and(|unlock| unlock > now && unlock <= now + 86_400_000)
    }));
    assert!(ending.items.windows(2).all(|pair| {
        pair[0].unlock_at_ms.unwrap_or(i64::MAX) <= pair[1].unlock_at_ms.unwrap_or(i64::MAX)
    }));
    let locked_only = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TradeQuery {
            lock_locked_only: true,
            per_page: 60,
            ..TradeQuery::default()
        },
    );
    assert!(locked_only.items.iter().all(|item| item.locked));

    let first = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TradeQuery {
            per_page: 60,
            ..TradeQuery::default()
        },
    );
    let fav_sku = first.items[0].sku.clone();
    let fav = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TradeQuery {
            favorite_skus: Some(vec![fav_sku.clone()]),
            per_page: 60,
            ..TradeQuery::default()
        },
    );
    assert!(fav.total >= 1);
    assert!(fav.items.iter().all(|item| item.sku == fav_sku));
    let none = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TradeQuery {
            favorite_skus: Some(Vec::new()),
            per_page: 60,
            ..TradeQuery::default()
        },
    );
    assert_eq!(none.total, 0);
}

#[test]
fn booms_overview_exposes_active_history_and_gainers() {
    let (mut world, _alice) = setup("Alice");
    let overview = world.booms_overview_at(world.world_time_ms, 8);
    assert!(!overview.active.is_empty());
    assert!(
        overview
            .active
            .iter()
            .any(|boom| boom.kind == "sticker_boom")
    );
    let boom = overview.active[0].clone();
    // Advance past boom end and process the tick to archive it into history.
    let end = boom.ends_at_ms + world.rules.tick_ms.max(1);
    world.world_time_ms = end;
    world.process_booms_tick(end);
    let after = world.booms_overview_at(end, 8);
    assert!(after.history.iter().any(|record| record.id == boom.id));
    assert!(after.gainers.len() <= 8);
    assert!(after.sticker_gainers.len() <= 8);
}

#[test]
fn lock_expiry_sweep_covers_stacks_and_tick_pipeline() {
    let (mut world, alice) = setup("Alice");
    let tick_ms = world.rules.tick_ms.max(1);
    let unlock_at = world.world_time_ms + tick_ms;
    let stack_id = world
        .mint_stack(
            &alice,
            "sticker-34_stack",
            3,
            300,
            "test",
            Some(unlock_at),
            Some(domain::enums::LockKind::Purchase),
        )
        .expect("mint locked stack");
    world.advance_ticks(1);
    let notifications = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .clone();
    let stack_notes: Vec<_> = notifications
        .iter()
        .filter(|n| n.kind == "trade_lock_expired" && n.message.contains(&stack_id))
        .collect();
    assert_eq!(
        stack_notes.len(),
        1,
        "tick sweep should notify stack unlock once"
    );
    assert!(stack_notes[0].message.contains("×3"));
    world.advance_ticks(1);
    let count = world
        .profile(&alice)
        .expect("profile")
        .notifications
        .iter()
        .filter(|n| n.kind == "trade_lock_expired" && n.message.contains(&stack_id))
        .count();
    assert_eq!(count, 1, "stack unlock notification must stay idempotent");
}

#[test]
fn legacy_hydration_marks_expired_locks_without_notification_burst() {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let (mut world, alice) = setup("Alice");
    let now = world.world_time_ms + 7 * 86_400_000;
    world.world_time_ms = now;
    let expired_stack = world
        .mint_stack(
            &alice,
            "sticker-34_stack",
            2,
            200,
            "test",
            Some(now - 1_000),
            Some(domain::enums::LockKind::Purchase),
        )
        .expect("expired stack");
    let expired_instance = world
        .mint_instance(
            &alice,
            "skin-24736fc09703_fn_normal",
            0,
            None,
            None,
            100,
            "test",
            Some(now - 1_000),
            Some(domain::enums::LockKind::Purchase),
        )
        .expect("expired instance");
    world.trade_lock_notified.clear();
    world
        .hydrate_legacy_market(&catalog, &content.config)
        .expect("hydrate legacy world");
    assert_eq!(world.sweep_trade_lock_notifications(now), 0);
    assert!(
        world
            .profile(&alice)
            .expect("profile")
            .notifications
            .iter()
            .all(|n| n.kind != "trade_lock_expired"),
        "old expired locks must not burst notifications on hydration"
    );
    assert!(
        world
            .trade_lock_notified
            .iter()
            .any(|key| key.starts_with(&format!("{expired_instance}:")))
    );
    assert!(
        world
            .trade_lock_notified
            .contains(&format!("stack:{expired_stack}:{}:both", now - 1_000))
    );
}

#[test]
fn select_budget_skips_escrowed_partner_instances() {
    let (mut world, alice) = setup("Alice");
    let request = TradeSelectBudgetRequest {
        partner: Some("bot_collector".to_string()),
        budget_cents: Some(100_000_000),
        max_per_category: Some(50),
        ..TradeSelectBudgetRequest::default()
    };
    let before = select_trade_within_budget(&world, Some(&alice), &request).expect("budget before");
    let escrowed_id = before
        .selected_instances
        .first()
        .cloned()
        .expect("bot book should expose instance positions");
    world
        .inventory
        .instances
        .get_mut(&escrowed_id)
        .expect("escrowed instance")
        .escrow_order_id = Some("ord_test".to_string());
    let after = select_trade_within_budget(&world, Some(&alice), &request).expect("budget after");
    assert!(
        !after.selected_instances.contains(&escrowed_id),
        "escrowed partner item must not be selected"
    );
    assert!(
        after
            .selected_items
            .iter()
            .all(|item| item.instance_id.as_deref() != Some(escrowed_id.as_str()))
    );
}
