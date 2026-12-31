//! Overview filtering/sorting, case detail and live EV/RTP economics.

use domain::games::{GameCaseDef, GameCaseFamily, GameCaseRarity, PoolType};
use engine::WorldError;
use engine::games::{GameCaseQuery, GameCaseSort, SortOrder};
use engine::progression::time::DAY_MS;
use engine::world::World;

use crate::common;

use super::support::{T0, case_def, full_world_at};

#[allow(clippy::too_many_arguments)]
fn setting_query(
    family: Option<GameCaseFamily>,
    rarity: Option<GameCaseRarity>,
    pool_type: Option<PoolType>,
    season_id: Option<&str>,
    event_tag: Option<&str>,
    available: Option<bool>,
    sort: GameCaseSort,
    order: SortOrder,
) -> GameCaseQuery {
    GameCaseQuery {
        family,
        season_id: season_id.map(str::to_owned),
        available,
        rarity,
        pool_type,
        event_tag: event_tag.map(str::to_owned),
        sort,
        order,
    }
}

fn season_rank(world: &World, case_id: &str) -> u32 {
    let def = world.games_catalog.case(case_id).expect("case exists");
    def.season_id
        .as_deref()
        .and_then(|id| world.games_catalog.season(id))
        .map_or(0, |season| season.order)
}

fn assert_case_order(
    world: &World,
    cards: &[engine::games::GameCaseCard],
    sort: GameCaseSort,
    order: SortOrder,
) {
    for pair in cards.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (primary, tie) = match sort {
            GameCaseSort::Rarity => (a.rarity.cmp(&b.rarity), a.id.cmp(&b.id)),
            GameCaseSort::Price => (a.price_cents.cmp(&b.price_cents), a.id.cmp(&b.id)),
            GameCaseSort::Family => (a.family.cmp(&b.family), a.id.cmp(&b.id)),
            GameCaseSort::Name => (a.name.cmp(&b.name), a.id.cmp(&b.id)),
            GameCaseSort::TopChance => (a.top_chance_bps.cmp(&b.top_chance_bps), a.id.cmp(&b.id)),
            GameCaseSort::Season => (
                season_rank(world, &a.id).cmp(&season_rank(world, &b.id)),
                a.id.cmp(&b.id),
            ),
        };
        let expected = match order {
            SortOrder::Asc => primary.then(tie),
            SortOrder::Desc => primary.reverse().then(tie),
        };
        assert_eq!(
            expected,
            std::cmp::Ordering::Less,
            "sort {sort:?} {order:?} violated for {} then {}",
            a.id,
            b.id
        );
    }
}

fn assert_no_profile_fields(value: &serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                assert!(
                    !key.contains("favorite") && !key.contains("preference"),
                    "unexpected profile field {key}"
                );
                assert_no_profile_fields(child);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                assert_no_profile_fields(item);
            }
        }
        _ => {}
    }
}

#[test]
fn overview_filters_and_sorts_all_100_cases_with_stable_id_tiebreak() {
    let (world, _profile) = full_world_at(5 * DAY_MS);
    let overview = world
        .games_overview(&GameCaseQuery::default())
        .expect("overview");
    assert!(overview.available);
    assert_eq!(overview.games_version.as_deref(), Some("1.0.0"));
    assert_eq!(overview.case_count, 100);
    assert_eq!(overview.cases.len(), 100);
    let current = overview.current_season.as_ref().expect("current season");
    assert_eq!(current.id, "spring");
    assert_eq!(current.season_number, 0);
    assert_eq!(
        overview.case_of_day.as_deref(),
        Some(
            world
                .games_catalog
                .case_of_day(&world)
                .expect("case of day")
                .as_str()
        )
    );
    let rules = &overview.upgrader_rules;
    assert_eq!(rules.house_edge_bps, 500);
    assert_eq!(rules.max_chance_bps, 8_000);
    assert_eq!(rules.min_raw_chance_bps, 100);
    assert_eq!(rules.max_stake_units, 20);
    assert_eq!(rules.max_plan_steps, 5);
    assert_eq!(rules.presets, vec!["×1.5", "×2", "×5", "×10", "50/50"]);
    let battle = &overview.battle_rules;
    assert_eq!(battle.min_cases, 1);
    assert_eq!(battle.max_cases, 5);
    assert_eq!(battle.min_opponents, 1);
    assert_eq!(battle.max_opponents, 3);
    assert_eq!(battle.modes.len(), 2);

    // Default query: rarity ascending then stable id ascending.
    assert_eq!(
        GameCaseQuery::default(),
        setting_query(
            None,
            None,
            None,
            None,
            None,
            None,
            GameCaseSort::Rarity,
            SortOrder::Asc
        )
    );
    assert_case_order(
        &world,
        &overview.cases,
        GameCaseSort::Rarity,
        SortOrder::Asc,
    );
    let mut ids: Vec<&str> = overview.cases.iter().map(|card| card.id.as_str()).collect();
    ids.sort_unstable();
    let catalog_ids: Vec<&str> = world
        .games_catalog
        .cases()
        .iter()
        .map(|case| case.id.as_str())
        .collect();
    assert_eq!(ids, catalog_ids);
    assert_eq!(ids.len(), 100);

    // No per-profile favorites/preferences fields anywhere in the payload.
    let json = serde_json::to_value(&overview).expect("serialize overview");
    assert_no_profile_fields(&json);

    // Family filter counts.
    let family_counts = [
        (GameCaseFamily::Standard, 24),
        (GameCaseFamily::Seasonal, 20),
        (GameCaseFamily::Chance1, 14),
        (GameCaseFamily::Chance5, 12),
        (GameCaseFamily::Chance10, 12),
        (GameCaseFamily::Coinflip50_50, 8),
        (GameCaseFamily::Ultra0_1, 10),
    ];
    for (family, expected_count) in family_counts {
        let query = GameCaseQuery {
            family: Some(family),
            ..GameCaseQuery::default()
        };
        let filtered = world.games_overview(&query).expect("family overview");
        assert_eq!(filtered.cases.len(), expected_count, "family {family:?}");
        assert!(filtered.cases.iter().all(|card| card.family == family));
    }

    // Standard rarity four-each and exact pool-type mix.
    let standard = world
        .games_overview(&GameCaseQuery {
            family: Some(GameCaseFamily::Standard),
            ..GameCaseQuery::default()
        })
        .expect("standard");
    for rarity in GameCaseRarity::ALL {
        assert_eq!(
            standard
                .cases
                .iter()
                .filter(|card| card.rarity == rarity)
                .count(),
            4,
            "standard rarity {rarity:?}"
        );
    }
    let standard_pools = [
        (PoolType::KnifeOnly, 4),
        (PoolType::GloveOnly, 3),
        (PoolType::StickerOnly, 3),
        (PoolType::AgentOnly, 2),
        (PoolType::CharmOnly, 1),
        (PoolType::WeaponOnly, 6),
        (PoolType::Mixed, 5),
    ];
    for (pool, expected_count) in standard_pools {
        let filtered = world
            .games_overview(&GameCaseQuery {
                family: Some(GameCaseFamily::Standard),
                pool_type: Some(pool),
                ..GameCaseQuery::default()
            })
            .expect("standard pool");
        assert_eq!(filtered.cases.len(), expected_count, "pool {pool:?}");
        assert!(filtered.cases.iter().all(|card| card.pool_type == pool));
    }

    // Rarity, season, event tag and availability filters.
    let rare = world
        .games_overview(&GameCaseQuery {
            rarity: Some(GameCaseRarity::Mythic),
            ..GameCaseQuery::default()
        })
        .expect("rarity");
    assert!(!rare.cases.is_empty());
    assert!(
        rare.cases
            .iter()
            .all(|card| card.rarity == GameCaseRarity::Mythic)
    );

    let spring = world
        .games_overview(&GameCaseQuery {
            season_id: Some("spring".to_string()),
            ..GameCaseQuery::default()
        })
        .expect("spring");
    assert_eq!(spring.cases.len(), 5);
    assert!(
        spring
            .cases
            .iter()
            .all(|card| card.season_id.as_deref() == Some("spring"))
    );

    let event = world
        .games_overview(&GameCaseQuery {
            event_tag: Some("world_event:content_update".to_string()),
            ..GameCaseQuery::default()
        })
        .expect("event");
    assert_eq!(event.cases.len(), 1);
    assert_eq!(event.cases[0].id, "gcase_0029");
    assert!(!event.cases[0].available);
    assert_eq!(
        event.cases[0].unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );

    let available = world
        .games_overview(&GameCaseQuery {
            available: Some(true),
            ..GameCaseQuery::default()
        })
        .expect("available");
    assert!(available.cases.iter().all(|card| card.available));
    assert_eq!(available.cases.len(), 84);
    let unavailable = world
        .games_overview(&GameCaseQuery {
            available: Some(false),
            ..GameCaseQuery::default()
        })
        .expect("unavailable");
    assert!(unavailable.cases.iter().all(|card| !card.available));
    assert_eq!(unavailable.cases.len(), 16);

    // Every sort asc/desc with stable id ascending tie-break.
    for sort in [
        GameCaseSort::Rarity,
        GameCaseSort::Price,
        GameCaseSort::Family,
        GameCaseSort::Name,
        GameCaseSort::TopChance,
        GameCaseSort::Season,
    ] {
        for order in [SortOrder::Asc, SortOrder::Desc] {
            let query = GameCaseQuery {
                sort,
                order,
                ..GameCaseQuery::default()
            };
            let sorted = world.games_overview(&query).expect("sorted overview");
            assert_eq!(sorted.cases.len(), 100);
            assert_case_order(&world, &sorted.cases, sort, order);
        }
    }
}

#[test]
fn case_detail_drop_table_sums_10000_exposes_top_tier_and_live_reference_values() {
    let (world, _profile) = full_world_at(5 * DAY_MS);
    for case_id in [
        "gcase_0001",
        "gcase_0008",
        "gcase_0021",
        "gcase_0029",
        "gcase_0039",
        "gcase_0085",
    ] {
        let def = case_def(&world, case_id);
        let detail = world.game_case_detail(case_id).expect("detail");
        assert_eq!(detail.card.id, def.id);
        assert_eq!(detail.card.name, def.name);
        assert_eq!(detail.card.description, def.description);
        assert_eq!(detail.card.family, def.family);
        assert_eq!(detail.card.rarity, def.rarity);
        assert_eq!(detail.card.pool_type, def.pool_type);
        assert_eq!(detail.card.season_id, def.season_id);
        assert_eq!(detail.card.event_tag, def.event_tag);
        assert_eq!(detail.card.price_cents, def.price_cents);
        assert_eq!(detail.card.top_chance_bps, def.top_chance_bps);
        assert_eq!(detail.card.theme, def.theme);
        assert_eq!(detail.card.tags, def.tags);
        assert_eq!(detail.card.reference_ev_cents, def.reference_ev_cents);
        assert_eq!(detail.card.reference_rtp_bps, def.computed_rtp_bps);
        assert_eq!(detail.card.pricing_source, def.price_basis);
        assert_eq!(detail.card.drop_count, def.drop_table.len());
        assert_eq!(detail.drop_table.len(), def.drop_table.len());

        let prob_sum: i64 = def
            .drop_table
            .iter()
            .map(|entry| entry.probability_bps)
            .sum();
        assert_eq!(prob_sum, 10_000);
        let top_sum: i64 = def
            .drop_table
            .iter()
            .filter(|entry| entry.is_top_tier)
            .map(|entry| entry.probability_bps)
            .sum();
        assert_eq!(top_sum, def.top_chance_bps);
        assert!(def.drop_table.iter().any(|entry| entry.is_top_tier));

        let mut weighted: i128 = 0;
        for (entry, view) in def.drop_table.iter().zip(&detail.drop_table) {
            assert_eq!(view.sku, entry.sku);
            assert_eq!(view.probability_bps, entry.probability_bps);
            assert_eq!(view.is_top_tier, entry.is_top_tier);
            let meta = world.catalog.sku(&entry.sku).expect("catalog sku");
            assert_eq!(view.stackable, meta.stackable);
            assert_eq!(view.category, meta.category);
            assert_eq!(view.rarity, meta.rarity);
            assert!(!view.name.is_empty());
            assert!(!view.image.is_empty());
            let expected_value = engine::games::world_expected_sku_value_cents(&world, &entry.sku)
                .expect("expected value");
            assert_eq!(view.expected_intrinsic_value_cents, expected_value);
            assert_eq!(view.live_intrinsic_value_cents, expected_value);
            weighted += i128::from(entry.probability_bps) * i128::from(expected_value);
        }
        let live_ev = i64::try_from(weighted / 10_000).expect("ev fits");
        assert_eq!(detail.card.live_ev_cents, live_ev);
        let live_rtp =
            i64::try_from(i128::from(live_ev) * 10_000 / i128::from(detail.card.price_cents))
                .expect("rtp fits");
        assert_eq!(detail.card.live_rtp_bps, live_rtp);
    }

    // Detail still returns off-season/event-locked cases with false availability.
    let off_season = world.game_case_detail("gcase_0041").expect("winter detail");
    assert!(!off_season.card.available);
    assert_eq!(
        off_season.card.unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Season)
    );
    let event_locked = world.game_case_detail("gcase_0029").expect("event detail");
    assert!(!event_locked.card.available);
    assert_eq!(
        event_locked.card.unavailable_reason,
        Some(engine::games::CaseUnavailableReason::Event)
    );

    assert!(matches!(
        world.game_case_detail("gcase_9999"),
        Err(WorldError::GameCaseNotFound(_))
    ));
}

#[test]
fn live_ev_rtp_matches_drop_table_and_missing_price_fails_closed() {
    let (mut world, _profile) = full_world_at(5 * DAY_MS);
    let def = case_def(&world, "gcase_0021");
    let recompute = |world: &World, def: &GameCaseDef| -> (i64, i64, Vec<i64>) {
        let mut weighted: i128 = 0;
        let mut values = Vec::new();
        for entry in &def.drop_table {
            let value = engine::games::world_expected_sku_value_cents(world, &entry.sku)
                .expect("expected value");
            values.push(value);
            weighted += i128::from(entry.probability_bps) * i128::from(value);
        }
        let ev = i64::try_from(weighted / 10_000).expect("ev fits");
        let rtp =
            i64::try_from(i128::from(ev) * 10_000 / i128::from(def.price_cents)).expect("rtp fits");
        (ev, rtp, values)
    };
    let (ev, rtp, values) = recompute(&world, &def);
    let economics = world
        .games_catalog
        .live_case_economics(&world, &def)
        .expect("live economics");
    assert_eq!(economics.live_ev_cents, ev);
    assert_eq!(economics.live_rtp_bps, rtp);
    assert_eq!(economics.reference_ev_cents, def.reference_ev_cents);
    assert_eq!(economics.reference_rtp_bps, def.computed_rtp_bps);
    assert_eq!(economics.price_cents, def.price_cents);
    assert_eq!(economics.pricing_source, def.price_basis);
    let detail = world.game_case_detail("gcase_0021").expect("detail");
    for (view, value) in detail.drop_table.iter().zip(&values) {
        assert_eq!(view.expected_intrinsic_value_cents, *value);
        assert_eq!(view.live_intrinsic_value_cents, *value);
    }

    // Live EV/RTP drifts with the server price source; stored reference fields stay fixed.
    let first = &def.drop_table[0];
    let old_price = world
        .market
        .pricebook_references
        .get(&first.sku)
        .copied()
        .expect("price exists");
    let new_price = old_price.saturating_mul(4).saturating_add(1_000);
    world
        .market
        .pricebook_references
        .insert(first.sku.clone(), new_price);
    let (ev2, rtp2, values2) = recompute(&world, &def);
    assert_ne!(ev2, ev);
    let economics2 = world
        .games_catalog
        .live_case_economics(&world, &def)
        .expect("live economics drift");
    assert_eq!(economics2.live_ev_cents, ev2);
    assert_eq!(economics2.live_rtp_bps, rtp2);
    assert_eq!(economics2.reference_ev_cents, def.reference_ev_cents);
    assert_eq!(economics2.reference_rtp_bps, def.computed_rtp_bps);
    let detail2 = world.game_case_detail("gcase_0021").expect("detail drift");
    assert_eq!(detail2.card.live_ev_cents, ev2);
    assert_eq!(detail2.card.live_rtp_bps, rtp2);
    assert_eq!(detail2.card.reference_ev_cents, def.reference_ev_cents);
    assert_eq!(detail2.card.reference_rtp_bps, def.computed_rtp_bps);
    assert_eq!(detail2.drop_table[0].live_intrinsic_value_cents, values2[0]);

    // Missing one usable reference fails closed without mutation.
    let second = &def.drop_table[1];
    world.market.pricebook_references.remove(&second.sku);
    let before = serde_json::to_value(&world).expect("snapshot value");
    assert!(matches!(
        world.games_catalog.live_case_economics(&world, &def),
        Err(WorldError::GamesUnavailable)
    ));
    assert!(matches!(
        world.game_case_detail("gcase_0021"),
        Err(WorldError::GamesUnavailable)
    ));
    assert!(matches!(
        world.games_overview(&GameCaseQuery::default()),
        Err(WorldError::GamesUnavailable)
    ));
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot value"),
        before,
        "failed reads must not mutate the world"
    );
}

#[test]
fn overview_without_artifact_reports_unavailable() {
    let (world, _) = common::market_world(T0);
    assert!(!world.games_available());
    let overview = world
        .games_overview(&GameCaseQuery::default())
        .expect("unavailable overview");
    assert!(!overview.available);
    assert_eq!(overview.games_version, None);
    assert_eq!(overview.case_count, 0);
    assert_eq!(overview.current_season, None);
    assert_eq!(overview.case_of_day, None);
    assert!(overview.cases.is_empty());
    assert_eq!(overview.upgrader_rules.house_edge_bps, 500);
    assert_eq!(overview.upgrader_rules.max_chance_bps, 8_000);
    assert_eq!(overview.upgrader_rules.min_raw_chance_bps, 100);
    assert_eq!(overview.upgrader_rules.max_stake_units, 20);
    assert_eq!(overview.upgrader_rules.max_plan_steps, 5);
    assert_eq!(overview.battle_rules.min_cases, 1);
    assert_eq!(overview.battle_rules.max_cases, 5);
    assert_eq!(overview.battle_rules.min_opponents, 1);
    assert_eq!(overview.battle_rules.max_opponents, 3);
    assert!(matches!(
        world.game_case_detail("gcase_0001"),
        Err(WorldError::GamesUnavailable)
    ));
    assert!(matches!(
        world.games_catalog.current_season(T0),
        Err(WorldError::GamesUnavailable)
    ));
    assert_eq!(world.games_catalog.case_of_day(&world), None);
}
