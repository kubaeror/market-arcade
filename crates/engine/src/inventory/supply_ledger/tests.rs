use super::*;

fn base_ledger() -> SupplyLedger {
    let mut ledger = SupplyLedger::default();
    ledger.skus.insert(
        "stack_sku".to_string(),
        SkuSupply {
            minted_units: 10,
            player_units: 4,
            agent_units: 2,
            house_units: 3,
            venue_units: 1,
            ..SkuSupply::default()
        },
    );
    ledger.skus.insert(
        "unique_sku".to_string(),
        SkuSupply {
            minted_units: 2,
            player_units: 1,
            house_units: 1,
            unique_units: 2,
            ..SkuSupply::default()
        },
    );
    ledger.unique_instances.insert(
        "inst_player".to_string(),
        UniqueInstanceRecord {
            sku: "unique_sku".to_string(),
            owner_bucket: SupplyOwnerBucket::Player,
            status: UniqueInstanceStatus::Live,
        },
    );
    ledger.unique_instances.insert(
        "inst_house".to_string(),
        UniqueInstanceRecord {
            sku: "unique_sku".to_string(),
            owner_bucket: SupplyOwnerBucket::House,
            status: UniqueInstanceStatus::Live,
        },
    );
    ledger
}

#[test]
#[allow(clippy::type_complexity)]
fn overlay_matches_full_ledger_for_transfer_sequences() {
    use SupplyOwnerBucket::{Agent, House, Player};

    let base = base_ledger();
    let cases: Vec<
        Vec<(
            &str,
            u64,
            SupplyOwnerBucket,
            SupplyOwnerBucket,
            Option<&str>,
        )>,
    > = vec![
        vec![
            ("stack_sku", 2, Player, House, None),
            ("stack_sku", 1, House, Agent, None),
        ],
        vec![("stack_sku", 5, Player, Agent, None)],
        vec![
            ("unique_sku", 1, Player, House, Some("inst_player")),
            ("unique_sku", 1, Player, Agent, Some("inst_player")),
        ],
        vec![("unique_sku", 1, House, Player, Some("inst_missing"))],
        vec![("unique_sku", 2, House, Player, None)],
        vec![("unique_sku", 1, Player, House, None)],
        vec![
            ("unique_sku", 1, House, Agent, Some("inst_house")),
            ("unique_sku", 1, Agent, Player, Some("inst_house")),
        ],
        vec![("missing_sku", 1, Player, House, None)],
    ];
    for case in cases {
        let mut full = base.clone();
        let mut overlay = base.overlay();
        for (sku, qty, from, to, unique) in case {
            let full_res = full.record_transfer(sku, qty, from, to, unique);
            let overlay_res = overlay.record_transfer(sku, qty, from, to, unique);
            assert_eq!(full_res, overlay_res, "result mismatch for {sku} qty {qty}");
            for key in base.skus.keys().chain(overlay.skus.keys()) {
                assert_eq!(
                    overlay.skus.get(key).or_else(|| base.skus.get(key)),
                    full.skus.get(key),
                    "sku state mismatch for {key}"
                );
            }
            for key in base
                .unique_instances
                .keys()
                .chain(overlay.unique_instances.keys())
            {
                assert_eq!(
                    overlay
                        .unique_instances
                        .get(key)
                        .or_else(|| base.unique_instances.get(key)),
                    full.unique_instances.get(key),
                    "unique state mismatch for {key}"
                );
            }
        }
    }
}

#[test]
fn selected_sku_hasher_mixes_prior_write_state() {
    use std::hash::Hasher;
    let mut first = SelectedSkuHasher::default();
    first.write(b"alpha");
    first.write(b"beta");
    let mut second = SelectedSkuHasher::default();
    second.write(b"gamma");
    second.write(b"beta");
    assert_ne!(first.finish(), second.finish());
    assert_ne!(first.finish(), {
        let mut third = SelectedSkuHasher::default();
        third.write(b"alpha");
        third.write_usize(7);
        third.finish()
    });
    assert_ne!(
        {
            let mut fourth = SelectedSkuHasher::default();
            fourth.write(b"alpha");
            fourth.write_usize(7);
            fourth.finish()
        },
        {
            let mut fifth = SelectedSkuHasher::default();
            fifth.write(b"gamma");
            fifth.write_usize(7);
            fifth.finish()
        }
    );
}

#[test]
fn selected_float_views_match_per_sku_views_with_duplicates_and_zero_flags() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let mut world = crate::world::initialize_new_world(
        &catalog,
        &content,
        &content.config,
        730,
        1_700_006_400_000,
    )
    .expect("world");
    let mut ledger = base_ledger();
    ledger.skus.insert(
        "unit_sku_a".to_string(),
        SkuSupply {
            minted_units: 10,
            player_units: 10,
            ..SkuSupply::default()
        },
    );
    ledger.skus.insert(
        "unit_sku_b".to_string(),
        SkuSupply {
            minted_units: 4,
            player_units: 3,
            house_units: 1,
            ..SkuSupply::default()
        },
    );
    world.supply_ledger = ledger.into();
    let now_ms = world.world_time_ms;
    let unlock_at_ms = now_ms.saturating_add(60_000);
    world.inventory.stacks.insert(
        "stk_unit_test".to_string(),
        crate::inventory::ItemStack {
            id: "stk_unit_test".to_string(),
            owner_id: "p_unit_test".to_string(),
            sku: "unit_sku_a".to_string(),
            qty: 3,
            cost_basis_total_cents: 0,
            acquired_at_ms: now_ms,
            unlock_at_ms: Some(unlock_at_ms),
            lock_kind: Some(domain::enums::LockKind::Purchase),
            lock_scope: domain::enums::LockScope::Both,
            source: "test".to_string(),
            origin_source: "test".to_string(),
            locker_id: None,
            collateral_id: Some("coll_unit_test".to_string()),
            promo_purchase: false,
        },
    );
    let requested = [
        "unit_sku_a",
        "unit_sku_b",
        "unit_sku_a",
        "missing_unit_sku",
        "unit_sku_b",
    ];
    let skus: Vec<String> = requested.iter().map(|sku| (*sku).to_string()).collect();
    let bulk = world.supply_float_views_for_skus(&skus);
    assert_eq!(bulk.len(), 3);
    assert!(bulk.contains_key("missing_unit_sku"));
    let flags = world.supply_storage_flag_map();
    let (escrow, lock, collateral) = flags.get("unit_sku_a").copied().unwrap_or((0, 0, 0));
    assert_eq!((escrow, lock, collateral), (0, 3, 3));
    assert_eq!(flags.get("unit_sku_b").copied(), None);
    assert_eq!(flags.get("missing_unit_sku").copied(), None);
    for sku in ["unit_sku_a", "unit_sku_b", "missing_unit_sku"] {
        let (escrow, lock, collateral) = flags.get(sku).copied().unwrap_or((0, 0, 0));
        let expected = world.supply_float_view(sku);
        assert_eq!(
            expected,
            world.supply_float_view_with_flags(sku, escrow, lock, collateral)
        );
        assert_eq!(
            bulk.get(sku),
            Some(&expected),
            "bulk view mismatch for {sku}"
        );
    }
}
