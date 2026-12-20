#![allow(clippy::too_many_lines)]

//! Task 8 progression integration tests: contacts/trust/perks, quest engine,
//! campaign chapter flow, choices, reset boundaries, Armory Pass lifecycle.

mod common;

const DAY: i64 = 86_400_000;
const TICK: i64 = 300_000;
/// Aligned to a week/rotation boundary (1000 weeks = 250 rotations).
const T0: i64 = 7 * DAY * 1000;

use domain::content::{ObjectiveDef, ObjectiveFilters};
use domain::enums::{ContactId, Difficulty, LockKind, ObjectiveKind, Wallet};
use engine::WorldError;
use engine::progression::armory::{self, armory_offers};
use engine::progression::contacts as contacts_api;
use engine::progression::events::ProgressEvent;
use engine::progression::paths;
use engine::progression::perks;
use engine::progression::quests::eval;
use engine::progression::quests::rewards;
use engine::progression::state::QuestStatus;
use engine::progression::time::{day_index, rotation_index, week_index};
use engine::world::{World, initialize_new_world};

fn new_world_at(now_ms: i64) -> World {
    let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, now_ms).expect("world")
}

fn new_world() -> World {
    new_world_at(T0)
}

fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

/// Advances one tick crossing a specific boundary timestamp.
fn jump_to_boundary_and_tick(world: &mut World, boundary_ms: i64) {
    world.world_time_ms = boundary_ms - TICK;
    world.advance_ticks(1);
}

#[test]
fn every_content_quest_objective_has_an_evaluator() {
    let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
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
fn armory_pass_xp_parallel_completion_credits_redemption_and_rotation() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let vault_before = world.profile(&alice).expect("profile").balances.vault_cents;
    let treasury_before = world.vault.house.treasury.reserve_cents;

    // XP earned before activation is not banked for passes.
    armory::earn_profile_xp(&mut world, &alice, "trade", 500, T0);
    assert_eq!(
        world
            .player_progression(&alice)
            .expect("state")
            .armory
            .credits,
        0
    );
    assert!(
        world
            .player_progression(&alice)
            .expect("state")
            .armory
            .passes
            .is_empty()
    );

    // Buy and activate a pass from Vault Balance ($9.99 ledger sink -> house).
    let pass1 = armory::buy_armory_pass(&mut world, &alice, T0).expect("pass1");
    assert_eq!(pass1.xp_credit_progress, 0);
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        vault_before - 999
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.kind == engine::LedgerKind::ArmoryPass
            && entry.amount_cents == -999
            && !entry.is_external_inflow()
    }));
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        treasury_before + 999
    );
    assert_eq!(
        world
            .player_progression(&alice)
            .expect("state")
            .stats
            .armory_pass_count,
        1,
        "armory_pass progress recorded"
    );
    // An accepted armory_pass challenge completes from the activation event.
    let armory_pass_quest = world
        .progression
        .content
        .quests
        .values()
        .find(|quest| {
            quest.category == "armory"
                && quest
                    .objectives
                    .iter()
                    .any(|objective| objective.kind == "armory_pass")
                && world
                    .quest_views(&alice)
                    .iter()
                    .any(|view| view.id == quest.id && view.status == "available")
        })
        .map(|quest| quest.id.clone());
    if let Some(quest_id) = armory_pass_quest {
        world
            .accept_quest(&alice, &quest_id, T0)
            .expect("accept armory pass challenge");
        let mut event = ProgressEvent::new(ObjectiveKind::ArmoryPass, 1);
        event.at_ms = Some(T0);
        world.record_progress_event(&alice, event);
        assert_eq!(
            world
                .quest_view(&alice, &quest_id)
                .map(|quest| quest.status),
            Some("completed".to_string())
        );
    }

    // 100 trade XP -> 1 credit, progress 100.
    armory::earn_profile_xp(&mut world, &alice, "trade", 100, T0);
    {
        let state = world.player_progression(&alice).expect("state");
        assert_eq!(state.armory.credits, 1);
        assert_eq!(state.armory.passes[0].xp_credit_progress, 100);
    }
    // Buy a second pass; both progress in parallel on the next XP grant.
    let _pass2 = armory::buy_armory_pass(&mut world, &alice, T0).expect("pass2");
    armory::earn_profile_xp(&mut world, &alice, "trade", 900, T0);
    {
        let state = world.player_progression(&alice).expect("state");
        assert_eq!(state.armory.passes.len(), 2);
        assert_eq!(state.armory.passes[0].xp_credit_progress, 1_000);
        assert_eq!(state.armory.passes[1].xp_credit_progress, 900);
        // 10 credits from pass1 + 9 credits from pass2 = 19 total.
        assert_eq!(state.armory.credits, 19);
    }
    // Daily trade cap is 1000 XP: another trade XP grant applies zero.
    armory::earn_profile_xp(&mut world, &alice, "trade", 500, T0);
    assert_eq!(
        world
            .player_progression(&alice)
            .expect("state")
            .armory
            .passes[0]
            .xp_credit_progress,
        1_000
    );
    // Quest XP (cap 5000) completes both passes in parallel; 40 credits each.
    armory::earn_profile_xp(&mut world, &alice, "quest", 5_000, T0);
    {
        let state = world.player_progression(&alice).expect("state");
        assert_eq!(state.armory.credits, 80);
        assert!(state.armory.passes.iter().all(|pass| pass.completed));
        assert_eq!(state.armory.active_pass_count(), 0);
        assert_eq!(state.stats.armory_pass_completed_count, 2);
    }
    // Completed passes freed slots: can activate up to 5 concurrent passes.
    for _ in 0..5 {
        armory::buy_armory_pass(&mut world, &alice, T0).expect("pass slot");
    }
    assert!(matches!(
        armory::buy_armory_pass(&mut world, &alice, T0),
        Err(WorldError::ArmoryPassLimit { max: 5 })
    ));
    // Hana unlock condition: first completed Armory Pass.
    assert!(world.contact_level(&alice, ContactId::HanaSato).1);

    // Redeem an offer: credits spent non-refundable, item locked 6h with FVM basis.
    let rotation = rotation_index(world.world_time_ms, world.rules.armory.rotation_weeks);
    let offers = armory_offers(&world, rotation);
    assert_eq!(offers.len(), 12);
    let offer = offers
        .iter()
        .find(|offer| offer.cost_credits <= 80)
        .cloned()
        .expect("affordable offer");
    let credits_before = world
        .player_progression(&alice)
        .expect("state")
        .armory
        .credits;
    let result = armory::redeem_armory_offer(&mut world, &alice, &offer.id, T0).expect("redeem");
    assert_eq!(
        result.credits_after,
        credits_before - i64::try_from(offer.cost_credits).unwrap_or(0)
    );
    assert_eq!(
        result.credits_after,
        world
            .player_progression(&alice)
            .expect("state")
            .armory
            .credits
    );
    assert!(result.cost_basis_cents > 0);
    assert_eq!(result.redemption.unlock_at_ms, T0 + 21_600_000);
    if let Some(instance_id) = &result.redemption.instance_id {
        let instance = world
            .inventory
            .instances
            .get(instance_id)
            .expect("instance");
        assert_eq!(instance.owner_id, alice);
        assert_eq!(instance.lock_kind, Some(LockKind::Armory));
        assert_eq!(instance.unlock_at_ms, Some(T0 + 21_600_000));
        assert_eq!(instance.cost_basis_cents, result.cost_basis_cents);
    }
    // Redemption limit reached returns structured error.
    let limit = offer.profile_limit;
    let state = world.ensure_progression_mut(&alice).expect("state");
    state.armory.credits = 100_000;
    for _ in 1..limit {
        armory::redeem_armory_offer(&mut world, &alice, &offer.id, T0)
            .expect("redeem within limit");
    }
    assert!(matches!(
        armory::redeem_armory_offer(&mut world, &alice, &offer.id, T0),
        Err(WorldError::ArmoryRedeemLimit { .. })
    ));

    // Credits persist across the rotation rollover; old offers expire.
    let credits_before_rollover = world
        .player_progression(&alice)
        .expect("state")
        .armory
        .credits;
    let passes_before = world
        .player_progression(&alice)
        .expect("state")
        .armory
        .passes
        .len();
    let next_rotation = T0 + 28 * DAY;
    jump_to_boundary_and_tick(&mut world, next_rotation);
    let state = world.player_progression(&alice).expect("state");
    assert_eq!(state.armory.credits, credits_before_rollover);
    assert_eq!(state.armory.passes.len(), passes_before);
    assert_eq!(
        rotation_index(world.world_time_ms, world.rules.armory.rotation_weeks),
        251
    );
    assert!(matches!(
        armory::redeem_armory_offer(&mut world, &alice, &offer.id, next_rotation),
        Err(WorldError::ArmoryOfferExpired(_))
    ));
    // New rotation offers are redeemable.
    let new_offers = armory_offers(&world, 251);
    assert!(!new_offers.is_empty());
    let _ = armory::redeem_armory_offer(&mut world, &alice, &new_offers[0].id, next_rotation)
        .expect("new rotation offer redeemable");
}

#[test]
fn path_declaration_switch_is_free_and_preserves_progress() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    // Paths locked before chapter 8.
    assert!(matches!(
        world.declare_path(&alice, "architect", T0),
        Err(WorldError::PathLocked { chapter: 8 })
    ));
    // Simulate campaign chapters 1-8 completed by marking their quests claimed.
    let chapter_ids: Vec<String> = world
        .progression
        .content
        .quests
        .values()
        .filter(|quest| quest.category == "campaign" && quest.chapter.is_some_and(|c| c <= 8))
        .map(|quest| quest.id.clone())
        .collect();
    {
        let state = world.ensure_progression_mut(&alice).expect("state");
        for id in chapter_ids {
            let mut record =
                engine::progression::state::QuestRecord::new(QuestStatus::Claimed, None);
            record.completed_at_ms = Some(T0);
            record.claimed_at_ms = Some(T0);
            state.quests.insert(id, record);
        }
    }
    assert!(paths::campaign_progress(&world, &alice).paths_unlocked);
    let before_trust = world.profile(&alice).expect("profile").contacts.clone();
    let before_history = world
        .player_progression(&alice)
        .expect("state")
        .history
        .clone();
    let architect = world
        .declare_path(&alice, "architect", T0)
        .expect("declare");
    assert!(architect.active);
    assert_eq!(world.active_path(&alice).as_deref(), Some("architect"));
    let curator = world.declare_path(&alice, "curator", T0).expect("switch");
    assert!(curator.active);
    assert!(curator.unlockable);
    assert_eq!(world.active_path(&alice).as_deref(), Some("curator"));
    assert_eq!(
        world.profile(&alice).expect("profile").contacts,
        before_trust
    );
    assert_eq!(
        world.player_progression(&alice).expect("state").history,
        before_history
    );
    assert!(matches!(
        world.declare_path(&alice, "unknown", T0),
        Err(WorldError::InvalidPath(_))
    ));
    // Reporter/quiet mechanics remain available regardless of path.
    assert_eq!(paths::path_views(&world, &alice).len(), 4);
    assert_eq!(
        world.journal_view(&alice).active_path.as_deref(),
        Some("curator")
    );
}

#[test]
fn legacy_contracts_unlock_after_path_capstone_claim() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    assert!(
        !world
            .quest_views(&alice)
            .iter()
            .any(|quest| quest.category == "legacy")
    );
    // Mark required path capstone completed, then claim via rewards.
    let capstone = world
        .progression
        .content
        .quests
        .values()
        .find(|quest| quest.id == "path_architect_16_2")
        .cloned()
        .expect("capstone");
    let progression = world.ensure_progression_mut(&alice).expect("state");
    progression.active_path = Some("architect".to_string());
    let mut record = engine::progression::state::QuestRecord::new(QuestStatus::Completed, None);
    record.accepted_at_ms = Some(T0);
    record.completed_at_ms = Some(T0);
    record.objectives =
        vec![engine::progression::state::ObjectiveProgress::default(); capstone.objectives.len()];
    record.claimed_at_ms = None;
    progression.quests.insert(capstone.id.clone(), record);
    // Mark prerequisites trusted.
    contacts_api::unlock_contact(&mut world, &alice, ContactId::MaraVoss, "test", T0);
    contacts_api::grant_trust_xp(&mut world, &alice, ContactId::MaraVoss, 3_000, "test", T0);
    let claim = world
        .claim_quest(&alice, "path_architect_16_2", T0)
        .expect("claim capstone");
    assert_eq!(claim.quest.status, "claimed");
    assert!(world.journal_view(&alice).legacy_unlocked);
    let views = world.quest_views(&alice);
    assert!(views.iter().any(|quest| quest.category == "legacy"));
    assert!(
        world
            .profile(&alice)
            .expect("profile")
            .titles
            .iter()
            .any(|title| title == "title_market_architect")
    );
}

#[test]
fn reward_loot_minting_is_deterministic_with_reward_lock() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let spec = domain::content::LootSpec {
        category: Some("stickers".to_string()),
        rarity: Some("rarity_rare".to_string()),
        base_id: None,
        sku: None,
        quantity: 2,
        note: None,
    };
    let first = rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "test_loot",
        7,
        "quest_reward",
        T0,
    )
    .expect("loot");
    assert_eq!(first.qty, 2);
    assert!(first.cost_basis_cents > 0);
    assert_eq!(first.unlock_at_ms, T0 + 21_600_000);
    // Repeating with same seed and salt mints the same SKU.
    let second = rewards::mint_loot(
        &mut world,
        &alice,
        &spec,
        "test_loot",
        7,
        "quest_reward",
        T0,
    )
    .expect("loot2");
    assert_eq!(first.sku, second.sku);
    // Explicit SKU locks and FVM basis.
    let explicit = domain::content::LootSpec {
        sku: Some("key-1385_stack".to_string()),
        quantity: 1,
        ..Default::default()
    };
    let grant = rewards::mint_loot(
        &mut world,
        &alice,
        &explicit,
        "explicit",
        1,
        "quest_reward",
        T0,
    )
    .expect("explicit loot");
    assert_eq!(grant.sku, "key-1385_stack");
    assert_eq!(grant.qty, 1);
    let stack = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.id == grant.stack_id.clone().unwrap_or_default())
        .expect("stack");
    assert_eq!(stack.unlock_at_ms, Some(T0 + 21_600_000));
    assert_eq!(stack.lock_kind, Some(LockKind::Reward));
    let _ = (Wallet::Market, T0);
}
