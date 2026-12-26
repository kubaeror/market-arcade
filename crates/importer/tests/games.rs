//! Games artifact importer tests: blueprint hash/counts, deterministic
//! generation, economic bounds, validator mutation rejection, docs and gates.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use domain::content::{CONTENT_FILES, parse_content};
use domain::games::{
    AchievementCounter, GAME_RARITY_TIERS, GAME_STANDARD_TOP_CHANCE_BPS, GameCaseFamily,
    GameTitleKind, MissionCounter, PRICE_BASIS_LIVE_MEDIAN, PoolType, event_tag_policy,
    parse_games_artifact, validate_games_artifact, validate_games_catalog_refs,
    validate_games_event_tags,
};
use domain::pricebook::{PriceBook, validate_pricebook};
use engine::catalog_index::CatalogIndex;
use engine::games::value::{expected_intrinsic_sku_value_cents, usable_pricebook_reference_cents};
use importer::games::{
    BLUEPRINT_SHA256, GamesValidationSummary, generate_games_artifact, load_blueprint,
    validate_games_dir, validate_games_file, write_games_outputs,
};
use importer::validate::{load_catalog, load_pricebook_file};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn docs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs")
}

fn blueprint_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/games/blueprint.json")
}

fn curated_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn file_hash(path: &Path) -> String {
    sha256_hex(&fs::read(path).unwrap_or_else(|err| panic!("read {}: {err}", path.display())))
}

fn load_domain_content(dir: &Path) -> domain::content::ContentBundle {
    let mut documents = BTreeMap::new();
    for stem in CONTENT_FILES {
        let path = dir.join("content").join(format!("{stem}.json"));
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
        documents.insert(stem.to_string(), text);
    }
    parse_content(&documents).expect("content parses under domain schema")
}

fn make_temp_data_dir() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    fs::create_dir_all(&data).expect("create temp data dir");
    let source = data_dir();
    symlink(source.join("catalog.json"), data.join("catalog.json")).expect("symlink catalog");
    symlink(source.join("pricebook.json"), data.join("pricebook.json")).expect("symlink pricebook");
    symlink(source.join("content"), data.join("content")).expect("symlink content");
    let docs = tmp.path().join("docs");
    (tmp, data, docs)
}

fn committed_artifact() -> domain::games::GamesArtifact {
    let text = fs::read_to_string(data_dir().join("games.json")).expect("read games.json");
    parse_games_artifact(&text).expect("games.json parses")
}

fn case_mut<'a>(root: &'a mut Value, case_id: &str) -> &'a mut Value {
    root["cases"]
        .as_array_mut()
        .expect("cases array")
        .iter_mut()
        .find(|case| case["id"].as_str() == Some(case_id))
        .unwrap_or_else(|| panic!("case {case_id} not found"))
}

fn mutation_error(data_dir: &Path, value: &Value) -> String {
    let tmp = tempdir().expect("tempdir");
    let path = tmp.path().join("games.json");
    fs::write(
        &path,
        serde_json::to_string_pretty(value).expect("serialize"),
    )
    .expect("write");
    let err = validate_games_file(data_dir, &path).expect_err("mutated artifact must fail");
    format!("{err:#}")
}

fn assert_mutation_rejected(data_dir: &Path, value: &Value, needle: &str) {
    let rendered = mutation_error(data_dir, value);
    assert!(
        rendered.contains(needle),
        "expected error containing `{needle}`, got: {rendered}"
    );
}

#[test]
fn blueprint_copy_hash_and_counts() {
    let path = blueprint_path();
    let bytes = fs::read(&path).expect("read blueprint copy");
    assert_eq!(sha256_hex(&bytes), BLUEPRINT_SHA256);
    let blueprint = load_blueprint(None).expect("embedded blueprint loads");
    let from_file = load_blueprint(Some(&path)).expect("file blueprint loads");
    assert_eq!(blueprint, from_file);
    assert_eq!(blueprint.schema_version, 1);
    assert_eq!(blueprint.games_version, "1.0.0");
    assert_eq!(blueprint.generated_at, "2026-12-24T00:00:00Z");
    assert_eq!(blueprint.seasons.len(), 4);
    assert_eq!(
        blueprint
            .seasons
            .iter()
            .map(|season| season.id.as_str())
            .collect::<Vec<_>>(),
        vec!["spring", "summer", "autumn", "winter"]
    );
    assert_eq!(blueprint.cases.len(), 100);
    let mut names = BTreeSet::new();
    for (index, case) in blueprint.cases.iter().enumerate() {
        assert_eq!(case.id, format!("gcase_{:04}", index + 1));
        assert!(
            names.insert(case.name.as_str()),
            "duplicate name {}",
            case.name
        );
    }
    let entries: usize = blueprint
        .cases
        .iter()
        .map(|case| case.drop_table.len())
        .sum();
    assert_eq!(entries, 1_028);
    let distinct: BTreeSet<&str> = blueprint
        .cases
        .iter()
        .flat_map(|case| case.drop_table.iter().map(|entry| entry.sku.as_str()))
        .collect();
    assert_eq!(distinct.len(), 890);
    let percentage = blueprint
        .cases
        .iter()
        .filter(|case| {
            !matches!(
                case.family,
                GameCaseFamily::Standard | GameCaseFamily::Seasonal
            )
        })
        .count();
    assert_eq!(percentage, 56);
}

#[test]
fn generate_games_matches_committed_byte_for_byte_on_rerun() {
    let source = data_dir();
    let watched = [
        source.join("catalog.json"),
        source.join("pricebook.json"),
        source.join("games.json"),
    ];
    let content_paths: Vec<PathBuf> = CONTENT_FILES
        .iter()
        .map(|stem| source.join("content").join(format!("{stem}.json")))
        .collect();
    let before: Vec<String> = watched
        .iter()
        .chain(content_paths.iter())
        .map(|path| file_hash(path))
        .collect();

    let (_tmp1, data1, docs1) = make_temp_data_dir();
    let (_tmp2, data2, docs2) = make_temp_data_dir();
    let summary1 = write_games_outputs(&data1, &docs1, None).expect("first generation");
    let summary2 = write_games_outputs(&data2, &docs2, None).expect("second generation");
    assert_eq!(summary1, summary2);
    assert_eq!(summary1.cases, 100);
    assert_eq!(summary1.percentage_bases, 56);

    let committed_games = fs::read(source.join("games.json")).expect("committed games.json");
    let committed_docs = fs::read(docs_dir().join("GAMES.md")).expect("committed GAMES.md");
    let generated_games_1 = fs::read(data1.join("games.json")).expect("generated games 1");
    let generated_games_2 = fs::read(data2.join("games.json")).expect("generated games 2");
    let generated_docs_1 = fs::read(docs1.join("GAMES.md")).expect("generated docs 1");
    let generated_docs_2 = fs::read(docs2.join("GAMES.md")).expect("generated docs 2");
    assert_eq!(generated_games_1, generated_games_2);
    assert_eq!(generated_docs_1, generated_docs_2);
    assert_eq!(generated_games_1, committed_games);
    assert_eq!(generated_docs_1, committed_docs);
    assert!(committed_games.ends_with(b"\n"));
    assert!(committed_docs.ends_with(b"\n"));

    let after: Vec<String> = watched
        .iter()
        .chain(content_paths.iter())
        .map(|path| file_hash(path))
        .collect();
    assert_eq!(before, after);
}

#[test]
#[allow(clippy::too_many_lines)]
fn artifact_counts_and_economic_bounds_match_blueprint() {
    let source = data_dir();
    let artifact = committed_artifact();
    validate_games_artifact(&artifact).expect("domain validation");
    let catalog = load_catalog(&source).expect("load catalog");
    let pricebook = load_pricebook_file(&source.join("pricebook.json")).expect("load pricebook");
    validate_pricebook(&pricebook).expect("pricebook valid");
    validate_games_catalog_refs(&artifact, &catalog).expect("catalog refs valid");
    let content = load_domain_content(&source);
    let policy = event_tag_policy(&content).expect("event policy");
    validate_games_event_tags(&artifact, &policy).expect("event tags valid");

    assert_eq!(artifact.games_version, "1.0.0");
    assert_eq!(artifact.schema_version, 1);
    assert_eq!(artifact.seasons.len(), 4);
    assert_eq!(artifact.cases.len(), 100);
    assert_eq!(artifact.game_titles.len(), 42);
    assert_eq!(artifact.pass_tiers.len(), 10);
    assert_eq!(artifact.missions.len(), 20);
    assert_eq!(artifact.achievements.len(), 12);
    assert_eq!(
        artifact
            .game_titles
            .iter()
            .filter(|title| title.kind == GameTitleKind::Title)
            .count(),
        10
    );
    assert_eq!(
        artifact
            .game_titles
            .iter()
            .filter(|title| title.kind == GameTitleKind::Badge)
            .count(),
        32
    );
    assert_eq!(
        artifact
            .missions
            .iter()
            .filter(|m| m.season_id == "spring")
            .count(),
        5
    );
    assert_eq!(
        artifact
            .missions
            .iter()
            .filter(|m| m.season_id == "summer")
            .count(),
        5
    );
    assert_eq!(
        artifact
            .missions
            .iter()
            .filter(|m| m.season_id == "autumn")
            .count(),
        5
    );
    assert_eq!(
        artifact
            .missions
            .iter()
            .filter(|m| m.season_id == "winter")
            .count(),
        5
    );
    assert_eq!(
        artifact
            .pass_tiers
            .iter()
            .map(|tier| tier.xp_required)
            .collect::<Vec<_>>(),
        vec![100, 250, 450, 700, 1_000, 1_400, 1_900, 2_500, 3_200, 4_000]
    );
    let mission_bank = [
        (MissionCounter::CasesOpened, 25, 200),
        (MissionCounter::KnifeOnlyCasesOpened, 3, 300),
        (MissionCounter::UpgradeWins, 3, 300),
        (MissionCounter::BattleWins, 3, 400),
        (MissionCounter::UnderdogWins, 1, 500),
    ];
    for season in ["spring", "summer", "autumn", "winter"] {
        for (counter, target, xp) in mission_bank {
            let mission = artifact
                .missions
                .iter()
                .find(|mission| {
                    mission.season_id == season
                        && mission.id == format!("game_mission_{season}_{}", counter.as_str())
                })
                .expect("mission exists");
            assert_eq!(mission.counter, counter);
            assert_eq!(mission.target, target);
            assert_eq!(mission.xp_reward, xp);
            assert_eq!(
                mission.title_id,
                format!("game_mission_title_{season}_{}", counter.as_str())
            );
        }
    }
    assert_eq!(
        artifact
            .achievements
            .iter()
            .find(|a| a.id == "games_high_value_pull")
            .unwrap()
            .counter,
        AchievementCounter::LargestPullValueCents
    );
    assert_eq!(
        artifact
            .achievements
            .iter()
            .find(|a| a.id == "games_high_value_pull")
            .unwrap()
            .threshold,
        100_000
    );

    let mut family_counts = BTreeMap::new();
    for case in &artifact.cases {
        *family_counts.entry(case.family).or_insert(0_usize) += 1;
    }
    assert_eq!(family_counts[&GameCaseFamily::Standard], 24);
    assert_eq!(family_counts[&GameCaseFamily::Seasonal], 20);
    assert_eq!(family_counts[&GameCaseFamily::Chance1], 14);
    assert_eq!(family_counts[&GameCaseFamily::Chance5], 12);
    assert_eq!(family_counts[&GameCaseFamily::Chance10], 12);
    assert_eq!(family_counts[&GameCaseFamily::Coinflip50_50], 8);
    assert_eq!(family_counts[&GameCaseFamily::Ultra0_1], 10);

    let mut standard_rarity = BTreeMap::new();
    let mut standard_pool = BTreeMap::new();
    for case in artifact
        .cases
        .iter()
        .filter(|case| case.family == GameCaseFamily::Standard)
    {
        *standard_rarity.entry(case.rarity).or_insert(0_usize) += 1;
        *standard_pool.entry(case.pool_type).or_insert(0_usize) += 1;
    }
    for rarity in GAME_RARITY_TIERS {
        assert_eq!(standard_rarity.get(&rarity), Some(&4), "rarity {rarity:?}");
    }
    assert_eq!(standard_pool.get(&PoolType::KnifeOnly), Some(&4));
    assert_eq!(standard_pool.get(&PoolType::GloveOnly), Some(&3));
    assert_eq!(standard_pool.get(&PoolType::StickerOnly), Some(&3));
    assert_eq!(standard_pool.get(&PoolType::AgentOnly), Some(&2));
    assert_eq!(standard_pool.get(&PoolType::CharmOnly), Some(&1));
    assert_eq!(standard_pool.get(&PoolType::WeaponOnly), Some(&6));
    assert_eq!(standard_pool.get(&PoolType::Mixed), Some(&5));

    let percentage = artifact
        .cases
        .iter()
        .filter(|case| {
            !matches!(
                case.family,
                GameCaseFamily::Standard | GameCaseFamily::Seasonal
            )
        })
        .count();
    assert_eq!(percentage, 56);
    let mut seasonal_counts = BTreeMap::new();
    let mut event_tags = 0_usize;
    let mut event_tags_per_season = BTreeMap::new();
    for case in &artifact.cases {
        if case.family == GameCaseFamily::Seasonal {
            *seasonal_counts
                .entry(case.season_id.as_deref().unwrap())
                .or_insert(0_usize) += 1;
        }
        if let Some(tag) = case.event_tag.as_deref() {
            event_tags += 1;
            assert_eq!(case.family, GameCaseFamily::Seasonal);
            assert!(tag.starts_with("world_event:") || tag.starts_with("boom:"));
            *event_tags_per_season
                .entry(case.season_id.as_deref().unwrap())
                .or_insert(0_usize) += 1;
        }
    }
    for season in &artifact.seasons {
        assert_eq!(seasonal_counts.get(season.id.as_str()), Some(&5));
        assert!(
            event_tags_per_season
                .get(season.id.as_str())
                .copied()
                .unwrap_or(0)
                <= 1
        );
    }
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
        assert!(always >= 80, "always purchasable {always} < 80");
        assert_eq!(always, 84);
    }

    let index = CatalogIndex::from_catalog(&catalog);
    let mut distinct = BTreeSet::new();
    let mut weighted_cache: BTreeMap<String, i64> = BTreeMap::new();
    let mut total_entries = 0_usize;
    for case in &artifact.cases {
        assert_eq!(case.price_basis, PRICE_BASIS_LIVE_MEDIAN);
        let mut top_min = i64::MAX;
        let mut non_top_max = i64::MIN;
        let mut weighted = 0_i128;
        for entry in &case.drop_table {
            total_entries += 1;
            distinct.insert(entry.sku.clone());
            let meta = index.sku(&entry.sku).expect("sku in catalog index");
            let reference = usable_pricebook_reference_cents(&pricebook, meta)
                .unwrap_or_else(|| panic!("no usable reference for {}", entry.sku));
            assert!(reference > 0);
            let value = *weighted_cache.entry(entry.sku.clone()).or_insert_with(|| {
                expected_intrinsic_sku_value_cents(
                    &index,
                    &content.config.crafting,
                    &entry.sku,
                    reference,
                )
                .expect("expected value")
            });
            assert!(value > 0);
            weighted += i128::from(entry.probability_bps) * i128::from(value);
            if entry.is_top_tier {
                top_min = top_min.min(value);
            } else {
                non_top_max = non_top_max.max(value);
            }
        }
        assert!(
            top_min > non_top_max,
            "top separation failed for {}",
            case.id
        );
        let reference_ev = i64::try_from(weighted / 10_000).expect("ev i64");
        assert_eq!(
            case.reference_ev_cents, reference_ev,
            "ev drift for {}",
            case.id
        );
        let target = i128::from(case.target_rtp_bps);
        let expected_price =
            i64::try_from((i128::from(reference_ev) * 10_000 + target - 1) / target)
                .expect("price i64");
        assert_eq!(case.price_cents, expected_price);
        let expected_rtp =
            i64::try_from(i128::from(reference_ev) * 10_000 / i128::from(case.price_cents))
                .expect("rtp i64");
        assert_eq!(case.computed_rtp_bps, expected_rtp);
        match case.family {
            GameCaseFamily::Standard | GameCaseFamily::Seasonal => {
                let expected = GAME_STANDARD_TOP_CHANCE_BPS
                    .iter()
                    .find(|(rarity, _)| *rarity == case.rarity)
                    .map(|(_, bps)| *bps)
                    .expect("rarity mapping");
                assert_eq!(case.top_chance_bps, expected);
            }
            GameCaseFamily::Chance1 => assert_eq!(case.top_chance_bps, 100),
            GameCaseFamily::Chance5 => assert_eq!(case.top_chance_bps, 500),
            GameCaseFamily::Chance10 => assert_eq!(case.top_chance_bps, 1_000),
            GameCaseFamily::Coinflip50_50 => {
                assert_eq!(case.top_chance_bps, 5_000);
                assert_eq!(case.drop_table.len(), 2);
                assert!(
                    case.drop_table
                        .iter()
                        .all(|entry| entry.probability_bps == 5_000)
                );
            }
            GameCaseFamily::Ultra0_1 => assert_eq!(case.top_chance_bps, 10),
        }
    }
    assert_eq!(total_entries, 1_028);
    assert_eq!(distinct.len(), 890);
    let min_price = artifact
        .cases
        .iter()
        .map(|case| case.price_cents)
        .min()
        .unwrap();
    let max_price = artifact
        .cases
        .iter()
        .map(|case| case.price_cents)
        .max()
        .unwrap();
    let min_rtp = artifact
        .cases
        .iter()
        .map(|case| case.computed_rtp_bps)
        .min()
        .unwrap();
    let max_rtp = artifact
        .cases
        .iter()
        .map(|case| case.computed_rtp_bps)
        .max()
        .unwrap();
    assert_eq!(min_price, 28);
    assert_eq!(max_price, 17_996);
    assert_eq!(min_rtp, 8_846);
    assert_eq!(max_rtp, 9_200);
    assert!(min_rtp >= 8_500 && max_rtp <= 9_200);
    for case in artifact.cases.iter().filter(|case| {
        matches!(
            case.family,
            GameCaseFamily::Standard | GameCaseFamily::Seasonal
        )
    }) {
        let expected = GAME_STANDARD_TOP_CHANCE_BPS
            .iter()
            .find(|(rarity, _)| *rarity == case.rarity)
            .map(|(_, bps)| *bps)
            .unwrap();
        assert_eq!(case.top_chance_bps, expected);
    }
}

#[test]
fn validate_games_rejects_souvenir_only_skus_in_pools() {
    let source = data_dir();
    let committed_text = fs::read_to_string(source.join("games.json")).expect("games.json");
    let mut value: Value = serde_json::from_str(&committed_text).expect("games JSON value");
    let case = case_mut(&mut value, "gcase_0010");
    let drop_table = case["drop_table"].as_array_mut().expect("drop table");
    let entry = drop_table
        .iter_mut()
        .find(|entry| entry["sku"] == json!("sticker-3410_stack"))
        .expect("replacement sticker entry");
    entry["sku"] = json!("sticker-306_stack");
    let error = mutation_error(&source, &value);
    assert!(
        error.contains("souvenir-only"),
        "expected souvenir-only rejection, got: {error}"
    );
}

#[test]
fn validate_games_rejects_souvenir_only_skus_in_hero_skus() {
    let source = data_dir();
    let committed_text = fs::read_to_string(source.join("games.json")).expect("games.json");
    let mut value: Value = serde_json::from_str(&committed_text).expect("games JSON value");
    let case = case_mut(&mut value, "gcase_0010");
    // Domain validation requires hero SKUs to appear in the case drop_table,
    // so the mutation seeds the souvenir-only sticker in both pools; the
    // validator must reject the artifact for the souvenir-only SKU reference.
    let drop_table = case["drop_table"].as_array_mut().expect("drop table");
    let entry = drop_table
        .iter_mut()
        .find(|entry| entry["sku"] == json!("sticker-3410_stack"))
        .expect("replacement sticker entry");
    entry["sku"] = json!("sticker-306_stack");
    case["theme"]["hero_skus"] = json!(["sticker-306_stack"]);
    let error = mutation_error(&source, &value);
    assert!(
        error.contains("souvenir-only") && error.contains("sticker-306_stack"),
        "expected souvenir-only hero_skus rejection, got: {error}"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn validate_games_accepts_committed_artifact_and_rejects_mutations() {
    let source = data_dir();
    let summary =
        validate_games_file(&source, &source.join("games.json")).expect("committed valid");
    assert_eq!(summary.cases, 100);
    assert_eq!(summary.distinct_skus, 890);

    let committed_text = fs::read_to_string(source.join("games.json")).expect("games.json");
    let committed: Value = serde_json::from_str(&committed_text).expect("games json value");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["drop_table"][0]["probability_bps"] = 2087.into();
    assert_mutation_rejected(&source, &value, "probability_bps sum");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["drop_table"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    assert_mutation_rejected(&source, &value, "canonically sorted");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["family"] = "chance_1".into();
    assert_mutation_rejected(&source, &value, "family count for standard is 23");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["rarity"] = "uncommon".into();
    assert_mutation_rejected(&source, &value, "standard rarity count for common is 3");

    // Standard rarity top-chance drift with a consistent table sum: common
    // 250 -> 100 while adding 150 bps to the first non-top outcome.
    let mut value = committed.clone();
    {
        let case = case_mut(&mut value, "gcase_0001");
        case["top_chance_bps"] = 100.into();
        let table = case["drop_table"].as_array_mut().unwrap();
        let top = table
            .iter_mut()
            .find(|entry| entry["is_top_tier"] == Value::Bool(true))
            .unwrap();
        assert_eq!(top["probability_bps"], 250);
        top["probability_bps"] = 100.into();
        let first_non_top = table
            .iter_mut()
            .find(|entry| entry["is_top_tier"] == Value::Bool(false))
            .unwrap();
        assert_eq!(first_non_top["probability_bps"], 2088);
        first_non_top["probability_bps"] = 2238.into();
    }
    assert_mutation_rejected(
        &source,
        &value,
        "rarity top_chance_bps is 100, expected 250",
    );

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["price_basis"] = "seed_price_cents".into();
    assert_mutation_rejected(&source, &value, "price_basis");

    let catalog = load_catalog(&source).expect("load catalog");
    let vanilla_knife = catalog
        .skus
        .iter()
        .find(|sku| {
            !sku.stackable
                && sku.min_float_micro.is_none()
                && sku.max_float_micro.is_none()
                && sku.category == "knives"
        })
        .expect("vanilla knife sku");
    let mut value = committed.clone();
    {
        let case = case_mut(&mut value, "gcase_0001");
        let hero_skus: BTreeSet<String> = case["theme"]["hero_skus"]
            .as_array()
            .unwrap()
            .iter()
            .map(|sku| sku.as_str().unwrap().to_string())
            .collect();
        let table = case["drop_table"].as_array_mut().unwrap();
        let entry = table
            .iter_mut()
            .find(|entry| {
                entry["is_top_tier"] == Value::Bool(false)
                    && !hero_skus.contains(entry["sku"].as_str().unwrap())
            })
            .unwrap();
        entry["sku"] = vanilla_knife.id.clone().into();
    }
    assert_mutation_rejected(&source, &value, "vanilla/no-float unique SKU");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["reference_ev_cents"] = 5_351.into();
    assert_mutation_rejected(&source, &value, "computed_rtp_bps");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["price_cents"] = 6_012.into();
    assert_mutation_rejected(&source, &value, "computed_rtp_bps");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["computed_rtp_bps"] = 9_050.into();
    assert_mutation_rejected(&source, &value, "computed_rtp_bps");

    // Rebuild a clean canonical 3-entry coinflip table.
    let mut value = committed.clone();
    {
        let coinflip_id = committed["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["family"] == "coinflip_50_50")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let other_sku = committed["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| case["family"] != "coinflip_50_50")
            .flat_map(|case| case["drop_table"].as_array().unwrap().iter())
            .map(|entry| entry["sku"].as_str().unwrap().to_string())
            .find(|sku| {
                !committed["cases"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|case| case["id"].as_str() == Some(coinflip_id.as_str()))
                    .unwrap()["drop_table"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|entry| entry["sku"].as_str() == Some(sku.as_str()))
            })
            .unwrap();
        let case = case_mut(&mut value, &coinflip_id);
        let original = case["drop_table"].as_array().unwrap().clone();
        let mut first = original[0].clone();
        first["probability_bps"] = 4_000.into();
        first["is_top_tier"] = false.into();
        let mut second = original[1].clone();
        second["probability_bps"] = 3_500.into();
        second["is_top_tier"] = true.into();
        let third = serde_json::json!({
            "sku": other_sku,
            "probability_bps": 2_500,
            "is_top_tier": false
        });
        let mut entries = vec![first, second, third];
        entries.sort_by(|left, right| {
            let left_prob = left["probability_bps"].as_i64().unwrap();
            let right_prob = right["probability_bps"].as_i64().unwrap();
            right_prob.cmp(&left_prob).then_with(|| {
                left["sku"]
                    .as_str()
                    .unwrap()
                    .cmp(right["sku"].as_str().unwrap())
            })
        });
        case["drop_table"] = Value::Array(entries);
        case["top_chance_bps"] = 3_500.into();
        case["theme"]["hero_skus"] = serde_json::json!([original[0]["sku"].as_str().unwrap()]);
    }
    assert_mutation_rejected(&source, &value, "must have exactly 2 entries");

    let mut value = committed.clone();
    {
        let coinflip_id = committed["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["family"] == "coinflip_50_50")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let case = case_mut(&mut value, &coinflip_id);
        let entries = case["drop_table"].as_array_mut().unwrap();
        entries[0]["probability_bps"] = 2_500.into();
        entries[1]["probability_bps"] = 2_500.into();
    }
    assert_mutation_rejected(&source, &value, "probability_bps sum");

    let mut value = committed.clone();
    {
        let coinflip_id = committed["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["family"] == "coinflip_50_50")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let case = case_mut(&mut value, &coinflip_id);
        let entries = case["drop_table"].as_array_mut().unwrap();
        entries[0]["probability_bps"] = 7_500.into();
        entries[1]["probability_bps"] = 2_500.into();
        entries[1]["is_top_tier"] = true.into();
        entries[1]["probability_bps"] = 2_500.into();
        entries[0]["is_top_tier"] = false.into();
        case["top_chance_bps"] = 2_500.into();
    }
    assert_mutation_rejected(
        &source,
        &value,
        "must have exactly 2 entries of 5000 bps each",
    );

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0001")["event_tag"] = "world_event:major".into();
    assert_mutation_rejected(&source, &value, "only allowed on seasonal cases");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0029")["event_tag"] = "world_event:weekly_reset".into();
    assert_mutation_rejected(&source, &value, "not an allowed long-lived event tag");

    let mut value = committed.clone();
    case_mut(&mut value, "gcase_0029")["event_tag"] = "world_event:nonexistent_kind".into();
    assert_mutation_rejected(&source, &value, "not an allowed long-lived event tag");

    let mut value = committed.clone();
    value["missions"].as_array_mut().unwrap().remove(0);
    assert_mutation_rejected(&source, &value, "mission count is 4, expected 5");

    let mut value = committed.clone();
    value["pass_tiers"].as_array_mut().unwrap().remove(0);
    assert_mutation_rejected(&source, &value, "pass tiers count is 9, expected 10");

    // PriceBook live-listing eligibility: replace one used SKU's live entry
    // with a suggested-only entry and then remove another used entry.
    let pricebook = load_pricebook_file(&source.join("pricebook.json")).expect("pricebook");
    let target_sku = artifact_sku_for_pricebook_mutation(&catalog);
    let entry = pricebook_entry_for_sku(&pricebook, &catalog, &target_sku);
    let entry_position = pricebook
        .entries
        .iter()
        .position(|candidate| candidate == &entry)
        .expect("entry position");

    let mut suggested = pricebook.clone();
    {
        let changed = &mut suggested.entries[entry_position];
        let median = changed.median_price_cents.expect("live median");
        changed.availability = domain::pricebook::Availability::SuggestedOnly;
        changed.quantity = 0;
        changed.min_price_cents = None;
        changed.median_price_cents = None;
        changed.mean_price_cents = None;
        changed.max_price_cents = None;
        changed.suggested_price_cents = Some(median);
        suggested.coverage.live_listing -= 1;
        suggested.coverage.suggested_only += 1;
        suggested.coverage.illiquid_entries += 1;
    }
    validate_pricebook(&suggested).expect("mutated pricebook remains structurally valid");
    let (_tmp, temp_data, _docs) = make_temp_data_dir();
    // Replace the symlinked pricebook with the mutated file.
    fs::remove_file(temp_data.join("pricebook.json")).expect("remove symlink");
    fs::write(
        temp_data.join("pricebook.json"),
        serde_json::to_string_pretty(&suggested).expect("serialize pricebook"),
    )
    .expect("write mutated pricebook");
    let err = validate_games_file(&temp_data, &source.join("games.json"))
        .expect_err("suggested-only reference must fail");
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains("usable PriceBook"),
        "expected usable PriceBook error, got: {rendered}"
    );

    let mut removed = pricebook.clone();
    removed.entries.remove(entry_position);
    removed.coverage = domain::pricebook::PriceBookCoverage::compute(&removed.entries);
    removed.source.items.row_count = removed.entries.len() as u64;
    validate_pricebook(&removed).expect("removed pricebook remains structurally valid");
    fs::write(
        temp_data.join("pricebook.json"),
        serde_json::to_string_pretty(&removed).expect("serialize removed pricebook"),
    )
    .expect("write removed pricebook");
    let err = validate_games_file(&temp_data, &source.join("games.json"))
        .expect_err("removed PriceBook entry must fail");
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains("usable PriceBook"),
        "expected usable PriceBook error, got: {rendered}"
    );

    // Curated catalog + full blueprint must fail closed (no seed fallback).
    let curated_catalog = load_catalog(&curated_dir()).expect("curated catalog");
    let content = load_domain_content(&source);
    let policy = event_tag_policy(&content).expect("policy");
    let blueprint = load_blueprint(None).expect("blueprint");
    let err = generate_games_artifact(
        &curated_catalog,
        &pricebook,
        &blueprint,
        &content.config,
        &policy,
    )
    .expect_err("curated catalog must not generate full blueprint");
    let rendered = format!("{err:#}");
    assert!(
        rendered.contains("unknown sku") || rendered.contains("usable PriceBook"),
        "expected fail-closed catalog error, got: {rendered}"
    );
}

fn artifact_sku_for_pricebook_mutation(catalog: &domain::catalog::Catalog) -> String {
    let artifact = committed_artifact();
    for case in &artifact.cases {
        for entry in &case.drop_table {
            let sku = catalog.sku(&entry.sku).expect("sku");
            if sku.market_hash_name.is_some() {
                return entry.sku.clone();
            }
        }
    }
    panic!("no usable sku");
}

fn pricebook_entry_for_sku(
    pricebook: &PriceBook,
    catalog: &domain::catalog::Catalog,
    sku_id: &str,
) -> domain::pricebook::PriceBookEntry {
    let sku = catalog.sku(sku_id).expect("sku");
    let version = domain::games::pricebook_version_for(sku.phase.as_deref());
    pricebook
        .entry(sku.market_hash_name.as_deref().expect("hash name"), version)
        .expect("pricebook entry")
        .clone()
}

#[test]
fn validate_games_cli_summary_and_docs_contain_required_sections() {
    let summary: GamesValidationSummary =
        validate_games_dir(&data_dir()).expect("committed artifact validates");
    assert_eq!(summary.cases, 100);
    assert_eq!(summary.percentage_bases, 56);
    assert_eq!(summary.seasons, 4);
    assert_eq!(summary.game_titles, 42);
    assert_eq!(summary.pass_tiers, 10);
    assert_eq!(summary.missions, 20);
    assert_eq!(summary.achievements, 12);
    assert_eq!(summary.distinct_skus, 890);
    assert_eq!(summary.min_price_cents, 28);
    assert_eq!(summary.max_price_cents, 17_996);
    assert_eq!(summary.min_rtp_bps, 8_846);
    assert_eq!(summary.max_rtp_bps, 9_200);
    assert_eq!(
        summary.families,
        BTreeMap::from([
            ("chance_1".to_string(), 14),
            ("chance_10".to_string(), 12),
            ("chance_5".to_string(), 12),
            ("coinflip_50_50".to_string(), 8),
            ("seasonal".to_string(), 20),
            ("standard".to_string(), 24),
            ("ultra_0_1".to_string(), 10),
        ])
    );
    assert_eq!(summary.rarities.values().sum::<usize>(), 100);
    assert_eq!(summary.pool_types.values().sum::<usize>(), 100);

    let docs = fs::read_to_string(docs_dir().join("GAMES.md")).expect("read GAMES.md");
    for needle in [
        "## Case families, rarities and pool types",
        "## Odds rules",
        "## Intrinsic valuation and PriceBook eligibility",
        "## Bulk open, compact DTO and history budgets",
        "## Result actions and sell-below batch",
        "## Upgrader",
        "## Standard and seasonal rarity top-chance mapping",
        "## Case battles: Highest and Underdog",
        "## Seasons, event tags and Case of the Day",
        "## Progression and leaderboards",
        "## Idempotency and retry",
        "## Live feed floor",
        "## Audit honesty",
        "## EV, buyback and fee realization",
        "GAME_FEED_MIN_VALUE_CENTS",
        "500",
        "250 / 300 / 400 / 500 / 650 / 800",
        "32 KiB",
        "12 KiB",
        "house edge",
        "8,000 bps",
        "1%",
        "Highest",
        "Underdog",
        "tie-break",
        "all-or-nothing",
        "Case of the Day",
        "X-Idempotency-Key",
        "idempotency_key_reused",
        "provably-fair",
        "FVM",
        "buyback",
        "price_basis = \"pricebook_live_listing_median_price_cents\"",
        "GAME_FEED_MIN_VALUE_CENTS = 500",
        "GAME_WIRE_MAX_BYTES = 32768",
        "GAME_HISTORY_RECORD_MAX_BYTES = 12288",
        "POST /api/games/result-actions/sell-to-vault/preview",
        "strictly `< threshold_cents`",
        "games.cases.open",
        "games.preferences.patch",
        "games.progression.claim",
        "games.upgrader.execute",
        "games.battles.execute",
        "games.result_actions.sell_to_vault",
        "| `common` | 250 |",
    ] {
        assert!(docs.contains(needle), "GAMES.md missing `{needle}`");
    }

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_vault730-importer"))
        .args(["validate-games", "--data-dir"])
        .arg(data_dir())
        .output()
        .expect("run importer CLI");
    assert!(
        output.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("games valid: 100 cases (56 percentage-based)"),
        "{stdout}"
    );
    assert!(stdout.contains("price range: 28..=17996 cents"), "{stdout}");
    assert!(stdout.contains("RTP range: 8846..=9200 bps"), "{stdout}");
}

#[test]
fn no_catalog_content_or_pricebook_edits() {
    let source = data_dir();
    let tracked = [source.join("catalog.json"), source.join("pricebook.json")];
    let content_paths: Vec<PathBuf> = CONTENT_FILES
        .iter()
        .map(|stem| source.join("content").join(format!("{stem}.json")))
        .collect();
    let before: Vec<Vec<u8>> = tracked
        .iter()
        .chain(content_paths.iter())
        .map(|path| fs::read(path).expect("read tracked data"))
        .collect();

    let (_tmp, temp_data, temp_docs) = make_temp_data_dir();
    write_games_outputs(&temp_data, &temp_docs, None).expect("generation");
    assert!(temp_data.join("games.json").is_file());
    assert!(temp_docs.join("GAMES.md").is_file());

    let after: Vec<Vec<u8>> = tracked
        .iter()
        .chain(content_paths.iter())
        .map(|path| fs::read(path).expect("read tracked data after"))
        .collect();
    assert_eq!(before, after);

    let mut names: Vec<String> = fs::read_dir(&temp_data)
        .expect("read temp data dir")
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec!["catalog.json", "content", "games.json", "pricebook.json"]
    );
}
