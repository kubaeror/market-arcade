//! NPC-vs-NPC rivalry records, daily guards, ranking and deterministic caches.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::Venue;
use engine::tape::TapePrintInput;
use engine::world::World;
use engine::world_events::state::{
    MAX_NPC_RIVALRY_PAIR_SKUS, MAX_NPC_RIVALRY_QUOTE_SKUS, MAX_NPC_RIVALRY_RECORDS,
    MAX_NPC_RIVALRY_SKUS,
};

use super::support::{T0, TICK, enabled_world, stackable_sku};

#[test]
fn npc_rivalry_competition_stats_feed_effects_histories_and_archival() {
    let mut world = enabled_world(732);
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .filter_map(|(sku, _)| {
            let book = world.liquidity_book(sku).ok()?;
            if !book.executable {
                return None;
            }
            let mut owners: Vec<String> = book
                .levels()
                .filter_map(|level| world.firm_id_for_actor_alias(&level.owner_id))
                .collect();
            owners.sort();
            owners.dedup();
            if owners.len() >= 2 {
                Some((sku.clone(), owners))
            } else {
                None
            }
        })
        .map(|(sku, owners)| (sku, owners[0].clone(), owners[1].clone()))
        .next()
        .expect("tradable SKU with two quoting firms");
    let (sku, firm_a, firm_b) = sku;
    let actor_a = world.firm_actor_id(&firm_a).expect("actor a");
    let actor_b = world.firm_actor_id(&firm_b).expect("actor b");
    let now = T0 + 10 * TICK;
    world.world_time_ms = now;
    // Real public tape fills between the two quoting firms with different
    // sizes/prices produce genuine shared flow, liquidity share and price war.
    let _ = world.record_tape_print(TapePrintInput {
        sku: sku.clone(),
        qty: 2,
        unit_price_cents: 1_000,
        gross_cents: 2_000,
        venue: Venue::Market,
        buyer_id: actor_a.clone(),
        seller_id: actor_b.clone(),
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    let _ = world.record_tape_print(TapePrintInput {
        sku: sku.clone(),
        qty: 3,
        unit_price_cents: 1_250,
        gross_cents: 3_750,
        venue: Venue::Market,
        buyer_id: actor_b.clone(),
        seller_id: actor_a.clone(),
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    // A public fill against an external actor makes firm A's tape volume
    // genuinely larger than firm B's on the shared SKU and reaches the intense
    // competition threshold for partner priority.
    record_fill(&mut world, &sku, &actor_a, "external_sector", 5_000, 20_000);
    world.refresh_npc_rivalries(now);
    assert!(!world.leagues.npc_rivalries.is_empty());
    assert!(
        world.leagues.npc_rivalries.len() <= engine::world_events::state::MAX_NPC_RIVALRY_RECORDS
    );
    let record = world
        .leagues
        .npc_rivalries
        .values()
        .find(|record| {
            (record.firm_a == firm_a && record.firm_b == firm_b)
                || (record.firm_a == firm_b && record.firm_b == firm_a)
        })
        .expect("expected pair rivalry record must be selected")
        .clone();
    assert!(world.leagues.npc_rivalries.len() <= MAX_NPC_RIVALRY_RECORDS);
    assert_eq!(record.status, "active");
    assert!(
        record.shared_fill_skus.iter().any(|value| value == &sku)
            || record.shared_quote_skus.iter().any(|value| value == &sku),
        "rivalry must be grounded in real quote/fill overlap"
    );
    assert!(record.shared_quote_skus.iter().any(|value| value == &sku));
    assert!(record.a_volume_cents + record.b_volume_cents > 0);
    assert_eq!(
        record.a_liquidity_share_bps + record.b_liquidity_share_bps,
        10_000
    );
    assert!(record.price_war_bps > 0);
    assert!(record.competition_score > 0);
    assert!(record.intensity_bps > 0);
    assert!(record.history.len() <= engine::world_events::state::MAX_NPC_RIVALRY_HISTORY);
    assert!(record.history.len() >= 1);

    let stats = world.npc_rivalry_stats();
    assert!(stats.total_pairs >= 1 && stats.active_pairs >= 1);
    assert!(stats.max_intensity_bps > 0);
    let public_view = world.rivals_view(None, now);
    assert!(!public_view.npc_rivalries.is_empty());
    let top = &public_view.npc_rivalries[0];
    assert!(!top.firm_a_name.is_empty() && !top.firm_b_name.is_empty());
    assert!(!top.shared_sku_names.is_empty());
    assert!(public_view.npc_rivalry_stats.total_pairs >= 1);
    let profile = world
        .rival_profile_view(&record.firm_a, now)
        .expect("profile view");
    assert!(!profile.npc_rivalries.is_empty());

    // Spread tightening and partner priority effects are bounded and wired.
    let tightening = world.npc_rivalry_spread_tightening_bps(&record.firm_a, &sku);
    assert!(tightening > 0 && tightening <= 120);
    let mut no_rivalry = world.clone();
    no_rivalry.leagues.npc_rivalries.clear();
    let book_with_rivalry = world.liquidity_book(&sku).expect("book with rivalry");
    let book_without_rivalry = no_rivalry
        .liquidity_book(&sku)
        .expect("book without rivalry");
    assert!(
        book_with_rivalry.spread_bps <= book_without_rivalry.spread_bps,
        "rivalry spread tightening must be consumed by derived liquidity quotes"
    );
    assert!(
        book_with_rivalry
            .levels()
            .zip(book_without_rivalry.levels())
            .any(|(with, without)| with.price_cents != without.price_cents),
        "at least one derived quote price must change under active rivalry"
    );
    let partner_actor = world.firm_actor_id(&record.firm_b).expect("partner actor");
    let bonus = world.npc_rivalry_partner_bonus_bps(&record.firm_a, &partner_actor);
    assert!(bonus > 0 && bonus <= 500);
    let other_actor = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.id != record.firm_a
                && bot.id != record.firm_b
                && bot.actor_id != partner_actor
        })
        .map(|bot| bot.actor_id.clone())
        .expect("non-rival peer actor");
    let peers = vec![other_actor.clone(), partner_actor.clone()];
    let ordered = world.npc_partner_priority_order(
        &record.firm_a,
        &world.firm_actor_id(&record.firm_a).expect("firm actor"),
        &peers,
        0,
        6,
    );
    assert_eq!(
        ordered.first(),
        Some(&partner_actor),
        "active rival must be prioritized even with <=6 peers"
    );
    let many_peers: Vec<String> = (0..8).map(|idx| format!("peer_{idx:02}")).collect();
    let mut with_rival = many_peers.clone();
    with_rival.push(partner_actor.clone());
    let limited = world.npc_partner_priority_order(
        &record.firm_a,
        &world.firm_actor_id(&record.firm_a).expect("firm actor"),
        &with_rival,
        0,
        6,
    );
    assert_eq!(limited.len(), 6);
    assert_eq!(limited.first(), Some(&partner_actor));

    // Reputation effect applied once per pair/day and bounded.
    let rep_a = world
        .bots
        .bots
        .get(&record.firm_a)
        .map_or(0, |bot| bot.reputation);
    let rep_b = world
        .bots
        .bots
        .get(&record.firm_b)
        .map_or(0, |bot| bot.reputation);
    assert!(rep_a != 0 || rep_b != 0, "rivalry must affect reputation");
    assert!(rep_a.abs() <= 1_000 && rep_b.abs() <= 1_000);

    // Real generated-firm story with catalog item name; no duplicate spam.
    let story_count = |world: &World| -> usize {
        world
            .world_events
            .articles
            .iter()
            .filter(|article| article.section.as_deref() == Some("rivalry_watch"))
            .count()
    };
    let stories_before = story_count(&world);
    assert!(stories_before >= 1, "rivalry story must be published");
    let item_name = world.item_display_name(&sku);
    let stories: Vec<_> = world
        .world_events
        .articles
        .iter()
        .filter(|article| article.section.as_deref() == Some("rivalry_watch"))
        .collect();
    assert!(stories.iter().all(|story| {
        !story.related_skus.is_empty()
            && story
                .body
                .contains(&world.item_display_name(&story.related_skus[0]))
            && !story.headline.contains("firm_")
            && !story.body.contains('<')
    }));
    let unique_headlines: BTreeSet<&str> = stories
        .iter()
        .map(|story| story.headline.as_str())
        .collect();
    assert_eq!(
        unique_headlines.len(),
        stories.len(),
        "no duplicate pair story spam"
    );
    let pair_story = stories.iter().find(|story| {
        story.headline.contains(&record.firm_a_name) || story.headline.contains(&record.firm_b_name)
    });
    if let Some(story) = pair_story {
        let (leader, share_leader, share_other) =
            if record.a_liquidity_share_bps >= record.b_liquidity_share_bps {
                (
                    record.firm_a_name.as_str(),
                    record.a_liquidity_share_bps,
                    record.b_liquidity_share_bps,
                )
            } else {
                (
                    record.firm_b_name.as_str(),
                    record.b_liquidity_share_bps,
                    record.a_liquidity_share_bps,
                )
            };
        if share_leader == share_other {
            assert!(story.lead.contains("split evenly"));
        } else {
            assert!(
                story.lead.contains(leader) && story.lead.contains("leads with"),
                "story lead must attribute the liquidity-share leader correctly: {}",
                story.lead
            );
        }
        let top_name = record
            .top_sku
            .as_deref()
            .map_or_else(|| item_name.clone(), |sku| world.item_display_name(sku));
        assert!(story.body.contains(&top_name));
    }
    assert!(!item_name.is_empty());
    world.refresh_npc_rivalries(now);
    let stories_after = story_count(&world);
    let unique_after: BTreeSet<&str> = world
        .world_events
        .articles
        .iter()
        .filter(|article| article.section.as_deref() == Some("rivalry_watch"))
        .map(|article| article.headline.as_str())
        .collect();
    assert_eq!(stories_after, unique_after.len(), "no duplicate pair spam");
    assert!(stories_after >= stories_before);

    // Gazette NPC Rival Watch rows expose the pair.
    let issue = world.build_gazette_issue(engine::progression::time::week_index(now), now);
    assert!(issue.npc_rivalries.iter().any(|row| {
        row.shared_skus >= 1
            && !row.top_sku_name.is_empty()
            && row.top_sku_name != row.firm_a
            && row.competition_score > 0
    }));

    // History stays bounded across refreshes with changed stats.
    for step in 1..=12_i64 {
        let stamp = now + step * TICK;
        world.world_time_ms = stamp;
        let _ = world.record_tape_print(TapePrintInput {
            sku: sku.clone(),
            qty: 1 + u64::try_from(step).unwrap_or(1),
            unit_price_cents: 1_000 + step * 25,
            gross_cents: 1_000 + step * 25,
            venue: Venue::Market,
            buyer_id: if step % 2 == 0 {
                actor_a.clone()
            } else {
                actor_b.clone()
            },
            seller_id: if step % 2 == 0 {
                actor_b.clone()
            } else {
                actor_a.clone()
            },
            side: None,
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            fee_cents: 0,
        });
        world.refresh_npc_rivalries(stamp);
    }
    for record in world.leagues.npc_rivalries.values() {
        assert!(record.history.len() <= engine::world_events::state::MAX_NPC_RIVALRY_HISTORY);
    }

    // Bankruptcy/retirement archives the pair while preserving resolvable refs.
    world.record_firm_bankruptcy(&record.firm_b, 0, now + 20 * TICK);
    let stamp = now + 21 * TICK;
    world.world_time_ms = stamp;
    world.refresh_npc_rivalries(stamp);
    let archived = world
        .leagues
        .npc_rivalries
        .get(&record.key)
        .expect("archived record retained");
    assert_eq!(archived.status, "archived");
    let archived_view = world
        .npc_rivalries_for_firm(&record.firm_b, 8)
        .into_iter()
        .find(|view| view.key == record.key)
        .expect("archived view resolves");
    assert_eq!(archived_view.status, "archived");
    assert!(!archived_view.firm_b_name.is_empty());
    assert!(world.npc_rivalry_stats().archived_pairs >= 1);
    assert!(world.firm_profile(&record.firm_b).is_some());
    let roundtrip: World =
        serde_json::from_value(serde_json::to_value(&world).expect("serialize world"))
            .expect("deserialize world");
    assert_eq!(roundtrip.leagues.npc_rivalries, world.leagues.npc_rivalries);
}

#[test]
fn repeated_seed_npc_rivalry_stats_are_deterministic() {
    fn snapshot(seed: u64) -> (BTreeMap<String, (i64, i64, i64, i64)>, usize) {
        let mut world = enabled_world(seed);
        let sku = stackable_sku(&world);
        let firms: Vec<(String, String)> = world
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
            .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
            .collect();
        assert!(firms.len() >= 2);
        let now = T0 + 6 * TICK;
        world.world_time_ms = now;
        for i in 0..4_i64 {
            let (buyer, seller) = if i % 2 == 0 {
                (&firms[0].1, &firms[1].1)
            } else {
                (&firms[1].1, &firms[0].1)
            };
            let _ = world.record_tape_print(TapePrintInput {
                sku: sku.clone(),
                qty: 1 + u64::try_from(i).unwrap_or(0),
                unit_price_cents: 1_000 + i * 30,
                gross_cents: 1_000 + i * 30,
                venue: Venue::Market,
                buyer_id: buyer.clone(),
                seller_id: seller.clone(),
                side: None,
                trade_id: None,
                order_id: None,
                maker_order_id: None,
                related_ids: Vec::new(),
                fee_cents: 0,
            });
        }
        world.refresh_npc_rivalries(now);
        let stats = world
            .leagues
            .npc_rivalries
            .iter()
            .map(|(key, record)| {
                (
                    key.clone(),
                    (
                        record.competition_score,
                        record.intensity_bps,
                        record.price_war_bps,
                        record.a_liquidity_share_bps,
                    ),
                )
            })
            .collect();
        (stats, world.leagues.npc_rivalries.len())
    }
    let first = snapshot(733);
    let second = snapshot(733);
    assert_eq!(first, second);
    assert!(first.1 >= 1);
}

fn record_fill(
    world: &mut World,
    sku: &str,
    buyer: &str,
    seller: &str,
    qty: u64,
    unit_price_cents: i64,
) {
    let _ = world.record_tape_print(TapePrintInput {
        sku: sku.to_string(),
        qty,
        unit_price_cents,
        gross_cents: unit_price_cents.saturating_mul(i64::try_from(qty).unwrap_or(1)),
        venue: Venue::Market,
        buyer_id: buyer.to_string(),
        seller_id: seller.to_string(),
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
}

#[test]
fn npc_daily_guards_survive_record_churn_and_prevent_repeat_effects() {
    let mut world = enabled_world(739);
    let firms: Vec<(String, String)> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .collect();
    assert!(firms.len() >= 2);
    let (firm_a, actor_a) = firms[0].clone();
    let (firm_b, actor_b) = firms[1].clone();
    let sku = stackable_sku(&world);
    let now = engine::progression::time::day_start_ms(T0) + 10 * TICK;
    let day = engine::progression::time::day_index(now);
    world.world_time_ms = now;
    record_fill(&mut world, &sku, &actor_a, &actor_b, 5, 1_000);
    record_fill(&mut world, &sku, &actor_a, "external_sector", 2, 1_500);
    world.refresh_npc_rivalries(now);
    let key_ab = if firm_a <= firm_b {
        format!("{firm_a}|{firm_b}")
    } else {
        format!("{firm_b}|{firm_a}")
    };
    let first_ab = world
        .leagues
        .npc_rivalries
        .get(&key_ab)
        .cloned()
        .expect("A/B active rivalry record");
    assert_eq!(first_ab.last_effect_day, Some(day));
    let guard = world
        .leagues
        .npc_rivalry_daily_guards
        .get(&key_ab)
        .cloned()
        .expect("A/B daily guard retained");
    assert_eq!(guard.last_effect_day, Some(day));
    assert_eq!(guard.last_story_day, Some(day));
    let stories_ab = |world: &World| -> usize {
        let a = world.firm_display_name(&firm_a);
        let b = world.firm_display_name(&firm_b);
        world
            .world_events
            .articles
            .iter()
            .filter(|article| {
                article.section.as_deref() == Some("rivalry_watch")
                    && article.headline.contains(&a)
                    && article.headline.contains(&b)
            })
            .count()
    };
    let stories_before = stories_ab(&world);
    assert!(stories_before >= 1);
    let rep_b_before = world.bots.bots.get(&firm_b).map_or(0, |bot| bot.reputation);

    // Simulate bounded-record eviction/churn: drop the selected record while
    // the compact per-pair daily guard must survive, then re-select same day.
    assert!(world.leagues.npc_rivalries.remove(&key_ab).is_some());
    assert!(
        world.leagues.npc_rivalry_daily_guards.contains_key(&key_ab),
        "daily guard survives record eviction"
    );
    world.world_time_ms = now + TICK;
    world.refresh_npc_rivalries(now + TICK);
    let returned = world
        .leagues
        .npc_rivalries
        .get(&key_ab)
        .cloned()
        .expect("A/B rivalry returns after eviction");
    assert_eq!(returned.last_effect_day, Some(day));
    assert_eq!(returned.last_story_day, guard.last_story_day);
    assert_eq!(stories_ab(&world), stories_before);
    let rep_b_after = world.bots.bots.get(&firm_b).map_or(0, |bot| bot.reputation);
    assert_eq!(
        rep_b_after, rep_b_before,
        "reputation effect must not repeat after record churn"
    );
    let guard_after = world
        .leagues
        .npc_rivalry_daily_guards
        .get(&key_ab)
        .expect("daily guard remains bounded");
    assert_eq!(guard_after.last_effect_day, Some(day));
    assert_eq!(guard_after.last_story_day, guard.last_story_day);
}

#[test]
fn npc_quote_only_pairs_and_ranked_sku_selection_work() {
    let mut world = enabled_world(740);
    world.tape.entries.clear();
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .take(MAX_NPC_RIVALRY_QUOTE_SKUS)
        .find_map(|(sku, _)| {
            let book = world.liquidity_book(sku).ok()?;
            if !book.executable {
                return None;
            }
            let mut owners: Vec<String> = book
                .levels()
                .filter_map(|level| world.firm_id_for_actor_alias(&level.owner_id))
                .collect();
            owners.sort();
            owners.dedup();
            (owners.len() >= 2).then(|| (sku.clone(), owners[0].clone(), owners[1].clone()))
        })
        .expect("quote-only SKU in ranked quote sample with two owners");
    let (sku, firm_a, firm_b) = sku;
    let now = T0 + 4 * TICK;
    world.world_time_ms = now;
    world.refresh_npc_rivalries(now);
    let quote_only = world.leagues.npc_rivalries.values().find(|record| {
        record.shared_quote_skus.iter().any(|value| value == &sku)
            && record.shared_fill_skus.is_empty()
            && ((record.firm_a == firm_a && record.firm_b == firm_b)
                || (record.firm_a == firm_b && record.firm_b == firm_a))
    });
    assert!(
        quote_only.is_some(),
        "quote-only competition without fills must create a rivalry pair"
    );

    // Ranking: target SKU is lexicographically last after 25 tiny-fill SKUs
    // but has by far the largest activity score, so it must be selected in the
    // ranked quote prefix and form a quote+fill pair.
    let mut ranked = enabled_world(741);
    ranked.tape.entries.clear();
    let pairs: Vec<(String, String, String)> = ranked
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && ranked.is_sku_tradable(sku))
        .filter_map(|(sku, _)| {
            let book = ranked.liquidity_book(sku).ok()?;
            if !book.executable {
                return None;
            }
            let mut owners: Vec<String> = book
                .levels()
                .filter_map(|level| ranked.firm_id_for_actor_alias(&level.owner_id))
                .collect();
            owners.sort();
            owners.dedup();
            (owners.len() >= 2).then(|| (sku.clone(), owners[0].clone(), owners[1].clone()))
        })
        .collect();
    assert!(pairs.len() > 26);
    let (target_sku, firm_a, firm_b) = pairs
        .last()
        .cloned()
        .expect("lexicographically late quoted SKU");
    let actor_a = ranked.firm_actor_id(&firm_a).expect("actor a");
    let actor_b = ranked.firm_actor_id(&firm_b).expect("actor b");
    let earlier: Vec<String> = ranked
        .catalog
        .skus
        .keys()
        .filter(|sku| sku.as_str() < target_sku.as_str() && ranked.is_sku_tradable(sku))
        .take(25)
        .cloned()
        .collect();
    assert_eq!(earlier.len(), 25);
    let now = T0 + 6 * TICK;
    ranked.world_time_ms = now;
    for sku in &earlier {
        record_fill(&mut ranked, sku, &actor_a, "external_sector", 1, 10);
    }
    record_fill(&mut ranked, &target_sku, &actor_a, &actor_b, 100, 10_000);
    ranked.refresh_npc_rivalries(now);
    let key = if firm_a <= firm_b {
        format!("{firm_a}|{firm_b}")
    } else {
        format!("{firm_b}|{firm_a}")
    };
    let record = ranked
        .leagues
        .npc_rivalries
        .get(&key)
        .expect("ranked target pair exists");
    assert!(
        record
            .shared_quote_skus
            .iter()
            .any(|sku| sku == &target_sku)
    );
    assert!(record.shared_fill_skus.iter().any(|sku| sku == &target_sku));
    assert_eq!(record.top_sku.as_deref(), Some(target_sku.as_str()));
    assert!(record.shared_quote_skus.len() <= MAX_NPC_RIVALRY_SKUS);
    assert!(ranked.npc_rivalry_stats().tracked_shared_skus <= MAX_NPC_RIVALRY_PAIR_SKUS);
}

#[test]
fn npc_rivalry_incremental_tape_cache_matches_cold_rebuild() {
    let mut warm = enabled_world(745);
    let bots: Vec<(String, String)> = warm
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .take(2)
        .collect();
    assert_eq!(bots.len(), 2);
    let (_, actor_a) = bots[0].clone();
    let (_, actor_b) = bots[1].clone();
    let sku = stackable_sku(&warm);
    let now = T0 + 12 * TICK;
    warm.world_time_ms = now;
    record_fill(&mut warm, &sku, &actor_a, &actor_b, 3, 4_000);
    record_fill(&mut warm, &sku, &actor_a, "external_sector", 2, 1_500);
    warm.refresh_npc_rivalries(now);
    assert!(!warm.leagues.npc_rivalries.is_empty());

    // Clone resets the transient tape cache while keeping persisted state.
    let mut cold = warm.clone();
    warm.market.orders.clear();
    cold.market.orders.clear();
    warm.liquidity.desks.clear();
    cold.liquidity.desks.clear();
    let later = now + TICK;
    warm.world_time_ms = later;
    cold.world_time_ms = later;
    record_fill(&mut warm, &sku, &actor_b, &actor_a, 5, 6_500);
    record_fill(&mut cold, &sku, &actor_b, &actor_a, 5, 6_500);
    warm.refresh_npc_rivalries(later);
    cold.refresh_npc_rivalries(later);

    assert_eq!(warm.leagues, cold.leagues);
    assert_eq!(warm.leagues.npc_rivalries, cold.leagues.npc_rivalries);
    assert_eq!(warm.world_events, cold.world_events);
    assert!(
        warm.leagues
            .npc_rivalries
            .values()
            .any(|record| { record.shared_fill_skus.iter().any(|value| value == &sku) })
    );
}
