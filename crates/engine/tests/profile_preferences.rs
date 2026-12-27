//! T25/T26 profile-scoped bulk presets and basket template preferences.
#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::Difficulty;
use engine::WorldError;
use engine::profile_preferences::{
    BASKET_TEMPLATES_MAX, BULK_PRESETS_MAX, BasketTemplate, BasketTemplateLeg, BulkPreset,
    BulkPresetKind, BulkPresetSort, BulkSortDir, ProfilePreferences, ProfilePreferencesPatch,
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

fn listing_preset(id: &str, name: &str) -> BulkPreset {
    BulkPreset {
        id: id.to_string(),
        name: name.to_string(),
        kind: BulkPresetKind::Listing,
        price_offset_bps: -250,
        sku_filters: vec!["crate-4669_stack".to_string()],
        group_qty_cap: 25,
        sort_by: BulkPresetSort::Value,
        sort_dir: BulkSortDir::Desc,
    }
}

fn template(id: &str, name: &str) -> BasketTemplate {
    BasketTemplate {
        id: id.to_string(),
        name: name.to_string(),
        legs: vec![BasketTemplateLeg {
            sku: "crate-4669_stack".to_string(),
            qty: 2,
            price_cents: 150,
        }],
    }
}

#[test]
fn profile_preferences_defaults_are_omitted_and_persist_roundtrip() {
    let (mut world, alice) = setup("Alice");
    assert_eq!(
        world.profile_preferences(&alice).expect("defaults"),
        ProfilePreferences::default()
    );
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let profile = snapshot["profiles"]
        .as_array()
        .and_then(|profiles| {
            profiles
                .iter()
                .find(|profile| profile["id"].as_str() == Some(alice.as_str()))
        })
        .expect("profile in snapshot");
    assert!(
        profile.get("preferences").is_none(),
        "default profile preferences must be omitted from snapshots"
    );

    let revision_before = world.revision;
    let updated = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: Some(1),
                bulk_presets: Some(vec![listing_preset("preset_1", "Quick cases")]),
                basket_templates: Some(vec![template("template_1", "Case run")]),
            },
        )
        .expect("update preferences");
    assert_eq!(updated.bulk_presets.len(), 1);
    assert_eq!(updated.bulk_presets[0].price_offset_bps, -250);
    assert_eq!(updated.basket_templates.len(), 1);
    assert_eq!(updated.basket_templates[0].legs[0].price_cents, 150);
    assert!(world.revision > revision_before);

    let loaded = world.profile_preferences(&alice).expect("stored");
    assert_eq!(loaded, updated);
    let snapshot = world.to_snapshot_value().expect("snapshot with prefs");
    let stored = &snapshot["profiles"][0]["preferences"];
    assert_eq!(stored["schema_version"], 1);
    assert_eq!(stored["bulk_presets"][0]["name"], "Quick cases");
    assert_eq!(
        stored["basket_templates"][0]["legs"][0]["sku"],
        "crate-4669_stack"
    );

    // Absent fields leave stored arrays unchanged; empty arrays clear them.
    let unchanged = world
        .update_profile_preferences(&alice, &ProfilePreferencesPatch::default())
        .expect("absent patch");
    assert_eq!(unchanged, loaded);
    let cleared = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: Some(Vec::new()),
                basket_templates: None,
            },
        )
        .expect("clear presets");
    assert!(cleared.bulk_presets.is_empty());
    assert_eq!(cleared.basket_templates.len(), 1);
}

#[test]
fn profile_preferences_validation_rejects_limits_shapes_and_unknown_skus() {
    let (mut world, alice) = setup("Alice");
    let revision_before = world.revision;

    // Too many presets.
    let too_many_presets: Vec<BulkPreset> = (0..=BULK_PRESETS_MAX)
        .map(|index| listing_preset(&format!("preset_{index}"), &format!("Preset {index}")))
        .collect();
    let err = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: Some(too_many_presets),
                basket_templates: None,
            },
        )
        .expect_err("preset cap");
    assert_eq!(err.code(), "invalid_profile_preferences");

    // Duplicate ids.
    let duplicate = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: Some(vec![
                    listing_preset("same", "One"),
                    listing_preset("same", "Two"),
                ]),
                basket_templates: None,
            },
        )
        .expect_err("duplicate ids");
    assert_eq!(duplicate.code(), "invalid_profile_preferences");
    let duplicate_name_case = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: Some(vec![
                    listing_preset("case_a", "Same Name"),
                    listing_preset("case_b", "same name"),
                ]),
                basket_templates: None,
            },
        )
        .expect_err("case-insensitive duplicate names");
    assert_eq!(duplicate_name_case.code(), "invalid_profile_preferences");

    // Price offset bounds, empty names, duplicate SKU filters.
    let mut bad_offset = listing_preset("bad_offset", "Bad");
    bad_offset.price_offset_bps = 5_001;
    let mut empty_name = listing_preset("empty_name", " ");
    empty_name.price_offset_bps = 0;
    let mut duplicate_filter = listing_preset("dup_filter", "Dup");
    duplicate_filter.sku_filters = vec!["crate-4669_stack".into(), "crate-4669_stack".into()];
    for preset in [bad_offset, empty_name, duplicate_filter] {
        let err = world
            .update_profile_preferences(
                &alice,
                &ProfilePreferencesPatch {
                    schema_version: None,
                    bulk_presets: Some(vec![preset]),
                    basket_templates: None,
                },
            )
            .expect_err("invalid preset");
        assert_eq!(err.code(), "invalid_profile_preferences");
    }

    // Unknown SKU filters and template legs.
    let mut unknown_filter = listing_preset("unknown_filter", "Unknown");
    unknown_filter.sku_filters = vec!["skin-does-not-exist_ft_normal".into()];
    let err = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: Some(vec![unknown_filter]),
                basket_templates: None,
            },
        )
        .expect_err("unknown filter sku");
    assert_eq!(err.code(), "invalid_profile_preferences");
    let mut unknown_leg = template("template_bad", "Bad leg");
    unknown_leg.legs[0].sku = "skin-does-not-exist_ft_normal".into();
    let err = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: None,
                basket_templates: Some(vec![unknown_leg]),
            },
        )
        .expect_err("unknown leg sku");
    assert_eq!(err.code(), "invalid_profile_preferences");

    // Too many templates and invalid price/qty.
    let too_many_templates: Vec<BasketTemplate> = (0..=BASKET_TEMPLATES_MAX)
        .map(|index| template(&format!("template_{index}"), &format!("Template {index}")))
        .collect();
    let err = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: None,
                basket_templates: Some(too_many_templates),
            },
        )
        .expect_err("template cap");
    assert_eq!(err.code(), "invalid_profile_preferences");
    let mut bad_leg = template("template_price", "Bad price");
    bad_leg.legs[0].price_cents = 0;
    let err = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: None,
                basket_templates: Some(vec![bad_leg]),
            },
        )
        .expect_err("zero price");
    assert_eq!(err.code(), "invalid_profile_preferences");

    // Schema version mismatch and malformed stored state.
    let err = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: Some(2),
                bulk_presets: None,
                basket_templates: None,
            },
        )
        .expect_err("bad schema");
    assert_eq!(err.code(), "invalid_profile_preferences");

    assert_eq!(
        world.revision, revision_before,
        "rejected updates do not mutate"
    );
    assert_eq!(
        world.profile_preferences(&alice).expect("defaults"),
        ProfilePreferences::default()
    );

    // Snapshots with malformed preferences are rejected by validation.
    let mut malformed = world.clone();
    malformed
        .profile_mut(&alice)
        .expect("profile")
        .preferences
        .bulk_presets
        .push(listing_preset("", "missing id"));
    let err = malformed
        .validate_invariants()
        .expect_err("malformed snapshot");
    assert!(matches!(err, WorldError::Snapshot(_)));
}

#[test]
fn profile_preferences_require_active_profile_and_bounded_payload() {
    let (mut world, alice) = setup("Alice");
    assert_eq!(
        world
            .profile_preferences("p_missing")
            .expect_err("unknown profile")
            .code(),
        "profile_not_found"
    );
    let mut many_filters = listing_preset("many_filters", "Many");
    many_filters.sku_filters = (0..30)
        .map(|index| format!("crate-{index}_stack"))
        .collect();
    let err = world
        .update_profile_preferences(
            &alice,
            &ProfilePreferencesPatch {
                schema_version: None,
                bulk_presets: Some(vec![many_filters]),
                basket_templates: None,
            },
        )
        .expect_err("filter cap");
    assert_eq!(err.code(), "invalid_profile_preferences");
}
