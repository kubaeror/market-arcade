//! Committed games artifact data-file test.
//!
//! Reads `data/games.json` and validates it against domain structural rules,
//! the committed catalog references and the committed content event policy.
//! The domain crate itself performs no filesystem I/O.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use domain::catalog::parse_catalog;
use domain::content::{CONTENT_FILES, parse_content};
use domain::games::{
    GAME_ACHIEVEMENT_COUNT, GAME_MISSIONS_PER_SEASON, GAME_PASS_TIER_COUNT, GAME_RARITY_TIERS,
    GAME_SEASON_COUNT, GAME_STANDARD_TOP_CHANCE_BPS, GameCaseFamily, PRICE_BASIS_LIVE_MEDIAN,
    event_tag_policy, parse_games_artifact, validate_games_artifact, validate_games_catalog_refs,
    validate_games_event_tags,
};

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// Returns the exact standard/seasonal rarity top-chance mapping.
fn rarity_top_chance(rarity: domain::games::GameCaseRarity) -> i64 {
    GAME_STANDARD_TOP_CHANCE_BPS
        .iter()
        .find(|(tier, _)| *tier == rarity)
        .map(|(_, bps)| *bps)
        .expect("rarity is present in the standard top-chance mapping")
}

#[test]
#[allow(clippy::too_many_lines)]
fn committed_games_json_parses_and_passes_domain_validation() {
    let dir = data_dir();
    let text = fs::read_to_string(dir.join("games.json")).expect("read committed games.json");
    let artifact = parse_games_artifact(&text).expect("committed games.json parses");
    validate_games_artifact(&artifact).expect("committed artifact passes domain validation");

    let catalog_text = fs::read_to_string(dir.join("catalog.json")).expect("read catalog.json");
    let catalog = parse_catalog(&catalog_text).expect("committed catalog parses");
    validate_games_catalog_refs(&artifact, &catalog)
        .expect("committed artifact catalog references resolve");

    let content_dir = dir.join("content");
    let documents: BTreeMap<String, String> = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let path = content_dir.join(format!("{stem}.json"));
            let document =
                fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {stem}.json: {err}"));
            (stem.to_owned(), document)
        })
        .collect();
    let content = parse_content(&documents).expect("committed content pack parses");
    let policy = event_tag_policy(&content).expect("event tag policy derives");
    validate_games_event_tags(&artifact, &policy)
        .expect("committed artifact event tags satisfy the content policy");

    assert_eq!(artifact.schema_version, 1);
    assert_eq!(artifact.games_version, "1.0.0");
    assert_eq!(artifact.seasons.len(), GAME_SEASON_COUNT);
    assert_eq!(
        artifact
            .seasons
            .iter()
            .map(|season| season.id.as_str())
            .collect::<Vec<_>>(),
        vec!["spring", "summer", "autumn", "winter"]
    );
    assert_eq!(artifact.cases.len(), 100);
    assert_eq!(artifact.game_titles.len(), 42);
    assert_eq!(artifact.pass_tiers.len(), GAME_PASS_TIER_COUNT);
    assert_eq!(
        artifact.missions.len(),
        GAME_SEASON_COUNT * GAME_MISSIONS_PER_SEASON
    );
    assert_eq!(artifact.achievements.len(), GAME_ACHIEVEMENT_COUNT);

    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut distinct_skus = BTreeSet::new();
    let mut family_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut standard_rarity_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut seasonal_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut event_by_season: BTreeMap<String, usize> = BTreeMap::new();
    let mut event_tags = 0_usize;
    let mut drop_entries = 0_usize;

    for (index, case) in artifact.cases.iter().enumerate() {
        assert_eq!(case.id, format!("gcase_{:04}", index + 1));
        assert!(ids.insert(case.id.clone()), "duplicate id {}", case.id);
        assert!(
            names.insert(case.name.clone()),
            "duplicate name {}",
            case.name
        );
        *family_counts.entry(case.family.as_str()).or_insert(0) += 1;
        if case.family == GameCaseFamily::Standard {
            *standard_rarity_counts
                .entry(case.rarity.as_str())
                .or_insert(0) += 1;
        }
        assert_eq!(case.price_basis, PRICE_BASIS_LIVE_MEDIAN);
        assert!(case.price_cents >= case.reference_ev_cents);
        assert!((8_500..=9_200).contains(&case.computed_rtp_bps));
        assert!((8_950..=9_200).contains(&case.target_rtp_bps));
        assert!((2..=24).contains(&case.drop_table.len()));
        if case.family == GameCaseFamily::Coinflip50_50 {
            assert_eq!(case.drop_table.len(), 2);
        }

        let mut probability_sum = 0_i64;
        let mut top_sum = 0_i64;
        let mut previous: Option<(i64, &str)> = None;
        for entry in &case.drop_table {
            assert!(entry.probability_bps > 0);
            probability_sum += entry.probability_bps;
            if entry.is_top_tier {
                top_sum += entry.probability_bps;
            }
            draft_canonical_sort_check(&mut previous, entry.probability_bps, entry.sku.as_str());
            distinct_skus.insert(entry.sku.clone());
            drop_entries += 1;
        }
        assert_eq!(
            probability_sum, 10_000,
            "case {} probabilities must sum to 10000",
            case.id
        );
        assert_eq!(
            top_sum, case.top_chance_bps,
            "case {} top_chance_bps must match top-tier sum",
            case.id
        );
        assert!(
            case.drop_table.iter().any(|entry| entry.is_top_tier),
            "case {} needs a top-tier entry",
            case.id
        );

        match case.family {
            GameCaseFamily::Standard | GameCaseFamily::Seasonal => {
                assert_eq!(case.top_chance_bps, rarity_top_chance(case.rarity));
            }
            GameCaseFamily::Chance1 => assert_eq!(case.top_chance_bps, 100),
            GameCaseFamily::Chance5 => assert_eq!(case.top_chance_bps, 500),
            GameCaseFamily::Chance10 => assert_eq!(case.top_chance_bps, 1_000),
            GameCaseFamily::Coinflip50_50 => {
                assert_eq!(case.top_chance_bps, 5_000);
                assert!(
                    case.drop_table
                        .iter()
                        .all(|entry| entry.probability_bps == 5_000)
                );
            }
            GameCaseFamily::Ultra0_1 => assert_eq!(case.top_chance_bps, 10),
        }

        if case.family == GameCaseFamily::Seasonal {
            let season_id = case.season_id.clone().expect("seasonal case season_id");
            *seasonal_counts.entry(season_id).or_insert(0) += 1;
        }
        if let Some(tag) = &case.event_tag {
            assert_eq!(case.family, GameCaseFamily::Seasonal);
            assert!(tag.starts_with("world_event:") || tag.starts_with("boom:"));
            let season_id = case.season_id.clone().expect("event case season_id");
            *event_by_season.entry(season_id).or_insert(0) += 1;
            event_tags += 1;
        }
    }

    assert_eq!(ids.len(), 100);
    assert_eq!(names.len(), 100);
    assert_eq!(drop_entries, 1_028);
    assert_eq!(distinct_skus.len(), 890);
    assert_eq!(
        family_counts,
        BTreeMap::from([
            ("chance_1", 14),
            ("chance_10", 12),
            ("chance_5", 12),
            ("coinflip_50_50", 8),
            ("seasonal", 20),
            ("standard", 24),
            ("ultra_0_1", 10),
        ])
    );
    let percentage_cases = family_counts
        .iter()
        .filter(|(family, _)| !matches!(**family, "standard" | "seasonal"))
        .map(|(_, count)| count)
        .sum::<usize>();
    assert_eq!(percentage_cases, 56);

    for rarity in GAME_RARITY_TIERS {
        assert_eq!(
            standard_rarity_counts.get(rarity.as_str()),
            Some(&4),
            "standard rarity {rarity:?} must have exactly 4 cases"
        );
    }
    for season in &artifact.seasons {
        assert_eq!(
            seasonal_counts.get(season.id.as_str()),
            Some(&5),
            "season {} must have 5 seasonal cases",
            season.id
        );
        assert!(
            event_by_season
                .get(season.id.as_str())
                .copied()
                .unwrap_or(0)
                <= 1
        );
    }
    assert!(event_tags <= 4);
    assert_eq!(event_tags, 4);

    let non_seasonal_always = artifact
        .cases
        .iter()
        .filter(|case| case.season_id.is_none() && case.event_tag.is_none())
        .count();
    for season in &artifact.seasons {
        let seasonal_always = artifact
            .cases
            .iter()
            .filter(|case| {
                case.season_id.as_deref() == Some(season.id.as_str()) && case.event_tag.is_none()
            })
            .count();
        let always = non_seasonal_always + seasonal_always;
        assert!(always >= 80, "only {always} cases always purchasable");
        assert_eq!(always, 84);
    }

    for sku in &distinct_skus {
        assert!(
            catalog.sku(sku).is_some(),
            "game drop SKU `{sku}` must resolve in committed catalog"
        );
    }
}

fn draft_canonical_sort_check<'a>(
    previous: &mut Option<(i64, &'a str)>,
    probability_bps: i64,
    sku: &'a str,
) {
    if let Some((previous_probability, previous_sku)) = *previous {
        assert!(
            previous_probability > probability_bps
                || (previous_probability == probability_bps && previous_sku < sku),
            "drop table must be sorted probability_bps desc then sku asc"
        );
    }
    *previous = Some((probability_bps, sku));
}
