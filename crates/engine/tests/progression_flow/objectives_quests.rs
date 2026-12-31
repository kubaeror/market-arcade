//! Objective evaluators and filters, contact state, campaign act one, choices,
//! reset boundaries and claim/choice rollback semantics.

use domain::content::{ObjectiveDef, ObjectiveFilters};
use domain::enums::{ContactId, Difficulty, ObjectiveKind};
use engine::WorldError;
use engine::progression::armory::armory_offers;
use engine::progression::contacts as contacts_api;
use engine::progression::events::ProgressEvent;
use engine::progression::paths;
use engine::progression::perks;
use engine::progression::quests::eval;
use engine::progression::state::QuestStatus;
use engine::progression::time::{day_index, rotation_index, week_index};
use engine::world::World;

use crate::common;

use super::support::*;

#[test]
fn every_content_quest_objective_has_an_evaluator() {
    let data_dir = common::curated_data_dir();
    let (_catalog, content) = common::load_catalog_and_content(&data_dir);
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    assert_eq!(world.progression.content.quests.len(), 271);
    assert_eq!(
        world.progression.content.quests.len(),
        content.quests.quests.len()
    );
    let mut seen_kinds = std::collections::BTreeSet::new();
    for quest in world
        .progression
        .content
        .quests
        .values()
        .cloned()
        .collect::<Vec<_>>()
    {
        for objective in quest
            .objectives
            .iter()
            .chain(quest.optional_objectives.iter())
        {
            seen_kinds.insert(objective.kind.clone());
            let view = eval::objective_view(
                &world,
                &alice,
                objective,
                engine::progression::state::ObjectiveProgress::default(),
            );
            assert_eq!(view.kind, objective.kind, "quest {}", quest.id);
            assert!(view.target_count >= 1);
        }
    }
    assert_eq!(seen_kinds.len(), 28);
    // All 29 vocabulary kinds have a live/event evaluator path.
    for kind in ObjectiveKind::ALL {
        let mut objective = ObjectiveDef {
            kind: kind.as_str().to_string(),
            count: 1,
            min_value_cents: None,
            filters: None,
            difficulty_scale_micro: None,
            description: None,
        };
        if matches!(
            kind,
            ObjectiveKind::TradeVolume | ObjectiveKind::RealizedProfit
        ) {
            objective.min_value_cents = Some(100);
        }
        if kind == ObjectiveKind::ContactTrust {
            objective.filters = Some(ObjectiveFilters {
                contact: Some("mara_voss".to_string()),
                ..ObjectiveFilters::default()
            });
        }
        if kind == ObjectiveKind::AcquireItem {
            objective.filters = Some(ObjectiveFilters {
                category: Some("stickers".to_string()),
                ..ObjectiveFilters::default()
            });
        }
        let mut record = engine::progression::state::ObjectiveProgress::default();
        if eval::is_live_kind(kind) {
            let (_, _done) = eval::live_progress(&world, &alice, &objective);
        } else {
            let mut event = ProgressEvent::new(kind, 1);
            event.value_cents = 500;
            event.realized_cents = 500;
            event.contact = Some("mara_voss".to_string());
            event.sticker_count = 4;
            assert!(
                eval::apply_event_to_objective(&world, &objective, &mut record, &event)
                    || matches!(kind, ObjectiveKind::ApplySticker),
                "kind {} not evaluated",
                kind.as_str()
            );
        }
        let _view = eval::objective_view(&world, &alice, &objective, record);
    }
    for kind in [
        ObjectiveKind::NetWorth,
        ObjectiveKind::HoldFloatPercent,
        ObjectiveKind::ContactTrust,
        ObjectiveKind::LeagueJoin,
        ObjectiveKind::TradeCount,
        ObjectiveKind::OpenContainers,
        ObjectiveKind::TradeUp,
        ObjectiveKind::ApplySticker,
        ObjectiveKind::VaultPurchase,
        ObjectiveKind::RealizedProfit,
        ObjectiveKind::TradeVolume,
        ObjectiveKind::QuietTrade,
        ObjectiveKind::LotBuy,
        ObjectiveKind::AuctionWin,
        ObjectiveKind::WantedFulfill,
        ObjectiveKind::WantedPost,
        ObjectiveKind::ExchangeTrade,
        ObjectiveKind::ArmoryPass,
        ObjectiveKind::ArmoryRedeem,
        ObjectiveKind::ArmoryCredits,
        ObjectiveKind::PredictionTrade,
        ObjectiveKind::CreditRepay,
        ObjectiveKind::PlaceLocker,
        ObjectiveKind::PlaceOrders,
        ObjectiveKind::ReadArticle,
        ObjectiveKind::WitnessEvent,
        ObjectiveKind::CompleteQuests,
        ObjectiveKind::AcquireItem,
        ObjectiveKind::VaultBuyback,
    ] {
        let mut objective = ObjectiveDef {
            kind: kind.as_str().to_string(),
            count: 1,
            min_value_cents: None,
            filters: None,
            difficulty_scale_micro: None,
            description: None,
        };
        if matches!(
            kind,
            ObjectiveKind::TradeVolume | ObjectiveKind::RealizedProfit
        ) {
            objective.min_value_cents = Some(100);
        }
        let mut progress = engine::progression::state::ObjectiveProgress::default();
        if !eval::is_live_kind(kind) {
            let mut event = ProgressEvent::new(kind, 1);
            event.value_cents = 500;
            event.realized_cents = 500;
            assert!(eval::apply_event_to_objective(
                &world,
                &objective,
                &mut progress,
                &event
            ));
            let view = eval::objective_view(&world, &alice, &objective, progress);
            assert!(view.completed, "kind {} should complete", kind.as_str());
        }
        let _ = &mut objective;
    }
}

#[test]
fn objective_filters_match_metadata() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let obj = ObjectiveDef {
        kind: "open_containers".to_string(),
        count: 1,
        min_value_cents: None,
        filters: Some(ObjectiveFilters {
            container_kind: Some("sticker_capsule".to_string()),
            venue: Some(vec!["vault_retail".to_string()]),
            ..ObjectiveFilters::default()
        }),
        difficulty_scale_micro: None,
        description: None,
    };
    let mut progress = engine::progression::state::ObjectiveProgress::default();
    let mut wrong = ProgressEvent::new(ObjectiveKind::OpenContainers, 1);
    wrong.venue = Some("vault_retail".to_string());
    wrong.container_kind = Some("case".to_string());
    assert!(!eval::apply_event_to_objective(
        &world,
        &obj,
        &mut progress,
        &wrong
    ));
    let mut right = ProgressEvent::new(ObjectiveKind::OpenContainers, 1);
    right.venue = Some("vault_retail".to_string());
    right.container_kind = Some("sticker_capsule".to_string());
    assert!(eval::apply_event_to_objective(
        &world,
        &obj,
        &mut progress,
        &right
    ));
    assert!(eval::objective_view(&world, &alice, &obj, progress).completed);

    // Contact filter and source filter on realized profit.
    let profit = ObjectiveDef {
        kind: "realized_profit".to_string(),
        count: 1,
        min_value_cents: Some(1_000),
        filters: Some(ObjectiveFilters {
            source: Some("armory".to_string()),
            ..ObjectiveFilters::default()
        }),
        difficulty_scale_micro: None,
        description: None,
    };
    let mut progress = engine::progression::state::ObjectiveProgress::default();
    let mut wrong_source = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
    wrong_source.source = Some("market".to_string());
    wrong_source.realized_cents = 5_000;
    assert!(!eval::apply_event_to_objective(
        &world,
        &profit,
        &mut progress,
        &wrong_source
    ));
    let mut right_source = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
    right_source.source = Some("armory".to_string());
    right_source.realized_cents = 5_000;
    assert!(eval::apply_event_to_objective(
        &world,
        &profit,
        &mut progress,
        &right_source
    ));
    assert!(eval::objective_view(&world, &alice, &profit, progress).completed);

    // Easy difficulty scales objective targets up/down via difficulty_scale_micro.
    let casual = world
        .create_profile("Casual", Difficulty::Casual, None, T0)
        .expect("casual")
        .id;
    let scaled = ObjectiveDef {
        kind: "realized_profit".to_string(),
        count: 1,
        min_value_cents: Some(10_000),
        filters: None,
        difficulty_scale_micro: Some(std::collections::BTreeMap::from([
            ("casual".to_string(), 800_000),
            ("standard".to_string(), 1_000_000),
            ("hardcore".to_string(), 1_200_000),
        ])),
        description: None,
    };
    let (_, value) = eval::scaled_targets(&world, &casual, &scaled);
    assert_eq!(value, Some(8_000));
}

#[test]
fn contact_initial_state_unlocks_trust_and_effective_perks() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let mara = world.contact_level(&alice, ContactId::MaraVoss);
    assert_eq!(mara, (1, true));
    for contact in ContactId::ALL {
        if contact != ContactId::MaraVoss {
            assert!(
                !world.contact_level(&alice, contact).1,
                "{contact:?} locked"
            );
        }
    }
    assert!(contacts_api::contact_is_protected(ContactId::IrisChen));
    assert_eq!(contacts_api::protected_contact_ids().len(), 12);

    // Mara's L1 fair value gauge resolves from contacts.json.
    assert!(perks::has_contact_feature(
        &world,
        &alice,
        ContactId::MaraVoss,
        "valuation"
    ));
    assert_eq!(
        perks::contact_feature_param(&world, &alice, ContactId::MaraVoss, "valuation", "band_bps"),
        Some(200)
    );
    assert!(!perks::has_contact_feature(
        &world,
        &alice,
        ContactId::MinaPark,
        "intake_priority"
    ));

    // Trust thresholds scale by difficulty: casual reaches L2 at 800 XP.
    let (old, new) =
        contacts_api::grant_trust_xp(&mut world, &alice, ContactId::MaraVoss, 1_000, "test", T0);
    assert_eq!((old, new), (1, 2));
    assert_eq!(world.contact_level(&alice, ContactId::MaraVoss).0, 2);
    assert!(perks::has_contact_feature(
        &world,
        &alice,
        ContactId::MaraVoss,
        "market_book"
    ));

    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    let (_, level) =
        contacts_api::grant_trust_xp(&mut world, &bob, ContactId::MaraVoss, 800, "test", T0);
    assert_eq!(level, 2, "casual multiplier is 0.8x");

    // Unlock condition: first Vault purchase unlocks Mina.
    let mut event = ProgressEvent::new(ObjectiveKind::VaultPurchase, 1);
    event.at_ms = Some(T0);
    world.record_progress_event(&alice, event);
    assert!(world.contact_level(&alice, ContactId::MinaPark).1);
    // Mina L2 Intake Priority boosts the Vault intake quota.
    let before_quota = world.vault_quota_limits(&bob).limit_units;
    contacts_api::unlock_contact(&mut world, &bob, ContactId::MinaPark, "test", T0);
    contacts_api::grant_trust_xp(&mut world, &bob, ContactId::MinaPark, 1_000, "test", T0);
    let after_quota = world.vault_quota_limits(&bob).limit_units;
    assert!(after_quota > before_quota, "Intake Priority +25% quota");

    // Unlock condition: first realized profit $25 unlocks Snipe.
    let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
    profit.realized_cents = 2_500;
    profit.at_ms = Some(T0);
    world.record_progress_event(&alice, profit);
    assert!(world.contact_level(&alice, ContactId::SnipeHale).1);

    // Unlock condition: first 4x sticker craft unlocks Mira.
    let mut craft = ProgressEvent::new(ObjectiveKind::ApplySticker, 4);
    craft.four_of_kind = true;
    craft.sticker_count = 4;
    craft.at_ms = Some(T0);
    world.record_progress_event(&alice, craft);
    assert!(world.contact_level(&alice, ContactId::MiraOkafor).1);

    // Inbox message is stored and mirrored to notifications.
    let messages = world
        .player_progression(&alice)
        .and_then(|state| state.contact_messages.get("mina_park"))
        .cloned()
        .unwrap_or_default();
    assert!(!messages.is_empty());
    assert!(world.profile(&alice).is_some_and(|profile| {
        profile
            .notifications
            .iter()
            .any(|n| n.kind == "contact_message")
    }));
}

#[test]
fn campaign_act_one_flow_rewards_external_inflow_and_contact_unlocks() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let selected: Vec<String> = world
        .quest_views(&alice)
        .into_iter()
        .filter(|quest| quest.category == "campaign" && quest.chapter == Some(1))
        .map(|quest| quest.id)
        .collect();
    assert_eq!(selected.len(), 4);
    assert!(selected.contains(&"camp_1_1".to_string()));
    assert!(
        world
            .quest_views(&alice)
            .iter()
            .any(|quest| quest.id == "mara_voss_intro" && quest.status == "active")
    );

    // camp_1_1: one public Market fill. Seed a bot sell order and buy IOC.
    let stack_sku = "sticker-34_stack";
    world
        .mint_stack("bot_tester", stack_sku, 2, 100, "test", None, None)
        .expect("mint");
    let sell = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "sell".into(),
        sku: stack_sku.into(),
        price_cents: Some(200),
        qty: 1,
        ..Default::default()
    };
    world
        .place_order("bot_tester", &sell, T0)
        .expect("sell rests");
    let buy = engine::market::requests::OrderRequest {
        kind: "market".into(),
        side: "buy".into(),
        sku: stack_sku.into(),
        qty: 1,
        max_price_per_unit_cents: Some(200),
        ..Default::default()
    };
    let fill = world.place_order(&alice, &buy, T0).expect("buy fill");
    assert_eq!(fill.trades.len(), 1);
    let camp11 = world.quest_view(&alice, "camp_1_1").expect("view");
    assert_eq!(
        camp11.status, "completed",
        "trade_count objective completes"
    );
    let inflow_before = world
        .profile(&alice)
        .expect("profile")
        .external_inflow_cents;
    let ledger_before = world.ledger.len();
    let claim = world.claim_quest(&alice, "camp_1_1", T0).expect("claim");
    assert_eq!(claim.quest.status, "claimed");
    let profile = world.profile(&alice).expect("profile");
    assert_eq!(profile.external_inflow_cents, inflow_before + 200);
    assert!(world.ledger.len() > ledger_before);
    assert!(world.ledger.iter().any(
        |entry| entry.kind == engine::LedgerKind::QuestCashReward && entry.amount_cents == 200
    ));
    // Rewards included unlock_contact mina_park.
    assert!(world.contact_level(&alice, ContactId::MinaPark).1);
    // Armory/xp reward reached profile progression.
    assert!(
        world
            .player_progression(&alice)
            .is_some_and(|state| state.xp >= 100)
    );

    // camp_1_2: one VAULT730 purchase.
    let sku = world
        .vault
        .skus
        .keys()
        .find(|sku| {
            world.vault_stock_units(sku) > 0
                && world
                    .catalog
                    .sku(sku)
                    .is_some_and(|meta| meta.stackable && meta.seed_price_cents <= 5_000)
        })
        .cloned()
        .expect("seeded vault stock");
    let checkout = world
        .execute_checkout(
            &alice,
            &engine::vault::CheckoutRequest {
                items: vec![engine::vault::CheckoutLineRequest {
                    instance_id: None,
                    sku: Some(sku.clone()),
                    qty: Some(1),
                    expected_unit_price_cents: None,
                }],
                expected_total_cents: None,
                accept_changed: true,
            },
            T0,
        )
        .expect("checkout");
    assert!(checkout.total_cents > 0);
    assert_eq!(
        world.quest_view(&alice, "camp_1_2").expect("camp12").status,
        "completed"
    );
    world
        .claim_quest(&alice, "camp_1_2", T0)
        .expect("claim camp12");

    // camp_1_3: place a resting market order.
    let rest = engine::market::requests::OrderRequest {
        kind: "limit".into(),
        side: "buy".into(),
        sku: stack_sku.into(),
        price_cents: Some(10),
        qty: 1,
        ..Default::default()
    };
    world.place_order(&alice, &rest, T0).expect("resting order");
    assert_eq!(
        world.quest_view(&alice, "camp_1_3").expect("camp13").status,
        "completed"
    );
    world
        .claim_quest(&alice, "camp_1_3", T0)
        .expect("claim camp13");

    // camp_1_4: read two newsroom articles.
    world.record_article_read(&alice, "newsroom_headlines", false);
    world.record_article_read(&alice, "newsroom_headlines", false);
    assert_eq!(
        world.quest_view(&alice, "camp_1_4").expect("camp14").status,
        "completed"
    );
    // Optional bonus objective (place_locker 2) still incomplete.
    let camp14 = world.quest_view(&alice, "camp_1_4").expect("camp14 view");
    assert!(!camp14.optional_done);
    world
        .claim_quest(&alice, "camp_1_4", T0)
        .expect("claim camp14");

    // Chapter 2 is now active and unlocked Snipe via campaign_chapter 2.
    let progress = paths::campaign_progress(&world, &alice);
    assert_eq!(progress.current_chapter, 2);
    assert!(!progress.paths_unlocked);
    assert!(world.contact_level(&alice, ContactId::SnipeHale).1);
    assert!(
        world
            .quest_views(&alice)
            .iter()
            .any(|quest| quest.id == "camp_2_1" && quest.status == "active")
    );
    // Save/reload snapshot preserves progression state.
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let reloaded = World::from_snapshot_value(snapshot).expect("reload");
    assert_eq!(reloaded.progression, world.progression);
}

#[test]
fn choices_require_selection_apply_trust_flags_and_never_lock_mechanics() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    contacts_api::unlock_contact(&mut world, &alice, ContactId::CipherNowak, "test", T0);
    contacts_api::unlock_contact(&mut world, &alice, ContactId::TheoGhost, "test", T0);
    // Drive camp_7_3 record to choice_required via events.
    let objective = world
        .progression
        .content
        .quests
        .get("camp_7_3")
        .expect("quest")
        .objectives[0]
        .clone();
    assert_eq!(objective.kind, "quiet_trade");
    {
        let state = world.ensure_progression_mut(&alice).expect("state");
        let mut record = engine::progression::state::QuestRecord::new(QuestStatus::Active, None);
        record.accepted_at_ms = Some(T0);
        record.objectives = vec![engine::progression::state::ObjectiveProgress::default(); 1];
        state.quests.insert("camp_7_3".to_string(), record);
    }
    for _ in 0..2 {
        let mut event = ProgressEvent::new(ObjectiveKind::QuietTrade, 1);
        event.contact = Some("cipher_nowak".to_string());
        event.at_ms = Some(T0);
        world.record_progress_event(&alice, event);
    }
    let view = world.quest_view(&alice, "camp_7_3").expect("view");
    assert_eq!(view.status, "choice_required");
    assert!(matches!(
        world.claim_quest(&alice, "camp_7_3", T0),
        Err(WorldError::ChoiceRequired)
    ));
    assert!(matches!(
        world.choose_quest(&alice, "camp_7_3", "nope", T0),
        Err(WorldError::InvalidChoice(_))
    ));
    let old_level = world.contact_level(&alice, ContactId::TheoGhost).0;
    let selected = world
        .choose_quest(&alice, "camp_7_3", "camp_7_3_choice", T0)
        .expect("choose");
    assert_eq!(selected.quest.status, "completed");
    assert_eq!(
        selected.quest.chosen_choice.as_deref(),
        Some("camp_7_3_choice")
    );
    assert!(
        world
            .profile(&alice)
            .expect("profile")
            .flags
            .contains("told_theo")
    );
    assert!(world.contact_level(&alice, ContactId::TheoGhost).0 > old_level);
    let journal = world.journal_view(&alice);
    assert!(
        journal
            .flags
            .iter()
            .any(|flag| flag.id == "told_theo" && flag.set)
    );
    assert!(
        journal
            .story
            .iter()
            .any(|entry| entry.choice_id.as_deref() == Some("camp_7_3_choice"))
    );
    // Choices never lock mechanics or contacts permanently.
    assert!(world.contact_level(&alice, ContactId::CipherNowak).1);
    assert!(world.contact_level(&alice, ContactId::TheoGhost).1);
    let claim = world.claim_quest(&alice, "camp_7_3", T0).expect("claim");
    assert_eq!(claim.quest.status, "claimed");
    // Profile still has both contacts and can call Quiet Desk gating helper.
    assert!(world.require_quiet_access(&alice).is_ok());
}

#[test]
fn weekly_daily_and_armory_reset_boundaries_expire_and_rearm() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    assert_eq!(week_index(world.world_time_ms), 1000);
    assert_eq!(day_index(world.world_time_ms), 7000);
    assert_eq!(
        rotation_index(world.world_time_ms, world.rules.armory.rotation_weeks),
        250
    );
    let weekly: Vec<_> = world
        .quest_views(&alice)
        .into_iter()
        .filter(|quest| quest.category == "weekly")
        .collect();
    assert_eq!(weekly.len(), 3);
    assert!(weekly.iter().all(|quest| quest.status == "active"));
    let weekly_families: std::collections::BTreeSet<String> = weekly
        .iter()
        .map(|quest| {
            quest
                .tags
                .iter()
                .find(|tag| tag.starts_with("family-"))
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(weekly_families.len(), 3, "one mission per weekly family");

    let daily: Vec<_> = world
        .quest_views(&alice)
        .into_iter()
        .filter(|quest| quest.category == "daily")
        .collect();
    assert_eq!(daily.len(), 2);
    assert!(daily.iter().all(|quest| quest.status == "available"));
    let accepted = world
        .accept_quest(&alice, &daily[0].id, T0)
        .expect("accept daily");
    assert_eq!(accepted.status, "active");
    assert_eq!(
        world
            .accept_quest(&alice, &daily[1].id, T0)
            .expect("accept second")
            .status,
        "active"
    );

    // Complete one weekly mission unclaimed, and one daily contract unclaimed.
    let mut weekly_completed = false;
    for quest in &weekly {
        let state = world.ensure_progression_mut(&alice).expect("state");
        if let Some(record) = state.quests.get_mut(&quest.id) {
            record.status = QuestStatus::Completed;
            record.completed_at_ms = Some(T0);
            weekly_completed = true;
            break;
        }
    }
    assert!(weekly_completed);
    {
        let state = world.ensure_progression_mut(&alice).expect("state");
        if let Some(record) = state.quests.get_mut(&daily[0].id) {
            record.status = QuestStatus::Completed;
        }
    }
    // Armory challenge offer: accept one challenge, then jump to next rotation.
    let armory_challenges: Vec<_> = world
        .quest_views(&alice)
        .into_iter()
        .filter(|quest| quest.category == "armory")
        .collect();
    assert_eq!(armory_challenges.len(), 6);
    let accepted_challenge = world
        .accept_quest(&alice, &armory_challenges[0].id, T0)
        .expect("accept armory challenge");
    assert_eq!(accepted_challenge.status, "active");

    // Next day boundary: daily contracts expire and refresh; weekly untouched.
    jump_to_boundary_and_tick(&mut world, T0 + DAY);
    assert_eq!(day_index(world.world_time_ms), 7001);
    assert_eq!(week_index(world.world_time_ms), 1000);
    let expired_daily = world
        .player_progression(&alice)
        .and_then(|state| state.quests.get(&daily[0].id))
        .map(|record| record.status);
    assert!(
        matches!(expired_daily, Some(QuestStatus::Expired)),
        "daily expires at day reset"
    );
    let new_daily: Vec<_> = world
        .quest_views(&alice)
        .into_iter()
        .filter(|quest| quest.category == "daily")
        .collect();
    assert_eq!(new_daily.len(), 2);
    assert!(new_daily.iter().all(|quest| quest.status == "available"
        || quest.status == "active"
        || quest.status == "expired"));
    // Fresh profile accepted offers new cycle remain available.
    assert!(new_daily.iter().any(|quest| quest.status == "available"));

    // Next week boundary: unclaimed completed weekly mission expires and new missions activate.
    jump_to_boundary_and_tick(&mut world, T0 + 7 * DAY);
    assert_eq!(week_index(world.world_time_ms), 1001);
    let finished_id = weekly
        .iter()
        .find(|quest| {
            world.player_progression(&alice).is_some_and(|state| {
                state
                    .history
                    .iter()
                    .any(|row| row.quest_id == quest.id && row.outcome == "expired")
            })
        })
        .map(|quest| quest.id.clone())
        .expect("weekly expiry recorded in history");
    let _ = finished_id;
    let new_weekly: Vec<_> = world
        .quest_views(&alice)
        .into_iter()
        .filter(|quest| quest.category == "weekly")
        .collect();
    assert_eq!(new_weekly.len(), 3);
    assert!(new_weekly.iter().all(|quest| quest.status == "active"));
    assert!(
        new_weekly
            .iter()
            .all(|quest| quest.period_key.as_deref() == Some("week:1001"))
    );

    // Next rotation boundary (28 days from T0): armory challenges re-arm and offers roll.
    let first_rotation_offers = armory_offers(&world, 250);
    jump_to_boundary_and_tick(&mut world, T0 + 28 * DAY);
    assert_eq!(
        rotation_index(world.world_time_ms, world.rules.armory.rotation_weeks),
        251
    );
    let second_rotation_offers = armory_offers(&world, 251);
    let first_ids: std::collections::BTreeSet<_> = first_rotation_offers
        .iter()
        .map(|offer| offer.id.clone())
        .collect();
    let second_ids: std::collections::BTreeSet<_> = second_rotation_offers
        .iter()
        .map(|offer| offer.id.clone())
        .collect();
    assert_ne!(first_ids, second_ids);
    let old_challenge = world
        .player_progression(&alice)
        .and_then(|state| state.quests.get(&armory_challenges[0].id))
        .map(|record| record.status);
    assert!(
        matches!(old_challenge, Some(QuestStatus::Expired)),
        "rotation challenge expired"
    );
    let new_challenges: Vec<_> = world
        .quest_views(&alice)
        .into_iter()
        .filter(|quest| quest.category == "armory")
        .collect();
    assert_eq!(new_challenges.len(), 6);
    assert!(
        new_challenges
            .iter()
            .any(|quest| quest.status == "available")
    );
}

#[test]
fn claim_and_choice_failures_rollback_and_retry_never_duplicates() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    // --- Claim atomicity ---
    activate_quest_record(&mut world, &alice, "camp_1_1");
    {
        let state = world.ensure_progression_mut(&alice).expect("state");
        state.quests.get_mut("camp_1_1").expect("record").status = QuestStatus::Completed;
    }
    let valid_cash = domain::content::RewardDef {
        kind: "cash".to_string(),
        wallet: Some("market".to_string()),
        amount_cents: Some(50_000),
        ..Default::default()
    };
    let valid_xp = domain::content::RewardDef {
        kind: "xp".to_string(),
        xp: Some(100),
        ..Default::default()
    };
    let invalid = domain::content::RewardDef {
        kind: "cash".to_string(),
        wallet: Some("bogus".to_string()),
        amount_cents: Some(1_000),
        ..Default::default()
    };
    {
        let quest = world
            .progression
            .content
            .quests
            .get_mut("camp_1_1")
            .expect("quest");
        quest.rewards = vec![valid_cash.clone(), valid_xp.clone(), invalid];
    }
    let before = world.clone();
    assert!(world.claim_quest(&alice, "camp_1_1", T0).is_err());
    assert_eq!(world, before, "failed claim must be atomic");
    // Fix rewards and claim once; a retry must not duplicate rewards.
    {
        let quest = world
            .progression
            .content
            .quests
            .get_mut("camp_1_1")
            .expect("quest");
        quest.rewards = vec![valid_cash, valid_xp];
    }
    let market_before = world.profile(&alice).expect("p").balances.market_cents;
    let claim = world.claim_quest(&alice, "camp_1_1", T0).expect("claim");
    assert_eq!(claim.rewards.cash.len(), 1);
    assert_eq!(claim.rewards.cash[0].amount_cents, 50_000);
    assert_eq!(
        world.profile(&alice).expect("p").balances.market_cents,
        market_before + 50_000
    );
    let after_claim = world.clone();
    assert!(world.claim_quest(&alice, "camp_1_1", T0).is_err());
    assert_eq!(world, after_claim, "failed retry must not mutate state");

    // --- Choice atomicity ---
    activate_quest_record(&mut world, &alice, "camp_7_3");
    {
        let state = world.ensure_progression_mut(&alice).expect("state");
        state.quests.get_mut("camp_7_3").expect("record").status = QuestStatus::ChoiceRequired;
        state.quests.get_mut("camp_7_3").expect("record").objectives =
            vec![engine::progression::state::ObjectiveProgress {
                count: 2,
                value_cents: 0,
            }];
    }
    let bad_reward_effect = domain::content::ChoiceEffectDef {
        kind: "reward".to_string(),
        reward: Some(domain::content::RewardDef {
            kind: "cash".to_string(),
            wallet: Some("bogus".to_string()),
            amount_cents: Some(500),
            ..Default::default()
        }),
        ..Default::default()
    };
    {
        let quest = world
            .progression
            .content
            .quests
            .get_mut("camp_7_3")
            .expect("quest");
        quest.choices[0].effects.push(bad_reward_effect);
    }
    let before = world.clone();
    assert!(
        world
            .choose_quest(&alice, "camp_7_3", "camp_7_3_choice", T0)
            .is_err()
    );
    assert_eq!(world, before, "failed choice must be atomic");
    {
        let quest = world
            .progression
            .content
            .quests
            .get_mut("camp_7_3")
            .expect("quest");
        quest.choices[0].effects.pop();
    }
    let chosen = world
        .choose_quest(&alice, "camp_7_3", "camp_7_3_choice", T0)
        .expect("choose");
    assert_eq!(chosen.quest.status, "completed");
    assert!(
        world
            .profile(&alice)
            .expect("p")
            .flags
            .contains("told_theo")
    );
    let after_choice = world.clone();
    assert!(
        world
            .choose_quest(&alice, "camp_7_3", "camp_7_3_choice", T0)
            .is_err()
    );
    assert_eq!(world, after_choice);
}
