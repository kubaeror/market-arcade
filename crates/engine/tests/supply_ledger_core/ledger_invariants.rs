//! Pure `SupplyLedger` conservation, atomic rejection and registry invariants.

use engine::inventory::supply_ledger::{
    SUPPLY_LEDGER_VERSION, SkuSupply, SupplyLedger, SupplyLedgerError, SupplyOwnerBucket,
    UniqueInstanceRecord, UniqueInstanceStatus,
};

#[test]
fn mint_transfer_burn_conserves_partition_and_totals() {
    let mut ledger = SupplyLedger::default();
    assert!(ledger.is_empty());
    assert_eq!(ledger.version, SUPPLY_LEDGER_VERSION);
    assert!(ledger.validate_partition().is_ok());

    ledger
        .record_mint("sku_a", 5, SupplyOwnerBucket::Player, None, "seed")
        .expect("mint player units");
    ledger
        .record_mint("sku_a", 2, SupplyOwnerBucket::Venue, None, "seed")
        .expect("mint venue units");
    let supply = ledger.sku_supply("sku_a").expect("sku supply");
    assert_eq!(supply.minted_units, 7);
    assert_eq!(supply.burned_units, 0);
    assert_eq!(supply.live_units(), 7);
    assert_eq!(supply.player_units, 5);
    assert_eq!(supply.venue_units, 2);
    assert_eq!(supply.unique_units, 0);

    ledger
        .record_transfer(
            "sku_a",
            3,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            None,
        )
        .expect("transfer stack units");
    let supply = ledger.sku_supply("sku_a").expect("sku supply");
    assert_eq!(supply.player_units, 2);
    assert_eq!(supply.agent_units, 3);
    assert_eq!(supply.venue_units, 2);
    assert_eq!(supply.live_units(), 7);
    assert_eq!(supply.minted_units, 7);
    assert_eq!(supply.burned_units, 0);

    ledger
        .record_mint("sku_u", 1, SupplyOwnerBucket::House, Some("inst_1"), "seed")
        .expect("mint unique");
    let unique = ledger.unique_instance("inst_1").expect("unique registered");
    assert_eq!(unique.sku, "sku_u");
    assert_eq!(unique.owner_bucket, SupplyOwnerBucket::House);
    assert_eq!(unique.status, UniqueInstanceStatus::Live);
    assert_eq!(
        ledger.sku_supply("sku_u").expect("unique sku").unique_units,
        1
    );

    ledger
        .record_transfer(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            SupplyOwnerBucket::Player,
            Some("inst_1"),
        )
        .expect("transfer unique");
    let unique = ledger
        .unique_instance("inst_1")
        .expect("unique still registered");
    assert_eq!(unique.owner_bucket, SupplyOwnerBucket::Player);
    assert_eq!(
        ledger.sku_supply("sku_u").expect("unique sku").house_units,
        0
    );
    assert_eq!(
        ledger.sku_supply("sku_u").expect("unique sku").player_units,
        1
    );
    assert_eq!(
        ledger.sku_supply("sku_u").expect("unique sku").unique_units,
        1
    );

    ledger
        .record_burn("sku_a", 1, SupplyOwnerBucket::Venue, None, "destroy")
        .expect("burn stack unit");
    let supply = ledger.sku_supply("sku_a").expect("sku supply");
    assert_eq!(supply.minted_units, 7);
    assert_eq!(supply.burned_units, 1);
    assert_eq!(supply.live_units(), 6);
    assert_eq!(supply.player_units, 2);
    assert_eq!(supply.agent_units, 3);
    assert_eq!(supply.venue_units, 1);

    ledger
        .record_burn(
            "sku_u",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_1"),
            "destroy",
        )
        .expect("burn unique");
    let unique = ledger.unique_instance("inst_1").expect("burned tombstone");
    assert_eq!(unique.status, UniqueInstanceStatus::Burned);
    let supply = ledger.sku_supply("sku_u").expect("unique sku");
    assert_eq!(supply.minted_units, 1);
    assert_eq!(supply.burned_units, 1);
    assert_eq!(supply.live_units(), 0);
    assert_eq!(supply.player_units, 0);
    assert_eq!(supply.unique_units, 0);

    assert_eq!(ledger.total_minted_units(), 8);
    assert_eq!(ledger.total_burned_units(), 2);
    assert_eq!(ledger.total_live_units(), 6);
    ledger.validate().expect("ledger valid");
    ledger.validate_partition().expect("partition valid");
}

#[test]
fn invalid_mutations_are_rejected_atomically() {
    let mut ledger = SupplyLedger::default();
    ledger
        .record_mint("sku_a", 3, SupplyOwnerBucket::Player, None, "seed")
        .expect("seed mint");
    ledger
        .record_mint(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            Some("inst_dup"),
            "seed",
        )
        .expect("seed unique");

    let before = ledger.clone();
    let err = ledger
        .record_burn("sku_a", 4, SupplyOwnerBucket::Player, None, "destroy")
        .expect_err("burn above live rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::InsufficientBucketUnits { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_burn("sku_a", 1, SupplyOwnerBucket::Agent, None, "destroy")
        .expect_err("burn from empty bucket rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::InsufficientBucketUnits { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_transfer(
            "sku_a",
            4,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            None,
        )
        .expect_err("transfer above live rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::InsufficientBucketUnits { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_burn(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            Some("inst_unknown"),
            "destroy",
        )
        .expect_err("unknown unique rejected");
    assert!(matches!(err, SupplyLedgerError::UniqueNotFound { .. }));
    assert_eq!(ledger, before);

    let err = ledger
        .record_transfer(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            SupplyOwnerBucket::Player,
            Some("inst_unknown"),
        )
        .expect_err("transfer unknown unique rejected");
    assert!(matches!(err, SupplyLedgerError::UniqueNotFound { .. }));
    assert_eq!(ledger, before);

    let err = ledger
        .record_mint(
            "sku_u",
            1,
            SupplyOwnerBucket::House,
            Some("inst_dup"),
            "seed",
        )
        .expect_err("duplicate unique rejected");
    assert!(matches!(err, SupplyLedgerError::DuplicateUniqueId { .. }));
    assert_eq!(ledger, before);

    let err = ledger
        .record_mint(
            "sku_u",
            2,
            SupplyOwnerBucket::House,
            Some("inst_two"),
            "seed",
        )
        .expect_err("unique qty must be one");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueQuantityMismatch { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_mint_with_stackable(
            "stack_sku",
            2,
            SupplyOwnerBucket::Player,
            None,
            "seed",
            Some(false),
        )
        .expect_err("unique sku requires unique id");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueStackableMismatch { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_mint_with_stackable(
            "stack_sku",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_on_stack"),
            "seed",
            Some(true),
        )
        .expect_err("stackable sku forbids unique id");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueStackableMismatch { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_burn(
            "sku_u",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_dup"),
            "destroy",
        )
        .expect_err("unique burn owner mismatch rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueOwnershipMismatch { .. }
    ));
    assert_eq!(ledger, before);

    let err = ledger
        .record_transfer(
            "sku_u",
            1,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            Some("inst_dup"),
        )
        .expect_err("unique transfer owner mismatch rejected");
    assert!(matches!(
        err,
        SupplyLedgerError::UniqueOwnershipMismatch { .. }
    ));
    assert_eq!(ledger, before);

    ledger
        .validate()
        .expect("still valid after rejected mutations");

    // Direct corruption is detected by validation.
    let mut corrupt = ledger.clone();
    corrupt
        .skus
        .get_mut("sku_a")
        .expect("sku entry")
        .player_units += 1;
    assert!(matches!(
        corrupt.validate_partition(),
        Err(SupplyLedgerError::PartitionMismatch { .. })
    ));

    let mut underflow = SupplyLedger::default();
    underflow.skus.insert(
        "bad".to_string(),
        engine::inventory::supply_ledger::SkuSupply {
            minted_units: 1,
            burned_units: 2,
            ..engine::inventory::supply_ledger::SkuSupply::default()
        },
    );
    assert!(matches!(
        underflow.validate_partition(),
        Err(SupplyLedgerError::Underflow { .. })
    ));

    let mut bad_registry = ledger;
    bad_registry
        .unique_instances
        .get_mut("inst_dup")
        .expect("unique record")
        .owner_bucket = SupplyOwnerBucket::Player;
    // Owner bucket may move only with counts; registry live unique count per
    // bucket must remain a subset of that bucket's live units.
    assert!(bad_registry.validate().is_err());
}

#[test]
fn stack_burn_and_transfer_cannot_abandon_live_unique_records() {
    let mut ledger = SupplyLedger::default();
    ledger
        .record_mint(
            "mixed",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_mix"),
            "seed",
        )
        .expect("mint unique");
    ledger
        .record_mint("mixed", 1, SupplyOwnerBucket::Player, None, "seed")
        .expect("mint stack");
    let before = ledger.clone();
    let err = ledger
        .record_burn("mixed", 2, SupplyOwnerBucket::Player, None, "sink")
        .expect_err("stack burn cannot consume unique unit");
    assert!(
        matches!(err, SupplyLedgerError::UniqueSubsetExceeded { .. }),
        "{err:?}"
    );
    assert_eq!(ledger, before, "failed burn is atomic");

    let err = ledger
        .record_transfer(
            "mixed",
            2,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            None,
        )
        .expect_err("stack transfer cannot leave unique record behind");
    assert!(
        matches!(err, SupplyLedgerError::UniqueSubsetExceeded { .. }),
        "{err:?}"
    );
    assert_eq!(ledger, before, "failed transfer is atomic");

    ledger
        .record_burn("mixed", 1, SupplyOwnerBucket::Player, None, "sink")
        .expect("burn stack unit while unique remains");
    let supply = ledger.sku_supply("mixed").expect("mixed supply");
    assert_eq!(supply.player_units, 1);
    assert_eq!(supply.unique_units, 1);
    assert_eq!(supply.burned_units, 1);
    ledger.validate().expect("valid mixed ledger");
    let err = ledger
        .record_burn("mixed", 1, SupplyOwnerBucket::Player, None, "sink")
        .expect_err("remaining unique unit cannot be burned as stack");
    assert!(
        matches!(err, SupplyLedgerError::UniqueSubsetExceeded { .. }),
        "{err:?}"
    );
    ledger.validate().expect("ledger still valid");

    let mut transfer_ledger = SupplyLedger::default();
    transfer_ledger
        .record_mint(
            "mixed2",
            1,
            SupplyOwnerBucket::Player,
            Some("inst_m2"),
            "seed",
        )
        .expect("mint unique");
    transfer_ledger
        .record_mint("mixed2", 1, SupplyOwnerBucket::Player, None, "seed")
        .expect("mint stack");
    transfer_ledger
        .record_transfer(
            "mixed2",
            1,
            SupplyOwnerBucket::Player,
            SupplyOwnerBucket::Agent,
            None,
        )
        .expect("transfer stack only when unique remains in source bucket");
    let supply = transfer_ledger.sku_supply("mixed2").expect("mixed2");
    assert_eq!(supply.player_units, 1);
    assert_eq!(supply.agent_units, 1);
    assert_eq!(supply.unique_units, 1);
    assert_eq!(
        transfer_ledger
            .unique_instance("inst_m2")
            .expect("unique record")
            .owner_bucket,
        SupplyOwnerBucket::Player
    );
    transfer_ledger.validate().expect("valid transfer ledger");
}

#[test]
fn validate_rejects_unique_registry_records_without_sku_counters() {
    let mut orphan = SupplyLedger::default();
    orphan.unique_instances.insert(
        "inst_orphan".to_string(),
        UniqueInstanceRecord {
            sku: "orphan_sku".to_string(),
            owner_bucket: SupplyOwnerBucket::Player,
            status: UniqueInstanceStatus::Live,
        },
    );
    let err = orphan
        .validate()
        .expect_err("live unique record with absent SKU entry rejected");
    assert!(
        matches!(err, SupplyLedgerError::UniqueRegistryMismatch { .. }),
        "{err:?}"
    );

    let mut mismatch = SupplyLedger::default();
    mismatch.skus.insert(
        "sku_x".to_string(),
        SkuSupply {
            minted_units: 1,
            player_units: 1,
            unique_units: 0,
            ..SkuSupply::default()
        },
    );
    mismatch.unique_instances.insert(
        "inst_x".to_string(),
        UniqueInstanceRecord {
            sku: "sku_x".to_string(),
            owner_bucket: SupplyOwnerBucket::Player,
            status: UniqueInstanceStatus::Live,
        },
    );
    let err = mismatch
        .validate()
        .expect_err("live registry count must match unique_units");
    assert!(
        matches!(err, SupplyLedgerError::UniqueRegistryMismatch { .. }),
        "{err:?}"
    );
}
