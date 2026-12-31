use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use domain::games::event_tag_policy;
use domain::pricebook::{PriceBook, validate_pricebook};
use importer::games::{generate_games_artifact, load_blueprint, validate_games_file};
use importer::validate::{load_catalog, load_pricebook_file};
use serde_json::{Value, json};
use tempfile::tempdir;

use super::support::*;

fn curated_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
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
