//! Trade inventory query, Trade Desk pricing/seed and legacy backfill tests.

mod common;

use domain::enums::Difficulty;
use engine::exchange::TradeQuery as TQ;
use engine::exchange::{
    TradeSort, ensure_trade_desk_assortment, partner_inventory, query_trade_inventory,
    resolve_partner, trade_inventory_all,
};

const T0: i64 = 1_700_006_400_000;

fn setup() -> (engine::world::World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile("Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn query() -> TQ {
    TQ {
        page: 1,
        per_page: 60,
        ..TQ::default()
    }
}

#[test]
fn fresh_trade_desk_has_rich_below_steam_book_and_previews() {
    let (world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let page = query_trade_inventory(&world, &partner, Some(&alice), &query());
    assert!(
        page.total >= 60 && page.total <= 120,
        "total {}",
        page.total
    );
    let facets = &page.facets;
    assert!(
        facets.categories.len() >= 8,
        "categories {:?}",
        facets.categories
    );
    assert!(facets.below_steam_count > 0);
    assert!(facets.wears.len() >= 3);
    assert!(facets.editions.len() >= 2);
    // At least one stickered unique instance with previews.
    let stickered = trade_inventory_all(&world, &partner, Some(&alice))
        .into_iter()
        .find(|item| item.sticker_count > 0)
        .expect("stickered trade item");
    assert!(!stickered.stickers.is_empty());
    assert!(!stickered.stickers[0].image.is_empty());
    assert!(!stickered.name.is_empty());
    assert_eq!(stickered.stickers.len(), stickered.sticker_count);
    // Below-Steam pricing: partner gives 9,700 bps of FVM vs reference.
    let below = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            only_below_steam: true,
            sort: TradeSort::BelowSteam,
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(below.total > 0);
    for pair in below.items.windows(2) {
        assert!(pair[0].discount_vs_reference_bps >= pair[1].discount_vs_reference_bps);
    }
    assert!(below.items[0].below_steam);
    assert!(below.items[0].partner_value_cents < below.items[0].reference_price_cents);
    // Locked showcase positions exist for lock=any and are excluded instant.
    let locked = world
        .inventory
        .instances
        .values()
        .filter(|instance| {
            instance.owner_id == partner.actor_id && instance.is_locked(world.world_time_ms)
        })
        .count();
    assert!(locked >= 1);
    let instant = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            lock_instant_only: true,
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(instant.items.iter().all(|item| !item.locked));
    assert_eq!(instant.total + locked, page.total);
}

#[test]
fn trade_filters_sorts_and_facets_are_deterministic() {
    let (world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let by_category = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            categories: vec!["knives".into(), "gloves".into()],
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(by_category.total > 0);
    assert!(
        by_category
            .items
            .iter()
            .all(|item| item.category == "knives" || item.category == "gloves")
    );
    let filtered = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            wears: vec!["fn".into()],
            editions: vec!["normal".into()],
            has_stickers: true,
            min_stickers: Some(1),
            min_price_cents: Some(1),
            max_price_cents: Some(1_000_000_000),
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(
        filtered
            .items
            .iter()
            .all(|item| item.wear.as_deref() == Some("fn")
                && item.edition.as_deref() == Some("normal")
                && item.sticker_count >= 1)
    );
    // All sorts deterministic and ordered.
    let price_asc = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            sort: TradeSort::PriceAsc,
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(
        price_asc
            .items
            .windows(2)
            .all(|w| w[0].partner_value_cents <= w[1].partner_value_cents)
    );
    let price_desc = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            sort: TradeSort::PriceDesc,
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(
        price_desc
            .items
            .windows(2)
            .all(|w| w[0].partner_value_cents >= w[1].partner_value_cents)
    );
    let ratio = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            sort: TradeSort::PriceToSteamAsc,
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(ratio.items.windows(2).all(|w| {
        i128::from(w[0].partner_value_cents) * i128::from(w[1].reference_price_cents)
            <= i128::from(w[1].partner_value_cents) * i128::from(w[0].reference_price_cents)
    }));
    let stickers = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            sort: TradeSort::StickersDesc,
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(
        stickers
            .items
            .windows(2)
            .all(|w| w[0].sticker_count >= w[1].sticker_count)
    );
    let floats = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            sort: TradeSort::FloatAsc,
            per_page: 60,
            ..TQ::default()
        },
    );
    let float_values: Vec<i64> = floats
        .items
        .iter()
        .filter_map(|item| item.float_micro)
        .collect();
    assert!(float_values.windows(2).all(|w| w[0] <= w[1]));
    // Search + pagination.
    let paginated = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            page: 2,
            per_page: 10,
            ..TQ::default()
        },
    );
    assert_eq!(paginated.page, 2);
    assert_eq!(paginated.per_page, 10);
    assert_eq!(paginated.items.len(), 10);
    assert!(paginated.total_pages >= 6);
    let search = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            search: Some("sticker".into()),
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(search.total > 0);
    assert!(search.items.iter().all(|item| {
        format!("{} {} {}", item.name, item.base_name, item.sku)
            .to_lowercase()
            .contains("sticker")
    }));
}

#[test]
fn trade_desk_seed_backfill_is_idempotent_and_never_mints_to_profiles() {
    let (mut world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let before = query_trade_inventory(&world, &partner, Some(&alice), &query()).total;
    let profile_instances = world.owned_instances(&alice).len();
    let profile_stacks = world.owned_stacks(&alice).len();
    ensure_trade_desk_assortment(&mut world).expect("idempotent");
    let after_repeat = query_trade_inventory(&world, &partner, Some(&alice), &query()).total;
    assert_eq!(before, after_repeat);
    // Simulate a legacy world with only starter stacks: clear desk stock and
    // backfill again; counts return to the rich assortment, profiles untouched.
    let actor = partner.actor_id.clone();
    world
        .inventory
        .instances
        .retain(|_, instance| instance.owner_id != actor);
    world
        .inventory
        .stacks
        .retain(|_, stack| stack.owner_id != actor);
    world.venue_accounts.trade_desk_assortment_seeded = false;
    ensure_trade_desk_assortment(&mut world).expect("backfill");
    let backfilled = query_trade_inventory(&world, &partner, Some(&alice), &query()).total;
    assert_eq!(backfilled, before);
    assert_eq!(world.owned_instances(&alice).len(), profile_instances);
    assert_eq!(world.owned_stacks(&alice).len(), profile_stacks);
    let repeat2 = query_trade_inventory(&world, &partner, Some(&alice), &query()).total;
    assert_eq!(repeat2, backfilled);
}

#[test]
fn partner_inventory_rows_carry_enriched_metadata_and_reference_discount() {
    let (world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let rows = partner_inventory(&world, &partner);
    assert!(rows.len() >= 60);
    let stickered = rows
        .iter()
        .find(|row| row.sticker_count > 0)
        .expect("stickered row");
    assert!(!stickered.name.is_empty());
    assert!(!stickered.image.is_empty());
    assert_eq!(stickered.stickers.len(), stickered.sticker_count);
    assert!(stickered.reference_price_cents > 0);
    let below = rows
        .iter()
        .find(|row| row.kind == "stack" && row.discount_vs_reference_bps > 0)
        .expect("below steam stack");
    assert!(below.partner_value_cents > 0);
    assert!(below.fvm_cents > 0);
    assert_eq!(below.unlock_at_ms, None);
}

#[test]
fn trade_sort_parse_accepts_all_documented_keys() {
    for key in [
        "default",
        "below_steam",
        "price_to_steam_asc",
        "price_asc",
        "price_desc",
        "float_asc",
        "float_desc",
        "stickers_desc",
    ] {
        let parsed = TradeSort::parse(key).expect(key);
        assert_eq!(parsed.as_str(), key);
    }
    assert!(TradeSort::parse("nope").is_none());
}
