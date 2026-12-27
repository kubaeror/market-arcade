//! Trade inventory query, Trade Desk pricing/seed and legacy backfill tests.

mod common;

use domain::enums::Difficulty;
use engine::exchange::TradeQuery as TQ;
use engine::exchange::{
    TradeSort, ensure_trade_desk_assortment, partner_inventory, query_trade_inventory,
    resolve_partner, trade_inventory_all,
};

const T0: i64 = 1_700_006_400_000;

fn trim_actor_stacks(
    world: &mut engine::world::World,
    actor: &str,
    keep_skus: &std::collections::BTreeSet<String>,
) {
    let removed: Vec<(String, String, u64)> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && !keep_skus.contains(&stack.sku))
        .map(|stack| (stack.id.clone(), stack.sku.clone(), stack.qty))
        .collect();
    for (_id, sku, qty) in removed {
        world
            .record_supply_burn(&sku, qty, actor, None, "test_trim")
            .expect("burn removed legacy stack");
    }
    world
        .inventory
        .stacks
        .retain(|_, stack| stack.owner_id != actor || keep_skus.contains(&stack.sku));
}

fn remove_actor_instances(
    world: &mut engine::world::World,
    actor: &str,
    keep_ids: &std::collections::BTreeSet<String>,
) {
    let removed: Vec<(String, String)> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor && !keep_ids.contains(&instance.id))
        .map(|instance| (instance.id.clone(), instance.sku.clone()))
        .collect();
    for (id, sku) in removed {
        world
            .record_supply_burn(&sku, 1, actor, Some(&id), "test_trim")
            .expect("burn removed legacy instance");
    }
    world
        .inventory
        .instances
        .retain(|id, instance| instance.owner_id != actor || keep_ids.contains(id));
}

fn move_instance_owner(world: &mut engine::world::World, instance_id: &str, from: &str, to: &str) {
    let sku = world
        .inventory
        .instances
        .get(instance_id)
        .expect("instance")
        .sku
        .clone();
    world
        .record_supply_transfer(&sku, 1, from, to, Some(instance_id))
        .expect("ledger ownership transfer");
    world
        .inventory
        .instances
        .get_mut(instance_id)
        .expect("instance")
        .owner_id = to.to_string();
}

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

fn catalog_with_extra_stackable(
    catalog: &domain::catalog::Catalog,
    suffix: &str,
) -> (domain::catalog::Catalog, String) {
    let mut expanded = catalog.clone();
    let source_base = expanded
        .base_items
        .iter()
        .find(|base| base.stackable)
        .cloned()
        .expect("stackable base item");
    let source_sku = expanded
        .skus
        .iter()
        .find(|sku| sku.stackable && sku.base_id == source_base.id)
        .cloned()
        .expect("stackable sku");
    let new_base_id = format!("{}_{suffix}", source_base.id);
    let new_sku_id = format!("{}_{suffix}", source_sku.id);
    let mut base = source_base;
    base.id.clone_from(&new_base_id);
    base.name = format!("{} [{suffix}]", base.name);
    expanded.base_items.push(base);
    let mut sku = source_sku;
    sku.id.clone_from(&new_sku_id);
    sku.base_id = new_base_id;
    sku.display_name = format!("{} [{suffix}]", sku.display_name);
    expanded.skus.push(sku);
    (expanded, new_sku_id)
}

#[test]
fn fresh_trade_desk_has_rich_below_steam_book_and_previews() {
    let (world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let page = query_trade_inventory(&world, &partner, Some(&alice), &query());
    assert!((250..=400).contains(&page.total), "total {}", page.total);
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
    // Below-Steam pricing: partner gives 9,000 bps of FVM vs reference.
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
#[allow(clippy::too_many_lines)]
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
    let empty = std::collections::BTreeSet::new();
    remove_actor_instances(&mut world, &actor, &empty);
    trim_actor_stacks(&mut world, &actor, &empty);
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

#[test]
fn trade_desk_pricing_is_all_in_below_steam_on_fresh_world() {
    use engine::exchange::{ExchangeOfferRequest, StackLine};
    let (world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let items = trade_inventory_all(&world, &partner, Some(&alice));
    let mut checked = 0usize;
    let mut chosen: Option<(String, i64, i64)> = None;
    for item in &items {
        if item.fvm_cents != item.reference_price_cents || item.reference_price_cents < 100 {
            continue;
        }
        assert!(item.below_steam, "nominal below steam for {}", item.sku);
        assert!(item.discount_vs_reference_bps > 0);
        let topup = engine::valuation::mul_div_sat(item.partner_value_cents, 10_100, 10_000);
        let commission = engine::valuation::mul_div_sat(item.partner_value_cents, 300, 10_000);
        let all_in = topup.saturating_add(commission);
        assert!(
            all_in < item.reference_price_cents,
            "all-in {all_in} must be below reference {} for {}",
            item.reference_price_cents,
            item.sku
        );
        assert!(
            i128::from(all_in) * 10_000 <= i128::from(item.fvm_cents) * 9_800,
            "all-in must be <= 9,800 bps FVM for {}",
            item.sku
        );
        checked += 1;
        if chosen.is_none() && item.kind == "stack" && item.qty > 0 {
            chosen = Some((
                item.sku.clone(),
                item.reference_price_cents,
                item.partner_value_cents,
            ));
        }
    }
    assert!(checked >= 30, "checked {checked} fresh below-Steam items");
    let (sku, reference, _) = chosen.expect("stack below steam");
    let preview = world
        .preview_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                receive_stacks: vec![StackLine {
                    sku: sku.clone(),
                    qty: 1,
                }],
                profile_topup_cents: 1_000_000,
                ..ExchangeOfferRequest::default()
            },
        )
        .expect("preview");
    assert_eq!(preview.decision, engine::exchange::PartnerDecision::Accept);
    // Cheapest acceptance is topup + commission; re-preview at exact margin topup.
    let cheapest_topup =
        engine::valuation::mul_div_sat(preview.partner_gives_value_cents, 10_100, 10_000);
    let preview2 = world
        .preview_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                receive_stacks: vec![StackLine { sku, qty: 1 }],
                profile_topup_cents: cheapest_topup,
                ..ExchangeOfferRequest::default()
            },
        )
        .expect("preview2");
    assert_eq!(preview2.decision, engine::exchange::PartnerDecision::Accept);
    let cost = preview2.profile_topup_cents + preview2.commission_cents;
    assert!(cost < reference, "all-in {cost} < reference {reference}");
}

#[test]
#[allow(clippy::too_many_lines)]
fn cross_partner_receive_cap_blocks_trade_desk_to_collector_arbitrage() {
    use engine::exchange::{
        ExchangeOfferRequest, PARTNER_RECEIVE_CAP_BPS, PartnerItemSide, PartnerModel, StackLine,
        partner_line_value_cents,
    };
    let (mut world, alice) = setup();
    let sku = "sticker-34_stack".to_string();
    let fvm = world.venue_unit_fvm_cents(&sku, None).max(1);
    let cap = engine::valuation::mul_div_sat(fvm, PARTNER_RECEIVE_CAP_BPS, 10_000).max(1);
    // Every non-profile model receiving side is capped at 8,500 bps FVM.
    for model in [
        PartnerModel::TradeDesk,
        PartnerModel::Collector,
        PartnerModel::Whale,
        PartnerModel::FairValue,
        PartnerModel::Generic,
        PartnerModel::Flipper,
        PartnerModel::Sniper,
    ] {
        let value = partner_line_value_cents(
            &world,
            model,
            &sku,
            None,
            1,
            PartnerItemSide::PartnerReceives,
        );
        assert!(value <= cap, "{model:?} receives {value} > cap {cap}");
        assert!(value <= world.promo_aware_max_buy_price(&sku, value));
    }
    // A bonused Collector instance is still capped.
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("desk");
    let inst = trade_inventory_all(&world, &partner, Some(&alice))
        .into_iter()
        .find(|item| item.kind == "instance" && item.sticker_count > 0)
        .expect("stickered instance");
    let inst_id = inst.instance_id.clone().expect("instance id");
    let inst_fvm = world.venue_unit_fvm_cents(&inst.sku, Some(&inst_id)).max(1);
    let inst_cap = engine::valuation::mul_div_sat(inst_fvm, PARTNER_RECEIVE_CAP_BPS, 10_000).max(1);
    let collector_inst = partner_line_value_cents(
        &world,
        PartnerModel::Collector,
        &inst.sku,
        Some(&inst_id),
        1,
        PartnerItemSide::PartnerReceives,
    );
    assert!(collector_inst <= inst_cap);

    world
        .profile_mut(&alice)
        .expect("profile")
        .balances
        .vault_cents = 5_000_000;
    let desk_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let topup = engine::valuation::mul_div_sat(desk_value, 10_100, 10_000);
    let buy = world
        .create_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                receive_stacks: vec![StackLine {
                    sku: sku.clone(),
                    qty: 1,
                }],
                profile_topup_cents: topup,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("buy from desk");
    assert_eq!(buy.status, engine::exchange::OfferStatus::Accepted);
    let settlement = buy.settlement.expect("settlement");
    let buy_cost = settlement.profile_topup_cents + settlement.commission_cents;
    let received = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.sku == sku && stack.qty > 0)
        .cloned()
        .expect("received stack");
    world.world_time_ms = received
        .unlock_at_ms
        .unwrap_or(world.world_time_ms)
        .saturating_add(1);

    let collector = resolve_partner(&world, "bot_collector", Some(&alice)).expect("collector");
    let collector_value = partner_line_value_cents(
        &world,
        collector.model,
        &sku,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    assert!(collector_value <= cap);
    let sell_request = ExchangeOfferRequest {
        partner_id: "bot_collector".to_string(),
        give_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        partner_topup_cents: collector_value,
        ..ExchangeOfferRequest::default()
    };
    let preview = world
        .preview_exchange_offer(&alice, &sell_request)
        .expect("sell preview");
    assert_eq!(preview.decision, engine::exchange::PartnerDecision::Accept);
    let before = world.profile(&alice).expect("profile").balances.vault_cents;
    let sold = world
        .create_exchange_offer(&alice, &sell_request, world.world_time_ms)
        .expect("sell to collector");
    assert_eq!(sold.status, engine::exchange::OfferStatus::Accepted);
    let after = world.profile(&alice).expect("profile").balances.vault_cents;
    let net_received = after - before;
    assert!(
        net_received <= buy_cost,
        "collector arbitrage net {net_received} must not exceed cost {buy_cost}"
    );
    assert!(collector_value <= buy_cost);
}

#[test]
#[allow(clippy::too_many_lines)]
fn trade_query_covers_remaining_filters_sorts_and_uppercase_inputs() {
    let (world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let all = trade_inventory_all(&world, &partner, Some(&alice));
    let rarity = all
        .iter()
        .find(|item| item.kind == "instance")
        .expect("instance")
        .rarity
        .clone();
    let by_rarity = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            rarity: Some(rarity.clone()),
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(by_rarity.total > 0);
    assert!(by_rarity.items.iter().all(|item| item.rarity == rarity));
    let collection = all.iter().find_map(|item| item.collection.clone());
    if let Some(collection) = collection {
        let by_collection = query_trade_inventory(
            &world,
            &partner,
            Some(&alice),
            &TQ {
                collection: Some(collection.clone()),
                per_page: 60,
                ..TQ::default()
            },
        );
        assert!(by_collection.total > 0);
        assert!(
            by_collection
                .items
                .iter()
                .all(|item| item.collection.as_deref() == Some(collection.as_str()))
        );
    }
    let pattern = all.iter().find_map(|item| item.pattern_tier.clone());
    if let Some(pattern) = pattern {
        let by_pattern = query_trade_inventory(
            &world,
            &partner,
            Some(&alice),
            &TQ {
                pattern_tier: Some(pattern.clone()),
                per_page: 60,
                ..TQ::default()
            },
        );
        assert!(by_pattern.total > 0);
        assert!(
            by_pattern
                .items
                .iter()
                .all(|item| item.pattern_tier.as_deref() == Some(pattern.as_str()))
        );
    }
    let floater = all
        .iter()
        .find(|item| item.float_micro.is_some())
        .expect("float item");
    let flo = floater.float_micro.unwrap();
    let by_float = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            float_min_micro: Some(flo),
            float_max_micro: Some(flo),
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(by_float.total > 0);
    assert!(
        by_float
            .items
            .iter()
            .all(|item| item.float_micro == Some(flo))
    );
    let by_discount = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            min_discount_bps: Some(500),
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(by_discount.total > 0);
    assert!(
        by_discount
            .items
            .iter()
            .all(|item| item.discount_vs_reference_bps >= 500)
    );
    let upper_search = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            search: Some("STICKER".into()),
            wears: vec!["FN".into()],
            editions: vec!["NORMAL".into()],
            per_page: 60,
            ..TQ::default()
        },
    );
    let lower_search = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            search: Some("sticker".into()),
            per_page: 60,
            ..TQ::default()
        },
    );
    assert!(lower_search.total > 0);
    assert_eq!(upper_search.total, 0); // stackables have no wear/edition; uppercase still parses safely
    let upper_instances = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            wears: vec!["FN".into()],
            editions: vec!["NORMAL".into()],
            per_page: 60,
            ..TQ::default()
        },
    );
    let lower_instances = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            wears: vec!["fn".into()],
            editions: vec!["normal".into()],
            per_page: 60,
            ..TQ::default()
        },
    );
    assert_eq!(upper_instances.total, lower_instances.total);
    assert!(upper_instances.total > 0);
    // Default sort: price desc, reference desc, sku asc, instance id asc.
    let default_sort = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            sort: TradeSort::Default,
            per_page: 60,
            ..TQ::default()
        },
    );
    for pair in default_sort.items.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        if a.partner_value_cents != b.partner_value_cents {
            assert!(
                a.partner_value_cents > b.partner_value_cents,
                "default sort price order {} vs {}",
                a.sku,
                b.sku
            );
        } else if a.reference_price_cents != b.reference_price_cents {
            assert!(a.reference_price_cents > b.reference_price_cents);
        } else {
            assert!(
                (a.sku.as_str(), a.instance_id.as_deref(), a.kind.as_str())
                    <= (b.sku.as_str(), b.instance_id.as_deref(), b.kind.as_str()),
                "default sort explicit tie-break {} vs {}",
                a.sku,
                b.sku
            );
        }
    }
    // Float desc: floats descending then stacks last; deterministic repeat.
    let float_desc = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            sort: TradeSort::FloatDesc,
            per_page: 60,
            ..TQ::default()
        },
    );
    let float_desc_repeat = query_trade_inventory(
        &world,
        &partner,
        Some(&alice),
        &TQ {
            sort: TradeSort::FloatDesc,
            per_page: 60,
            ..TQ::default()
        },
    );
    assert_eq!(
        float_desc
            .items
            .iter()
            .map(|i| i.sku.clone())
            .collect::<Vec<_>>(),
        float_desc_repeat
            .items
            .iter()
            .map(|i| i.sku.clone())
            .collect::<Vec<_>>()
    );
    let mut saw_none = false;
    let mut last_float: Option<i64> = None;
    for item in &float_desc.items {
        match item.float_micro {
            Some(value) => {
                assert!(!saw_none, "float item after stack in float_desc");
                if let Some(prev) = last_float {
                    assert!(value <= prev);
                }
                last_float = Some(value);
            }
            None => saw_none = true,
        }
    }
}

#[test]
fn legacy_world_hydration_backfills_deterministically_and_retry_after_time_does_not_duplicate() {
    let (mut world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let actor = partner.actor_id.clone();
    let before_full = query_trade_inventory(&world, &partner, Some(&alice), &query()).total;
    // Simulate a real legacy snapshot: only two old starter stacks, no rich
    // instances, assortment flag unset; serialize + decode + hydrate.
    let keep_skus: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && stack.qty > 0)
        .map(|stack| stack.sku.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .take(2)
        .collect();
    let kept_qty: Vec<(String, u64)> = keep_skus
        .iter()
        .map(|sku| {
            let qty = world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == actor && stack.sku == *sku)
                .map(|stack| stack.qty)
                .sum();
            (sku.clone(), qty)
        })
        .collect();
    let keep_set: std::collections::BTreeSet<String> = keep_skus.iter().cloned().collect();
    trim_actor_stacks(&mut world, &actor, &keep_set);
    let empty = std::collections::BTreeSet::new();
    remove_actor_instances(&mut world, &actor, &empty);
    world.venue_accounts.trade_desk_assortment_seeded = false;
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut legacy = engine::world::World::from_snapshot_value(snapshot).expect("decode");
    assert!(!legacy.venue_accounts.trade_desk_assortment_seeded);
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let profile_instances = legacy.owned_instances(&alice).len();
    legacy
        .hydrate_legacy_market(&catalog, &content.config)
        .expect("hydrate");
    let partner2 = resolve_partner(&legacy, "trade_desk", Some(&alice)).expect("partner");
    assert!(legacy.venue_accounts.trade_desk_assortment_seeded);
    let after_hydrate = query_trade_inventory(&legacy, &partner2, Some(&alice), &query()).total;
    assert_eq!(after_hydrate, before_full);
    for (sku, qty) in &kept_qty {
        let actual: u64 = legacy
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == actor && stack.sku == *sku)
            .map(|stack| stack.qty)
            .sum();
        assert_eq!(actual, *qty, "legacy starter stack preserved for {sku}");
    }
    assert_eq!(legacy.owned_instances(&alice).len(), profile_instances);
    // Hydrating again is idempotent.
    legacy
        .hydrate_legacy_market(&catalog, &content.config)
        .expect("hydrate2");
    assert_eq!(
        query_trade_inventory(&legacy, &partner2, Some(&alice), &query()).total,
        after_hydrate
    );
    // A retry at a later world time (e.g. after an earlier partial failure)
    // does not duplicate locked instances because dedupe ignores unlock time.
    legacy.venue_accounts.trade_desk_assortment_seeded = false;
    legacy.world_time_ms = legacy.world_time_ms.saturating_add(86_400_000);
    ensure_trade_desk_assortment(&mut legacy).expect("retry");
    assert_eq!(
        query_trade_inventory(&legacy, &partner2, Some(&alice), &query()).total,
        after_hydrate
    );
    let locked = legacy
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor && instance.unlock_at_ms.is_some())
        .count();
    assert_eq!(locked, 4);
}

#[test]
#[allow(clippy::too_many_lines)]
fn legacy_catalog_upgrade_rebuilds_index_seeds_and_trade_desk_backfills() {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let (mut world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let actor = partner.actor_id.clone();
    let full_total = query_trade_inventory(&world, &partner, Some(&alice), &query()).total;
    assert_eq!(
        full_total, 280,
        "Trade Desk excludes the 8 curated collectibles from assortment"
    );

    // Keep two starter stacks, sell one showcase unique to Alice, and keep
    // the Trade Desk seed flags set (an already-seeded legacy world).
    let keep_stack_skus: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && stack.qty > 0)
        .map(|stack| stack.sku.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .take(2)
        .collect();
    let keep_set: std::collections::BTreeSet<String> = keep_stack_skus.iter().cloned().collect();
    trim_actor_stacks(&mut world, &actor, &keep_set);
    let sold_unique = world
        .inventory
        .instances
        .values()
        .find(|instance| instance.owner_id == actor)
        .cloned()
        .expect("seeded trade desk unique");
    move_instance_owner(&mut world, &sold_unique.id, &actor, &alice);
    world.venue_accounts.trade_desk_assortment_seeded = true;
    world.venue_accounts.partner_bots_assortment_seeded = true;

    // Simulate a metadata-less legacy snapshot (same version/schema) so
    // hydration must detect safe structural coverage without metadata drift.
    let mut snapshot = world.to_snapshot_value().expect("snapshot");
    snapshot
        .as_object_mut()
        .expect("snapshot object")
        .remove("snapshot_meta");
    let mut legacy = engine::world::World::from_snapshot_value(snapshot).expect("decode legacy");
    assert!(legacy.snapshot_meta.is_none());
    assert_eq!(legacy.catalog_version, catalog.catalog_version);
    assert_eq!(legacy.catalog_schema_version, catalog.schema_version);
    assert!(legacy.catalog.skus.is_empty());
    assert!(legacy.market.seeds.is_empty());

    let (expanded_catalog, new_sku) = catalog_with_extra_stackable(&catalog, "legacy_upgrade");
    assert_eq!(
        expanded_catalog.catalog_version, catalog.catalog_version,
        "structural expansion under unchanged version/schema"
    );
    assert!(!legacy.market.seeds.contains_key(&new_sku));
    assert!(legacy.quote(&new_sku, None).is_err());

    legacy
        .hydrate_legacy_market(&expanded_catalog, &content.config)
        .expect("hydrate upgraded catalog");
    assert!(legacy.catalog.sku(&new_sku).is_some());
    assert!(legacy.market.seeds.contains_key(&new_sku));
    assert!(legacy.quote(&new_sku, None).is_ok());
    assert!(
        legacy
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == actor && stack.sku == new_sku && stack.qty > 0),
        "new stackable SKU is seeded into the Trade Desk"
    );
    assert!(legacy.venue_accounts.trade_desk_assortment_seeded);
    let partner2 = resolve_partner(&legacy, "trade_desk", Some(&alice)).expect("partner");
    assert_eq!(
        query_trade_inventory(&legacy, &partner2, Some(&alice), &query()).total,
        full_total,
        "backfills missing/new stackable coverage (net +1 new SKU, -1 sold unique) without reminting the sold unique"
    );
    let unique_instances = legacy
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor)
        .count();
    assert_eq!(unique_instances, 55);
    assert!(
        legacy
            .inventory
            .instances
            .get(&sold_unique.id)
            .is_some_and(|instance| instance.owner_id == alice),
        "sold showcase unique remains owned by the buyer"
    );
    assert!(
        !legacy.inventory.instances.values().any(|instance| {
            instance.owner_id == actor
                && instance.sku == sold_unique.sku
                && instance.float_micro == sold_unique.float_micro
                && instance.edition == sold_unique.edition
                && instance.wear == sold_unique.wear
                && instance.pattern_seed == sold_unique.pattern_seed
        }),
        "sold showcase unique must not be re-minted to the Trade Desk"
    );
    // Existing seed flag for partner bots is preserved (no duplicate books).
    assert!(legacy.venue_accounts.partner_bots_assortment_seeded);
    // Hydrating again with the expanded catalog is idempotent.
    legacy
        .hydrate_legacy_market(&expanded_catalog, &content.config)
        .expect("hydrate again");
    assert_eq!(
        query_trade_inventory(&legacy, &partner2, Some(&alice), &query()).total,
        full_total
    );
}

#[test]
fn metadata_only_catalog_change_does_not_remint_sold_trade_desk_unique() {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let (mut world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let actor = partner.actor_id.clone();
    let sold_unique = world
        .inventory
        .instances
        .values()
        .find(|instance| instance.owner_id == actor)
        .cloned()
        .expect("seeded trade desk unique");
    move_instance_owner(&mut world, &sold_unique.id, &actor, &alice);
    let uniques_before = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor)
        .count();
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut decoded = engine::world::World::from_snapshot_value(snapshot).expect("decode snapshot");

    let mut changed_catalog = catalog.clone();
    let base = &mut changed_catalog.base_items[0];
    base.name = format!("{} Renamed", base.name);
    base.image = "placeholder-item.svg".to_string();
    let target_index = changed_catalog
        .skus
        .iter()
        .position(|sku| sku.kind == "unique_skin_variant")
        .expect("unique sku");
    let base_id = changed_catalog.skus[target_index].base_id.clone();
    let (base_name, base_image) = changed_catalog
        .base_items
        .iter()
        .find(|base| base.id == base_id)
        .map(|base| (base.name.clone(), base.image.clone()))
        .expect("sku base item");
    let target_sku = &mut changed_catalog.skus[target_index];
    let changed_sku_id = target_sku.id.clone();
    target_sku.display_name = format!("{base_name} (metadata refresh)");
    target_sku.image = base_image;
    target_sku.seed_price_cents = target_sku.seed_price_cents.saturating_add(1);
    target_sku.tags.push("metadata_only".to_string());
    let changed_seed_price = target_sku.seed_price_cents;

    decoded
        .hydrate_loaded_snapshot(&changed_catalog, &content)
        .expect("hydrate metadata-only catalog change");
    assert_eq!(
        decoded
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == actor)
            .count(),
        uniques_before,
        "metadata-only catalog change must not re-seed Trade Desk uniques"
    );
    assert!(
        !decoded.inventory.instances.values().any(|instance| {
            instance.owner_id == actor
                && instance.sku == sold_unique.sku
                && instance.float_micro == sold_unique.float_micro
                && instance.edition == sold_unique.edition
                && instance.wear == sold_unique.wear
                && instance.pattern_seed == sold_unique.pattern_seed
        }),
        "sold showcase unique must not be re-minted after metadata drift"
    );
    assert_eq!(
        decoded
            .market
            .seeds
            .get(&changed_sku_id)
            .map(|seed| seed.seed_price_cents),
        Some(changed_seed_price),
        "market seeds still rebuild from the updated catalog metadata"
    );
    // Repeating hydration with the same metadata edit stays a no-op for stock.
    decoded
        .hydrate_loaded_snapshot(&changed_catalog, &content)
        .expect("repeat hydration");
    assert_eq!(
        decoded
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == actor)
            .count(),
        uniques_before
    );
}

#[test]
fn structural_catalog_expansion_backfills_new_stackable_without_reminting_sold_unique() {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let (mut world, alice) = setup();
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let actor = partner.actor_id.clone();
    let sold_unique = world
        .inventory
        .instances
        .values()
        .find(|instance| instance.owner_id == actor)
        .cloned()
        .expect("seeded trade desk unique");
    move_instance_owner(&mut world, &sold_unique.id, &actor, &alice);
    let uniques_before = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == actor)
        .count();
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut decoded = engine::world::World::from_snapshot_value(snapshot).expect("decode snapshot");

    let (expanded_catalog, new_sku) = catalog_with_extra_stackable(&catalog, "structural_expand");
    assert_eq!(
        expanded_catalog.catalog_version, catalog.catalog_version,
        "structural expansion under unchanged version/schema"
    );
    assert!(!decoded.market.seeds.contains_key(&new_sku));
    assert!(decoded.quote(&new_sku, None).is_err());

    decoded
        .hydrate_loaded_snapshot(&expanded_catalog, &content)
        .expect("hydrate structural expansion");
    assert!(decoded.catalog.sku(&new_sku).is_some());
    assert!(decoded.market.seeds.contains_key(&new_sku));
    assert!(decoded.quote(&new_sku, None).is_ok());
    assert!(
        decoded
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == actor && stack.sku == new_sku && stack.qty > 0),
        "new stackable SKU is seeded into the Trade Desk"
    );
    assert_eq!(
        decoded
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == actor)
            .count(),
        uniques_before,
        "structural expansion must not re-mint sold showcase uniques"
    );
    assert!(!decoded.inventory.instances.values().any(|instance| {
        instance.owner_id == actor
            && instance.sku == sold_unique.sku
            && instance.float_micro == sold_unique.float_micro
            && instance.edition == sold_unique.edition
            && instance.wear == sold_unique.wear
            && instance.pattern_seed == sold_unique.pattern_seed
    }));
}
