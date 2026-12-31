//! Target allowlist, search, presets, pagination, cache bounds, and preview
//! side-effect freedom.

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::games::ELIGIBLE_GAME_CATEGORIES;
use engine::WorldError;
use engine::games::{UpgradePreset, UpgraderTargetRequest, expected_intrinsic_sku_value_cents};

use super::support::*;

#[test]
fn target_allowlist_usable_price_non_vanilla_and_strictly_higher() {
    let mut world = raw_world();
    let unique_categories = [
        "knives",
        "gloves",
        "rifles",
        "pistols",
        "smgs",
        "heavy",
        "equipment",
    ];
    let stack_categories = [
        "stickers",
        "charms",
        "agents",
        "music_kits",
        "pins",
        "patches",
        "graffiti",
        "collectibles",
    ];
    assert_eq!(
        unique_categories.len() + stack_categories.len(),
        ELIGIBLE_GAME_CATEGORIES.len()
    );
    for (index, category) in unique_categories.into_iter().enumerate() {
        insert_synthetic_sku(
            &mut world,
            &format!("upg_unique_{index}"),
            &format!("Unique Target {index}"),
            category,
            false,
            Some(0),
            Some(1_000_000),
        );
    }
    for (index, category) in stack_categories.into_iter().enumerate() {
        insert_synthetic_sku(
            &mut world,
            &format!("upg_stack_{index}"),
            &format!("Stack Target {index}"),
            category,
            true,
            None,
            None,
        );
    }
    insert_synthetic_sku(
        &mut world,
        "upg_vanilla",
        "Vanilla Target",
        "knives",
        false,
        None,
        None,
    );
    insert_synthetic_sku(
        &mut world,
        "upg_no_price",
        "No Price Target",
        "knives",
        false,
        Some(0),
        Some(1_000_000),
    );
    let profile = attach_and_profile(&mut world);
    mint_stake_stack(&mut world, &profile, 1, 100_000);
    set_price(&mut world, STAKE_STACK, 100_000);
    for (index, _) in unique_categories.iter().enumerate() {
        set_price(&mut world, &format!("upg_unique_{index}"), 1_000_000);
    }
    for (index, _) in stack_categories.iter().enumerate() {
        set_price(&mut world, &format!("upg_stack_{index}"), 1_000_000);
    }
    set_price(&mut world, "upg_vanilla", 1_000_000);
    set_price(&mut world, "crate-4669_stack", 1_000_000);
    set_price(&mut world, "key-1385_stack", 1_000_000);

    // Every one of the 15 eligible categories validates as a target.
    for (index, category) in unique_categories.into_iter().enumerate() {
        let sku = format!("upg_unique_{index}");
        let preview = world
            .preview_upgrade(&profile, &single_request(1, &sku))
            .expect("preview");
        assert!(preview.valid, "category {category}: {:?}", preview.errors);
        let meta_rarity = world.catalog.sku(&sku).expect("meta").rarity.clone();
        let step = &preview.preview.expect("data").steps[0];
        assert_eq!(step.target_category, category);
        assert_eq!(step.target_rarity, meta_rarity);
        assert!(!step.target_name.is_empty());
        assert!(!step.target_image.is_empty());
    }
    for (index, category) in stack_categories.into_iter().enumerate() {
        let sku = format!("upg_stack_{index}");
        let preview = world
            .preview_upgrade(&profile, &single_request(1, &sku))
            .expect("preview");
        if category == "collectibles" {
            assert!(!preview.valid, "collectibles are non-tradable targets");
            assert_eq!(error_codes(&preview), vec!["item_not_tradable"]);
            continue;
        }
        assert!(preview.valid, "category {category}: {:?}", preview.errors);
        assert_eq!(
            preview.preview.expect("data").steps[0].target_category,
            category
        );
    }

    // Excluded categories, vanilla, missing price, unknown SKU.
    for sku in [
        "crate-4669_stack",
        "upg_vanilla",
        "upg_no_price",
        "missing_target_sku",
    ] {
        let result = world
            .preview_upgrade(&profile, &single_request(1, sku))
            .expect("preview");
        assert!(!result.valid, "expected invalid target {sku}");
        assert_eq!(
            error_codes(&result),
            vec!["upgrade_target_invalid"],
            "target {sku}"
        );
    }
    // Keys are non-tradable and rejected before category/price checks.
    let key_target = world
        .preview_upgrade(&profile, &single_request(1, "key-1385_stack"))
        .expect("key target preview");
    assert!(!key_target.valid);
    assert_eq!(error_codes(&key_target), vec!["item_not_tradable"]);

    // Strictly higher expected target value required.
    set_price(&mut world, TARGET_STACK_A, 100_000);
    let equal = world
        .preview_upgrade(&profile, &single_request(1, TARGET_STACK_A))
        .expect("preview");
    assert!(!equal.valid);
    assert_eq!(error_codes(&equal), vec!["upgrade_target_too_cheap"]);
    set_price(&mut world, TARGET_STACK_A, 99_999);
    let cheaper = world
        .preview_upgrade(&profile, &single_request(1, TARGET_STACK_A))
        .expect("preview");
    assert!(!cheaper.valid);
    assert_eq!(error_codes(&cheaper), vec!["upgrade_target_too_cheap"]);

    // Expected target value uses the shared exact formula with crafting caps.
    let target = "upg_unique_0";
    set_price(&mut world, target, 1_000_000);
    let reference = 1_000_000_i64;
    let exact = expected_intrinsic_sku_value_cents(
        &world.catalog,
        &world.rules.crafting,
        target,
        reference,
    )
    .expect("expected value");
    let preview = world
        .preview_upgrade(&profile, &single_request(1, target))
        .expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    assert_eq!(
        preview.preview.expect("data").steps[0].target_expected_value_cents,
        exact
    );
    // Changing caps changes expected value using the same helper.
    world.rules.crafting.unique_pricing.float_premium_max_bps = 250;
    world.rules.crafting.unique_pricing.pattern_premium_max_bps = 500;
    world.rules.crafting.unique_pricing.total_premium_cap_bps = 1_000;
    let exact_capped = expected_intrinsic_sku_value_cents(
        &world.catalog,
        &world.rules.crafting,
        target,
        reference,
    )
    .expect("expected value capped");
    assert_ne!(exact_capped, exact);
    let preview = world
        .preview_upgrade(&profile, &single_request(1, target))
        .expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    assert_eq!(
        preview.preview.expect("data").steps[0].target_expected_value_cents,
        exact_capped
    );
}

#[test]
fn target_search_presets_filter_sort_pagination_and_favorites() {
    let mut world = raw_world();
    let entries = [
        ("upg_t1", "Alpha One", "stickers", 1_000_i64),
        ("upg_t2", "Bravo Two", "stickers", 2_500),
        ("upg_t3", "Charlie Three", "charms", 3_500),
        ("upg_t4", "Delta Four", "stickers", 5_000),
        ("upg_t5", "Echo Five", "stickers", 9_500),
        ("upg_t6", "Foxtrot Six", "stickers", 10_000),
        ("upg_t7", "Golf Seven", "patches", 20_000),
        ("upg_t8", "Hotel High", "stickers", 10_000_000),
    ];
    for (sku, name, category, _) in entries {
        insert_synthetic_sku(&mut world, sku, name, category, true, None, None);
    }
    let profile = attach_and_profile(&mut world);
    for (sku, _, _, price) in entries {
        set_price(&mut world, sku, price);
    }
    world
        .games
        .profile_mut_or_insert(&profile)
        .preferences
        .favorite_target_skus = vec!["upg_t3".to_string()];
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");

    // No preset: expected asc then sku asc; q/category/range filters.
    let request = UpgraderTargetRequest {
        q: Some("UPG_T".to_string()),
        limit: Some(50),
        ..UpgraderTargetRequest::default()
    };
    let page = world
        .upgrader_targets(None, &request)
        .expect("target search");
    assert_eq!(page.total, 8);
    assert_eq!(
        page.items
            .iter()
            .map(|i| i.sku.as_str())
            .collect::<Vec<_>>(),
        vec![
            "upg_t1", "upg_t2", "upg_t3", "upg_t4", "upg_t5", "upg_t6", "upg_t7", "upg_t8"
        ]
    );
    assert!(page.items.iter().all(|item| !item.favorite));
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.items[0].name, "Alpha One (upg_t1)");
    assert_eq!(page.items[0].category, "stickers");
    assert!(page.items[0].stackable);
    assert_eq!(page.items[0].expected_value_cents, 1_000);
    assert_eq!(page.items[0].advisory_chance_bps, None);

    // Case-insensitive search over display/base name.
    let by_name = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("echo five".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("search by name");
    assert_eq!(by_name.items.len(), 1);
    assert_eq!(by_name.items[0].sku, "upg_t5");

    let by_category = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                category: Some("charms".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("category filter");
    assert_eq!(by_category.total, 1);
    assert_eq!(by_category.items[0].sku, "upg_t3");

    let by_range = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                min_value_cents: Some(3_500),
                max_value_cents: Some(10_000),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("range filter");
    assert_eq!(
        by_range
            .items
            .iter()
            .map(|i| i.sku.as_str())
            .collect::<Vec<_>>(),
        vec!["upg_t3", "upg_t4", "upg_t5", "upg_t6"]
    );

    // Multiplier presets sort by distance to stake * bps / 10000 with tie
    // lower expected value then sku.
    let preset_request = |preset, stake| UpgraderTargetRequest {
        q: Some("upg_t".to_string()),
        preset: Some(preset),
        stake_value_cents: Some(stake),
        limit: Some(50),
        ..UpgraderTargetRequest::default()
    };
    let expected_order = |stake: i64, multiplier_bps: i64| {
        let target = i128::from(stake) * i128::from(multiplier_bps) / 10_000;
        let mut values: Vec<(&str, i64)> = entries
            .iter()
            .map(|(sku, _, _, price)| (*sku, *price))
            .collect();
        values.sort_by_key(|(sku, price)| {
            ((i128::from(*price) - target).abs(), *price, sku.to_string())
        });
        values
            .into_iter()
            .map(|(sku, _)| sku)
            .collect::<Vec<&str>>()
    };
    for (preset, bps) in [
        (UpgradePreset::Multiplier1_5, 15_000_i64),
        (UpgradePreset::Multiplier2, 20_000),
        (UpgradePreset::Multiplier5, 50_000),
        (UpgradePreset::Multiplier10, 100_000),
    ] {
        let stake = 2_000;
        let page = world
            .upgrader_targets(None, &preset_request(preset, stake))
            .expect("preset page");
        let expected = expected_order(stake, bps);
        assert_eq!(
            page.items
                .iter()
                .map(|i| i.sku.as_str())
                .collect::<Vec<_>>(),
            expected,
            "preset {preset:?}"
        );
        for item in &page.items {
            let raw = i128::from(stake) * 9_500 / i128::from(item.expected_value_cents);
            let capped = raw.min(8_000);
            assert_eq!(
                item.advisory_chance_bps,
                Some(i64::try_from(capped).expect("fits"))
            );
        }
    }

    // 50/50 preset includes all usable targets (even targets that preview
    // would reject) sorted by distance of capped chance from 5000.
    let page = world
        .upgrader_targets(None, &preset_request(UpgradePreset::FiftyFifty, 5_000))
        .expect("50/50 page");
    assert_eq!(page.total, 8);
    let expected_50: Vec<&str> = {
        let mut rows: Vec<(&str, i64, i64)> = entries
            .iter()
            .map(|(sku, _, _, price)| {
                let raw = i128::from(5_000_i64) * 9_500 / i128::from(*price);
                let capped = i64::try_from(raw.min(8_000)).expect("fits");
                (*sku, capped, *price)
            })
            .collect();
        rows.sort_by_key(|(sku, chance, price)| ((chance - 5_000).abs(), *price, sku.to_string()));
        rows.into_iter().map(|(sku, _, _)| sku).collect()
    };
    assert_eq!(
        page.items
            .iter()
            .map(|i| i.sku.as_str())
            .collect::<Vec<_>>(),
        expected_50
    );
    assert_eq!(page.items.first().expect("first").sku, "upg_t5");
    let capped = page
        .items
        .iter()
        .find(|i| i.sku == "upg_t1")
        .expect("upg_t1 present");
    assert_eq!(capped.advisory_chance_bps, Some(8_000));
    let low = page
        .items
        .iter()
        .find(|i| i.sku == "upg_t8")
        .expect("upg_t8 present");
    assert_eq!(low.advisory_chance_bps, Some(4));

    // Pagination cursor/limit and bounded total.
    let first = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                limit: Some(3),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("first page");
    assert_eq!(first.total, 8);
    assert_eq!(first.items.len(), 3);
    assert_eq!(first.next_cursor.as_deref(), Some("o:3"));
    let second = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                limit: Some(3),
                cursor: Some("o:3".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("second page");
    assert_eq!(second.total, 8);
    assert_eq!(second.items.len(), 3);
    assert_eq!(second.next_cursor.as_deref(), Some("o:6"));
    let third = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                limit: Some(3),
                cursor: Some("o:6".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("third page");
    assert_eq!(third.items.len(), 2);
    assert_eq!(third.next_cursor, None);
    let default_limit = world
        .upgrader_targets(None, &request)
        .expect("default limit");
    assert_eq!(default_limit.items.len(), 8);

    // Favorites: profile-scoped, anonymous always false and favorites_only
    // requires a profile.
    let favored = world
        .upgrader_targets(
            Some(&profile),
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("favored page");
    assert_eq!(
        favored
            .items
            .iter()
            .filter(|item| item.favorite)
            .map(|item| item.sku.as_str())
            .collect::<Vec<_>>(),
        vec!["upg_t3"]
    );
    let favorites_only = world
        .upgrader_targets(
            Some(&profile),
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                favorites_only: Some(true),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("favorites only");
    assert_eq!(favorites_only.total, 1);
    assert_eq!(favorites_only.items[0].sku, "upg_t3");
    assert!(favorites_only.items[0].favorite);
    let anonymous_favorites_only = world.upgrader_targets(
        None,
        &UpgraderTargetRequest {
            q: Some("upg_t".to_string()),
            favorites_only: Some(true),
            ..UpgraderTargetRequest::default()
        },
    );
    assert!(matches!(
        anonymous_favorites_only,
        Err(WorldError::InvalidGameRequest(_))
    ));
    let anonymous = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t3".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("anonymous");
    assert!(!anonymous.items[0].favorite);

    // Invalid bounds/cursor/preset/category/q.
    let invalid_requests = [
        UpgraderTargetRequest {
            limit: Some(0),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            limit: Some(51),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            cursor: Some("bad".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            cursor: Some("o:x".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            preset: Some(UpgradePreset::Multiplier2),
            stake_value_cents: None,
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            preset: Some(UpgradePreset::Multiplier2),
            stake_value_cents: Some(0),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            stake_value_cents: Some(-1),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            category: Some("cases_capsules".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            category: Some("keys".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            category: Some("not_a_category".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            min_value_cents: Some(-1),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            min_value_cents: Some(100),
            max_value_cents: Some(99),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            q: Some("x".repeat(200)),
            ..UpgraderTargetRequest::default()
        },
    ];
    for request in invalid_requests {
        let result = world.upgrader_targets(None, &request);
        assert!(
            matches!(result, Err(WorldError::InvalidGameRequest(_))),
            "expected invalid request for {request:?}, got {result:?}"
        );
    }

    // Pinned preset JSON strings and deny_unknown_fields.
    assert_eq!(
        serde_json::to_string(&UpgradePreset::Multiplier1_5).expect("json"),
        "\"x1_5\""
    );
    assert_eq!(
        serde_json::to_string(&UpgradePreset::Multiplier2).expect("json"),
        "\"x2\""
    );
    assert_eq!(
        serde_json::to_string(&UpgradePreset::Multiplier5).expect("json"),
        "\"x5\""
    );
    assert_eq!(
        serde_json::to_string(&UpgradePreset::Multiplier10).expect("json"),
        "\"x10\""
    );
    assert_eq!(
        serde_json::to_string(&UpgradePreset::FiftyFifty).expect("json"),
        "\"fifty_fifty\""
    );
    assert!(serde_json::from_str::<UpgraderTargetRequest>(r#"{"bogus":true}"#).is_err());
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before,
        "target search must not mutate"
    );
}

#[test]
fn target_search_uses_bounded_catalog_cache_and_meets_full_data_bound() {
    let (world, _profile) = full_world_at(5 * 3_600_000);
    assert_eq!(world.games_catalog.expected_premium_cache_len(), 0);
    let started = Instant::now();
    let page = world
        .upgrader_targets(None, &UpgraderTargetRequest::default())
        .expect("full target search");
    assert!(!page.items.is_empty());
    assert!(page.total > 1_000, "full target catalog loaded");
    let first_elapsed = started.elapsed();
    let computes_after_first = world.games_catalog.expected_premium_cache_computes();
    let len_after_first = world.games_catalog.expected_premium_cache_len();
    assert!(computes_after_first > 0);
    assert!(len_after_first > 0);
    assert!(len_after_first <= world.catalog.skus.len());
    assert!(computes_after_first <= len_after_first as u64);
    assert!(len_after_first <= usize::try_from(computes_after_first).unwrap_or(usize::MAX));

    // Second request with 50/50 preset and a positive advisory stake reuses
    // every cached `(sku, caps)` entry; no closed-form recomputation occurs.
    let started = Instant::now();
    let preset_page = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                preset: Some(UpgradePreset::FiftyFifty),
                stake_value_cents: Some(100_000),
                limit: Some(20),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("50/50 full target search");
    let second_elapsed = started.elapsed();
    assert_eq!(preset_page.items.len(), 20);
    assert!(
        preset_page
            .items
            .iter()
            .all(|item| item.advisory_chance_bps.is_some())
    );
    assert_eq!(
        world.games_catalog.expected_premium_cache_len(),
        len_after_first
    );
    assert_eq!(
        world.games_catalog.expected_premium_cache_computes(),
        computes_after_first
    );
    // Multiplier preset path also remains cache-only.
    let multiplier_page = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                preset: Some(UpgradePreset::Multiplier2),
                stake_value_cents: Some(100_000),
                limit: Some(20),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("x2 full target search");
    assert_eq!(multiplier_page.items.len(), 20);
    assert_eq!(
        world.games_catalog.expected_premium_cache_computes(),
        computes_after_first
    );
    eprintln!(
        "full target search first={first_elapsed:?} second={second_elapsed:?} cache_len={len_after_first} computes={computes_after_first}"
    );
    assert!(
        first_elapsed < Duration::from_secs(60),
        "full target search took {first_elapsed:?}"
    );
    assert!(
        second_elapsed < Duration::from_secs(5),
        "cached target search took {second_elapsed:?}"
    );
}

#[test]
fn preview_never_mutates_or_consumes_serial_or_rng() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 100_000);
    let stack_id = world
        .mint_stack(&profile, STAKE_STACK, 2, 20_000, "market", None, None)
        .expect("mint stack");
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;

    let valid = world
        .preview_upgrade(&profile, &single_request(2, TARGET_STACK_A))
        .expect("valid preview");
    assert!(valid.valid);
    let invalid = world
        .preview_upgrade(&profile, &single_request(2, "missing_target"))
        .expect("invalid preview");
    assert!(!invalid.valid);
    let _ = world
        .upgrader_targets(
            Some(&profile),
            &UpgraderTargetRequest {
                stake_value_cents: Some(10_000),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("targets");
    let _ = world
        .upgrader_targets(None, &UpgraderTargetRequest::default())
        .expect("anonymous targets");

    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);
    assert!(
        world
            .inventory
            .stacks
            .get(&stack_id)
            .is_some_and(|stack| stack.qty == 2 && stack.cost_basis_total_cents == 20_000)
    );
    assert!(world.games.profiles.is_empty());
    // Early infra errors are surfaced as errors, not business previews.
    assert_eq!(
        world
            .preview_upgrade("p_missing", &single_request(1, TARGET_STACK_A))
            .expect_err("missing profile"),
        WorldError::ProfileNotFound
    );
    world.profile_mut(&profile).expect("profile").retired = true;
    assert_eq!(
        world
            .preview_upgrade(&profile, &single_request(1, TARGET_STACK_A))
            .expect_err("retired profile"),
        WorldError::ProfileRetired
    );
    world.profile_mut(&profile).expect("profile").retired = false;
    world
        .attach_games_catalog_arc(Arc::new(engine::games::GamesCatalog::empty()))
        .expect("detach games");
    assert_eq!(
        world
            .preview_upgrade(&profile, &single_request(1, TARGET_STACK_A))
            .expect_err("games unavailable"),
        WorldError::GamesUnavailable
    );
}
