use super::*;

fn test_pools() -> AgentIdentityConfig {
    AgentIdentityConfig {
        note: "test".to_string(),
        first_name_parts: vec!["Alder".into(), "Bram".into(), "Celia".into()],
        second_name_parts: vec!["Ashby".into(), "Calder".into(), "Dunmore".into()],
        name_prefixes: vec!["North".into(), "Iron".into()],
        name_suffixes: vec!["Capital".into(), "Group".into()],
        archetype_labels: std::collections::BTreeMap::from([
            (
                "flipper".to_string(),
                vec!["Flip Desk".into(), "Turn Crew".into()],
            ),
            (
                "analyst".to_string(),
                vec!["Research Desk".into(), "Signal Office".into()],
            ),
        ]),
        bio_templates: vec![
            "{name} runs {label} across {category} using {trait}.".to_string(),
            "Founded as {label}, {name} reads {category} depth.".to_string(),
        ],
        tagline_templates: vec![
            "Measured {trait} flow in every {category} book.".to_string(),
            "{label} built on {category} patience.".to_string(),
        ],
        trait_vocabulary: vec![
            "patient_entry".into(),
            "fast_reaction".into(),
            "deep_liquidity".into(),
            "tight_spread".into(),
            "risk_averse".into(),
            "risk_seeking".into(),
            "momentum_reader".into(),
            "value_hunter".into(),
        ],
    }
}

#[test]
fn slugify_and_initials_are_ascii_safe() {
    assert_eq!(slugify("North Alder Capital"), "north-alder-capital");
    assert_eq!(slugify("  --  "), "agent");
    assert_eq!(initials_for("North Alder Capital", "flipper"), "NA");
    assert_eq!(initials_for("", "analyst"), "AN");
    assert!(name_is_safe("North Alder Capital"));
    assert!(!name_is_safe("North <Alder> Capital"));
    assert!(!name_is_safe("North Scam Capital"));
}

#[test]
fn generator_is_deterministic_and_bounded_under_collisions() {
    let pools = test_pools();
    let empty_ids = BTreeSet::new();
    let empty_names = BTreeSet::new();
    let empty_slugs = BTreeSet::new();
    let first = generate_agent_identity(
        7,
        "flipper",
        3,
        &pools,
        &empty_ids,
        &empty_names,
        &empty_slugs,
    );
    assert_eq!(first.id, "firm_flipper_3");
    assert!(name_is_safe(&first.name));
    assert!(!first.strategy_traits.is_empty());
    assert!(!first.home_categories.is_empty());
    assert!(
        first
            .slug
            .chars()
            .all(|ch| { ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_' })
    );

    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    for serial in 1..=32_u64 {
        let identity = generate_agent_identity(11, "flipper", serial, &pools, &ids, &names, &slugs);
        assert!(ids.insert(identity.id.clone()));
        assert!(names.insert(identity.name.to_ascii_lowercase()));
        assert!(slugs.insert(identity.slug.clone()));
    }
    assert_eq!(ids.len(), 32);
}
