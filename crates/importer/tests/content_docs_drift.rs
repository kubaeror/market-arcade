//! Drift guard for `docs/CONTENT.md` against committed content data/schema
//! and the importer's documented vocabulary constants (B8-1).

use std::path::{Path, PathBuf};

use importer::content::generate::CONTENT_FILES;
use importer::content::{
    BOOM_EVENT_KINDS, CHOICE_EFFECT_KINDS, DIFFICULTIES, FIRM_ARCHETYPES, FLASH_EVENT_KINDS,
    MACRO_EVENT_KINDS, NEWS_CHANNELS, OBJECTIVE_KINDS, PATHS, PROMO_CAMPAIGN_KINDS,
    QUEST_CATEGORIES, REGIMES, RESET_GROUPS, REWARD_KINDS, VENUES, WALLETS, WORLD_EVENT_KINDS,
};
use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn content_doc() -> String {
    std::fs::read_to_string(repo_root().join("docs/CONTENT.md")).expect("read docs/CONTENT.md")
}

fn assert_documented(doc: &str, values: &[&str], label: &str) {
    let missing: Vec<&str> = values
        .iter()
        .copied()
        .filter(|value| !doc.contains(&format!("`{value}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/CONTENT.md is missing backticked {label} entries: {missing:?}"
    );
}

#[test]
fn content_docs_list_all_content_files_and_config_sections() {
    let doc = content_doc();

    assert_eq!(CONTENT_FILES.len(), 7);
    for file in CONTENT_FILES {
        assert!(
            doc.contains(file),
            "docs/CONTENT.md must document content file `{file}`"
        );
    }

    let config_text = std::fs::read_to_string(repo_root().join("data/content/config.json"))
        .expect("read data/content/config.json");
    let config: Value = serde_json::from_str(&config_text).expect("parse data/content/config.json");
    let config_object = config.as_object().expect("config.json must be an object");
    assert!(
        config_object.contains_key("units") && config_object.contains_key("comments"),
        "committed config must carry authoring sections units/comments"
    );
    let mut missing: Vec<&str> = config_object
        .keys()
        .map(String::as_str)
        .filter(|key| !doc.contains(&format!("`{key}`")))
        .collect();
    missing.sort_unstable();
    assert!(
        missing.is_empty(),
        "docs/CONTENT.md is missing committed config top-level section(s) as backticked keys: {missing:?}"
    );
}

#[test]
fn content_docs_list_vocabulary_constants() {
    let doc = content_doc();

    assert_documented(&doc, &OBJECTIVE_KINDS, "OBJECTIVE_KINDS");
    assert_documented(&doc, &REWARD_KINDS, "REWARD_KINDS");
    assert_documented(&doc, &CHOICE_EFFECT_KINDS, "CHOICE_EFFECT_KINDS");
    assert_documented(&doc, &VENUES, "VENUES");
    assert_documented(&doc, &WORLD_EVENT_KINDS, "WORLD_EVENT_KINDS");
    assert_documented(&doc, &FLASH_EVENT_KINDS, "FLASH_EVENT_KINDS");
    assert_documented(&doc, &MACRO_EVENT_KINDS, "MACRO_EVENT_KINDS");
    assert_documented(&doc, &BOOM_EVENT_KINDS, "BOOM_EVENT_KINDS");
    assert_documented(&doc, &PROMO_CAMPAIGN_KINDS, "PROMO_CAMPAIGN_KINDS");
    assert_documented(&doc, &FIRM_ARCHETYPES, "FIRM_ARCHETYPES");
    assert_documented(&doc, &REGIMES, "REGIMES");
    assert_documented(&doc, &NEWS_CHANNELS, "NEWS_CHANNELS");
    assert_documented(&doc, &PATHS, "PATHS");
    assert_documented(&doc, &DIFFICULTIES, "DIFFICULTIES");
    assert_documented(&doc, &WALLETS, "WALLETS");
    assert_documented(&doc, &QUEST_CATEGORIES, "QUEST_CATEGORIES");
    assert_documented(&doc, &RESET_GROUPS, "RESET_GROUPS");
}
