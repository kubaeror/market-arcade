//! Generated-agent identity content schema tests: committed pools validate,
//! pool mutations are rejected, and serde defaults keep legacy configs loading.

use std::collections::BTreeMap;
use std::path::PathBuf;

use domain::content::config::AgentIdentityConfig;
use domain::content::{
    AGENT_ARCHETYPES, AGENT_TEMPLATE_PLACEHOLDERS, CONTENT_FILES, MIN_ARCHETYPE_LABELS,
    MIN_BIO_TEMPLATES, MIN_FIRST_NAME_PARTS, MIN_NAME_PREFIXES, MIN_NAME_SUFFIXES,
    MIN_SECOND_NAME_PARTS, MIN_TAGLINE_TEMPLATES, MIN_TRAIT_VOCABULARY, parse_content,
};
use serde_json::json;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn content_texts() -> BTreeMap<String, String> {
    let dir = data_dir().join("content");
    CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let text = std::fs::read_to_string(dir.join(format!("{stem}.json")))
                .unwrap_or_else(|err| panic!("read {stem}.json: {err}"));
            (stem.to_string(), text)
        })
        .collect()
}

fn valid_fixture() -> AgentIdentityConfig {
    let names = |prefix: &str, count: usize| -> Vec<String> {
        (0..count)
            .map(|index| format!("{prefix}{:02}", index + 1))
            .collect()
    };
    let labels = |prefix: &str| -> Vec<String> {
        (0..MIN_ARCHETYPE_LABELS)
            .map(|index| format!("{prefix} Label {index}"))
            .collect()
    };
    let archetype_labels: BTreeMap<String, Vec<String>> = AGENT_ARCHETYPES
        .iter()
        .enumerate()
        .map(|(index, archetype)| {
            (
                (*archetype).to_owned(),
                labels(&format!("Desk{}", index + 1)),
            )
        })
        .collect();
    let templates = |prefix: &str, count: usize| -> Vec<String> {
        (0..count)
            .map(|index| format!("{prefix} {{name}} at {{archetype}} #{index}."))
            .collect()
    };
    AgentIdentityConfig {
        note: "Fixture identity pools for schema tests.".to_owned(),
        first_name_parts: names("Aston", MIN_FIRST_NAME_PARTS),
        second_name_parts: names("Barrow", MIN_SECOND_NAME_PARTS),
        name_prefixes: names("North", MIN_NAME_PREFIXES),
        name_suffixes: names("Capital", MIN_NAME_SUFFIXES),
        archetype_labels,
        bio_templates: templates("Bio for", MIN_BIO_TEMPLATES),
        tagline_templates: templates("Tagline for", MIN_TAGLINE_TEMPLATES),
        trait_vocabulary: (0..MIN_TRAIT_VOCABULARY)
            .map(|index| format!("trait_{:02}", index + 1))
            .collect(),
    }
}

fn assert_invalid(config: &AgentIdentityConfig, needle: &str) {
    let err = config.validate().expect_err("identity config must fail");
    let rendered = err.to_string();
    assert!(
        rendered.contains(needle),
        "expected error containing `{needle}`, got: {rendered}"
    );
}

#[test]
fn fixture_validates_required_pools_and_archetype_labels() {
    let config = valid_fixture();
    config.validate().expect("valid fixture");
    assert_eq!(config.first_name_parts.len(), MIN_FIRST_NAME_PARTS);
    assert_eq!(AGENT_ARCHETYPES.len(), 8);
    assert!(AGENT_ARCHETYPES.contains(&"analyst"));
    assert_eq!(config.archetype_labels.len(), AGENT_ARCHETYPES.len());
    assert_eq!(
        AGENT_TEMPLATE_PLACEHOLDERS,
        [
            "name",
            "archetype",
            "label",
            "category",
            "trait",
            "prefix",
            "suffix"
        ]
    );
}

#[test]
fn committed_content_pack_loads_and_validates_agent_identities() {
    let bundle = parse_content(&content_texts()).expect("committed content parses");
    let identities = &bundle.agent_identities;
    identities
        .validate()
        .expect("committed identities validate");
    assert!(identities.first_name_parts.len() >= MIN_FIRST_NAME_PARTS);
    assert!(identities.second_name_parts.len() >= MIN_SECOND_NAME_PARTS);
    assert!(identities.name_prefixes.len() >= MIN_NAME_PREFIXES);
    assert!(identities.name_suffixes.len() >= MIN_NAME_SUFFIXES);
    assert!(identities.bio_templates.len() >= MIN_BIO_TEMPLATES);
    assert!(identities.tagline_templates.len() >= MIN_TAGLINE_TEMPLATES);
    assert!(identities.trait_vocabulary.len() >= MIN_TRAIT_VOCABULARY);
    for archetype in AGENT_ARCHETYPES {
        let labels = identities
            .archetype_labels
            .get(archetype)
            .unwrap_or_else(|| panic!("missing archetype labels for {archetype}"));
        assert!(labels.len() >= MIN_ARCHETYPE_LABELS);
    }
    let analyst_labels = identities
        .archetype_labels
        .get("analyst")
        .expect("analyst label pool");
    assert!(analyst_labels.len() >= MIN_ARCHETYPE_LABELS);
    assert!(bundle.raw("agent_identities").is_some());
}

#[test]
fn missing_agent_identities_document_is_rejected() {
    let mut docs = content_texts();
    docs.remove("agent_identities");
    let err = parse_content(&docs).expect_err("missing identities rejected");
    assert!(err.to_string().contains("agent_identities.json"), "{err}");
}

#[test]
fn empty_and_small_pools_are_rejected() {
    let mut config = valid_fixture();
    config.first_name_parts.clear();
    assert_invalid(&config, "first_name_parts");

    let mut config = valid_fixture();
    config.second_name_parts.truncate(MIN_SECOND_NAME_PARTS - 1);
    assert_invalid(&config, "second_name_parts");

    let mut config = valid_fixture();
    config.name_prefixes.clear();
    assert_invalid(&config, "name_prefixes");

    let mut config = valid_fixture();
    config.name_suffixes.clear();
    assert_invalid(&config, "name_suffixes");

    let mut config = valid_fixture();
    config.bio_templates.truncate(MIN_BIO_TEMPLATES - 1);
    assert_invalid(&config, "bio_templates");

    let mut config = valid_fixture();
    config.tagline_templates.clear();
    assert_invalid(&config, "tagline_templates");

    let mut config = valid_fixture();
    config.trait_vocabulary.clear();
    assert_invalid(&config, "trait_vocabulary");
}

#[test]
fn duplicate_tokens_are_rejected_case_insensitively() {
    let mut config = valid_fixture();
    let duplicate = config.first_name_parts[0].to_lowercase();
    config.first_name_parts.push(duplicate);
    assert_invalid(&config, "duplicate");

    let mut config = valid_fixture();
    config
        .trait_vocabulary
        .push(config.trait_vocabulary[0].clone());
    assert_invalid(&config, "duplicate");

    let mut config = valid_fixture();
    let label = config
        .archetype_labels
        .get_mut("flipper")
        .expect("flipper labels");
    label.push(label[0].to_lowercase());
    assert_invalid(&config, "duplicate");
}

#[test]
fn banned_tokens_in_pools_and_templates_are_rejected() {
    let mut config = valid_fixture();
    config.first_name_parts[0] = "Idiot".to_owned();
    assert_invalid(&config, "banned");

    let mut config = valid_fixture();
    config
        .archetype_labels
        .get_mut("whale")
        .expect("whale labels")[0] = "Crypto Scam".to_owned();
    assert_invalid(&config, "banned");

    let mut config = valid_fixture();
    config.bio_templates[0] = "A total fraud runs {name}.".to_owned();
    assert_invalid(&config, "banned");
}

#[test]
fn unknown_template_placeholders_are_rejected() {
    let mut config = valid_fixture();
    config.bio_templates[0] = "Bio for {name} as {label} at {category}.".to_owned();
    config
        .validate()
        .expect("{label} is a canonical placeholder");

    let mut config = valid_fixture();
    config.bio_templates[0] = "Bio for {name} with {mystery}.".to_owned();
    assert_invalid(&config, "placeholder");

    let mut config = valid_fixture();
    config.tagline_templates[0] = "Tagline for {label} with {unknown_token}.".to_owned();
    assert_invalid(&config, "placeholder");

    let mut config = valid_fixture();
    config.bio_templates[0] = "Bio for {name} from {home}.".to_owned();
    assert_invalid(&config, "unknown placeholder `{home}`");
}

#[test]
fn non_ascii_and_unsafe_display_tokens_are_rejected() {
    let mut config = valid_fixture();
    config.first_name_parts[0] = "Zoë".to_owned();
    assert_invalid(&config, "ASCII");

    let mut config = valid_fixture();
    config.second_name_parts[0] = "Naïve".to_owned();
    assert_invalid(&config, "ASCII");

    let mut config = valid_fixture();
    config.trait_vocabulary[0] = "Trait With Spaces".to_owned();
    assert_invalid(&config, "trait_vocabulary");

    let mut config = valid_fixture();
    config.bio_templates[0] = "Bio with <b>HTML</b> {name}.".to_owned();
    assert_invalid(&config, "HTML");
}

#[test]
fn archetype_label_vocabulary_is_required_and_bounded() {
    let mut config = valid_fixture();
    config.archetype_labels.remove("whale");
    assert_invalid(&config, "whale");

    let mut config = valid_fixture();
    config.archetype_labels.remove("analyst");
    assert_invalid(&config, "analyst");

    let mut config = valid_fixture();
    config
        .archetype_labels
        .get_mut("analyst")
        .expect("analyst labels")
        .truncate(1);
    assert_invalid(&config, "analyst");

    let mut config = valid_fixture();
    config
        .archetype_labels
        .get_mut("sniper")
        .expect("sniper labels")
        .truncate(1);
    assert_invalid(&config, "sniper");

    let mut config = valid_fixture();
    config
        .archetype_labels
        .insert("unknown desk".to_owned(), vec!["One".to_owned()]);
    assert_invalid(&config, "archetype_labels");
}

#[test]
fn identity_config_serde_defaults_are_backward_compatible() {
    let config: AgentIdentityConfig =
        serde_json::from_value(json!({"note": "legacy config without pools"})).expect("defaults");
    assert_eq!(config.first_name_parts, Vec::<String>::new());
    assert_eq!(
        config.archetype_labels,
        BTreeMap::<String, Vec<String>>::new()
    );
    assert!(config.validate().is_err());

    let empty: AgentIdentityConfig = serde_json::from_value(json!({})).expect("empty defaults");
    assert_eq!(empty.note, String::new());
    assert_eq!(empty.trait_vocabulary, Vec::<String>::new());
}
