//! Reference pricing, world valuation fallbacks, eligibility and pattern delegation.

use domain::pricebook::{
    APP_ID, Availability, CURRENCY, GAME, PRICE_UNIT, PRICEBOOK_VERSION, PriceBook,
    PriceBookCoverage, PriceBookEntry, PriceBookSource, SCHEMA_VERSION, SourceEndpoint,
};
use engine::WorldError;
use engine::catalog_index::SkuMeta;
use engine::games::{
    OutcomeKind, RolledPrizeAttrs, expected_intrinsic_sku_value_cents,
    intrinsic_instance_value_cents, is_games_eligible_sku, usable_pricebook_reference_cents,
    world_expected_sku_value_cents, world_intrinsic_instance_value_cents,
    world_usable_reference_price_cents,
};
use engine::inventory::AppliedSticker;
use engine::items::provenance::{Certificate, CertificateTier, InstanceProvenance};
use engine::vault::unique::{pattern_for, pattern_for_catalog};

use super::support::*;

#[test]
fn intrinsic_value_excludes_stickers_and_provenance() {
    let (mut world, profile) = setup_world();
    world
        .market
        .pricebook_references
        .insert(CURATED_UNIQUE.to_string(), 25_000);
    let instance_id = world
        .mint_instance(
            &profile,
            CURATED_UNIQUE,
            42_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            1_000,
            "game_case",
            None,
            None,
        )
        .expect("mint instance");
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance exists");
        instance.pattern_seed = Some(17);
        instance.pattern_tier = Some("ruby".to_string());
        instance.pattern_label = Some("Ruby".to_string());
    }
    let plain = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();
    let intrinsic_plain = world_intrinsic_instance_value_cents(&world, &plain);
    let display_plain = engine::vault::pricing::instance_value_cents(&world, &plain);
    assert_eq!(
        intrinsic_plain,
        intrinsic_instance_value_cents(
            &world.rules.crafting,
            25_000,
            plain.float_micro,
            plain.pattern_tier.as_deref()
        )
    );

    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance exists");
        instance.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: STICKER_SKU.to_string(),
            applied_at_ms: T0,
            cost_basis_cents: 500,
        });
        instance.provenance = InstanceProvenance {
            eligible: true,
            activated_at_ms: Some(T0),
            backfilled: true,
            certificate: Some(Certificate {
                id: "cert_00000001".to_string(),
                tier: CertificateTier::Masterwork,
                score: 9_500,
                certified_at_ms: T0,
                premium_bps: 500,
            }),
            featured: true,
            entries: Vec::new(),
        };
    }
    let decorated = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();
    assert_eq!(decorated.float_micro, plain.float_micro);
    assert_eq!(decorated.pattern_tier, plain.pattern_tier);
    let intrinsic_decorated = world_intrinsic_instance_value_cents(&world, &decorated);
    let display_decorated = engine::vault::pricing::instance_value_cents(&world, &decorated);
    assert_eq!(
        intrinsic_plain, intrinsic_decorated,
        "intrinsic value must ignore stickers and provenance"
    );
    assert!(
        display_decorated > display_plain,
        "display instance_value_cents includes stickers/provenance: {display_decorated} vs {display_plain}"
    );
    assert_eq!(
        intrinsic_decorated,
        intrinsic_instance_value_cents(
            &world.rules.crafting,
            25_000,
            decorated.float_micro,
            decorated.pattern_tier.as_deref()
        )
    );
}

#[test]
fn usable_pricebook_reference_uses_live_listing_median_and_phase_version() {
    let entry = |name: &str,
                 version: Option<&str>,
                 quantity: i64,
                 availability: Availability,
                 median: Option<i64>| PriceBookEntry {
        market_hash_name: name.to_string(),
        version: version.map(str::to_string),
        currency: CURRENCY.to_string(),
        quantity,
        availability,
        suggested_price_cents: Some(50),
        min_price_cents: median.map(|value| value - 1),
        median_price_cents: median,
        mean_price_cents: median,
        max_price_cents: median.map(|value| value + 1),
        updated_at: "2026-12-22T00:00:00Z".to_string(),
        history: None,
    };
    let mut entries = vec![
        entry(
            "AK-47 | Redline (Field-Tested)",
            None,
            4,
            Availability::LiveListing,
            Some(1_234),
        ),
        entry(
            "AK-47 | Redline (Field-Tested)",
            Some("Ruby"),
            0,
            Availability::SuggestedOnly,
            None,
        ),
        entry(
            "AK-47 | Redline (Field-Tested)",
            Some("Sapphire"),
            3,
            Availability::LiveListing,
            Some(5_000),
        ),
        entry("Suggested Only", None, 0, Availability::SuggestedOnly, None),
        entry("Zero Median", None, 2, Availability::LiveListing, Some(0)),
        entry(
            "Zero Qty Live Flag",
            None,
            0,
            Availability::LiveListing,
            Some(100),
        ),
    ];
    entries.sort_by(|a, b| {
        (a.market_hash_name.as_str(), a.version.as_deref())
            .cmp(&(b.market_hash_name.as_str(), b.version.as_deref()))
    });
    let book = PriceBook {
        schema_version: SCHEMA_VERSION,
        pricebook_version: PRICEBOOK_VERSION.to_string(),
        game: GAME.to_string(),
        app_id: APP_ID,
        currency: CURRENCY.to_string(),
        price_unit: PRICE_UNIT.to_string(),
        fetched_at: "2026-12-22T00:00:00Z".to_string(),
        source: PriceBookSource {
            name: "Test".to_string(),
            base_url: "https://example.invalid".to_string(),
            items: SourceEndpoint {
                url: "https://example.invalid/items".to_string(),
                sha256: "a".repeat(64),
                row_count: u64::try_from(entries.len()).expect("rows"),
            },
            history: SourceEndpoint {
                url: "https://example.invalid/history".to_string(),
                sha256: "b".repeat(64),
                row_count: 0,
            },
            snapshot_sha256: "c".repeat(64),
            attribution: "Test".to_string(),
            caveats: "Test".to_string(),
        },
        coverage: PriceBookCoverage::compute(&entries),
        entries,
    };
    let meta_for = |hash: Option<&str>, phase: Option<&str>| SkuMeta {
        market_hash_name: hash.map(str::to_string),
        phase: phase.map(str::to_string),
        ..SkuMeta::default()
    };
    assert_eq!(
        usable_pricebook_reference_cents(
            &book,
            &meta_for(Some("AK-47 | Redline (Field-Tested)"), None)
        ),
        Some(1_234)
    );
    assert_eq!(
        usable_pricebook_reference_cents(
            &book,
            &meta_for(Some("AK-47 | Redline (Field-Tested)"), Some("Ruby"))
        ),
        None
    );
    assert_eq!(
        usable_pricebook_reference_cents(
            &book,
            &meta_for(Some("AK-47 | Redline (Field-Tested)"), Some("Sapphire"))
        ),
        Some(5_000)
    );
    // Unknown phases fall back to the unversioned composite key.
    assert_eq!(
        usable_pricebook_reference_cents(
            &book,
            &meta_for(Some("AK-47 | Redline (Field-Tested)"), Some("Custom"))
        ),
        Some(1_234)
    );
    assert_eq!(
        usable_pricebook_reference_cents(&book, &meta_for(Some("Suggested Only"), None)),
        None
    );
    assert_eq!(
        usable_pricebook_reference_cents(&book, &meta_for(Some("Zero Median"), None)),
        None
    );
    assert_eq!(
        usable_pricebook_reference_cents(&book, &meta_for(Some("Zero Qty Live Flag"), None)),
        None
    );
    assert_eq!(
        usable_pricebook_reference_cents(&book, &meta_for(None, None)),
        None
    );
}

#[test]
fn world_reference_helpers_fail_closed_without_seed_fallback() {
    let (mut world, profile) = setup_world();
    let sku = CURATED_UNIQUE;
    assert!(world_usable_reference_price_cents(&world, sku).is_none());
    assert!(matches!(
        world_expected_sku_value_cents(&world, sku),
        Err(WorldError::GamesUnavailable)
    ));
    world.market.pricebook_references.insert(sku.to_string(), 0);
    assert!(world_usable_reference_price_cents(&world, sku).is_none());
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), -50);
    assert!(world_usable_reference_price_cents(&world, sku).is_none());
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), 7_654);
    assert_eq!(world_usable_reference_price_cents(&world, sku), Some(7_654));
    assert_eq!(
        world_expected_sku_value_cents(&world, sku).expect("expected"),
        expected_intrinsic_sku_value_cents(&world.catalog, &world.rules.crafting, sku, 7_654)
            .expect("helper")
    );
    // Unknown SKU with a reference still rejects as InvalidSku.
    world
        .market
        .pricebook_references
        .insert("missing-sku".to_string(), 100);
    assert!(matches!(
        world_expected_sku_value_cents(&world, "missing-sku"),
        Err(WorldError::InvalidSku(_))
    ));
    // No usable reference for the instance returns 0 from the intrinsic fallback.
    let instance_id = world
        .mint_instance(
            &profile,
            CURATED_UNIQUE,
            123_456,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "game_case",
            None,
            None,
        )
        .expect("instance");
    world.market.pricebook_references.remove(CURATED_UNIQUE);
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance");
    assert_eq!(world_intrinsic_instance_value_cents(&world, instance), 0);
}

#[test]
fn is_games_eligible_sku_checks_category_bounds_and_reference() {
    let (mut world, _profile) = setup_world();
    // Curated unique rifle with no reference yet is not eligible.
    assert!(!is_games_eligible_sku(&world, CURATED_UNIQUE));
    world
        .market
        .pricebook_references
        .insert(CURATED_UNIQUE.to_string(), 1_000);
    assert!(is_games_eligible_sku(&world, CURATED_UNIQUE));
    // Stackable eligible categories pass; excluded categories fail.
    world
        .market
        .pricebook_references
        .insert(STICKER_SKU.to_string(), 100);
    world
        .market
        .pricebook_references
        .insert(CASE_SKU.to_string(), 100);
    world
        .market
        .pricebook_references
        .insert(KEY_SKU.to_string(), 100);
    assert!(is_games_eligible_sku(&world, STICKER_SKU));
    assert!(!is_games_eligible_sku(&world, CASE_SKU));
    assert!(!is_games_eligible_sku(&world, KEY_SKU));
    // Vanilla/no-float unique is excluded even with a usable reference.
    add_unique_to_world(
        &mut world,
        "test_vanilla_eligible",
        "base_test_vanilla_eligible",
        "★ Test | Vanilla",
        Some("fn"),
        None,
        None,
        None,
    );
    world
        .market
        .pricebook_references
        .insert("test_vanilla_eligible".to_string(), 1_000);
    assert!(!is_games_eligible_sku(&world, "test_vanilla_eligible"));
    // Unknown SKU never eligible.
    assert!(!is_games_eligible_sku(&world, "does-not-exist"));
}

#[test]
fn pattern_for_delegates_to_catalog_helper_and_outcome_wire_strings() {
    let (world, _profile) = setup_world();
    for sku in [
        CURATED_UNIQUE,
        "skin-e9fb2b0e49e8_fn_normal",
        "skin-352633fab46b_fn_normal",
    ] {
        for seed in [0u32, 1, 9, 10, 29, 30, 39, 40, 999, 1_000, 42_424] {
            assert_eq!(
                pattern_for(&world, sku, seed),
                pattern_for_catalog(&world.catalog, sku, seed),
                "delegation mismatch for {sku} seed {seed}"
            );
        }
    }
    assert_eq!(
        serde_json::to_string(&OutcomeKind::Instance).expect("serde"),
        "\"instance\""
    );
    assert_eq!(
        serde_json::to_string(&OutcomeKind::Stack).expect("serde"),
        "\"stack\""
    );
    let outcome = engine::games::GamePrizeOutcome {
        kind: OutcomeKind::Instance,
        item_id: "inst_00000001".to_string(),
        sku: "sku".to_string(),
        estimated_value_cents: 123,
        float_micro: Some(456),
        pattern_tier: Some("ruby".to_string()),
        pattern_seed: Some(789),
        big_pull: false,
    };
    let json = serde_json::to_string(&outcome).expect("serialize");
    let back: engine::games::GamePrizeOutcome = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, outcome);
    let attrs = RolledPrizeAttrs {
        float_micro: 1,
        pattern_seed: 2,
    };
    assert_eq!(
        serde_json::from_str::<RolledPrizeAttrs>(&serde_json::to_string(&attrs).expect("serde"))
            .expect("back"),
        attrs
    );
}
