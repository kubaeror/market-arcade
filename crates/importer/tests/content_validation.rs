//! Content validator tests: the committed content pack passes, deliberate
//! corruptions fail loudly, and generation is byte-for-byte deterministic.

use std::path::{Path, PathBuf};

use importer::content::generate::{CONTENT_FILES, generate_content};
use importer::content::validate::{
    MIN_CAMPAIGN_QUESTS, MIN_CONTACT_QUESTS, MIN_DAILY, MIN_LEGACY, MIN_TOTAL_QUESTS, MIN_WEEKLY,
    load_content, validate_bundle,
};
use importer::model::Catalog;
use importer::validate::load_catalog;

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn committed() -> (Catalog, importer::content::generate::ContentBundle) {
    let dir = data_dir();
    let catalog = load_catalog(&dir).unwrap();
    let bundle = load_content(&dir.join("content")).unwrap();
    (catalog, bundle)
}

fn assert_invalid(
    catalog: &Catalog,
    bundle: &importer::content::generate::ContentBundle,
    needle: &str,
) {
    let err = validate_bundle(catalog, bundle).unwrap_err();
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains(needle),
        "expected error containing `{needle}`, got: {rendered}"
    );
}

#[test]
fn committed_content_validates_with_required_counts() {
    let (catalog, bundle) = committed();
    let summary = validate_bundle(&catalog, &bundle).unwrap();
    let counts = &summary.quests;
    assert!(counts.total >= MIN_TOTAL_QUESTS);
    assert!(counts.campaign >= MIN_CAMPAIGN_QUESTS);
    assert!(counts.contact >= MIN_CONTACT_QUESTS);
    assert!(counts.weekly >= MIN_WEEKLY);
    assert!(counts.daily >= MIN_DAILY);
    assert!(counts.job >= 24);
    assert!(counts.armory >= 12);
    assert!(counts.legacy >= MIN_LEGACY);
    assert_eq!(summary.contacts, 12);
    assert_eq!(summary.perks, 60);
    assert_eq!(summary.paths, 4);
    assert_eq!(summary.world_events, 5);
    assert_eq!(summary.flash_events, 17);
    assert_eq!(summary.macro_events, 6);
    assert!(summary.titles >= 15);
    assert!(summary.prediction_templates >= 6);
    assert!(summary.rival_challenges >= 4);
    assert!(summary.office_themes >= 6);
    assert!(summary.analysts >= 4);
    assert_eq!(summary.league_divisions, 6);
    let firm_total: usize = summary.firms.values().sum();
    assert!((20..=40).contains(&firm_total));
    assert!(summary.campaign_quests_with_choices >= 8);
}

#[test]
fn duplicate_quest_id_is_rejected() {
    let (catalog, mut bundle) = committed();
    let first = bundle.quests.payload.quests[0].id.clone();
    bundle.quests.payload.quests[1].id = first;
    assert_invalid(&catalog, &bundle, "duplicate quest id");
}

#[test]
fn unknown_objective_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].objectives[0].kind = "steal_knife".to_owned();
    assert_invalid(&catalog, &bundle, "unknown objective kind");
}

#[test]
fn unknown_reward_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].rewards[0].kind = "pony".to_owned();
    assert_invalid(&catalog, &bundle, "unknown reward kind");
}

#[test]
fn missing_title_reward_reference_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].rewards[0].kind = "title".to_owned();
    bundle.quests.payload.quests[0].rewards[0].title_id = Some("title_nope".to_owned());
    assert_invalid(&catalog, &bundle, "missing title");
}

#[test]
fn missing_questline_milestone_is_rejected() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if quest.contact_questline.as_deref() == Some("mara_voss") && quest.milestone == Some(1) {
            quest.milestone = Some(4);
            quest.id.push_str("_x");
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "missing questline milestone");
}

#[test]
fn unknown_flag_in_choice_is_rejected() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| !quest.choices.is_empty())
        .unwrap();
    quest.choices[0].effects[0].kind = "set_flag".to_owned();
    quest.choices[0].effects[0].flag = Some("flag_not_declared".to_owned());
    assert_invalid(&catalog, &bundle, "undeclared flag");
}

#[test]
fn missing_capstone_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.paths[0].capstone_quest = "capstone_gone".to_owned();
    assert_invalid(&catalog, &bundle, "does not exist");
}

#[test]
fn unknown_contact_giver_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].giver = "mystery_person".to_owned();
    assert_invalid(&catalog, &bundle, "unknown giver");
}

#[test]
fn unknown_loot_sku_is_rejected() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if let Some(loot) = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
        {
            loot.sku = Some("sku-does-not-exist".to_owned());
            loot.category = None;
            loot.rarity = None;
            loot.base_id = None;
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "missing SKU");
}

#[test]
fn html_in_text_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].description = "Buy the <b>dip</b> now.".to_owned();
    assert_invalid(&catalog, &bundle, "must not contain HTML");
}

#[test]
fn missing_flash_event_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .events
        .payload
        .flash_events
        .retain(|event| event.kind != "streamer_hype");
    assert_invalid(
        &catalog,
        &bundle,
        "missing flash event kind `streamer_hype`",
    );
}

#[test]
fn config_tick_anchor_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.config.payload.clock.tick_ms = 123_456;
    assert_invalid(&catalog, &bundle, "tick_ms must be 300000");
}

#[test]
fn missing_contact_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .contacts
        .payload
        .contacts
        .retain(|contact| contact.id != "mara_voss");
    assert_invalid(&catalog, &bundle, "missing required contact `mara_voss`");
}

#[test]
fn too_few_weekly_templates_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .quests
        .payload
        .quests
        .retain(|quest| quest.category != "weekly");
    assert_invalid(&catalog, &bundle, "weekly templates 0 below minimum");
}

#[test]
fn office_economic_effect_must_be_none() {
    let (catalog, mut bundle) = committed();
    bundle.office.payload.economic_effect = "xp".to_owned();
    assert_invalid(&catalog, &bundle, "economic_effect must be `none`");
}

#[test]
fn template_placeholder_missing_from_vocabulary_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.news.wire_templates[0].template =
        "{handle} unboxed {nope} from {container}.".to_owned();
    assert_invalid(
        &catalog,
        &bundle,
        "missing from news.placeholder_vocabulary",
    );
}

#[test]
fn unused_vocabulary_entry_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .events
        .payload
        .news
        .placeholder_vocabulary
        .insert("{unused_token}".to_owned(), "Never rendered.".to_owned());
    assert_invalid(&catalog, &bundle, "never used by any template");
}

#[test]
fn flash_duration_range_must_be_positive_and_ascending() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.flash_events[0].duration_range_ms = vec![21_600_000, 3_600_000];
    assert_invalid(
        &catalog,
        &bundle,
        "duration range must be [positive min, larger max]",
    );
}

#[test]
fn armory_challenges_require_rotation_reset_group() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if quest.category == "armory" {
            quest.reset_group = None;
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "must reset with group `armory_rotation`");
}

#[test]
fn rival_challenge_category_must_be_catalog_id_or_any() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.rival_challenges[0].objective.category =
        Some("not_a_category".to_owned());
    assert_invalid(&catalog, &bundle, "references unknown category");
}

#[test]
fn prediction_close_before_resolve_must_be_positive() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.predictions[0].close_before_resolve_ms = 0;
    assert_invalid(
        &catalog,
        &bundle,
        "close_before_resolve_ms must be positive",
    );
}

#[test]
fn prediction_close_must_precede_minimum_window() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.predictions[0].close_before_resolve_ms = 86_400_000;
    assert_invalid(
        &catalog,
        &bundle,
        "close_before_resolve_ms must be shorter than the minimum window",
    );
}

#[test]
fn macro_duration_range_must_be_positive_and_ascending() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.macro_events[0].duration_range_ms = vec![0, 0];
    assert_invalid(
        &catalog,
        &bundle,
        "duration range must be [positive min, larger max]",
    );
}

#[test]
fn news_channel_metadata_is_checked() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.news.channels[0].name = String::new();
    assert_invalid(&catalog, &bundle, "news channel name must not be empty");
}

#[test]
fn generation_is_deterministic_and_matches_committed_files() {
    let dir = data_dir();
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("content");
    generate_content(&dir, &out).unwrap();
    let committed_dir = dir.join("content");
    for name in CONTENT_FILES {
        let generated = std::fs::read_to_string(out.join(name)).unwrap();
        let committed = std::fs::read_to_string(committed_dir.join(name)).unwrap();
        assert_eq!(
            generated, committed,
            "generated `{name}` differs from the committed file"
        );
    }
}
