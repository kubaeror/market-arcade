use std::collections::BTreeMap;

use super::super::state::{ConsensusSnapshot, SentimentPoll};
use super::consensus::{
    AnalystBulkContext, AnalystCategorySlice, analyst_tradable_slices, fnv1a,
    home_biases_for_category, prepare_analysts, signed_noise,
};
use crate::progression::time::day_index;
use crate::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;

#[test]
fn analyst_consensus_chunk_partition_preserves_entries_and_movers() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    let now = T0 + 86_400_000;
    let day = day_index(now);
    let analysts = world.active_analyst_personas();
    let prepared = prepare_analysts(&analysts);
    let full: Vec<AnalystCategorySlice<'_>> = world
        .catalog
        .category_skus
        .keys()
        .filter_map(|category| {
            let skus = world.catalog.tradable_skus_in_category(category);
            (!skus.is_empty()).then_some(AnalystCategorySlice { category, skus })
        })
        .collect();
    assert!(full.len() > 1);
    let bulk = AnalystBulkContext::for_world(&world);
    let (entries, movers, categories) =
        world.compute_analyst_consensus_chunk(day, now, &prepared, &full, &bulk);
    let expected_consensus: BTreeMap<String, ConsensusSnapshot> = entries.into_iter().collect();
    let mut chunks: Vec<Vec<AnalystCategorySlice<'_>>> = Vec::new();
    for slice in &full {
        for part in slice.skus.chunks(7) {
            chunks.push(vec![AnalystCategorySlice {
                category: slice.category,
                skus: part,
            }]);
        }
    }
    let mut merged_consensus = BTreeMap::new();
    let mut merged_movers = Vec::new();
    let mut merged_categories: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for chunk in &chunks {
        let (entries, movers, chunk_categories) =
            world.compute_analyst_consensus_chunk(day, now, &prepared, chunk, &bulk);
        merged_consensus.extend(entries);
        merged_movers.extend(movers);
        for (category, (sum, count)) in chunk_categories {
            let entry = merged_categories.entry(category).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(sum);
            entry.1 += count;
        }
    }
    merged_movers.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    merged_movers.truncate(5);
    assert_eq!(expected_consensus, merged_consensus);
    assert_eq!(movers, merged_movers);
    assert_eq!(categories, merged_categories);
    let mut expected_categories: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for (sku, snapshot) in &expected_consensus {
        let category = world
            .catalog
            .sku(sku)
            .expect("catalog meta")
            .category
            .clone();
        let entry = expected_categories.entry(category).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(snapshot.expected_change_bps);
        entry.1 += 1;
    }
    assert_eq!(categories, expected_categories);
}

#[test]
fn sentiment_poll_from_categories_matches_full_poll_with_live_bots() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    let now = T0 + 86_400_000;
    let day = day_index(now);
    let mut consensus = BTreeMap::new();
    for sku in world.catalog.tradable_skus.iter().take(8) {
        if let Some(snapshot) = world.compute_analyst_consensus(sku, day, now) {
            consensus.insert(sku.clone(), snapshot);
        }
    }
    assert!(!consensus.is_empty());
    for (index, home_categories) in [
        Vec::new(),
        vec![
            "skins".to_string(),
            "cases_capsules".to_string(),
            "skins".to_string(),
        ],
        vec!["stickers".to_string()],
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("firm_test_{index}");
        let bot = crate::sim::bots::BotFirm {
            id: id.clone(),
            actor_id: format!("actor_test_{index}"),
            status: "active".to_string(),
            home_categories,
            ..crate::sim::bots::BotFirm::default()
        };
        world.bots.bots.insert(id, bot);
    }
    let expected = world.compute_sentiment_poll(day, &consensus, now);
    let mut by_category: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for (sku, snapshot) in &consensus {
        let meta = world.catalog.sku(sku).expect("catalog meta");
        let entry = by_category.entry(meta.category.clone()).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(snapshot.expected_change_bps);
        entry.1 += 1;
    }
    let actual = world.compute_sentiment_poll_from_categories(day, &by_category, now);
    assert_eq!(actual, expected);
}

fn legacy_sentiment_poll_from_active_profiles(
    world: &World,
    day: u64,
    by_category: &BTreeMap<String, (i64, i64)>,
    now_ms: i64,
) -> SentimentPoll {
    let firms = world.active_firm_profiles();
    if firms.is_empty() {
        return SentimentPoll {
            day,
            bullish_bps: 3_333,
            bearish_bps: 3_333,
            neutral_bps: 3_334,
            sample_size: 0,
            updated_at_ms: now_ms,
        };
    }
    let mut bullish = 0u32;
    let mut bearish = 0u32;
    let all_categories = by_category
        .values()
        .fold((0i64, 0i64), |(sum, count), (part_sum, part_count)| {
            (sum.saturating_add(*part_sum), count + *part_count)
        });
    for firm in &firms {
        let (sum, count) = if firm.home_categories.is_empty() {
            all_categories
        } else {
            let mut sum = 0i64;
            let mut count = 0i64;
            let mut seen: Vec<&str> = Vec::with_capacity(firm.home_categories.len());
            for category in &firm.home_categories {
                if seen.contains(&category.as_str()) {
                    continue;
                }
                seen.push(category.as_str());
                if let Some((part_sum, part_count)) = by_category.get(category.as_str()) {
                    sum = sum.saturating_add(*part_sum);
                    count += *part_count;
                }
            }
            (sum, count)
        };
        let base = if count > 0 { sum / count } else { 0 };
        let noise = signed_noise(
            world.seed,
            "sentiment_poll",
            day.wrapping_mul(131)
                .wrapping_add(fnv1a(firm.id.as_bytes())),
            70,
        );
        let view = base + noise;
        if view >= 40 {
            bullish += 1;
        } else if view <= -40 {
            bearish += 1;
        }
    }
    let total = u32::try_from(firms.len().max(1)).unwrap_or(u32::MAX);
    let to_bps = |part: u32| i64::from(part) * 10_000 / i64::from(total);
    let bullish_bps = to_bps(bullish);
    let bearish_bps = to_bps(bearish);
    let neutral_bps = (10_000 - bullish_bps - bearish_bps).max(0);
    SentimentPoll {
        day,
        bullish_bps,
        bearish_bps,
        neutral_bps,
        sample_size: u32::try_from(firms.len()).unwrap_or(u32::MAX),
        updated_at_ms: now_ms,
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn sentiment_poll_matches_legacy_profile_reference_across_firm_sources() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    let now = T0 + 86_400_000;
    let day = day_index(now);
    let categories: Vec<String> = world
        .catalog
        .category_skus
        .keys()
        .take(2)
        .cloned()
        .collect();
    assert!(!categories.is_empty());
    let mut by_category = BTreeMap::new();
    by_category.insert(categories[0].clone(), (18_000, 4));
    if let Some(second) = categories.get(1) {
        by_category.insert(second.clone(), (-12_000, 3));
    }

    // Dynamic path: active firms included, duplicate home categories
    // deduped, inactive/bankrupt firms filtered.
    world.bots.bots.clear();
    world.bots.former_agents.clear();
    world.bots.initialized = true;
    world.leagues.bankrupt_firms.clear();
    let active_categories = vec![
        categories[0].clone(),
        categories[0].clone(),
        "missing_category".to_string(),
    ];
    let second_categories = categories
        .get(1)
        .map(|category| vec![category.clone()])
        .unwrap_or_default();
    for (id, status, home_categories, bankrupt) in [
        ("firm_active_a", "active", active_categories, false),
        ("firm_active_b", "active", second_categories, false),
        (
            "firm_bankrupt_flag",
            "active",
            vec![categories[0].clone()],
            true,
        ),
        ("firm_former", "former", vec![categories[0].clone()], false),
        (
            "firm_retired",
            "retired",
            vec![categories[0].clone()],
            false,
        ),
    ] {
        if bankrupt {
            world.leagues.bankrupt_firms.insert(id.to_string());
        }
        let bot = crate::sim::bots::BotFirm {
            id: id.to_string(),
            actor_id: format!("actor_{id}"),
            status: status.to_string(),
            home_categories,
            ..crate::sim::bots::BotFirm::default()
        };
        world.bots.bots.insert(id.to_string(), bot);
    }
    let actual = world.compute_sentiment_poll_from_categories(day, &by_category, now);
    let expected = legacy_sentiment_poll_from_active_profiles(&world, day, &by_category, now);
    assert_eq!(actual, expected);
    assert_eq!(actual.sample_size, 2);

    // Static-content fallback when no agent ecosystem has been initialized.
    world.bots.bots.clear();
    world.bots.former_agents.clear();
    world.bots.initialized = false;
    world.leagues.bankrupt_firms.clear();
    world
        .leagues
        .bankrupt_firms
        .insert("content_bankrupt".to_string());
    world.leagues.content.firms = vec![
        super::super::content::FirmProfile {
            id: "content_b".to_string(),
            name: "Content B".to_string(),
            home_categories: vec![categories[0].clone(), categories[0].clone()],
            ..super::super::content::FirmProfile::default()
        },
        super::super::content::FirmProfile {
            id: "content_a".to_string(),
            name: "Content A".to_string(),
            home_categories: Vec::new(),
            ..super::super::content::FirmProfile::default()
        },
        super::super::content::FirmProfile {
            id: "content_bankrupt".to_string(),
            name: "Content Bankrupt".to_string(),
            home_categories: vec![categories[0].clone()],
            ..super::super::content::FirmProfile::default()
        },
        super::super::content::FirmProfile {
            id: "content_missing".to_string(),
            name: "Content Missing".to_string(),
            home_categories: vec!["unknown_category".to_string()],
            ..super::super::content::FirmProfile::default()
        },
    ];
    let actual = world.compute_sentiment_poll_from_categories(day, &by_category, now);
    let expected = legacy_sentiment_poll_from_active_profiles(&world, day, &by_category, now);
    assert_eq!(actual, expected);
    assert_eq!(actual.sample_size, 3);

    // Empty static content returns the neutral default poll.
    world.leagues.content.firms.clear();
    let actual = world.compute_sentiment_poll_from_categories(day, &by_category, now);
    let expected = legacy_sentiment_poll_from_active_profiles(&world, day, &by_category, now);
    assert_eq!(actual, expected);
    assert_eq!(actual.sample_size, 0);
}

#[test]
fn bulk_analyst_inputs_match_cached_consensus_for_tradable_catalog() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    let world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    let now = T0 + 86_400_000;
    let day = day_index(now);
    let analysts = world.active_analyst_personas();
    let prepared = prepare_analysts(&analysts);
    assert!(!prepared.is_empty());
    let (slices, _) = analyst_tradable_slices(&world);
    let bulk = AnalystBulkContext::for_world(&world);
    let mut compared = 0usize;
    for slice in &slices {
        let home_biases = home_biases_for_category(&prepared, slice.category);
        for sku in slice.skus {
            let Some(meta) = world.catalog.sku(sku) else {
                continue;
            };
            let cached = world
                .compute_analyst_consensus_prepared(sku, day, now, &prepared, false)
                .expect("cached consensus");
            let inputs = bulk.sku_inputs(&world, sku);
            let bulk_snapshot = world
                .compute_analyst_consensus_with_inputs(
                    sku,
                    meta,
                    day,
                    now,
                    &prepared,
                    false,
                    Some(&home_biases),
                    inputs,
                )
                .expect("bulk consensus");
            assert_eq!(cached, bulk_snapshot, "consensus diverged for {sku}");
            compared += 1;
        }
    }
    assert!(compared > 0);
}

#[test]
fn gazette_desk_matches_full_consensus_summary_on_fresh_and_stored_days() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    let now = T0 + 86_400_000;
    let day = day_index(now);
    let fresh_desk = world.analyst_gazette_desk(now);
    assert!(fresh_desk.sample_size > 0);

    let summaries = world.analyst_consensus_summaries(now);
    let expected_consensus: BTreeMap<String, ConsensusSnapshot> = summaries
        .into_iter()
        .map(|snapshot| (snapshot.sku.clone(), snapshot))
        .collect();
    let mut expected_changes: Vec<i64> = expected_consensus
        .values()
        .map(|snapshot| snapshot.expected_change_bps)
        .collect();
    expected_changes.sort_unstable();
    let expected_median = expected_changes[expected_changes.len() / 2];
    let mut ranked: Vec<(i64, String)> = expected_consensus
        .values()
        .map(|snapshot| (snapshot.expected_change_bps, snapshot.sku.clone()))
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let expected_bullish: Vec<String> = ranked
        .iter()
        .take(5)
        .filter(|(change, _)| *change > 0)
        .map(|(_, sku)| sku.clone())
        .collect();
    let expected_bearish: Vec<String> = ranked
        .iter()
        .rev()
        .take(5)
        .filter(|(change, _)| *change < 0)
        .map(|(_, sku)| sku.clone())
        .collect();
    let expected_poll = world.compute_sentiment_poll(day, &expected_consensus, now);
    assert_eq!(fresh_desk.sample_size, expected_consensus.len());
    assert_eq!(fresh_desk.median_change_bps, expected_median);
    assert_eq!(fresh_desk.bullish_symbols, expected_bullish);
    assert_eq!(fresh_desk.bearish_symbols, expected_bearish);
    assert!(fresh_desk.summary.contains(&format!(
        "{} bullish",
        crate::world_events::news::format_pct_bps(expected_poll.bullish_bps)
    )));

    world.on_analyst_day_boundary(now);
    let stored_desk = world.analyst_gazette_desk(now);
    assert_eq!(fresh_desk, stored_desk);

    // Stored consensus with a missing stored poll still computes the same
    // poll from the stored category totals.
    world.leagues.make_mut().analyst.sentiment = None;
    let stored_no_poll = world.analyst_gazette_desk(now);
    assert_eq!(fresh_desk, stored_no_poll);
}
