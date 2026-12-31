//! Shop catalog filtering and trade request/tradability validation.

use domain::catalog::Catalog;
use domain::enums::{Difficulty, LockKind};
use engine::exchange::{
    ShopCatalogQuery, ShopCatalogSort, ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest,
    query_shop_catalog, shop_catalog_item,
};
use engine::vault::HOUSE_RETAIL_ACTOR;
use engine::world::initialize_new_world;

use super::support::*;
use crate::common;

#[test]
fn shop_catalog_excludes_non_tradables_and_uses_effective_promo_units() {
    let (mut world, alice) = setup("Alice");
    ensure_house_stack(&mut world, STICKER, 10);
    let now = world.world_time_ms;
    let promo = world
        .create_vault_promo(STICKER, "scheduled", 4_000, 2, now, now + 3_600_000)
        .expect("promo");
    let page = query_shop_catalog(
        &world,
        Some(&alice),
        &ShopCatalogQuery {
            search: Some(STICKER.to_string()),
            ..ShopCatalogQuery::default()
        },
    )
    .expect("catalog");
    assert_eq!(page.total, 1);
    let item = &page.items[0];
    assert_eq!(item.sku, STICKER);
    assert!(item.tradable);
    assert!(item.stackable);
    assert!(item.sale_cents < item.normal_sale_cents);
    assert_eq!(
        item.promo_savings_cents,
        item.normal_sale_cents - item.sale_cents
    );
    assert_eq!(item.promo_id.as_deref(), Some(promo.id.as_str()));
    assert_eq!(item.promo_discount_bps, Some(4_000));
    assert_eq!(item.promo_remaining_qty, Some(2));
    assert_eq!(item.promo_qty_limit, Some(2));
    let effective = item.promo_available_units.expect("promo units");
    assert_eq!(effective, 2.min(item.purchasable_stock_units));
    assert_eq!(item.effective_available_units, effective);
    assert!(item.in_stock);
    assert!(item.promo_ends_in_ms.is_some_and(|ms| ms > 0));
    assert!(item.fvm_cents > 0 && item.reference_price_cents > 0);
    // `q`/search non-tradables are excluded from the catalog entirely.
    let key_page = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            search: Some(KEY.to_string()),
            ..ShopCatalogQuery::default()
        },
    )
    .expect("keys catalog");
    assert_eq!(key_page.total, 0);
    assert!(key_page.items.is_empty());
    assert!(shop_catalog_item(&world, KEY, Some(&alice)).is_err());
    // Catalog items are all tradable retail SKUs and facets exclude keys.
    let all = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            per_page: 60,
            ..ShopCatalogQuery::default()
        },
    )
    .expect("all catalog");
    assert!(all.total > 100);
    assert!(all.items.iter().all(|item| item.tradable
        && world.is_sku_tradable(&item.sku)
        && world.is_sku_retail_sellable(&item.sku)));
    assert!(all.facets.categories.iter().all(|facet| facet.id != "keys"));
    let promo_only = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            only_promo: true,
            ..ShopCatalogQuery::default()
        },
    )
    .expect("promo catalog");
    assert_eq!(promo_only.total, 1);
    assert_eq!(promo_only.items[0].sku, STICKER);
    let paged = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            sort: ShopCatalogSort::PriceAsc,
            page: 2,
            per_page: 5,
            ..ShopCatalogQuery::default()
        },
    )
    .expect("paged catalog");
    assert_eq!(paged.page, 2);
    assert_eq!(paged.per_page, 5);
    assert!(paged.items.len() <= 5);
    assert!(paged.total_pages >= 2);
    let prices: Vec<i64> = paged.items.iter().map(|item| item.sale_cents).collect();
    assert!(prices.windows(2).all(|pair| pair[0] <= pair[1]));
    // Price filter uses current sale price (promo included).
    let filtered = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            search: Some(STICKER.to_string()),
            max_price_cents: Some(item.sale_cents),
            ..ShopCatalogQuery::default()
        },
    )
    .expect("filtered catalog");
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.items[0].sku, STICKER);
}

#[test]
fn validation_rejects_empty_duplicates_nontradables_locks_escrow_and_overflow() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    ensure_house_stack(&mut world, HIGH_STICKER, 10);
    world
        .mint_stack(&alice, STICKER, 3, 300, "test", None, None)
        .expect("stack");
    world
        .mint_stack(&alice, KEY, 1, 100, "test", None, None)
        .expect("key");
    let locked_id = world
        .mint_instance(
            &alice,
            CHEAP,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "test",
            Some(T0 + 60_000),
            Some(LockKind::Purchase),
        )
        .expect("locked");
    let escrow_id = world
        .mint_instance(
            &alice,
            CHEAP,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "test",
            None,
            None,
        )
        .expect("escrow");
    world
        .inventory
        .instances
        .get_mut(&escrow_id)
        .expect("instance")
        .escrow_order_id = Some("ord_1".to_string());
    let collateral_id = world
        .mint_instance(
            &alice,
            CHEAP,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "test",
            None,
            None,
        )
        .expect("collateral");
    world
        .inventory
        .instances
        .get_mut(&collateral_id)
        .expect("instance")
        .collateral_id = Some("loan_1".to_string());
    let valid_receive = ShopReceiveLine {
        instance_id: None,
        sku: Some(HIGH_STICKER.to_string()),
        qty: Some(1),
        expected_unit_price_cents: None,
    };
    let valid_give = ShopGiveStackLine {
        sku: STICKER.to_string(),
        qty: 1,
    };
    let request = |give_instances: Vec<String>,
                   give_stacks: Vec<ShopGiveStackLine>,
                   receive_items: Vec<ShopReceiveLine>| ShopTradeRequest {
        give_instances,
        give_stacks,
        receive_items,
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    // Empty sides.
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(vec![], vec![], vec![valid_receive.clone()])
            )
            .expect_err("empty give")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(&alice, &request(vec![], vec![valid_give.clone()], vec![]))
            .expect_err("empty receive")
            .code(),
        "invalid_qty"
    );
    // Zero quantity and overflow quantity.
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: STICKER.to_string(),
                        qty: 0
                    }],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("zero give")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some(HIGH_STICKER.to_string()),
                        qty: Some(0),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("zero receive")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: STICKER.to_string(),
                        qty: u64::MAX
                    }],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("overflow give")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some(HIGH_STICKER.to_string()),
                        qty: Some(u64::MAX),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("overflow receive")
            .code(),
        "invalid_qty"
    );
    // Duplicates and malformed receive shapes.
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone(), valid_give.clone()],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("duplicate give stack")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![valid_receive.clone(), valid_receive.clone()],
                ),
            )
            .expect_err("duplicate receive stack")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        instance_id: Some("inst_x".to_string()),
                        sku: Some(HIGH_STICKER.to_string()),
                        qty: Some(1),
                        expected_unit_price_cents: None,
                    }],
                ),
            )
            .expect_err("both refs")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine::default()],
                ),
            )
            .expect_err("missing ref")
            .code(),
        "invalid_qty"
    );
    // Non-tradables rejected on both give and receive sides (keys).
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: KEY.to_string(),
                        qty: 1
                    }],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("give key")
            .code(),
        "item_not_tradable"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some(KEY.to_string()),
                        qty: Some(1),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("receive key")
            .code(),
        "item_not_tradable"
    );
    // Unknown SKUs/instances.
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: "not-a-sku".to_string(),
                        qty: 1
                    }],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("unknown give sku")
            .code(),
        "sku_not_found"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some("not-a-sku".to_string()),
                        qty: Some(1),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("unknown receive sku")
            .code(),
        "sku_not_found"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec!["inst_missing".to_string()],
                    vec![valid_give.clone()],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("unknown give instance")
            .code(),
        "instance_not_found"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        instance_id: Some("inst_missing".to_string()),
                        sku: None,
                        qty: Some(1),
                        expected_unit_price_cents: None,
                    }],
                ),
            )
            .expect_err("unknown receive instance")
            .code(),
        "instance_not_found"
    );
    // Locked / escrow / collateral give items fail closed with typed errors.
    for (id, expected) in [
        (&locked_id, "item_locked"),
        (&escrow_id, "invalid_qty"),
        (&collateral_id, "collateral_locked"),
    ] {
        let err = world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![id.clone()],
                    vec![valid_give.clone()],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("invalid give instance");
        assert_eq!(err.code(), expected);
    }
    // Shape mismatches: stackable give cannot use instance; unique receive
    // cannot use sku; unique give cannot use stack. Build a legacy malformed
    // stackable-as-instance fixture directly (normal mint rejects it).
    let stack_instance = world
        .mint_instance(
            &alice,
            CHEAP,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "test",
            None,
            None,
        )
        .expect("temporary unique fixture");
    if let Some(instance) = world.inventory.instances.get_mut(&stack_instance) {
        instance.sku = STICKER.to_string();
    }
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(vec![stack_instance], vec![], vec![valid_receive.clone()],),
            )
            .expect_err("stackable instance give")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some(CHEAP.to_string()),
                        qty: Some(1),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("unique receive via sku")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: CHEAP.to_string(),
                        qty: 1
                    }],
                    vec![valid_receive],
                ),
            )
            .expect_err("unique give via stack")
            .code(),
        "invalid_qty"
    );
    // Invalid/unknown instance line for receive and locked house instance.
    let cheap_id = house_instance_id(&world, CHEAP);
    let locked_house_id = world
        .mint_instance(
            HOUSE_RETAIL_ACTOR,
            CHEAP,
            200_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "vault_initial",
            None,
            None,
        )
        .expect("house instance");
    world
        .inventory
        .instances
        .get_mut(&locked_house_id)
        .expect("house instance")
        .unlock_at_ms = Some(T0 + 60_000);
    let locked_receive = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![valid_give],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(locked_house_id),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world
        .preview_shop_trade(&alice, &locked_receive)
        .expect("locked house preview");
    assert!(!preview.receive_lines[0].valid);
    assert_eq!(
        preview.receive_lines[0].reason.as_deref(),
        Some("instance_unavailable")
    );
    let _ = cheap_id;
    // Non-stackable unique instance cannot have qty != 1.
    let unique_preview = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(CHEAP.to_string()),
            sku: None,
            qty: Some(2),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    assert_eq!(
        world
            .preview_shop_trade(&alice, &unique_preview)
            .expect_err("unique qty")
            .code(),
        "invalid_qty"
    );
}

#[test]
fn hidden_collectible_kinds_are_excluded_and_rejected_on_both_sides() {
    const HIDDEN: &str = "collectible-medal-test_stack";
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut catalog: Catalog = catalog;
    let mut base = catalog
        .base_item("collectible-874")
        .expect("collectible base")
        .clone();
    base.id = "collectible-medal-test".to_string();
    base.name = "Service Medal Test".to_string();
    base.kind = Some("service_medal".to_string());
    let mut sku = catalog
        .sku("collectible-874_stack")
        .expect("collectible sku")
        .clone();
    sku.id = HIDDEN.to_string();
    sku.base_id = "collectible-medal-test".to_string();
    sku.display_name = "Service Medal Test".to_string();
    catalog.base_items.push(base);
    catalog.skus.push(sku);
    let mut world =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.promo_campaigns.clear();
    world.world_time_ms = T0;
    let alice = world
        .create_profile("Hidden Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund(&mut world, &alice, 100_000, 0);
    world
        .mint_stack(&alice, HIDDEN, 2, 100, "test", None, None)
        .expect("hidden give");
    world
        .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
        .expect("sticker give");
    ensure_house_stack(&mut world, HIGH_STICKER, 5);
    ensure_house_stack(&mut world, HIDDEN, 5);
    // Hidden from catalog search and direct item helper.
    let catalog_page = query_shop_catalog(
        &world,
        Some(&alice),
        &ShopCatalogQuery {
            search: Some(HIDDEN.to_string()),
            ..ShopCatalogQuery::default()
        },
    )
    .expect("catalog");
    assert_eq!(catalog_page.total, 0);
    assert!(shop_catalog_item(&world, HIDDEN, Some(&alice)).is_err());
    // Rejected on give and receive sides.
    let give_hidden = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: HIDDEN.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIGH_STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    assert_eq!(
        world
            .preview_shop_trade(&alice, &give_hidden)
            .expect_err("hidden give")
            .code(),
        "item_not_tradable"
    );
    let receive_hidden = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIDDEN.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    assert_eq!(
        world
            .preview_shop_trade(&alice, &receive_hidden)
            .expect_err("hidden receive")
            .code(),
        "item_not_tradable"
    );
}
